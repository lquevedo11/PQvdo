//! Frames at even distances by the clock (`pace` = `even`), for a PC that does not keep up with the game's limit and a screen of whatever rate.
//!
//! While the frames keep the limit nothing is done. Once the middle one of thirty takes 6 % longer than that, each is shown a certain time after the
//! one before: the mean of those thirty and 3 % more. What is ready early waits, so a slow frame has the time a quick one before it did not need. Three
//! late ones of twenty make that time 2 % longer; while all are there well before it is over it gets shorter again. A single long frame changes
//! nothing; back at the limit the frames are let go.
//!
//! The idea and its measures are from the frame pacer of Vodka (`framepace.rs`, by LarpedChimera after MiB119, a310a04f; GPL-3.0-or-later). This one is
//! written anew and smaller.
use std::time::{Duration, Instant};

/// So many frames say how long they take, and so many of the last whether they are late.
const LEARNS: usize = 30;
const LOOKS: usize = 20;
const LATE: Duration = Duration::from_millis(1);
/// Slower than that is no rate to hold, and one that took so long says nothing of the others.
const MOST: Duration = Duration::from_millis(50);
const HITCH: Duration = Duration::from_millis(250);
/// Frames without a rise until the time gets shorter, and the most of them after rises that came soon after another.
const REST: u32 = 45;
const REST_MOST: u32 = 180;

#[derive(Debug, Default)]
pub(super) struct Even {
    /// The time from one to the next; none: as they come.
    every: Option<Duration>,
    shown: Option<Instant>,
    /// How long after the one before each of the last was ready.
    took: std::collections::VecDeque<Duration>,
    /// Which of the last were late, a bit each.
    late: u32,
    since_rise: u32,
    rest: u32,
    /// Frames in a row that nothing had to be waited for.
    idle: u32,
}

impl Even {
    /// A frame is `ready`; `limit`: how long one is at the game's limit. When it is to be shown.
    pub(super) fn due(&mut self, ready: Instant, limit: Duration) -> Instant {
        let Some(shown) = self.shown.replace(ready) else { return ready };
        let took = ready.saturating_duration_since(shown);
        if took > HITCH {
            return ready;
        }
        if self.took.len() == LEARNS {
            self.took.pop_front();
        }
        self.took.push_back(took);
        let Some(every) = self.every else {
            self.every = self.learned(limit);
            if self.every.is_some() {
                self.took.clear();
                (self.late, self.since_rise, self.rest, self.idle) = (0, 0, REST, 0);
            }
            return ready;
        };
        self.every = self.next(every, took, limit);
        if self.every.is_none() {
            self.took.clear();
        }
        let due = shown + every;
        if ready > due + LATE {
            // (Nothing is made up for: the next one has its whole time from here.)
            return ready;
        }
        self.shown = Some(due);
        due.max(ready)
    }

    /// The time held now.
    pub(super) fn every(&self) -> Option<Duration> {
        self.every
    }

    fn learned(&self, limit: Duration) -> Option<Duration> {
        if self.took.len() < LEARNS {
            return None;
        }
        let mut all: Vec<_> = self.took.iter().copied().collect();
        all.sort_unstable();
        let (middle, mean) = (all[LEARNS / 2], all.iter().sum::<Duration>() / LEARNS as u32);
        let every = mean.min(middle.mul_f64(1.2)).mul_f64(1.03);
        (middle > limit.mul_f64(1.06) && every <= MOST).then_some(every)
    }

