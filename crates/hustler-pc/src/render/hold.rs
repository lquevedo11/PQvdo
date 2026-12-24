//! Holds the engine's ticks while NVIDIA's frame generation shows its pictures.
//!
//! The driver's own sleep ([`super::reflex`]) does nothing then: the pictures come from a queue of ours, not from the engine's. (Measured on an
//! RTX 5070: 17 ms a tick without frame generation, 0.0 with it.) The engine runs ahead until its own limit stops it. So we do here what the driver does otherwise, out of what we know: when
//! a frame's first lists were sent, and when the card was through with the frame before. Were they sent long before that, they only waited, and the
//! next tick may begin later by a part of it.
//!
//! How early they have to be is a matter of how long the engine takes to send all of a frame: the card must not come to the end of what is there
//! already before the rest is. (Measured with 19 ms of that at 24 ms a frame: 16 early cost no frames and saved 12 ms of 84; 12 early cost a tenth
//! of the frames, 4 a quarter.)
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// A frame's first lists are sent this part of the time all of them take before the card is through with the frame before, and so long at least.
const EARLY: f32 = 0.85;
const LEAST: f32 = 0.004;
/// The part of what is wrong that one tick makes good. (What comes of it is seen some three frames later: much more would swing.)
const PART: f32 = 0.15;
/// Without a frame for so long nothing is known, and nobody is held.
const STALE: Duration = Duration::from_millis(250);
/// No tick is held longer.
const MOST: Duration = Duration::from_millis(50);

#[derive(Default)]
struct Hold {
    /// How long the card takes for a frame, and when it was through with the last.
    every: Duration,
    drawn: Option<Instant>,
    /// How long the engine takes from a frame's first lists to its last.
    sending: Duration,
    /// How much later than now ticks should begin, in seconds (less than nought: earlier); taken by the next one.
    later: f32,
    /// When the last tick began.
    tick: Option<Instant>,
}

impl Hold {
    /// The card was through with a frame at `at`; its first lists had been sent at `sent`, and its last at `whole`.
    fn drawn(&mut self, sent: Instant, whole: Instant, at: Instant) {
        let Some(before) = self.drawn.replace(at) else { return };
        let took = at.saturating_duration_since(before);
        if took >= STALE {
            (self.every, self.sending, self.later) = (Duration::ZERO, Duration::ZERO, 0.0);
            return;
        }
        let usual = |before: Duration, now: Duration| if before.is_zero() { now } else { (before * 7 + now) / 8 };
        self.every = usual(self.every, took);
        self.sending = usual(self.sending, whole.saturating_duration_since(sent));
        // How long they waited for the card (less than nought: the card waited for them).
        let waited = before.saturating_duration_since(sent).as_secs_f32() - sent.saturating_duration_since(before).as_secs_f32();
        self.later = (waited - (self.sending.as_secs_f32() * EARLY).max(LEAST)).clamp(-0.05, 0.1) * PART;
    }

    /// A tick wants to begin `now`: how long it is held. (It begins behind that.)
    fn tick(&mut self, now: Instant) -> Duration {
        let later = std::mem::take(&mut self.later);
        let known = !self.every.is_zero() && self.drawn.is_some_and(|at| now.saturating_duration_since(at) < STALE);
        let held = match self.tick {
            Some(last) if known => {
                let step = (self.every.as_secs_f32() + later).max(0.0);
                (last + Duration::from_secs_f32(step)).saturating_duration_since(now).min(MOST)
            }
            _ => Duration::ZERO,
        };
        self.tick = Some(now + held);
        held
    }
}

static HOLD: Mutex<Hold> = Mutex::new(Hold { every: Duration::ZERO, drawn: None, sending: Duration::ZERO, later: 0.0, tick: None });
/// Pictures are shown by [`super::later`], and ticks are to be held for them.
static WORKS: AtomicBool = AtomicBool::new(false);
static TIMES: AtomicU32 = AtomicU32::new(0);

fn hold() -> MutexGuard<'static, Hold> {
    HOLD.lock().unwrap_or_else(PoisonError::into_inner)
}

