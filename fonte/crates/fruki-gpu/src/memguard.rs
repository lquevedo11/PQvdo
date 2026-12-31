//! The floors the driver's shader compiles are held to, and what a refused
//! compile is told to its maker. Ported from the base.
//!
//! It is the admission of one thing that cannot be undone half way, a
//! compile inside the driver. The base's own commit figures (the drawn
//! pipelines' 4 GiB headroom floor in `pipeline::make`, the advisor's
//! warning) decide what is kept; this decides what may start.
//!
//! Why: the card's shader compiler runs inside our process and takes
//! gigabytes for a big program. Where it finds no memory it ends the process
//! (`ptxas fatal: Memory allocation failure`), and an allocation that fails
//! in a driver library cannot be caught, so it has to be kept from
//! happening: before the driver is asked to compile, the commit the PC can
//! still promise is looked at (`crate::compilemem`).
//!
//! Commit is the hard limit: when it is exhausted allocations fail for the
//! whole process (`FRUKI_MOTOR_COMMIT_FLOOR_MB`, default 4096: commit that must
//! remain; `0` turns that check off). Free physical memory is not: Windows
//! trims working sets and pages to the pagefile, and the title itself commits
//! some 17 GB, so on a 31 GB PC what is free sits near 3 GB in every run. It
//! is a soft throttle (`FRUKI_MOTOR_MEMORY_FLOOR_MB`, default 1024; `0` off):
//! under it nothing is refused for that alone, compiles are let start one at
//! a time. A floor of 3072 refused 4,182 compiles in one run.
//!
//! The commit left is the limit of the moment plus what the pagefiles may
//! still grow by ([`available_commit`], `FRUKI_MOTOR_COMMIT_GROWTH=0` for the
//! limit alone). Counted from the limit of the moment alone
//! (`ullAvailPageFile`), a system-managed pagefile kept the guard at its
//! floor through the whole world load: 1,325 to 1,354 compiles put off in
//! each of three runs (RTX 5080, 32 GB, Series X, 1440p and 4K), the draws of
//! those pipelines dropped and the game at 0.1 to 0.2 fps, with 3.9 GB left
//! under the limit of the moment while 83 GB could still be committed.
//!
//! shortcut: the figures are the system's, read when asked, with no
//! reservation: two threads that ask together can both be let through. The
//! floors are large against any one compile, which covers that.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};

use windows_sys::Win32::System::SystemInformation::MEMORYSTATUSEX;

const MIB: u64 = 1 << 20;
const GIB: u64 = 1 << 30;
const PHYSICAL_FLOOR_MB: u64 = 1024;
const COMMIT_FLOOR_MB: u64 = 4096;

/// What the system says is free.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Figures {
    /// The PC's physical memory.
    pub(crate) physical: u64,
    /// Physical memory available now.
    pub(crate) free_physical: u64,
    /// Commit that can still be promised: the commit limit less the commit,
    /// plus what the pagefiles may still grow by.
    pub(crate) free_commit: u64,
}

/// What must remain free after a compile starts (0: not checked).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Floors {
    pub(crate) physical: u64,
    pub(crate) commit: u64,
}

/// The answer for one compile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Verdict {
    Allow,
    /// Free physical memory would fall under its (soft) floor: nothing is
    /// refused for that alone ([`Verdict::refuses`]).
    Throttle,
    /// The commit left would fall under its floor.
    Commit,
}

impl Verdict {
    /// Whether the compile is turned down: only for commit.
    pub(crate) fn refuses(self) -> bool {
        self == Verdict::Commit
    }

    fn text(self) -> &'static str {
        match self {
            Verdict::Allow => "allowed",
            Verdict::Throttle => "free physical memory would fall under its soft floor",
            Verdict::Commit => "the commit left would fall under its floor",
        }
    }
}

/// The floors the switches name; a value that is not a number is the default.
pub(crate) fn floors_of(physical_mb: Option<&str>, commit_mb: Option<&str>) -> Floors {
    let mb = |v: Option<&str>, default: u64| {
        v.and_then(|v| v.trim().parse::<u64>().ok()).unwrap_or(default).saturating_mul(MIB)
    };
    Floors { physical: mb(physical_mb, PHYSICAL_FLOOR_MB), commit: mb(commit_mb, COMMIT_FLOOR_MB) }
}

