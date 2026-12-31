//! What is sent when, without Windows, so that a test can play a whole evening.
//!
//! Every 31 samples (7.75 ms at 4 kHz) the stream's thread calls [`Engine::tick`], which sends a packet at most: the pad gets them evenly.
//!
//! With the first haptics that are not silent the stream begins (`0x86`), and what is heard follows at once. The pad confirms it (`0x44`: accepted, or
//! active already); without that it is ended and begun again after 250 ms, three times at most, then packets are sent all the same. A refusal is let
//! rest for 5 s. When the pad says that the stream ended (it ran dry, or the pad was away) it begins again with the next haptics. After
//! [`Config::hangover_ms`] of silence it ends. Rumble alone neither begins nor keeps it: SDL has that.

use crate::config::Config;
use crate::dsp::{Renderer, Source, silent_packet};
use crate::protocol::{self, Report, Status};
use crate::servo::Servo;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sent {
    Ok,
    /// The device's queue is full: this packet is dropped.
    Busy,
    /// The device went away.
    Lost,
}

pub trait Sink {
    fn send(&mut self, report: &Report) -> Sent;
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Arm {
    Off,
    Arming { since: f64, attempt: u8, acked: u8 },
    On { since: f64, confirmed: bool },
    Backoff { until: f64 },
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Counters {
    #[cfg(test)]
    pub ticks: u64,
    pub packets: u64,
    pub silent_packets: u64,
    pub busy: u64,
    pub arms: u64,
    pub retries: u64,
    pub unconfirmed: u64,
    pub firmware_stops: u64,
    pub rejected: u64,
    pub starved: u64,
    pub trimmed_frames: u64,
}

const ACK_TIMEOUT_MS: f64 = 250.0;
const ATTEMPTS: u8 = 3;
const BACKOFF_MS: f64 = 5000.0;
/// A stop event this soon after arming belongs to the arming itself.
const STOP_GRACE_MS: f64 = 200.0;
/// Above target + this, the excess is dropped at once (after a stall).
const MAX_EXCESS_MS: f64 = 24.0;

pub struct Engine {
    least: f32,
    hangover: f64,
    rate: u32,
    renderer: Renderer,
    servo: Servo,
    running: bool,
    starved_at: Option<f64>,
    last_tick: Option<f64>,
    ratio: f64,
    arm: Arm,
    last_content: f64,
    pub counters: Counters,
    silent: Report,
}

impl Engine {
    pub fn new(c: &Config) -> Self {
        Self {
            least: c.least,
            hangover: c.hangover_ms,
            rate: c.rate,
            renderer: Renderer::new(c),
            servo: Servo::new(c.margin_ms * 48.0),
            running: false,
            starved_at: None,
            last_tick: None,
            ratio: 1.0,
            arm: Arm::Off,
            last_content: f64::NEG_INFINITY,
            counters: Counters::default(),
            silent: silent_packet(),
        }
    }

    pub fn period_ms(&self) -> f64 {
        protocol::SAMPLES as f64 * 1000.0 / self.rate as f64
    }

    pub fn levels(&mut self) -> crate::dsp::Levels {
        self.renderer.levels.take()
    }

    pub fn streaming(&self) -> bool {
        matches!(self.arm, Arm::Arming { .. } | Arm::On { .. })
    }

    /// A new device or none: forget the stream (the pad's state is unknown).
    pub fn reset(&mut self) {
        self.arm = Arm::Off;
        self.running = false;
        self.starved_at = None;
        self.renderer.reset();
        self.servo.reset();
    }

    /// No device to play on: keep the ring empty so nothing stale plays later.
    pub fn discard(&mut self, src: &mut dyn Source) {
        let n = src.available();
        src.skip(n);
        if self.running {
            self.running = false;
            self.starved_at = None;
        }
    }

    fn status(&mut self, now: f64, s: Status) {
        tracing::debug!("grips: the pad says {}", s.describe());
        if !s.is_grip() {
            return;
        }
        match self.arm {
            Arm::Arming { since, attempt, mut acked } => {
                if s.flags & protocol::FLAG_REJECTED_INVALID != 0 {
                    self.counters.rejected += 1;
                    self.arm = Arm::Backoff { until: now + BACKOFF_MS };
                    if self.counters.rejected == 1 {
                        tracing::warn!("grips: the pad refuses the stream; tried again every 5 s");
                    }
                    return;
                }
                if s.flags & (protocol::FLAG_ACCEPTED | protocol::FLAG_ALREADY_ACTIVE) != 0 {
                    acked |= 1 << s.actuator;
                    if acked == 0b11 {
                        self.arm = Arm::On { since: now, confirmed: true };
                        tracing::debug!("grips: both confirmed the stream after {:.0} ms", now - since);
                    } else {
                        self.arm = Arm::Arming { since, attempt, acked };
                    }
                }
            }
            Arm::On { since, .. } => {
                if s.flags & protocol::FLAG_STOPPED != 0 && now - since > STOP_GRACE_MS {
                    self.counters.firmware_stops += 1;
                    self.arm = Arm::Off;
                }
            }
            _ => {}
        }
    }

    fn send(&mut self, sink: &mut dyn Sink, report: &Report) -> bool {
        match sink.send(report) {
            Sent::Ok => {
                if report[0] == protocol::PCM {
                    self.counters.packets += 1;
                    if *report == self.silent {
                        self.counters.silent_packets += 1;
                    }
                }
                true
            }
            Sent::Busy => {
                self.counters.busy += 1;
                true
            }
            Sent::Lost => false,
        }
    }

    fn render(&mut self, now: f64, src: &mut dyn Source, dt: f64) -> Option<Report> {
        let margin = self.servo.margin();
        if !self.running {
            let need = self.renderer.frames_per_packet(1.0) as f64 + margin;
            if (src.available() as f64) < need {
                return None;
            }
            self.running = true;
            self.servo.restart();
            if self.starved_at.is_none_or(|t| now - t > 50.0) {
                self.renderer.reset();
            }
        }
        // After a stall the mixer catches up in a burst: drop what is beyond
        // the margin at once rather than playing it late for seconds.
        if self.servo.floor() > margin + MAX_EXCESS_MS * 48.0 {
            let n = (self.servo.floor() - margin) as usize;
            self.counters.trimmed_frames += src.skip(n) as u64;
            self.servo.restart();
        }
        // Headroom: what is buffered beyond what this packet will take.
        let headroom = src.available() as f64 - self.renderer.frames_per_packet(self.ratio) as f64;
        self.servo.observe(headroom, dt);
        self.ratio = self.servo.ratio(dt);
        let missing = self.renderer.levels.missing;
        let out = self.renderer.render(Some(src), self.ratio);
        if self.renderer.levels.missing > missing {
            self.running = false;
            self.starved_at = Some(now);
            self.counters.starved += 1;
        }
        Some(out)
    }

    /// The motors' speeds (0 to 1), which play in the stream.
    pub fn set_rumble(&mut self, speeds: [f64; 2]) {
        self.renderer.set_rumble(speeds);
    }

    /// One packet period. Returns false when the device is lost.
    pub fn tick(&mut self, now: f64, src: &mut dyn Source, statuses: &[Status], sink: &mut dyn Sink) -> bool {
        #[cfg(test)]
        {
            self.counters.ticks += 1;
        }
        for &s in statuses {
            self.status(now, s);
        }
        let dt = self.last_tick.map_or(0.0, |t| ((now - t) / 1000.0).clamp(0.0, 0.1));
        self.last_tick = Some(now);
        let mut packet = self.render(now, src, dt);
        let content = packet.is_some() && self.renderer.haptics >= self.least;
        if content {
            self.last_content = now;
        }
        if packet.is_none() && self.renderer.rumble_active() {
            packet = Some(self.renderer.render(None, 1.0));
        }
        match self.arm {
            Arm::Off if content => {
                self.counters.arms += 1;
                self.arm = Arm::Arming { since: now, attempt: 1, acked: 0 };
                if !self.send(sink, &protocol::start(self.rate)) {
                    return false;
                }
            }
            Arm::Arming { since, attempt, acked } if now - since > ACK_TIMEOUT_MS => {
                if attempt < ATTEMPTS {
                    self.counters.retries += 1;
                    self.arm = Arm::Arming { since: now, attempt: attempt + 1, acked };
                    if !self.send(sink, &protocol::stop()) || !self.send(sink, &protocol::start(self.rate)) {
                        return false;
                    }
                } else {
                    self.counters.unconfirmed += 1;
                    self.arm = Arm::On { since: now, confirmed: false };
                    if self.counters.unconfirmed == 1 {
                        tracing::warn!("grips: the pad does not confirm the stream; it is sent all the same");
                    }
                }
            }
            Arm::Backoff { until } if now >= until => self.arm = Arm::Off,
            _ => {}
        }
        if self.streaming() {
            if now - self.last_content > self.hangover {
                self.arm = Arm::Off;
                return self.send(sink, &protocol::stop());
            }
            return self.send(sink, &packet.unwrap_or(self.silent));
        }
        true
    }

    /// Leaving: stop the stream if it runs.
    pub fn shutdown(&mut self, sink: &mut dyn Sink) {
        if self.streaming() {
            self.arm = Arm::Off;
            let _ = sink.send(&protocol::stop());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::USUAL;
    use std::collections::VecDeque;

    #[derive(Default)]
    struct Pad {
        sent: Vec<Report>,
        ack: bool,
        pending: Vec<Status>,
    }

    impl Sink for Pad {
        fn send(&mut self, r: &Report) -> Sent {
            if self.ack && r[0] == protocol::CONFIGURE && r[1] == 2 {
                self.pending.push(Status { actuator: 0, flags: 0x20 });
                self.pending.push(Status { actuator: 1, flags: 0x20 });
            }
            self.sent.push(*r);
            Sent::Ok
        }
    }

    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> f64 {
            self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (self.0 >> 11) as f64 / (1u64 << 53) as f64
        }
    }

    fn block(t: &mut u64, amp: f32) -> Vec<f32> {
        (0..256)
            .map(|_| {
                *t += 1;
                amp * (2.0 * std::f32::consts::PI * 120.0 * *t as f32 / 48_000.0).sin()
            })
            .collect()
    }

    /// The mixer delivers 256-frame blocks at 48 kHz * (1 + ppm), in bursts of
    /// up to `burst` blocks; the stream thread ticks with up to 1 ms of jitter.
    /// Returns (engine, pad, fill samples (ms) after warm-up).
    fn simulate(seconds: f64, ppm: f64, burst: usize, stall_at: Option<f64>) -> (Engine, Pad, Vec<f64>) {
        let cfg = Config { hangover_ms: 1e9, ..USUAL };
        let mut e = Engine::new(&cfg);
        let mut pad = Pad { ack: true, ..Default::default() };
        let mut ring: VecDeque<[f32; 2]> = VecDeque::new();
        let mut rng = Rng(7);
        let block_ms = 256.0 / 48.0 / (1.0 + ppm * 1e-6);
        let period = e.period_ms();
        let (mut next_block, mut next_tick, mut t) = (0.0, 0.0, 0u64);
        let mut held = 0usize;
        let mut fills = Vec::new();
        let end = seconds * 1000.0;
        while next_tick < end {
            if next_block <= next_tick {
                let stalled = stall_at.is_some_and(|s| next_block >= s && next_block < s + 40.0);
                held += 1;
                if !stalled && (held >= burst || rng.next() < 0.5) {
                    for _ in 0..held {
                        let b = block(&mut t, 0.3);
                        ring.extend(b.iter().map(|&x| [x, x]));
                    }
                    held = 0;
                }
                next_block += block_ms;
            } else {
                let statuses = std::mem::take(&mut pad.pending);
                let jitter = rng.next();
                assert!(e.tick(next_tick + jitter, &mut ring, &statuses, &mut pad));
                if next_tick > 3000.0 {
                    if fills.is_empty() {
                        // Warm-up over: count from here.
                        e.counters.starved = 0;
                    }
                    fills.push(ring.len() as f64 / 48.0);
                }
                next_tick += period;
            }
        }
        (e, pad, fills)
    }

    #[test]
    fn clocks_apart_by_up_to_3000_ppm_never_starve_or_drift() {
        for ppm in [-3000.0, -300.0, 0.0, 300.0, 3000.0] {
            let (mut e, _, fills) = simulate(120.0, ppm, 2, None);
            let lv = e.levels();
            let max = fills.iter().cloned().fold(0.0, f64::max);
            let min = fills.iter().cloned().fold(1e9, f64::min);
            assert_eq!(e.counters.starved, 0, "{ppm} ppm starved");
            assert_eq!(e.counters.trimmed_frames, 0, "{ppm} ppm trimmed");
            // The fill's low point stays near the margin; its high point is
            // margin + one packet + the largest burst.
            assert!(min >= 0.0 && max < 4.0 + 7.75 + 10.7 + 3.0, "{ppm}: fill {min:.1}..{max:.1} ms");
            assert!(lv.missing < 600, "{ppm}: {} missing", lv.missing);
        }
    }

    #[test]
    fn one_packet_per_period_after_arming() {
        let (e, pad, _) = simulate(10.0, 0.0, 2, None);
        let starts = pad.sent.iter().filter(|r| r[0] == 0x86 && r[1] == 2).count();
        assert_eq!(starts, 1);
        assert!(matches!(e.arm, Arm::On { confirmed: true, .. }));
        let pcm = pad.sent.iter().filter(|r| r[0] == 0x88).count() as f64;
        let ticks = e.counters.ticks as f64;
        assert!(pcm <= ticks && pcm > ticks - 10.0, "{pcm} packets in {ticks} ticks");
    }

    #[test]
    fn a_stall_costs_latency_only_briefly() {
        let (mut e, _, fills) = simulate(20.0, 0.0, 2, Some(10_000.0));
        // A 40 ms stall outlasts the buffer: a gap (and at most one more
        // while the floor is relearned), then back to the margin.
        assert!((1..=2).contains(&e.counters.starved), "{}", e.counters.starved);
        let after: Vec<f64> = fills.iter().skip(((10_000.0 - 3000.0 + 3000.0) / e.period_ms()) as usize).cloned().collect();
        let late_max = after.iter().cloned().fold(0.0, f64::max);
        assert!(late_max < 4.0 + 7.75 + 10.7 + 3.0, "fill after recovery {late_max:.1} ms");
        let _ = e.levels();
    }

    #[test]
    fn arming_retries_then_streams_unconfirmed() {
        let cfg = Config { hangover_ms: 1000.0, ..USUAL };
        let mut e = Engine::new(&cfg);
        let mut pad = Pad::default();
        let mut ring: VecDeque<[f32; 2]> = VecDeque::new();
        let mut t = 0u64;
        let mut now = 0.0;
        for _ in 0..200 {
            while ring.len() < 2000 {
                ring.extend(block(&mut t, 0.3).iter().map(|&x| [x, x]));
            }
            assert!(e.tick(now, &mut ring, &[], &mut pad));
            now += 7.75;
        }
        let starts = pad.sent.iter().filter(|r| r[0] == 0x86 && r[1] == 2).count();
        let stops = pad.sent.iter().filter(|r| r[0] == 0x86 && r[1] == 1).count();
        assert_eq!((starts, stops), (3, 2));
        assert!(matches!(e.arm, Arm::On { confirmed: false, .. }));
        assert_eq!(e.counters.unconfirmed, 1);
        // Data flowed from the first tick on: onsets are not held back.
        assert_eq!(pad.sent[1][0], 0x88);
    }

    #[test]
    fn silence_disarms_and_content_rearms_and_pad_stops_rearm() {
        let cfg = Config { hangover_ms: 500.0, ..USUAL };
        let mut e = Engine::new(&cfg);
        let mut pad = Pad { ack: true, ..Default::default() };
        let mut ring: VecDeque<[f32; 2]> = VecDeque::new();
        let mut t = 0u64;
        let mut now = 0.0;
        let mut run = |e: &mut Engine, pad: &mut Pad, ring: &mut VecDeque<[f32; 2]>, ms: f64, amp: f32, extra: &[Status]| {
            let end = now + ms;
            let mut first = true;
            while now < end {
                while ring.len() < 1000 {
                    ring.extend(block(&mut t, amp).iter().map(|&x| [x, x]));
                }
                let mut st = std::mem::take(&mut pad.pending);
                if first {
                    st.extend_from_slice(extra);
                    first = false;
                }
                assert!(e.tick(now, ring, &st, pad));
                now += 7.75;
            }
        };
        run(&mut e, &mut pad, &mut ring, 300.0, 0.3, &[]);
        assert!(matches!(e.arm, Arm::On { confirmed: true, .. }));
        run(&mut e, &mut pad, &mut ring, 1000.0, 0.0, &[]);
        assert_eq!(e.arm, Arm::Off);
        run(&mut e, &mut pad, &mut ring, 300.0, 0.3, &[]);
        assert!(matches!(e.arm, Arm::On { .. }));
        // The pad reports the grips stopped (e.g. it reconnected): re-armed at once.
        run(&mut e, &mut pad, &mut ring, 100.0, 0.3, &[Status { actuator: 0, flags: 0x02 }]);
        assert_eq!(e.counters.firmware_stops, 1);
        assert_eq!(e.counters.arms, 3);
        assert!(matches!(e.arm, Arm::On { .. }));
    }

    #[test]
    fn rumble_alone_neither_begins_nor_keeps_the_stream() {
        let mut engine = Engine::new(&USUAL);
        let mut pad = Pad { ack: true, ..Default::default() };
        let mut ring = VecDeque::new();
        engine.set_rumble([0.5; 2]);
        let mut clock = 0.0;
        for frame in 0..100 {
            let sample = if (10..30).contains(&frame) { 0.2 } else { 0.0 };
            ring.extend(std::iter::repeat_n([sample, sample], 372));
            let statuses = std::mem::take(&mut pad.pending);
            assert!(engine.tick(clock, &mut ring, &statuses, &mut pad));
            if frame == 9 {
                assert_eq!(engine.arm, Arm::Off);
            }
            if frame == 29 {
                assert!(engine.streaming());
            }
            clock += 7.75;
        }
        assert_eq!(engine.arm, Arm::Off);
        assert_eq!(engine.counters.arms, 1);
    }

    #[test]
    fn rejection_backs_off() {
        let mut e = Engine::new(&USUAL);
        let mut pad = Pad::default();
        let mut ring: VecDeque<[f32; 2]> = VecDeque::new();
        let mut t = 0u64;
        let mut now = 0.0;
        for i in 0..100 {
            while ring.len() < 1000 {
                ring.extend(block(&mut t, 0.3).iter().map(|&x| [x, x]));
            }
            let st = if i == 3 { vec![Status { actuator: 0, flags: 0x10 }] } else { vec![] };
            e.tick(now, &mut ring, &st, &mut pad);
            now += 7.75;
        }
        assert!(matches!(e.arm, Arm::Backoff { .. }));
        assert_eq!(e.counters.rejected, 1);
    }

    #[test]
    fn shutdown_stops_a_running_stream() {
        let mut e = Engine::new(&USUAL);
        let mut pad = Pad { ack: true, ..Default::default() };
        let mut ring: VecDeque<[f32; 2]> = VecDeque::new();
        let mut t = 0u64;
        for i in 0..20 {
            ring.extend(block(&mut t, 0.3).iter().map(|&x| [x, x]));
            ring.extend(block(&mut t, 0.3).iter().map(|&x| [x, x]));
            let st = std::mem::take(&mut pad.pending);
            e.tick(i as f64 * 7.75, &mut ring, &st, &mut pad);
        }
        e.shutdown(&mut pad);
        assert_eq!(&pad.sent.last().unwrap()[..4], &[0x86, 1, 2, 0]);
    }
}
