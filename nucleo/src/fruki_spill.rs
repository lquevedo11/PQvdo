//! FRUKI: admission of explicitly optional GPU resources into non-local memory.
//! No allocation is performed by this ledger. The backend must acknowledge
//! actual allocation and physical release, and only credit verified sampling.
use crate::fruki_memory::{FrukiHostMemory, FrukiHostState};
use std::collections::BTreeMap;

const MIB: u64 = 1 << 20;
const MAX_SAMPLE_AGE_MS: u64 = 1250;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct FrukiSpillId(u64);

#[derive(Debug, Clone, Copy)]
pub struct FrukiSpillSample {
    pub at_ms: u64,
    pub host: FrukiHostMemory,
    pub nonlocal_budget: u64,
    pub nonlocal_usage: u64,
    /// Only acknowledge commits actually visible to all measured counters.
    /// If this cannot be proven, retain the last acknowledged watermark.
    pub accounted_through: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrukiSpillError {
    Unknown,
    Pressure,
    Insufficient,
    InvalidSample,
    InvalidRequest,
    WrongState,
    IdExhausted,
}

#[derive(Debug, Clone, Copy)]
struct Entry {
    bytes: u64,
    sequence: Option<u64>,
}

#[derive(Debug, Default)]
pub struct FrukiSpill {
    sample: Option<FrukiSpillSample>,
    // Keep these after invalidation so an older measurement cannot revive credit.
    last_sample_at: Option<u64>,
    watermark: u64,
    entries: BTreeMap<FrukiSpillId, Entry>,
    next: u64,
    committed: u64,
    unaccounted: u64,
}

impl FrukiSpill {
    pub fn committed_sequence(&self) -> u64 {
        self.committed
    }
    pub fn invalidate(&mut self) {
        self.sample = None;
    }

    pub fn observe(&mut self, s: FrukiSpillSample) -> Result<(), FrukiSpillError> {
        let h = s.host;
        if self.last_sample_at.is_some_and(|t| s.at_ms <= t)
            || s.accounted_through < self.watermark
            || s.accounted_through > self.committed
            || h.physical_total == 0
            || h.physical_free > h.physical_total
            || h.commit_limit == 0
            || h.commit_free > h.commit_limit
            || s.nonlocal_budget == 0
        {
            self.invalidate();
            return Err(FrukiSpillError::InvalidSample);
        }
        self.last_sample_at = Some(s.at_ms);
        if self.watermark != s.accounted_through {
            self.watermark = s.accounted_through;
            self.unaccounted = self
                .entries
                .values()
                .filter(|e| e.sequence.is_none_or(|seq| seq > self.watermark))
                .fold(0u64, |n, e| n.saturating_add(e.bytes));
        }
        self.sample = Some(s);
        Ok(())
    }

    pub fn pending_bytes(&self) -> u64 {
        self.unaccounted
    }

    pub fn headroom(&self, now_ms: u64, state: FrukiHostState) -> Result<u64, FrukiSpillError> {
        if state != FrukiHostState::Healthy {
            return Err(if state == FrukiHostState::Unknown {
                FrukiSpillError::Unknown
            } else {
                FrukiSpillError::Pressure
            });
        }
        let s = self
            .sample
            .filter(|s| now_ms >= s.at_ms && now_ms - s.at_ms <= MAX_SAMPLE_AGE_MS)
            .ok_or(FrukiSpillError::Unknown)?;
        let h = s.host;
        let physical_floor = (h.physical_total / 32).clamp(768 * MIB, 2048 * MIB);
        let commit_floor = (h.commit_limit / 64).clamp(512 * MIB, 1024 * MIB);
        let nonlocal_floor = (s.nonlocal_budget / 16)
            .max(128 * MIB)
            .min(s.nonlocal_budget);
        let room = h
            .physical_free
            .saturating_sub(physical_floor)
            .min(h.commit_free.saturating_sub(commit_floor))
            .min(
                s.nonlocal_budget
                    .saturating_sub(s.nonlocal_usage)
                    .saturating_sub(nonlocal_floor),
            );
        Ok(room.saturating_sub(self.pending_bytes()))
    }