/// Whether `size` more bytes may be taken. Unknown figures (the call failed)
/// let it through: nothing is known to be wrong.
pub(crate) fn decide(size: u64, figures: Option<Figures>, floors: Floors) -> Verdict {
    let Some(f) = figures else {
        return Verdict::Allow;
    };
    if floors.commit > 0 && f.free_commit.saturating_sub(size) < floors.commit {
        return Verdict::Commit;
    }
    if floors.physical > 0 && f.free_physical.saturating_sub(size) < floors.physical {
        return Verdict::Throttle;
    }
    Verdict::Allow
}

/// The system's figures now (the base's own query, `host::specs::memory_status`).
pub(crate) fn figures_now() -> Option<Figures> {
    let m = crate::host::specs::memory_status()?;
    Some(Figures { physical: m.ullTotalPhys, free_physical: m.ullAvailPhys, free_commit: available_commit(&m) })
}

/// The floors of this run.
pub(crate) fn floors() -> Floors {
    static FLOORS: OnceLock<Floors> = OnceLock::new();
    *FLOORS.get_or_init(|| {
        let floors = floors_of(
            std::env::var("FRUKI_MOTOR_MEMORY_FLOOR_MB").ok().as_deref(),
            std::env::var("FRUKI_MOTOR_COMMIT_FLOOR_MB").ok().as_deref(),
        );
        tracing::info!(
            physical_mb = floors.physical >> 20,
            commit_mb = floors.commit >> 20,
            "memory guard: a driver compile starts one at a time while free physical memory is under the first floor, and is put off while it would leave commit under the second (FRUKI_MOTOR_MEMORY_FLOOR_MB, FRUKI_MOTOR_COMMIT_FLOOR_MB; 0 turns a check off)"
        );
        floors
    })
}

/// Compiles refused (put off), since the start.
static REFUSED: AtomicU64 = AtomicU64::new(0);

/// [`REFUSED`], for the benchmark record (`compile_put_off`).
pub(crate) fn refused_all() -> u64 {
    REFUSED.load(Ordering::Relaxed)
}