/// [`super::later`] begins. Whether ticks are held for it (`LARP_FRAME_GENERATION_HOLD`: 0 never, `ab` every other time, to compare).
pub(super) fn begins() -> bool {
    let works = match std::env::var("LARP_FRAME_GENERATION_HOLD").as_deref() {
        Ok("0") => false,
        Ok("ab") => TIMES.fetch_add(1, Relaxed) % 2 == 1,
        _ => true,
    };
    *hold() = Hold::default();
    WORKS.store(works, Relaxed);
    works
}

pub(super) fn ends() {
    WORKS.store(false, Relaxed);
}

/// See [`Hold::drawn`].
pub(super) fn drawn(sent: Instant, whole: Instant, at: Instant) {
    hold().drawn(sent, whole, at);
}

/// The update thread is about to begin a tick, and sleeps if it is too early for one. How long it did.
pub(super) fn tick() -> Duration {
    if !WORKS.load(Relaxed) {
        return Duration::ZERO;
    }
    let held = hold().tick(Instant::now());
    super::pace::sleep(held);
    held
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An engine that gets `ahead` frames before the card at the most, needs `work` from a tick to its lists, and a card that needs `card` for a
    /// frame. From the ticks of the last frames until they are drawn, in the middle, and how long the card takes from one to the next.
    fn run(held: bool, ahead: usize, work: f32, card: f32) -> (f32, f32) {
        let zero = Instant::now();
        let at = |ms: f32| zero + Duration::from_secs_f32(ms / 1000.0);
        let mut hold = Hold::default();
        let (mut free, mut drawn, mut seen) = (0.0f32, Vec::<(f32, f32, f32)>::new(), 0);
        for n in 0..400 {
            // The update thread is free again, and the engine's own limit lets it.
            let mut now = free;
            if n >= ahead {
                now = now.max(drawn[n - ahead].2);
            }
            while seen < drawn.len() && drawn[seen].2 <= now {
                hold.drawn(at(drawn[seen].1), at(drawn[seen].1 + 10.0), at(drawn[seen].2));
                seen += 1;
            }
            if held {
                now += hold.tick(at(now)).as_secs_f32() * 1000.0;
            }
            let sent = now + work;
            // (A little uneven.)
            let card = card + [0.0, 1.0, -1.0, 0.5, -0.5][n % 5];
            let before = drawn.last().map_or(0.0, |d| d.2);
            drawn.push((now, sent, before.max(sent) + card));
            free = now + work;
        }
        let last = &drawn[200..];
        let mut delays: Vec<_> = last.iter().map(|d| d.2 - d.0).collect();
        delays.sort_by(f32::total_cmp);
        (delays[delays.len() / 2], (last[last.len() - 1].2 - last[0].2) / (last.len() - 1) as f32)
    }

    #[test]
    fn a_frame_does_not_wait_behind_others_and_the_card_never_for_one() {
        // Four frames ahead, 30 ms each on the card: 120 ms without it.
        let (delay, every) = run(false, 4, 12.0, 30.0);
        assert!(delay > 110.0 && (every - 30.0).abs() < 0.2, "{delay} {every}");
        let (delay, every) = run(true, 4, 12.0, 30.0);
        // (12 to its lists, 8.5 early, 30 on the card.)
        assert!(delay < 54.0, "{delay}");
        assert!((every - 30.0).abs() < 0.3, "{every}");
    }

    #[test]
    fn nobody_is_held_who_is_late_already() {
        let (without, with) = (run(false, 4, 20.0, 10.0), run(true, 4, 20.0, 10.0));
        assert!((without.1 - with.1).abs() < 0.2, "{without:?} {with:?}");
    }

    #[test]
    fn nothing_is_held_for_what_is_long_ago() {
        let (zero, ms) = (Instant::now(), Duration::from_millis);
        let mut hold = Hold::default();
        assert_eq!(hold.tick(zero), Duration::ZERO);
        hold.drawn(zero, zero, zero + ms(30));
        hold.drawn(zero + ms(1), zero + ms(1), zero + ms(60));
        assert!(hold.tick(zero + ms(10)) > ms(15));
        assert_eq!(hold.tick(zero + ms(400)), Duration::ZERO);
        // The first frame after a pause says nothing of how long one takes.
        hold.drawn(zero + ms(390), zero + ms(390), zero + ms(900));
        assert_eq!(hold.tick(zero + ms(901)), Duration::ZERO);
    }
}