    /// How long from the next one on.
    fn next(&mut self, every: Duration, took: Duration, limit: Duration) -> Option<Duration> {
        self.since_rise = self.since_rise.saturating_add(1);
        // (One that is late by more than half of it is a hitch, unless others are late too.)
        let late = took > every + LATE && (took < every.mul_f64(1.5) || self.late != 0);
        self.late = (self.late << 1 | u32::from(late)) & ((1 << LOOKS) - 1);
        let lates = self.late.count_ones() as usize;
        if lates >= 3 && late {
            // Late again soon after it got shorter: this is where they are, and it is not tried so soon again. (Rises one right after another are one.)
            self.rest = match self.since_rise {
                ..REST => self.rest,
                n if n < 2 * self.rest => (self.rest * 2).min(REST_MOST),
                _ => REST,
            };
            self.since_rise = 0;
            let mean = self.took.iter().rev().take(LOOKS / 2).sum::<Duration>() / (LOOKS / 2).min(self.took.len()) as u32;
            // Half of them late: the frames have become slower, and small steps would take too long.
            let to = if lates * 2 >= LOOKS { every.mul_f64(1.02).max(mean.mul_f64(1.01)) } else { every.mul_f64(1.02) };
            if lates * 2 < LOOKS {
                self.late = 0;
            }
            return (to <= MOST).then_some(to);
        }
        if self.took.len() < 12 {
            return Some(every);
        }
        let mut last: Vec<_> = self.took.iter().rev().take(24).copied().collect();
        // A frame that is there as soon as the one before is shown takes only the engine's own work until its present, however much time is left. How
        // many had to be waited for says it.
        last.sort_unstable();
        let own = last[last.len() / 4];
        let waited = last.iter().filter(|t| **t > own + (own / 4).max(Duration::from_millis(3))).count();
        let shorter = match waited {
            _ if lates > 0 || self.since_rise < self.rest => 1.0,
            0 if last[last.len() - 1] < every * 19 / 20 => {
                // (For longer than a moment, and far from the limit: a much quicker scene.)
                self.idle += 1;
                if self.idle > 24 && every > limit.mul_f64(1.15) { 0.99 } else { 0.996 }
            }
            0..=2 => 0.999,
            _ => 1.0,
        };
        if shorter > 0.9985 {
            self.idle = 0;
        }
        let to = every.mul_f64(shorter);
        (to > limit.mul_f64(1.02)).then_some(to)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIMIT: Duration = Duration::from_micros(33_333);

    /// Frames whose work takes so many milliseconds each, with one more in the making while one waits to be shown: the times between those shown, with
    /// the pace and without.
    fn between(e: &mut Even, paced: bool, work: &[f64]) -> Vec<f64> {
        // (On from where the last stretch ended.)
        let start = e.shown.unwrap_or_else(Instant::now);
        let (mut done, mut last, mut before) = (start, start, start);
        let mut out = Vec::new();
        for ms in work {
            // (The engine begins one once the one before the last is on the screen.)
            done = done.max(before) + Duration::from_secs_f64(ms / 1000.0);
            let ready = done.max(last);
            let at = if paced { e.due(ready, LIMIT) } else { ready };
            out.push((at - last).as_secs_f64() * 1000.0);
            (before, last) = (last, at);
        }
        out
    }

    fn mean_and_spread(all: &[f64]) -> (f64, f64) {
        let mean = all.iter().sum::<f64>() / all.len() as f64;
        (mean, (all.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / all.len() as f64).sqrt())
    }

    /// Numbers that look like chance, from 0 to 1, always the same.
    fn chance(n: usize) -> impl Iterator<Item = f64> {
        let mut x = 0x9e37_79b9_u32;
        std::iter::repeat_with(move || {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            f64::from(x) / f64::from(u32::MAX)
        })
        .take(n)
    }

    #[test]
    fn uneven_frames_are_shown_evenly_and_hardly_fewer() {
        let work: Vec<f64> = chance(1200).map(|c| 32.0 + 12.0 * c).collect();
        let mut e = Even::default();
        let (plain, even) = (between(&mut e, false, &work), between(&mut e, true, &work));
        let ((a, uneven), (b, rest)) = (mean_and_spread(&plain[200..]), mean_and_spread(&even[200..]));
        println!("{a:.2} +- {uneven:.2} ms as they come, {b:.2} +- {rest:.2} ms paced");
        assert!(rest < uneven / 2.0, "{uneven} {rest}");
        assert!(b < a * 1.05, "{a} {b}");
    }

    #[test]
    fn frames_that_keep_the_limit_are_left_alone() {
        let work: Vec<f64> = chance(600).map(|c| 32.8 + c).collect();
        let mut e = Even::default();
        between(&mut e, true, &work);
        assert_eq!(e.every(), None);
        // And again once a scene is that quick.
        between(&mut e, true, &[40.0; 60]);
        assert!(e.every().is_some());
        between(&mut e, true, &[20.0; 150]);
        assert_eq!(e.every(), None);
    }

    #[test]
    fn a_quicker_scene_gets_its_rate_back_and_a_slower_one_its_time() {
        let mut e = Even::default();
        let slow = between(&mut e, true, &[46.0; 600]);
        let (mean, spread) = mean_and_spread(&slow[100..]);
        assert!((45.9..47.5).contains(&mean) && spread < 1.0, "{mean} {spread}");
        let quicker = between(&mut e, true, &[38.0; 400]);
        assert!(mean_and_spread(&quicker[300..]).0 < 40.5, "{:?}", e.every());
        let slower = between(&mut e, true, &[44.0; 200]);
        let (mean, spread) = mean_and_spread(&slower[100..]);
        assert!(mean < 46.0 && spread < 1.0, "{mean} {spread}");
    }

    #[test]
    fn one_long_frame_changes_nothing_and_a_very_slow_game_is_not_held() {
        let mut e = Even::default();
        between(&mut e, true, &[40.0; 40]);
        let before = e.every().unwrap();
        between(&mut e, true, &[40.0, 90.0, 40.0, 40.0, 400.0, 40.0]);
        assert_eq!(e.every(), Some(before));
        let mut e = Even::default();
        between(&mut e, true, &[70.0; 200]);
        assert_eq!(e.every(), None);
    }
}
