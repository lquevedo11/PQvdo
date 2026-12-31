//! When the world was first shown: the first presented frame of 500 draws or
//! more, past the logos, menus and loading screens (the base's `world_since`,
//! the same test as `FRUKI_MOTOR_CAPTURE_WORLD`). The start-screen press
//! (`FRUKI_MOTOR_SKIP_START`) stops there, and Bink movies are not skipped after it
//! (`FRUKI_MOTOR_SKIP_BINK`: a mission's movie is waited for by its script).

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Instant;

static SINCE: OnceLock<Instant> = OnceLock::new();

/// When the first frame of the world was presented; none before.
pub fn world_since() -> Option<Instant> {
    SINCE.get().copied()
}

/// At a present: the draws run on the host so far.
pub(crate) fn frame_drew(drawn: u64) {
    static LAST: AtomicU64 = AtomicU64::new(0);
    let before = LAST.swap(drawn, Relaxed);
    if SINCE.get().is_none() && reached(before, drawn) && SINCE.set(Instant::now()).is_ok() {
        tracing::info!("the world: the first frame of 500 draws or more");
    }
}

/// Whether a frame that ran the draws from `before` to `drawn` is one of the world's.
fn reached(before: u64, drawn: u64) -> bool {
    drawn.saturating_sub(before) >= 500
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frame_of_500_draws_is_the_world() {
        assert!(!reached(0, 499));
        assert!(reached(0, 500));
        assert!(reached(1000, 1600));
        // (A counter that went back is no frame.)
        assert!(!reached(2000, 100));
    }
}
