//! How the times of a session are spread: how long half of them are at the most, and 95 and 99 of a hundred. Every one counts, each a step of a counter,
//! and nothing is ever cut or left out for want of room; what is told is at most a thirty-second part more than it was.
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::time::Duration;

/// So many steps to a doubling.
const FINE: usize = 1 << BITS;
const BITS: u32 = 5;
/// As far as microseconds go in 32 bits: 71 minutes.
const STEPS: usize = (32 - BITS as usize + 1) * FINE;

pub(crate) struct Spread([AtomicU32; STEPS]);

impl Default for Spread {
    fn default() -> Spread {
        Spread([const { AtomicU32::new(0) }; STEPS])
    }
}

/// The step for so many microseconds.
fn step(us: u32) -> usize {
    let shift = us.max(1).ilog2().saturating_sub(BITS);
    // (Below the first doubling each microsecond has its own.)
    if us < FINE as u32 { us as usize } else { (shift as usize + 1) * FINE + (us >> shift) as usize - FINE }
}

/// The most microseconds that step has.
fn most(step: usize) -> u64 {
    if step < FINE { step as u64 } else { ((FINE + step % FINE + 1) as u64) << (step / FINE - 1) }.saturating_sub(u64::from(step >= FINE))
}

impl Spread {
    pub(crate) fn add(&self, time: Duration) {
        self.0[step(u32::try_from(time.as_micros()).unwrap_or(u32::MAX))].fetch_add(1, Relaxed);
    }

    /// How many there are, and of so many of a hundred the longest, in microseconds.
    fn of<const N: usize>(&self, shares: [u64; N]) -> (u64, [u64; N]) {
        let all: Vec<u64> = self.0.iter().map(|n| n.load(Relaxed).into()).collect();
        let count: u64 = all.iter().sum();
        let longest = |share: u64| {
            let (mut left, rank) = (0, (count * share).div_ceil(100).max(1));
            let at = all.iter().position(|n| {
                left += n;
                left >= rank
            });
            at.map_or(0, most)
        };
        (count, shares.map(longest))
    }
}

/// For the log.
impl std::fmt::Display for Spread {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (count, of) = self.of([50, 95, 99, 100]);
        if count == 0 {
            return f.write_str("none");
        }
        let [half, most, nearly, longest] = of.map(|us| us as f64 / 1000.0);
        write!(f, "p50 {half:.2} p95 {most:.2} p99 {nearly:.2} longest {longest:.2} ms, n={count}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_time_has_its_step_and_none_is_told_much_longer() {
        for us in (0..5_000).chain([65_535, 65_536, 1_000_000, 59_999_999, u32::MAX - 1, u32::MAX]) {
            let told = most(step(us));
            assert!(told >= us.into() && told <= u64::from(us) + u64::from(us / 32), "{us}: {told}");
        }
        assert_eq!(step(u32::MAX), STEPS - 1);
    }

    #[test]
    fn of_a_hundred_times_the_ranks_are_the_ones_counted() {
        let times = Spread::default();
        assert_eq!((times.to_string().as_str(), times.of([50])), ("none", (0, [0])));
        // (These are all exact: a microsecond each.)
        (1..=20).for_each(|us| times.add(Duration::from_micros(us)));
        assert_eq!(times.of([50, 95, 99, 100]), (20, [10, 19, 20, 20]));
        // One long one among many is the longest, and no more than that.
        (0..980).for_each(|_| times.add(Duration::from_micros(7)));
        times.add(Duration::from_secs(3));
        let (count, [half, _, nearly, longest]) = times.of([50, 95, 99, 100]);
        assert_eq!((count, half, nearly <= 20, (3_000_000..3_100_000).contains(&longest)), (1001, 7, true, true));
    }
}
