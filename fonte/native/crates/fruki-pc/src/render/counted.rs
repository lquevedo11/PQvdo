//! Without Resizable BAR: the frame heap that only the card writes (`docs/PC_RENDER.md`, "Without Resizable BAR").
//!
//! Programs that sort what is to be drawn count and list it there and write the arguments of the draws; others and the draws read that. The processor deals
//! out the room and has no business with the bytes. In ordinary memory each count of such a program goes over the bus and back, so this
//! heap has memory of the card's own ([`super::space::Space::cards_own`]) where `FRUKI_MOTOR_COUNTS_ON_CARD` or [`super::space`]'s rule says so.
//!
//! That the processor writes nothing there is what the table of the engine's heaps says (`FrameHeapGlobals`), and is not proven. So it is looked at
//! too: the ordinary memory is still where the processor would write, and the card does not see it any more. It is filled with a pattern, and whatever else
//! is found there later the processor wrote. (What it reads there nobody notices.)
//!
//! After Jesper and Scully (db0c2e3c and 2f99a1a4), GPL-3.0-or-later.
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

/// No count, no address and no number in floating point that anybody writes.
const PATTERN: u64 = 0xa5c3_96e1_5a3c_691e;
/// So much is looked at with each line of the log: a frame waits for it. (All of it with `FRUKI_MOTOR_PC_RENDER_CACHED_CHECK=1`.)
const LOOKED: u64 = 2 << 20;

pub(super) struct Counted {
    /// Where it begins in the block of the frames' data, where the processor finds that, and how long it is.
    pub(super) from: u64,
    cpu: u64,
    pub(super) len: u64,
    /// Bytes that were looked at.
    looked: AtomicU64,
    /// Words that did not have the pattern any more.
    strange: AtomicU64,
    /// How often we wanted to read there ourselves.
    asked: AtomicU64,
}

impl Counted {
    /// # Safety
    /// `cpu` is `len` bytes on a multiple of eight, mapped for as long as this lives, and nobody needs what is in them.
    pub(super) unsafe fn new(from: u64, cpu: u64, len: u64) -> Counted {
        let c = Counted { from, cpu, len, looked: AtomicU64::new(0), strange: AtomicU64::new(0), asked: AtomicU64::new(0) };
        (0..len).step_by(8).for_each(|at| c.word(at).store(PATTERN, Relaxed));
        c
    }

    fn word(&self, at: u64) -> &AtomicU64 {
        // SAFETY: inside the mapping ([`Self::new`]). (If the engine writes there after all, neither of us tears a word.)
        unsafe { AtomicU64::from_ptr((self.cpu + at) as *mut u64) }
    }

    /// Looks at the next `bytes`. Each word that is not the pattern is counted, and is the pattern again. It returns where the first of them lies in the
    /// block, and what it was.
    fn look(&self, bytes: u64) -> Option<(u64, u64)> {
        let bytes = bytes.min(self.len);
        let from = self.looked.fetch_add(bytes, Relaxed);
        let mut found = None;
        for at in (from..from + bytes).step_by(8).map(|at| at % self.len) {
            let is = self.word(at).load(Relaxed);
            if is != PATTERN {
                self.word(at).store(PATTERN, Relaxed);
                self.strange.fetch_add(1, Relaxed);
                found = found.or(Some((self.from + at, is)));
            }
        }
        found
    }

    /// Somebody of ours wants to read there, and the processor has nothing of it.
    pub(super) fn asked(&self, off: u64) {
        if self.asked.fetch_add(1, Relaxed) == 0 {
            tracing::warn!("PC renderer: we were to read {off:#x} of the frames' data, which only the card has (FRUKI_MOTOR_COUNTS_ON_CARD=0 leaves it where the processor sees it)");
        }
    }

    /// For the log. (It looks, too.)
    pub(super) fn line(&self) -> String {
        if let Some((at, word)) = self.look(if super::cached::checked() { self.len } else { LOOKED }) {
            tracing::warn!(
                "PC renderer: the processor wrote {word:#x} at {at:#x} of the frames' data, where only the card was to write, and the card does not see it: with wrong \
                 pictures, FRUKI_MOTOR_COUNTS_ON_CARD=0 leaves that heap in ordinary memory"
            );
        }
        format!(
            "; the heap only the card writes: {} MiB of the card's own from {:#x} on; {} MiB looked at for what the processor wrote there, {} words found; {} reads of ours refused",
            self.len >> 20,
            self.from,
            self.looked.load(Relaxed) >> 20,
            self.strange.load(Relaxed),
            self.asked.load(Relaxed)
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_processor_writes_there_is_found_once_noughts_too() {
        const LEN: u64 = 4096;
        let mut memory = vec![0u64; LEN as usize / 8];
        let cpu = memory.as_mut_ptr() as u64;
        // SAFETY: the test's memory, which outlives it.
        let c = unsafe { Counted::new(0x7000, cpu, LEN) };
        let put = |at: u64, word: u32| {
            // SAFETY: inside it.
            unsafe { ((cpu + at) as *mut u32).write_volatile(word) }
        };
        assert_eq!((c.look(LEN), c.strange.load(Relaxed)), (None, 0));
        // A count that is made nought, half a word, and the last one there is. The next look begins where the last ended, and goes round.
        (put(8, 0), put(2052, 7), put(LEN - 4, 9));
        assert_eq!(c.look(LEN / 2), Some((0x7008, PATTERN & !0xffff_ffff)));
        assert_eq!(c.look(LEN), Some((0x7800, PATTERN & 0xffff_ffff | 7 << 32)));
        assert_eq!((c.look(2 * LEN), c.strange.load(Relaxed), c.looked.load(Relaxed)), (None, 3, 7 * LEN / 2));
    }
}
