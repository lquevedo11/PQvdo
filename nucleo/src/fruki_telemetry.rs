//! Two explicit clocks: actual render intervals vs display intervals. No
//! synthetic count or inference of Frame Generation from displayed rate.
use std::collections::VecDeque;
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FrukiFrameStats {
    pub samples: usize,
    pub fps: f64,
    pub p50_ms: f64,
    pub p95_ms: f64,
    pub p99_ms: f64,
    pub pauses_over_100ms: usize,
}
#[derive(Debug)]
pub struct FrukiFrameWindow {
    capacity: usize,
    native: VecDeque<u64>,
    displayed: VecDeque<u64>,
}
impl FrukiFrameWindow {
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity,
            native: VecDeque::with_capacity(capacity),
            displayed: VecDeque::with_capacity(capacity),
        }
    }
    fn observe(q: &mut VecDeque<u64>, cap: usize, us: u64) {
        if us == 0 || cap == 0 {
            return;
        }
        if q.len() == cap {
            q.pop_front();
        }
        q.push_back(us);
    }
    pub fn native_frame(&mut self, interval_us: u64) {
        Self::observe(&mut self.native, self.capacity, interval_us)
    }
    pub fn displayed_frame(&mut self, interval_us: u64) {
        Self::observe(&mut self.displayed, self.capacity, interval_us)
    }
    pub fn native_intervals(&self) -> impl Iterator<Item = u64> + '_ {
        self.native.iter().copied()
    }
    pub fn displayed_intervals(&self) -> impl Iterator<Item = u64> + '_ {
        self.displayed.iter().copied()
    }

    pub fn native_stats(&self) -> Option<FrukiFrameStats> {
        Self::stats(&self.native)
    }
    pub fn displayed_stats(&self) -> Option<FrukiFrameStats> {
        Self::stats(&self.displayed)
    }
    fn stats(q: &VecDeque<u64>) -> Option<FrukiFrameStats> {
        if q.is_empty() {
            return None;
        }
        let mut sorted: Vec<_> = q.iter().copied().collect();
        sorted.sort_unstable();
        let quantile = |pct: usize| {
            sorted[(sorted.len() * pct).div_ceil(100).saturating_sub(1)] as f64 / 1000.0
        };
        let sum = q.iter().map(|&x| x as f64).sum::<f64>();
        Some(FrukiFrameStats {
            samples: q.len(),
            fps: q.len() as f64 * 1_000_000.0 / sum,
            p50_ms: quantile(50),
            p95_ms: quantile(95),
            p99_ms: quantile(99),
            pauses_over_100ms: q.iter().filter(|&&x| x > 100_000).count(),
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_displayed_are_distinct() {
        let mut f = FrukiFrameWindow::new(4);
        assert_eq!(f.native_stats(), None);
        for _ in 0..4 {
            f.native_frame(50_000);
            f.displayed_frame(16_000);
        }
        assert_eq!(f.native_stats().unwrap().fps, 20.0);
        assert_eq!(f.displayed_stats().unwrap().fps, 62.5);
        f.native_frame(150_000);
        assert_eq!(f.native_stats().unwrap().p99_ms, 150.0);
        assert_eq!(f.native_stats().unwrap().pauses_over_100ms, 1);
        assert_eq!(f.displayed_stats().unwrap().pauses_over_100ms, 0);
    }
}