    pub fn reserve(
        &mut self,
        bytes: u64,
        alignment: u64,
        now_ms: u64,
        state: FrukiHostState,
    ) -> Result<FrukiSpillId, FrukiSpillError> {
        if bytes == 0 || !alignment.is_power_of_two() {
            return Err(FrukiSpillError::InvalidRequest);
        }
        let bytes = bytes
            .checked_add(alignment - 1)
            .map(|n| n & !(alignment - 1))
            .ok_or(FrukiSpillError::InvalidRequest)?;
        if bytes > self.headroom(now_ms, state)? {
            return Err(FrukiSpillError::Insufficient);
        }
        self.next = self
            .next
            .checked_add(1)
            .ok_or(FrukiSpillError::IdExhausted)?;
        let id = FrukiSpillId(self.next);
        self.unaccounted = self
            .unaccounted
            .checked_add(bytes)
            .ok_or(FrukiSpillError::Insufficient)?;
        self.entries.insert(
            id,
            Entry {
                bytes,
                sequence: None,
            },
        );
        Ok(id)
    }

    pub fn commit(&mut self, id: FrukiSpillId) -> Result<u64, FrukiSpillError> {
        let e = self
            .entries
            .get_mut(&id)
            .filter(|e| e.sequence.is_none())
            .ok_or(FrukiSpillError::WrongState)?;
        self.committed = self
            .committed
            .checked_add(1)
            .ok_or(FrukiSpillError::IdExhausted)?;
        e.sequence = Some(self.committed);
        Ok(self.committed)
    }

    pub fn cancel(&mut self, id: FrukiSpillId) -> Result<(), FrukiSpillError> {
        if !self.entries.get(&id).is_some_and(|e| e.sequence.is_none()) {
            return Err(FrukiSpillError::WrongState);
        }
        let e = self.entries.remove(&id).unwrap();
        self.unaccounted = self.unaccounted.saturating_sub(e.bytes);
        Ok(())
    }

