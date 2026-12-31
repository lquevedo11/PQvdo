//! Parts of the renderer that can be left out while the game runs, to measure what each is worth in one session: `FRUKI_MOTOR_PC_RENDER_WITHOUT=<names>`
//! from the start on, or `set without <names>` in a scene (`none`: all of them work).
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

/// Rows for the title's processor go over the bus by a queue of their own ([`super::away`]).
pub(super) const AWAY: u32 = 1;

const NAMES: [(&str, u32); 1] = [("away", AWAY)];

fn named(names: &str) -> Result<u32, String> {
    names.split([',', ' ']).filter(|n| !n.is_empty() && *n != "none").try_fold(0, |all, name| {
        let part = NAMES.iter().find(|(n, _)| *n == name).ok_or_else(|| format!("no part is called `{name}`"))?;
        Ok(all | part.1)
    })
}

fn out() -> &'static AtomicU32 {
    static OUT: OnceLock<AtomicU32> = OnceLock::new();
    OUT.get_or_init(|| {
        let asked = std::env::var("FRUKI_MOTOR_PC_RENDER_WITHOUT").unwrap_or_else(|_| "away".into());
        AtomicU32::new(named(&asked).unwrap_or_else(|why| {
            tracing::warn!(why, "PC renderer: FRUKI_MOTOR_PC_RENDER_WITHOUT");
            0
        }))
    })
}

pub(super) fn without(part: u32) -> bool {
    out().load(Relaxed) & part != 0
}

pub(crate) fn leave_out(names: &str) -> Result<(), String> {
    out().store(named(names)?, Relaxed);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_are_known_by_name() {
        assert_eq!([named(""), named("none"), named("away")], [Ok(0), Ok(0), Ok(AWAY)]);
        assert!(named("away, shadows").is_err());
    }
}