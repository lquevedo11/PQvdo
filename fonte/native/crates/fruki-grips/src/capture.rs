//! The engine's blocks, from its mixer thread to ours.
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::ring::Ring;

pub(crate) static RING: OnceLock<Ring> = OnceLock::new();
static READY: AtomicBool = AtomicBool::new(false);
static BUSY: AtomicBool = AtomicBool::new(false);

/// The mixer's output is hooked, and its haptics are wanted.
pub fn ready(on: bool) {
    READY.store(on, Ordering::Release);
}

/// Whether the engine's haptics go to a pad of ours.
pub fn capturing() -> bool {
    READY.load(Ordering::Acquire) && crate::runtime::has_pad()
}

/// A block of the engine's, on its mixer thread: it waits for nobody. `by`: the player's strength, 0 for none.
pub fn push(left: &[f32], right: &[f32], by: f32) {
    if by <= 0.0 || crate::feedback::is_off(crate::feedback::current()) || !capturing() || BUSY.swap(true, Ordering::Acquire) {
        return;
    }
    if let Some(ring) = RING.get() {
        ring.push_block(left, right, by);
    }
    BUSY.store(false, Ordering::Release);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_are_taken_with_a_pad_and_wanted_haptics_only() {
        let ring = RING.get_or_init(|| Ring::new(1 << 14));
        let taken = || {
            push(&[0.25; 256], &[-0.5; 256], 0.0);
            push(&[0.5; 256], &[-1.0; 256], 0.5);
            let n = ring.available();
            assert_eq!(ring.pop(), (n != 0).then_some([0.25, -0.5]));
            ring.skip(ring.available());
            n
        };
        ready(true);
        assert_eq!(taken(), 0);
        // (No thread of ours runs here: nobody has begun.)
        crate::runtime::opened(123, 0x28de, 0x1304, Some("none".into()));
        assert_eq!(taken(), 256);
        ready(false);
        assert_eq!(taken(), 0);
        ready(true);
        crate::runtime::closed(123);
        assert_eq!(taken(), 0);
        assert!(!crate::runtime::has_pad());
    }
}