    /// Only after every relevant GPU fence and actual resource destruction.
    /// An accounted allocation does not grant new credit until a fresh sample.
    pub fn confirm_release(&mut self, id: FrukiSpillId) -> Result<(), FrukiSpillError> {
        if !self.entries.get(&id).is_some_and(|e| e.sequence.is_some()) {
            return Err(FrukiSpillError::WrongState);
        }
        let e = self.entries.remove(&id).unwrap();
        if e.sequence.is_some_and(|seq| seq > self.watermark) {
            self.unaccounted = self.unaccounted.saturating_sub(e.bytes);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const HEALTHY: FrukiHostState = FrukiHostState::Healthy;
    fn sample(at_ms: u64, watermark: u64) -> FrukiSpillSample {
        FrukiSpillSample {
            at_ms,
            host: FrukiHostMemory {
                physical_total: 16 * 1024 * MIB,
                physical_free: 2 * 1024 * MIB,
                commit_limit: 32 * 1024 * MIB,
                commit_free: 3 * 1024 * MIB,
            },
            nonlocal_budget: 4 * 1024 * MIB,
            nonlocal_usage: 2 * 1024 * MIB,
            accounted_through: watermark,
        }
    }
    #[test]
    fn reservation_is_not_double_credit() {
        let mut l = FrukiSpill::default();
        l.observe(sample(10, 0)).unwrap();
        let a = l.reserve(1024 * MIB, 65536, 10, HEALTHY).unwrap();
        assert_eq!(
            l.reserve(512 * MIB, 65536, 10, HEALTHY),
            Err(FrukiSpillError::Insufficient)
        );
        let s = l.commit(a).unwrap();
        l.observe(sample(260, 0)).unwrap();
        assert_eq!(l.pending_bytes(), 1024 * MIB);
        let mut seen = sample(510, s);
        seen.host.physical_free -= 1024 * MIB;
        seen.host.commit_free -= 1024 * MIB;
        seen.nonlocal_usage += 1024 * MIB;
        l.observe(seen).unwrap();
        assert_eq!(l.pending_bytes(), 0);
        assert_eq!(l.headroom(510, HEALTHY).unwrap(), 256 * MIB);
        l.confirm_release(a).unwrap();
        assert_eq!(l.headroom(510, HEALTHY).unwrap(), 256 * MIB);
        l.observe(sample(760, s)).unwrap();
        assert_eq!(l.headroom(760, HEALTHY).unwrap(), 1280 * MIB);
    }
    #[test]
    fn blocks_unmeasured_or_pressure_even_if_gpu_budget_is_available() {
        let mut l = FrukiSpill::default();
        assert_eq!(l.reserve(MIB, 1, 0, HEALTHY), Err(FrukiSpillError::Unknown));
        l.observe(sample(10, 0)).unwrap();
        assert_eq!(
            l.headroom(10, FrukiHostState::Constrained),
            Err(FrukiSpillError::Pressure)
        );
        assert_eq!(
            l.headroom(10, FrukiHostState::Recovering),
            Err(FrukiSpillError::Pressure)
        );
        assert_eq!(l.headroom(1261, HEALTHY), Err(FrukiSpillError::Unknown));
        l.invalidate();
        assert_eq!(l.headroom(10, HEALTHY), Err(FrukiSpillError::Unknown));
        assert_eq!(
            l.observe(sample(10, 0)),
            Err(FrukiSpillError::InvalidSample)
        );
    }
    #[test]
    fn cancellation_and_release_state_are_distinct() {
        let mut l = FrukiSpill::default();
        l.observe(sample(10, 0)).unwrap();
        let a = l.reserve(5, 8, 10, HEALTHY).unwrap();
        assert_eq!(l.pending_bytes(), 8);
        assert_eq!(l.confirm_release(a), Err(FrukiSpillError::WrongState));
        l.cancel(a).unwrap();
        assert_eq!(l.pending_bytes(), 0);
        assert_eq!(l.commit(a), Err(FrukiSpillError::WrongState));
        let b = l.reserve(5, 8, 10, HEALTHY).unwrap();
        l.commit(b).unwrap();
        assert_eq!(l.cancel(b), Err(FrukiSpillError::WrongState));
        l.confirm_release(b).unwrap();
        assert_eq!(l.pending_bytes(), 0);
    }
    #[test]
    fn respects_each_independent_limit_and_watermark() {
        let mut l = FrukiSpill::default();
        let mut s = sample(10, 0);
        s.nonlocal_usage = s.nonlocal_budget;
        l.observe(s).unwrap();
        assert_eq!(l.headroom(10, HEALTHY), Ok(0));
        let mut s = sample(260, 0);
        s.host.commit_free = 512 * MIB;
        l.observe(s).unwrap();
        assert_eq!(l.headroom(260, HEALTHY), Ok(0));
        assert_eq!(
            l.observe(sample(510, 1)),
            Err(FrukiSpillError::InvalidSample)
        );
        assert_eq!(l.headroom(510, HEALTHY), Err(FrukiSpillError::Unknown));
    }
}

#[cfg(test)]
mod perf_equivalence_tests {
    use super::*;
    #[test]
    fn unchanged_and_advanced_watermarks_match_scan() {
        const MIB: u64 = 1 << 20;
        let mut l = FrukiSpill::default();
        let mut at = 1;
        let mut seed = 3u64;
        let s = |at_ms, accounted_through| FrukiSpillSample {
            at_ms,
            accounted_through,
            host: FrukiHostMemory {
                physical_total: 32 * 1024 * MIB,
                physical_free: 16 * 1024 * MIB,
                commit_limit: 64 * 1024 * MIB,
                commit_free: 32 * 1024 * MIB,
            },
            nonlocal_budget: 16 * 1024 * MIB,
            nonlocal_usage: 1024 * MIB,
        };
        l.observe(s(at, 0)).unwrap();
        for _ in 0..10_000 {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            let id = l
                .entries
                .keys()
                .nth(seed as usize % l.entries.len().max(1))
                .copied();
            match ((seed >> 32) % 6, id) {
                (0 | 1, _) => {
                    let _ = l.reserve(65536, 65536, at, FrukiHostState::Healthy);
                }
                (2, Some(id)) => {
                    let _ = l.commit(id);
                }
                (3, Some(id)) => {
                    let _ = l.cancel(id);
                }
                (4, Some(id)) => {
                    let _ = l.confirm_release(id);
                }
                (5, _) => {
                    at += 1;
                    let w = if seed & 1 != 0 {
                        l.watermark
                    } else {
                        l.watermark + (l.committed_sequence() - l.watermark) / 2
                    };
                    l.observe(s(at, w)).unwrap();
                }
                _ => {}
            }
            assert_eq!(
                l.pending_bytes(),
                l.entries
                    .values()
                    .filter(|e| e.sequence.is_none_or(|seq| seq > l.watermark))
                    .map(|e| e.bytes)
                    .sum::<u64>()
            );
        }
    }
}