thread_local! {
    /// Set when a compile on this thread was refused for the PC's memory
    /// ([`take_deferred`]).
    static DEFERRED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// A compile the gate (`crate::compilemem`) did not let start: counted, said
/// in the log (the first, and every power of two after), and told to the
/// pipeline's maker, which makes the pipeline again later.
pub(crate) fn refuse_compile(what: &str, verdict: Verdict, figures: Option<Figures>) {
    let n = REFUSED.fetch_add(1, Ordering::Relaxed) + 1;
    if n == 1 || n.is_power_of_two() {
        tracing::warn!(
            what,
            so_far = n,
            free_physical_mb = figures.map_or(0, |f| f.free_physical >> 20),
            free_commit_mb = figures.map_or(0, |f| f.free_commit >> 20),
            reason = verdict.text(),
            "memory guard: a compile is put off (it is made again later; the process goes on)"
        );
    }
    DEFERRED.set(true);
}

/// Whether a compile on this thread was refused by the guard since the last
/// call. A pipeline whose compile was refused so is not refused for good: it
/// is made again later (`pipeline::make`).
pub(crate) fn take_deferred() -> bool {
    DEFERRED.replace(false)
}

/// Whether a compile on this thread was refused since [`take_deferred`]
/// (looked at, not taken).
pub(crate) fn deferred() -> bool {
    DEFERRED.get()
}

/// The error a refused compile gives: what the driver itself gives when it
/// finds no memory.
pub(crate) fn refusal() -> windows::core::Error {
    windows::core::Error::from(windows::Win32::Foundation::E_OUTOFMEMORY)
}

/// What is left to commit: what is left under the system's commit limit now,
/// plus what its pagefiles may still grow by ([`commit_growth`]).
pub(crate) fn available_commit(status: &MEMORYSTATUSEX) -> u64 {
    status.ullAvailPageFile.saturating_add(commit_growth(status))
}

/// How much more the system's commit limit can grow: Windows grows a
/// system-managed pagefile (the default) when commit reaches the limit, up to
/// three times the RAM (at least 4 GB) and an eighth of its volume, and a
/// custom one up to its maximum. Counting only the limit of the moment, a
/// PC with 61.6 GB of RAM and a 7.9 GB system-managed pagefile (that Windows
/// grew to 13 GB in the same run) read 0.9 GB left to commit while 23 GB of
/// RAM was free. What a pagefile can still grow by is also held to the free
/// space of its volume, less 8 GB. Read from `HKLM\SYSTEM\
/// CurrentControlSet\Control\Session Manager\Memory Management\PagingFiles`;
/// the free space is looked at again every 5 s.
/// `FRUKI_MOTOR_COMMIT_GROWTH=0`: the limit of the moment alone.
fn commit_growth(status: &MEMORYSTATUSEX) -> u64 {
    static OFF: OnceLock<bool> = OnceLock::new();
    if *OFF.get_or_init(|| std::env::var_os("FRUKI_MOTOR_COMMIT_GROWTH").is_some_and(|v| v == "0")) {
        return 0;
    }
    static FILES: OnceLock<Vec<Pagefile>> = OnceLock::new();
    let files = FILES.get_or_init(|| {
        let files = pagefiles();
        let said: Vec<String> = files
            .iter()
            .map(|f| match f.max_mb {
                Some(mb) => format!("{} up to {mb} MB", f.root),
                None => format!("{} system-managed", f.root),
            })
            .collect();
        tracing::info!(
            pagefiles = ?said,
            commit_limit_mib = status.ullTotalPageFile >> 20,
            "pagefiles: commit can grow beyond the limit of the moment (FRUKI_MOTOR_COMMIT_GROWTH=0: not counted)"
        );
        files
    });
    if files.is_empty() {
        return 0;
    }
    static NEXT: AtomicU64 = AtomicU64::new(0);
    static GROWTH: AtomicU64 = AtomicU64::new(0);
    let now = crate::host::now_ms();
    let next = NEXT.load(Ordering::Relaxed);
    if now >= next && NEXT.compare_exchange(next, now.saturating_add(5000), Ordering::Relaxed, Ordering::Relaxed).is_ok() {
        let volumes: Vec<Option<(u64, u64)>> = files.iter().map(|f| volume_space(&f.root)).collect();
        GROWTH.store(growth_of(status.ullTotalPageFile, status.ullTotalPhys, files, &volumes), Ordering::Relaxed);
    }
    GROWTH.load(Ordering::Relaxed)
}

/// What the pagefiles `files` may still grow by, their volumes' size and free
/// space in `volumes` (one each; `None`: not known, that file not counted).
fn growth_of(commit_limit: u64, physical: u64, files: &[Pagefile], volumes: &[Option<(u64, u64)>]) -> u64 {
    // The pagefiles' size now: the commit limit less the RAM (near enough).
    let size_now = commit_limit.saturating_sub(physical);
    let mut most = 0u64;
    let mut room = 0u64;
    let mut roots: Vec<&str> = Vec::new();
    for (file, volume) in files.iter().zip(volumes) {
        let Some((total, free)) = *volume else { continue };
        most += match file.max_mb {
            Some(mb) => mb * MIB,
            None => (3 * physical).max(4 * GIB).min(total / 8),
        };
        if !roots.contains(&file.root.as_str()) {
            roots.push(&file.root);
            room += free.saturating_sub(8 * GIB);
        }
    }
    most.saturating_sub(size_now).min(room)
}

/// A pagefile of the system's: its volume (`C:\`) and its largest size in MB
/// (`None`: system-managed).
struct Pagefile {
    root: String,
    max_mb: Option<u64>,
}

/// The system's pagefiles, from the registry (empty if it cannot be read).
fn pagefiles() -> Vec<Pagefile> {
    use windows_sys::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_MULTI_SZ, RRF_RT_REG_SZ, RegGetValueW};
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let key = wide(r"SYSTEM\CurrentControlSet\Control\Session Manager\Memory Management");
    let value = wide("PagingFiles");
    let types = RRF_RT_REG_MULTI_SZ | RRF_RT_REG_SZ;
    let mut bytes = 0u32;
    // SAFETY: a size query, then the read into a buffer of that size.
    let sized = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            key.as_ptr(),
            value.as_ptr(),
            types,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut bytes,
        )
    };
    if sized != 0 || bytes == 0 {
        return Vec::new();
    }
    let mut buffer = vec![0u16; (bytes as usize).div_ceil(2)];
    // SAFETY: as above; the buffer holds `bytes` bytes.
    let read = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            key.as_ptr(),
            value.as_ptr(),
            types,
            std::ptr::null_mut(),
            buffer.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    if read != 0 {
        return Vec::new();
    }
    let system_drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
    let len = (bytes as usize / 2).min(buffer.len());
    String::from_utf16_lossy(&buffer[..len]).split('\0').filter_map(|entry| parse_pagefile(entry, &system_drive)).collect()
}

