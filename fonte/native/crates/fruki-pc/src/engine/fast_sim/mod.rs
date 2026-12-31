//! Experimental scheduling for the retail build. See NOTICE.md for the source.
//!
//! All offsets, function signatures and object layouts below are for this image only.
//! The first thread prepares every change before the engine runs. A mismatch leaves
//! every site alone. Once writes begin, an error must abort startup (start::begin).
mod entity_rates;
mod simulation;

use std::sync::atomic::AtomicUsize;

const BUILD: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";

struct Call {
    name: &'static str,
    at: usize,
    expected: [u8; 5],
    with: usize,
}

struct Entry {
    name: &'static str,
    at: usize,
    expected: &'static [u8],
    with: usize,
}

struct ClockRead {
    at: usize,
    old: [u8; 4],
    new: [u8; 4],
}

#[derive(Default)]
struct Plan {
    calls: Vec<Call>,
    entries: Vec<Entry>,
    detours: Vec<(Entry, &'static AtomicUsize)>,
    reads: Vec<ClockRead>,
}

fn enabled(value: Option<&str>) -> bool {
    value == Some("1")
}

/// All ranges must belong to mapped, readable code. No concurrent patchers.
unsafe fn validate(sites: &mut [(usize, &[u8], &str)]) -> Result<(), String> {
    sites.sort_unstable_by_key(|s| s.0);
    let mut end = 0;
    for &(at, expected, name) in sites.iter() {
        if at < end {
            return Err(format!("overlapping fast simulation hooks at {name}"));
        }
        end = at.checked_add(expected.len()).ok_or("invalid hook range")?;
        // SAFETY: the caller holds the image still until all installations finish.
        if unsafe { std::slice::from_raw_parts(at as *const u8, expected.len()) } != expected {
            return Err(format!("unexpected code at {name}"));
        }
    }
    Ok(())
}

// SAFETY: the range belongs to the mapped build. Native keeps the original scene queue.
unsafe fn same(base: usize, start: usize, end: usize, expected: &str) -> bool {
    let code = unsafe { std::slice::from_raw_parts((base + start) as *const u8, end - start) };
    blake3::hash(code).to_hex().as_str() == expected
}

impl Plan {
    unsafe fn prepare(base: usize) -> Result<Self, String> {
        let mut plan = Plan::default();
        // SAFETY: install checked the build. Modules only populate the plan and their
        // private state here, and have no callers until all hooks have been placed.
        unsafe {
            simulation::prepare(base, &mut plan)?;
            entity_rates::prepare(base, &mut plan)?;
        }
        let mut sites = Vec::new();
        for call in &plan.calls {
            if call.expected[0] != 0xe8 {
                return Err(format!("invalid call at {}", call.name));
            }
            sites.push((call.at, call.expected.as_slice(), call.name));
        }
        for entry in plan
            .entries
            .iter()
            .chain(plan.detours.iter().map(|(entry, _)| entry))
        {
            if !(5..=19).contains(&entry.expected.len()) {
                return Err(format!("invalid entry at {}", entry.name));
            }
            sites.push((entry.at, entry.expected, entry.name));
        }
        for read in &plan.reads {
            sites.push((read.at, &read.old, "sound clock"));
        }
        unsafe { validate(&mut sites) }?;
        Ok(plan)
    }

    unsafe fn apply(self) -> Result<(), String> {
        let failed = |what: &str, e| format!("fast simulation: {what}: {e}");
        // SAFETY: all sites were checked together, are disjoint, and the loader checks
        // each again. Detours displace whole, position-independent instructions. The
        // clock fields are complete RIP displacements, checked against their targets.
        unsafe {
            for (e, original) in &self.detours {
                fruki_loader::detour(e.at, e.expected, &[], e.with, original)
                    .map_err(|error| failed(e.name, error))?;
            }
            for e in &self.entries {
                fruki_loader::replace(e.at, e.expected, e.with)
                    .map_err(|error| failed(e.name, error))?;
            }
            for c in &self.calls {
                fruki_loader::call_site(c.at, &c.expected, c.with)
                    .map_err(|error| failed(c.name, error))?;
            }
            for r in &self.reads {
                fruki_loader::patch(r.at, &r.old, &r.new)
                    .map_err(|error| failed("sound clock", error))?;
            }
        }
        tracing::info!(
            calls = self.calls.len(),
            replacements = self.entries.len(),
            detours = self.detours.len(),
            clock_reads = self.reads.len(),
            "fast simulation: installed"
        );
        Ok(())
    }
}

/// # Safety
/// Called once on the first thread with the verified Native image, before the engine runs.
pub(super) unsafe fn install(base: usize) -> Result<(), String> {
    if !enabled(std::env::var("FRUKI_MOTOR_FAST_SIM").ok().as_deref()) {
        return Ok(());
    }
    if crate::title::BUILD != BUILD {
        tracing::warn!("fast simulation: unsupported build, left off");
        return Ok(());
    }
    match unsafe { Plan::prepare(base) } {
        Ok(plan) => unsafe { plan.apply() },
        Err(reason) => {
            tracing::warn!(%reason, "fast simulation: left off");
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_explicit_one_enables_both_modules() {
        for value in [
            None,
            Some(""),
            Some("0"),
            Some("true"),
            Some(" 1"),
            Some("1 "),
        ] {
            assert!(!enabled(value));
        }
        assert!(enabled(Some("1")));
    }

    #[test]
    fn adjacent_sites_are_valid_but_an_overlap_refuses_the_group() {
        let bytes = [1u8; 10];
        let first = bytes.as_ptr().expose_provenance();
        // SAFETY: all ranges lie in bytes. Validation never writes to the buffer.
        unsafe {
            assert!(
                validate(&mut [(first + 5, &bytes[..5], "b"), (first, &bytes[..5], "a")]).is_ok()
            );
            assert!(
                validate(&mut [(first + 4, &bytes[..5], "b"), (first, &bytes[..5], "a")]).is_err()
            );
        }
    }

    #[test]
    fn a_late_mismatch_rejects_all_sites_before_writing() {
        let bytes = [1u8; 10];
        let first = bytes.as_ptr().expose_provenance();
        // SAFETY: as above.
        let result = unsafe { validate(&mut [(first, &[1; 5], "a"), (first + 5, &[2; 5], "b")]) };
        assert!(result.is_err());
        assert_eq!(bytes, [1; 10]);
    }
}
