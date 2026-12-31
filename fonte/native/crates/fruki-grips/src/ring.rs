//! Single-producer, single-consumer ring of stereo frames: the engine's mixer
//! thread writes whole 256-frame blocks, the stream thread reads. Lock-free
//! and allocation-free on the producer side.

use std::cell::UnsafeCell;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

pub struct Ring {
    buf: Box<[UnsafeCell<[f32; 2]>]>,
    mask: usize,
    /// Frames ever written / read (wrapping counters).
    head: AtomicUsize,
    tail: AtomicUsize,
    pub dropped_blocks: AtomicU64,
}

// SAFETY: one producer writes only free slots before publishing `head`; one
// consumer reads only published slots before releasing them through `tail`.
unsafe impl Sync for Ring {}
unsafe impl Send for Ring {}

impl Ring {
    pub fn new(capacity_pow2: usize) -> Self {
        assert!(capacity_pow2.is_power_of_two());
        Self {
            buf: (0..capacity_pow2).map(|_| UnsafeCell::new([0.0; 2])).collect(),
            mask: capacity_pow2 - 1,
            head: AtomicUsize::new(0),
            tail: AtomicUsize::new(0),
            dropped_blocks: AtomicU64::new(0),
        }
    }

    pub fn capacity(&self) -> usize {
        self.mask + 1
    }

    /// Producer: a whole block, times `by`, or nothing (when the consumer is far behind).
    pub fn push_block(&self, left: &[f32], right: &[f32], by: f32) -> bool {
        let n = left.len().min(right.len());
        let head = self.head.load(Ordering::Relaxed);
        let tail = self.tail.load(Ordering::Acquire);
        if self.capacity() - head.wrapping_sub(tail) < n {
            self.dropped_blocks.fetch_add(1, Ordering::Relaxed);
            return false;
        }
        for i in 0..n {
            // SAFETY: a free slot, owned by the producer until `head` moves.
            unsafe { *self.buf[(head.wrapping_add(i)) & self.mask].get() = [left[i] * by, right[i] * by] };
        }
        self.head.store(head.wrapping_add(n), Ordering::Release);
        true
    }

    /// Consumer: frames ready.
    pub fn available(&self) -> usize {
        self.head.load(Ordering::Acquire).wrapping_sub(self.tail.load(Ordering::Relaxed))
    }

    /// Consumer: the next frame.
    pub fn pop(&self) -> Option<[f32; 2]> {
        let tail = self.tail.load(Ordering::Relaxed);
        if self.head.load(Ordering::Acquire) == tail {
            return None;
        }
        // SAFETY: a published slot, owned by the consumer until `tail` moves.
        let f = unsafe { *self.buf[tail & self.mask].get() };
        self.tail.store(tail.wrapping_add(1), Ordering::Release);
        Some(f)
    }

    /// Consumer: drops up to `n` frames.
    pub fn skip(&self, n: usize) -> usize {
        let n = n.min(self.available());
        let tail = self.tail.load(Ordering::Relaxed);
        self.tail.store(tail.wrapping_add(n), Ordering::Release);
        n
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn order_capacity_and_drop_policy() {
        let r = Ring::new(8);
        assert!(r.push_block(&[1.0, 2.0, 3.0], &[-1.0, -2.0, -3.0], 1.0));
        assert!(r.push_block(&[4.0, 5.0, 6.0, 7.0, 8.0], &[0.0; 5], 1.0));
        assert!(!r.push_block(&[9.0], &[9.0], 1.0));
        assert_eq!(r.dropped_blocks.load(Ordering::Relaxed), 1);
        assert_eq!(r.pop(), Some([1.0, -1.0]));
        assert_eq!(r.skip(2), 2);
        assert_eq!(r.pop(), Some([4.0, 0.0]));
        assert_eq!(r.available(), 4);
        assert!(r.push_block(&[9.0, 10.0], &[0.0; 2], 1.0));
        assert_eq!(r.skip(100), 6);
        assert_eq!(r.pop(), None);
    }

    #[test]
    fn threads() {
        let r = std::sync::Arc::new(Ring::new(1024));
        let p = r.clone();
        let t = std::thread::spawn(move || {
            let mut k = 0.0f32;
            for _ in 0..2000 {
                let block: Vec<f32> = (0..256).map(|i| k + i as f32).collect();
                while !p.push_block(&block, &block, 1.0) {
                    p.dropped_blocks.fetch_sub(1, Ordering::Relaxed);
                    std::thread::yield_now();
                }
                k += 256.0;
            }
        });
        let mut expect = 0.0f32;
        while expect < 2000.0 * 256.0 {
            if let Some([l, rr]) = r.pop() {
                assert_eq!(l, expect);
                assert_eq!(rr, expect);
                expect += 1.0;
            }
        }
        t.join().unwrap();
    }
}
