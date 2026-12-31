mod loading;
mod sound;

use super::{periods, step};
use crate::engine::fast_sim::Plan;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering};

const FRAME: usize = 0xabb_ef44;
const BLACKED: usize = 0x745_3ed0;

static BASE: OnceLock<usize> = OnceLock::new();

struct Turn {
    phase: u32,
    waited: AtomicU32,
    seen: AtomicU32,
}

impl Turn {
    const fn new(phase: u32) -> Self {
        Self {
            phase,
            waited: AtomicU32::new(0),
            seen: AtomicU32::new(0),
        }
    }

    unsafe fn due(&self) -> bool {
        unsafe { self.advance(at(FRAME), at::<u32>(BLACKED) != 0, step()) }
    }

    fn advance(&self, frame: u32, blacked: bool, step: f32) -> bool {
        let waited = self.waited.load(Ordering::Relaxed) + 1;
        let moved = self.seen.swap(frame, Ordering::Relaxed) != frame;
        let due = blacked || step <= 0.0 || {
            let period = u32::from(periods(step)[0]);
            waited >= period || moved && frame.wrapping_add(self.phase) % period == 0
        };
        self.waited
            .store(if due { 0 } else { waited }, Ordering::Relaxed);
        due
    }
}

unsafe fn at<T: Copy>(rva: usize) -> T {
    unsafe { ((BASE.get().unwrap() + rva) as *const T).read_volatile() }
}

pub(super) unsafe fn prepare(base: usize, plan: &mut Plan) -> Result<(), String> {
    if BASE.set(base).is_err() {
        return Err("fast simulation already prepared".into());
    }
    unsafe {
        loading::prepare(base, plan)?;
        sound::prepare(base, plan)
    }
}

#[cfg(test)]
mod tests {
    use super::Turn;

    #[test]
    fn staggered_passes_catch_up_and_run_on_black_screens() {
        let load = Turn::new(0);
        let sound = Turn::new(1);
        let step = 1.0 / 60.0;
        assert!(!load.advance(1, false, step));
        assert!(sound.advance(1, false, step));
        assert!(load.advance(2, false, step));
        assert!(!sound.advance(2, false, step));
        assert!(sound.advance(2, false, step));
        assert!(load.advance(3, true, step));
        assert!(sound.advance(4, false, 0.0));
    }
}
