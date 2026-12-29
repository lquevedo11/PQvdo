//! Original FRUKI upload scheduler. Bounded FIFO lanes, no mip modification,
//! no GPU operation, byte accounting per returned batch.
use crate::fruki_memory::{FrukiClass, FrukiHostState};
use std::collections::{HashMap, HashSet, VecDeque};
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrukiUpload {
    pub key: u64,
    pub bytes: u64,
    pub class: FrukiClass,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrukiQueueError {
    Duplicate,
    Full,
    EmptyUpload,
    ExceedsMaximumTransfer,
    NotInFlight,
}
#[derive(Debug)]
pub struct FrukiStreamScheduler {
    lanes: [VecDeque<FrukiUpload>; 3],
    keys: HashSet<u64>,
    inflight: HashMap<u64, FrukiUpload>,
    max_pending: usize,
    max_transfer: u64,
    visible_streak: u8,
}
impl FrukiStreamScheduler {
    pub fn new(max_pending: usize, max_transfer: u64) -> Self {
        Self {
            lanes: std::array::from_fn(|_| VecDeque::new()),
            keys: HashSet::new(),
            inflight: HashMap::new(),
            max_pending,
            max_transfer,
            visible_streak: 0,
        }
    }
    pub fn pending(&self) -> usize {
        self.keys.len()
    }
    pub fn enqueue(&mut self, job: FrukiUpload) -> Result<(), FrukiQueueError> {
        if job.bytes == 0 {
            return Err(FrukiQueueError::EmptyUpload);
        }
        if job.bytes > self.max_transfer {
            return Err(FrukiQueueError::ExceedsMaximumTransfer);
        }
        if self.keys.contains(&job.key) {
            return Err(FrukiQueueError::Duplicate);
        }
        if self.keys.len() >= self.max_pending {
            return Err(FrukiQueueError::Full);
        }
        let i = match job.class {
            FrukiClass::Essential => 0,
            FrukiClass::Visible => 1,
            FrukiClass::Prefetch => 2,
        };
        self.keys.insert(job.key);
        self.lanes[i].push_back(job);
        Ok(())
    }
    /// Returns complete transfers fitting the byte cap: urgent jobs first, then
    /// visible, then background; after 8 visible grants background gets one
    /// opportunity without ever preempting an essential job. If the required
    /// head doesn't fit, preserve it and signal no grant rather than downgrading.
    /// An accepted job stays in-flight until the backend confirms submission or retries. No duplicate admission.
    pub fn schedule(
        &mut self,
        mut bytes: u64,
        max_jobs: usize,
        host: FrukiHostState,
    ) -> Vec<FrukiUpload> {
        let mut out = Vec::new();
        while out.len() < max_jobs && bytes > 0 {
            let prefetch = host == FrukiHostState::Healthy;
            let order = if prefetch && self.visible_streak >= 8 {
                [0, 2, 1]
            } else {
                [0, 1, 2]
            };
            let mut lane = None;
            for i in order {
                if i == 2 && !prefetch {
                    continue;
                }
                if let Some(front) = self.lanes[i].front() {
                    if front.bytes <= bytes {
                        lane = Some(i);
                        break;
                    } else if i == 0 || i == 1 {
                        break;
                    }
                }
            }
            let Some(i) = lane else { break };
            let job = self.lanes[i].pop_front().unwrap();
            self.inflight.insert(job.key, job);
            bytes -= job.bytes;
            if i == 1 {
                self.visible_streak = self.visible_streak.saturating_add(1)
            } else if i == 2 {
                self.visible_streak = 0
            };
            out.push(job);
        }
        out
    }
    pub fn in_flight(&self) -> usize {
        self.inflight.len()
    }
    pub fn complete(&mut self, key: u64) -> Result<(), FrukiQueueError> {
        if self.inflight.remove(&key).is_none() {
            return Err(FrukiQueueError::NotInFlight);
        }
        self.keys.remove(&key);
        Ok(())
    }
    pub fn retry(&mut self, key: u64) -> Result<(), FrukiQueueError> {
        let job = self
            .inflight
            .remove(&key)
            .ok_or(FrukiQueueError::NotInFlight)?;
        let i = match job.class {
            FrukiClass::Essential => 0,
            FrukiClass::Visible => 1,
            FrukiClass::Prefetch => 2,
        };
        self.lanes[i].push_front(job);
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn j(key: u64, bytes: u64, class: FrukiClass) -> FrukiUpload {
        FrukiUpload { key, bytes, class }
    }
    #[test]
    fn essential_and_visible_precede_prefetch() {
        let mut s = FrukiStreamScheduler::new(8, 100);
        s.enqueue(j(1, 10, FrukiClass::Prefetch)).unwrap();
        s.enqueue(j(2, 10, FrukiClass::Visible)).unwrap();
        s.enqueue(j(3, 10, FrukiClass::Essential)).unwrap();
        assert_eq!(
            s.schedule(30, 3, FrukiHostState::Healthy)
                .iter()
                .map(|x| x.key)
                .collect::<Vec<_>>(),
            vec![3, 2, 1]
        );
    }
    #[test]
    fn no_drops_or_bypass_under_insufficient_capacity() {
        let mut s = FrukiStreamScheduler::new(8, 100);
        s.enqueue(j(1, 40, FrukiClass::Essential)).unwrap();
        s.enqueue(j(2, 10, FrukiClass::Visible)).unwrap();
        assert!(s.schedule(20, 8, FrukiHostState::Healthy).is_empty());
        assert_eq!(s.pending(), 2);
        assert_eq!(
            s.schedule(50, 8, FrukiHostState::Healthy)
                .iter()
                .map(|x| x.bytes)
                .sum::<u64>(),
            50
        );
    }
    #[test]
    fn host_pressure_defers_prefetch_and_keeps_content() {
        let mut s = FrukiStreamScheduler::new(8, 100);
        s.enqueue(j(1, 15, FrukiClass::Prefetch)).unwrap();
        s.enqueue(j(2, 10, FrukiClass::Visible)).unwrap();
        assert_eq!(
            s.schedule(100, 8, FrukiHostState::Constrained),
            vec![j(2, 10, FrukiClass::Visible)]
        );
        assert_eq!(s.pending(), 2);
        assert_eq!(s.in_flight(), 1);
        s.complete(2).unwrap();
        assert_eq!(s.pending(), 1);
        assert_eq!(
            s.schedule(100, 8, FrukiHostState::Healthy),
            vec![j(1, 15, FrukiClass::Prefetch)]
        );
    }
    #[test]
    fn bounds_duplicates_and_oversize() {
        let mut s = FrukiStreamScheduler::new(1, 100);
        assert_eq!(
            s.enqueue(j(1, 101, FrukiClass::Visible)),
            Err(FrukiQueueError::ExceedsMaximumTransfer)
        );
        s.enqueue(j(1, 1, FrukiClass::Visible)).unwrap();
        assert_eq!(
            s.enqueue(j(1, 1, FrukiClass::Visible)),
            Err(FrukiQueueError::Duplicate)
        );
        assert_eq!(
            s.enqueue(j(2, 1, FrukiClass::Visible)),
            Err(FrukiQueueError::Full)
        );
    }
    #[test]
    fn background_has_bounded_fairness_when_healthy() {
        let mut s = FrukiStreamScheduler::new(20, 100);
        s.enqueue(j(99, 1, FrukiClass::Prefetch)).unwrap();
        for n in 1..=12 {
            s.enqueue(j(n, 1, FrukiClass::Visible)).unwrap();
        }
        let out = s.schedule(10, 10, FrukiHostState::Healthy);
        assert_eq!(out[8].key, 99);
    }
    #[test]
    fn duplicate_blocked_while_inflight_and_retry_does_not_drop() {
        let mut s = FrukiStreamScheduler::new(2, 100);
        let job = j(1, 15, FrukiClass::Visible);
        s.enqueue(job).unwrap();
        assert_eq!(s.schedule(20, 1, FrukiHostState::Healthy), vec![job]);
        assert_eq!(s.enqueue(job), Err(FrukiQueueError::Duplicate));
        s.retry(1).unwrap();
        assert_eq!(s.schedule(20, 1, FrukiHostState::Healthy), vec![job]);
        s.complete(1).unwrap();
        assert_eq!(s.pending(), 0);
    }
}
