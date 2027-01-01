//! Without Resizable BAR: which bytes of the frames' data the card's own memory does not have yet (`docs/PC_RENDER.md`, "Without Resizable BAR").
//!
//! The copy that [`super::cached`] keeps lies in ordinary memory there, and programs that follow lists in it wait for the bus at every step. So the
//! card reads memory of its own instead (`FRUKI_MOTOR_FRAMES_ON_CARD`: on by itself on NVIDIA's cards). The engine says thousands of times a frame that
//! it is done with something small, too often for a copy each: it is marked here, and goes with the next lists in as few pieces as there are
//! ([`super::carry`]).
//!
//! After Mandy (MoonEyes, 15a5bd8a), GPL-3.0-or-later.
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};

use windows::Win32::Graphics::Direct3D12::{ID3D12Heap, ID3D12Resource};

/// So many bytes have one mark: a line of the console's caches, which are written back in whole lines too. So what the card writes there itself shares
/// none with what the processor writes, and is not overwritten.
pub(super) const UNIT: usize = 64;

pub(super) struct Marks {
    pub(super) len: usize,
    /// A bit for each [`UNIT`], and one for each of these words with a bit in it.
    units: Box<[AtomicU64]>,
    words: Box<[AtomicU64]>,
}

impl Marks {
    pub(super) fn new(len: usize) -> Marks {
        let nought = |n: usize| (0..n).map(|_| AtomicU64::new(0)).collect::<Box<[_]>>();
        let units = nought(len.div_ceil(64 * UNIT));
        Marks { len, words: nought(units.len().div_ceil(64)), units }
    }

    /// Some bytes were written, and are to go to the card.
    pub(super) fn add(&self, off: usize, bytes: usize) {
        if bytes == 0 {
            return;
        }
        let (first, last) = (off / UNIT, (off + bytes - 1) / UNIT);
        for w in first / 64..=last / 64 {
            let (from, to) = (first.max(64 * w) % 64, last.min(64 * w + 63) % 64);
            // (Behind the bytes, and the word's bit behind its own: who takes a mark finds what it stands for.)
            self.units[w].fetch_or(u64::MAX << from & u64::MAX >> (63 - to), SeqCst);
            self.words[w / 64].fetch_or(1 << (w % 64), SeqCst);
        }
    }

    /// Whether anything was marked that nobody has taken yet.
    pub(super) fn any(&self) -> bool {
        self.words.iter().any(|w| w.load(SeqCst) != 0)
    }

    /// In how many pieces of 64 [`UNIT`]s, 4 KiB, something is marked by now.
    pub(super) fn places(&self) -> u32 {
        self.words.iter().map(|words| words.load(SeqCst).count_ones()).sum()
    }

    /// What was marked, as stretches (where, bytes) in their order. It is marked no longer.
    pub(super) fn take(&self) -> Vec<(u64, u64)> {
        let mut all: Vec<(u64, u64)> = Vec::new();
        for (i, words) in self.words.iter().enumerate() {
            let mut words = if words.load(SeqCst) == 0 { 0 } else { words.swap(0, SeqCst) };
            while words != 0 {
                let w = 64 * i + words.trailing_zeros() as usize;
                words &= words - 1;
                let mut units = self.units[w].swap(0, SeqCst);
                while units != 0 {
                    let from = units.trailing_zeros();
                    let n = (units >> from).trailing_ones();
                    units &= !(u64::MAX >> (64 - n) << from);
                    let at = ((64 * w + from as usize) * UNIT) as u64;
                    let end = (at + u64::from(n) * UNIT as u64).min(self.len as u64);
                    match all.last_mut() {
                        Some((first, len)) if *first + *len == at => *len = end - *first,
                        _ => all.push((at, end - at)),
                    }
                }
            }
        }
        all
    }
}

/// Memory the processor writes, and its like on the card.
pub(super) struct Mirror {
    pub(super) marks: Arc<Marks>,
    pub(super) from: ID3D12Resource,
    /// The memory behind that.
    pub(super) _heap: ID3D12Heap,
    /// The buffer it goes to, and the place in there.
    pub(super) to: ID3D12Resource,
    pub(super) at: u64,
}

#[cfg(test)]
mod tests {
    use super::*;

    const U: u64 = UNIT as u64;

    #[test]
    fn what_was_marked_comes_once_in_as_few_stretches_as_there_are() {
        let m = Marks::new(200 * 64 * UNIT + 100);
        assert!(!m.any() && m.take().is_empty());
        // A byte, two units over an edge, a neighbour of those, nothing, whole words and more, and the end, which is no whole unit.
        let word = 64 * UNIT;
        for (off, n) in [(5, 1), (10 * UNIT - 1, 2), (11 * UNIT, 3), (77, 0), (3 * word - UNIT, 2 * word + 1), (200 * word + 99, 1)] {
            m.add(off, n);
        }
        let word = word as u64;
        assert_eq!(m.places(), 5, "one in the first piece, three of 4 KiB around the whole ones, and the end");
        assert_eq!(m.take(), [(0, U), (9 * U, 3 * U), (3 * word - U, 2 * word + U), (200 * word + U, 100 - U)]);
        assert_eq!((m.any(), m.take(), m.places()), (false, vec![], 0));
        m.add(200 * 64 * UNIT + 99, 1);
        assert!(m.any());
        m.add(0, 200 * 64 * UNIT + 100);
        assert_eq!(m.take(), [(0, 200 * word + 100)]);
    }

    #[test]
    fn no_mark_is_lost_between_threads() {
        const THREADS: usize = 4;
        const EACH: usize = 20_000;
        let m = Marks::new(THREADS * EACH * UNIT);
        let mut seen = vec![0u32; THREADS * EACH];
        let mut count = |all: Vec<(u64, u64)>| all.iter().for_each(|(at, n)| (at / U..(at + n) / U).for_each(|i| seen[i as usize] += 1));
        std::thread::scope(|s| {
            // (Neighbours in one word are different threads'.)
            let all: Vec<_> = (0..THREADS).map(|t| (t, &m)).map(|(t, m)| s.spawn(move || (0..EACH).for_each(|i| m.add((i * THREADS + t) * UNIT, 1)))).collect();
            while all.iter().any(|t| !t.is_finished()) {
                count(m.take());
            }
        });
        count(m.take());
        assert!(seen.iter().all(|n| *n == 1), "each once");
    }
}