/// One `PagingFiles` entry: `<path> [<initial MB> <max MB>]`. No sizes, or a
/// maximum of 0: system-managed; `?:\pagefile.sys`: managed automatically,
/// on the system drive.
fn parse_pagefile(entry: &str, system_drive: &str) -> Option<Pagefile> {
    let mut parts = entry.split_whitespace();
    let path = parts.next()?;
    let drive = path.get(..2).filter(|d| d.ends_with(':'))?;
    let drive = if drive.starts_with('?') { system_drive.get(..2)? } else { drive };
    let sizes: Vec<u64> = parts.filter_map(|p| p.parse().ok()).collect();
    let max_mb = match sizes.as_slice() {
        [_, max] if *max > 0 => Some(*max),
        _ => None,
    };
    Some(Pagefile { root: format!(r"{}\", drive.to_ascii_uppercase()), max_mb })
}

/// A volume's size and its free space, in bytes.
fn volume_space(root: &str) -> Option<(u64, u64)> {
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let wide: Vec<u16> = root.encode_utf16().chain([0]).collect();
    let (mut free, mut total, mut total_free) = (0u64, 0u64, 0u64);
    // SAFETY: a path and three out-values of ours.
    let ok = unsafe { GetDiskFreeSpaceExW(wide.as_ptr(), &mut free, &mut total, &mut total_free) } != 0;
    ok.then_some((total, free))
}

#[cfg(test)]
mod tests {
    use super::{Figures, Floors, Pagefile, Verdict, decide, floors_of, growth_of, parse_pagefile};

    const MB: u64 = 1 << 20;
    const GB: u64 = 1 << 30;

    fn figures(free_physical: u64, free_commit: u64) -> Option<Figures> {
        Some(Figures { physical: 31 * GB, free_physical, free_commit })
    }

    fn floors() -> Floors {
        floors_of(None, None)
    }

    #[test]
    fn the_defaults_are_one_gb_of_memory_and_four_of_commit() {
        assert_eq!(floors(), Floors { physical: GB, commit: 4 * GB });
        assert_eq!(floors_of(Some(" 1024 "), Some("0")), Floors { physical: GB, commit: 0 });
        assert_eq!(floors_of(Some("many"), Some("")), floors(), "what is not a number is the default");
    }

    #[test]
    fn plenty_of_room_lets_a_compile_through() {
        assert_eq!(decide(GB, figures(20 * GB, 40 * GB), floors()), Verdict::Allow);
        // Just on the floors: what remains is the floor, which is allowed.
        assert_eq!(decide(GB, figures(2 * GB, 5 * GB), floors()), Verdict::Allow);
    }

    #[test]
    fn free_memory_under_its_floor_throttles_and_refuses_nothing() {
        assert_eq!(decide(0, figures(GB - 1, 40 * GB), floors()), Verdict::Throttle);
        assert_eq!(decide(64 * MB, figures(GB + 63 * MB, 40 * GB), floors()), Verdict::Throttle);
        assert_eq!(decide(64 * MB, figures(GB + 64 * MB, 40 * GB), floors()), Verdict::Allow);
        // More than is free: throttled, not wrapped around, and not refused.
        let v = decide(40 * GB, figures(2 * GB, 400 * GB), floors());
        assert_eq!(v, Verdict::Throttle);
        assert!(!v.refuses());
        // Commit comes first: with both short the answer is the hard one.
        assert_eq!(decide(0, figures(0, 0), floors()), Verdict::Commit);
        assert!(Verdict::Commit.refuses() && !Verdict::Allow.refuses());
    }

    #[test]
    fn commit_under_its_floor_refuses_even_with_free_memory() {
        assert_eq!(decide(0, figures(20 * GB, 4 * GB - 1), floors()), Verdict::Commit);
        assert_eq!(decide(GB, figures(20 * GB, 4 * GB + GB - 1), floors()), Verdict::Commit);
        assert_eq!(decide(GB, figures(20 * GB, 5 * GB), floors()), Verdict::Allow);
    }

    #[test]
    fn a_floor_of_zero_is_not_checked_and_unknown_figures_let_it_through() {
        let off = floors_of(Some("0"), Some("0"));
        assert_eq!(decide(40 * GB, figures(0, 0), off), Verdict::Allow);
        assert_eq!(decide(40 * GB, None, floors()), Verdict::Allow);
        let commit_only = floors_of(Some("0"), None);
        assert_eq!(decide(0, figures(0, 40 * GB), commit_only), Verdict::Allow);
        assert_eq!(decide(0, figures(40 * GB, 0), commit_only), Verdict::Commit);
    }

    #[test]
    fn a_compile_refused_for_memory_is_told_to_its_maker_once() {
        super::take_deferred();
        assert!(!super::deferred());
        super::refuse_compile("a test", Verdict::Commit, figures(GB, 2 * GB));
        assert!(super::deferred(), "looking does not take it");
        assert!(super::take_deferred(), "refused: told");
        assert!(!super::take_deferred(), "and taken");
    }

    #[test]
    fn pagefile_entries_say_their_volume_and_largest_size() {
        let f = parse_pagefile(r"?:\pagefile.sys", "C:").unwrap();
        assert_eq!((f.root.as_str(), f.max_mb), (r"C:\", None));
        let f = parse_pagefile(r"d:\pagefile.sys 0 0", "C:").unwrap();
        assert_eq!((f.root.as_str(), f.max_mb), (r"D:\", None));
        let f = parse_pagefile(r"C:\pagefile.sys 16384 49152", "C:").unwrap();
        assert_eq!((f.root.as_str(), f.max_mb), (r"C:\", Some(49152)));
        assert!(parse_pagefile("", "C:").is_none());
    }

    #[test]
    fn a_pagefile_grows_to_its_largest_size_within_its_volume() {
        let managed = |root: &str| Pagefile { root: root.to_owned(), max_mb: None };
        // 32 GB of RAM, an 8 GB system-managed pagefile on a 1 TB volume with
        // 500 GB free: it may grow to three times the RAM.
        let files = [managed(r"C:\")];
        let growth = growth_of(40 * GB, 32 * GB, &files, &[Some((1024 * GB, 500 * GB))]);
        assert_eq!(growth, 96 * GB - 8 * GB);
        // A nearly full volume holds it to its free space less 8 GB.
        assert_eq!(growth_of(40 * GB, 32 * GB, &files, &[Some((1024 * GB, 10 * GB))]), 2 * GB);
        // A custom pagefile grows to its maximum; one already there, no more.
        let custom = [Pagefile { root: r"D:\".to_owned(), max_mb: Some(16384) }];
        assert_eq!(growth_of(40 * GB, 32 * GB, &custom, &[Some((1024 * GB, 500 * GB))]), 8 * GB);
        assert_eq!(growth_of(48 * GB, 32 * GB, &custom, &[Some((1024 * GB, 500 * GB))]), 0);
        // A volume that cannot be read is not counted.
        assert_eq!(growth_of(40 * GB, 32 * GB, &files, &[None]), 0);
    }
}
