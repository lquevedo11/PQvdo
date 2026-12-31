//! Whether the player has vibration on, as `fruki-input` counts it: an even number is on, an odd one off, and each change makes another. What was
//! asked for under an older number is over.
use std::sync::atomic::{AtomicU32, Ordering};

static GENERATION: AtomicU32 = AtomicU32::new(0);

pub(crate) fn current() -> u32 {
    GENERATION.load(Ordering::Acquire)
}

pub(crate) fn is_off(generation: u32) -> bool {
    generation & 1 != 0
}

pub fn set_generation(value: u32) {
    GENERATION.store(value, Ordering::Release);
}

pub(crate) fn accepts(asked: u32, now: u32) -> bool {
    !is_off(now) && asked == now
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_asked_for_before_a_change_is_over() {
        assert_eq!([(0, 0), (2, 2)].map(|(asked, now)| accepts(asked, now)), [true; 2]);
        assert_eq!([(0, 1), (0, 2), (1, 2), (3, 3)].map(|(asked, now)| accepts(asked, now)), [false; 4]);
    }
}
