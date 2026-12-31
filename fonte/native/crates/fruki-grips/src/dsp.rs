//! The engine's sound at 48 kHz, as packets of the pad's:
//!
//! 1. the gain, and what would be more than an actuator can do is turned down as a whole ([`Ceiling`]): cut off at the top it would be another sound;
//! 2. a Butterworth low-pass of the 4th order (two RBJ biquads);
//! 3. the stream's rate, by straight lines between samples. The low-pass is far below the new rate's half, and its 24 dB an octave with what the
//!    lines take away leave less above it than the 8 bits of a sample can show. The rate gives way a little ([`crate::servo`]): the engine's
//!    clock and ours are two;
//! 4. the two motors of ordinary rumble as tones ([`Rumble`]): the pad ends its stream at any rumble report of SDL's;
//! 5. 16 bits, then 8 by G.711's mu-law.

use crate::config::Config;
use crate::protocol::{self, Report, SAMPLES};

const SOURCE_RATE: f64 = 48_000.0;

#[derive(Clone, Copy, Debug, Default)]
struct Biquad {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
    z1: f64,
    z2: f64,
}

impl Biquad {
    fn lowpass(fs: f64, f: f64, q: f64) -> Self {
        let w = 2.0 * std::f64::consts::PI * f / fs;
        let (s, c) = w.sin_cos();
        let alpha = s / (2.0 * q);
        let a0 = 1.0 + alpha;
        Self {
            b0: (1.0 - c) / 2.0 / a0,
            b1: (1.0 - c) / a0,
            b2: (1.0 - c) / 2.0 / a0,
            a1: -2.0 * c / a0,
            a2: (1.0 - alpha) / a0,
            z1: 0.0,
            z2: 0.0,
        }
    }

    #[inline]
    fn run(&mut self, x: f64) -> f64 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        y
    }

    fn reset(&mut self) {
        self.z1 = 0.0;
        self.z2 = 0.0;
    }
}

/// 4th-order Butterworth: Q = 1/(2 cos(pi/8)) and 1/(2 cos(3 pi/8)).
#[derive(Clone, Copy, Debug)]
pub struct Butterworth4([Biquad; 2]);

impl Butterworth4 {
    pub fn new(fs: f64, f: f64) -> Self {
        Self([Biquad::lowpass(fs, f, 0.541_196_100_146_197), Biquad::lowpass(fs, f, 1.306_562_964_876_377)])
    }

    #[inline]
    pub fn run(&mut self, x: f64) -> f64 {
        let y = self.0[0].run(x);
        self.0[1].run(y)
    }

    pub fn reset(&mut self) {
        self.0.iter_mut().for_each(Biquad::reset);
    }
}

pub trait Source {
    fn available(&self) -> usize;
    fn pop(&mut self) -> Option<[f32; 2]>;
    fn skip(&mut self, n: usize) -> usize;
}

impl Source for std::collections::VecDeque<[f32; 2]> {
    fn available(&self) -> usize {
        self.len()
    }
    fn pop(&mut self) -> Option<[f32; 2]> {
        self.pop_front()
    }
    fn skip(&mut self, n: usize) -> usize {
        let n = n.min(self.len());
        self.drain(..n);
        n
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Levels {
    /// Of the engine's samples asked for, those that were not there.
    pub missing: u64,
    /// Samples of either side beyond full scale.
    pub clipped: u64,
    pub peak_in: f32,
    pub peak_out: f32,
    /// The squares of what each grip played.
    #[cfg(test)]
    pub squares: [f64; 2],
}

impl Levels {
    /// These, and from now on new ones.
    pub fn take(&mut self) -> Levels {
        std::mem::take(self)
    }
}

/// The two motors of ordinary rumble as steady tones: the large one in the left grip, the small one in the right. A new speed is reached in some
/// 15 ms and the tone goes on, so that nothing clicks.
#[derive(Clone, Copy, Debug)]
struct Rumble {
    step: [f64; 2],
    phase: [f64; 2],
    speed: [f64; 2],
    wanted: [f64; 2],
    glide: f64,
    level: f64,
}

impl Rumble {
    fn new(rate: u32, tones: [f32; 2], level: f32) -> Self {
        Self {
            step: tones.map(|hz| f64::from(hz) * std::f64::consts::TAU / f64::from(rate)),
            phase: [0.0; 2],
            speed: [0.0; 2],
            wanted: [0.0; 2],
            glide: (-1.0 / (f64::from(rate) * 0.015)).exp(),
            level: f64::from(level),
        }
    }

    fn active(&self) -> bool {
        self.wanted.iter().chain(&self.speed).any(|&a| a > 1e-4)
    }

    #[inline]
    fn next(&mut self) -> [f64; 2] {
        std::array::from_fn(|m| {
            self.speed[m] = self.wanted[m] + (self.speed[m] - self.wanted[m]) * self.glide;
            self.phase[m] = (self.phase[m] + self.step[m]) % std::f64::consts::TAU;
            self.speed[m] * self.level * self.phase[m].sin()
        })
    }
}

/// What is too loud is turned down, both grips alike, at once and for as long as it stays loud; then it comes back up. The engine's backfires come in at
/// up to ten times full scale. What fits is not touched.
#[derive(Default)]
struct Ceiling {
    /// The loudest lately, falling by [`Ceiling::FALLS_MS`].
    loud: f64,
}

impl Ceiling {
    /// Long against a wave that can be felt, so that it keeps its shape, and short against the time between two bangs.
    const FALLS_MS: f64 = 120.0;

    /// The sample of both grips with no more than `room` of full scale.
    #[inline]
    fn under(&mut self, room: f64, pair: [f64; 2], falls: f64) -> [f64; 2] {
        self.loud = (self.loud * falls).max(pair[0].abs()).max(pair[1].abs());
        if self.loud <= room { pair } else { pair.map(|x| x * room / self.loud) }
    }
}

pub struct Renderer {
    /// The loudest of the engine's haptics in the last packet, without the motors.
    pub haptics: f32,
    gain: f64,
    ceiling: Ceiling,
    /// What is left of [`Ceiling::loud`] after a sample.
    falls: f64,
    step: f64,
    lp: [Butterworth4; 2],
    /// The two samples the next one lies between, and where: 0 is at the first, 1 at the second.
    prev: [f64; 2],
    cur: [f64; 2],
    frac: f64,
    rumble: Rumble,
    pub levels: Levels,
}

impl Renderer {
    pub fn new(c: &Config) -> Self {
        Self {
            haptics: 0.0,
            gain: f64::from(c.gain),
            ceiling: Ceiling::default(),
            falls: (-1000.0 / (Ceiling::FALLS_MS * SOURCE_RATE)).exp(),
            step: SOURCE_RATE / f64::from(c.rate),
            lp: [Butterworth4::new(SOURCE_RATE, f64::from(c.lowpass_hz)); 2],
            prev: [0.0; 2],
            cur: [0.0; 2],
            frac: 1.0,
            rumble: Rumble::new(c.rate, c.rumble_hz, c.rumble),
            levels: Levels::default(),
        }
    }

    /// The motors' speeds (0 to 1).
    pub fn set_rumble(&mut self, speeds: [f64; 2]) {
        self.rumble.wanted = speeds.map(|s| s.clamp(0.0, 1.0));
    }

    pub fn rumble_active(&self) -> bool {
        self.rumble.active()
    }

    /// Source frames one packet consumes at this ratio (rounded up), plus the
    /// interpolator's look-ahead.
    pub fn frames_per_packet(&self, ratio: f64) -> usize {
        (self.step * ratio * SAMPLES as f64).ceil() as usize + 1
    }

    pub fn reset(&mut self) {
        self.lp.iter_mut().for_each(Butterworth4::reset);
        self.ceiling = Ceiling::default();
        (self.rumble.speed, self.rumble.wanted, self.rumble.phase) = ([0.0; 2], [0.0; 2], [0.0; 2]);
        self.prev = [0.0; 2];
        self.cur = [0.0; 2];
        self.frac = 1.0;
    }

    fn pull(&mut self, src: &mut dyn Source) -> [f64; 2] {
        let frame = src.pop().unwrap_or_else(|| {
            self.levels.missing += 1;
            [0.0; 2]
        });
        self.levels.peak_in = self.levels.peak_in.max(frame[0].abs()).max(frame[1].abs());
        // (A sample that is no number would stay in the filter for good.)
        let pair = frame.map(|x| if x.is_finite() { f64::from(x) * self.gain } else { 0.0 });
        // The motors' tones come on top, and the low-pass goes a little beyond what it is given.
        let room = 0.95 - self.rumble.level * self.rumble.speed.iter().chain(&self.rumble.wanted).fold(0.0, |most, &speed| speed.max(most));
        let pair = self.ceiling.under(room, pair, self.falls);
        std::array::from_fn(|ch| self.lp[ch].run(pair[ch]))
    }

    /// One packet's worth: 31 samples per grip, consuming about
    /// `31 * 48000 / rate * ratio` source frames (none without a source: then
    /// only the rumble plays).
    pub fn render(&mut self, mut src: Option<&mut dyn Source>, ratio: f64) -> Report {
        let mut l = [0u8; SAMPLES];
        let mut r = [0u8; SAMPLES];
        self.haptics = 0.0;
        let step = self.step * ratio;
        for i in 0..SAMPLES {
            let mut pair = [0.0; 2];
            if let Some(src) = src.as_deref_mut() {
                while self.frac >= 1.0 {
                    self.prev = self.cur;
                    self.cur = self.pull(src);
                    self.frac -= 1.0;
                }
                for ch in 0..2 {
                    pair[ch] = self.prev[ch] + (self.cur[ch] - self.prev[ch]) * self.frac;
                }
            }
            self.haptics = self.haptics.max(pair[0].abs().max(pair[1].abs()) as f32);
            let motors = self.rumble.next();
            pair = [pair[0] + motors[0], pair[1] + motors[1]];
            for ch in 0..2 {
                self.levels.clipped += u64::from(pair[ch].abs() > 1.0);
                let y = pair[ch].clamp(-1.0, 1.0);
                self.levels.peak_out = self.levels.peak_out.max(y.abs() as f32);
                #[cfg(test)]
                {
                    self.levels.squares[ch] += y * y;
                }
                let s = (y * 32767.0).round() as i16;
                let byte = protocol::mulaw(s);
                if ch == 0 {
                    l[i] = byte;
                } else {
                    r[i] = byte;
                }
            }
            if src.is_some() {
                self.frac += step;
            }
        }
        protocol::pcm(&l, &r)
    }
}

pub fn silent_packet() -> Report {
    protocol::pcm(&[protocol::MULAW_SILENCE; SAMPLES], &[protocol::MULAW_SILENCE; SAMPLES])
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;

    /// Nothing changed but what is above 250 Hz taken away; the motors 80 and 160 Hz.
    const PLAIN: Config = Config { gain: 1.0, lowpass_hz: 250.0, rumble: 0.6, rumble_hz: [80.0, 160.0], ..crate::config::USUAL };

    fn tone(f: f64, amp: f32, n: usize) -> VecDeque<[f32; 2]> {
        (0..n)
            .map(|i| {
                let v = amp * (2.0 * std::f64::consts::PI * f * i as f64 / SOURCE_RATE).sin() as f32;
                [v, -v]
            })
            .collect()
    }

    fn decode(report: &Report) -> (Vec<f64>, Vec<f64>) {
        let d = |b: &[u8]| b.iter().map(|&x| protocol::mulaw_decode(x) as f64 / 32767.0).collect();
        (d(&report[2..33]), d(&report[33..64]))
    }

    /// RMS of the output for a tone, after the filter settles.
    fn gain_at(f: f64, rate: u32) -> f64 {
        let mut r = Renderer::new(&Config { rate, ..PLAIN });
        let mut src = tone(f, 0.5, 48_000 * 2);
        let mut out = Vec::new();
        while src.len() > 600 {
            let p = r.render(Some(&mut src), 1.0);
            out.extend(decode(&p).0);
        }
        let tail = &out[out.len() / 2..];
        let rms = (tail.iter().map(|x| x * x).sum::<f64>() / tail.len() as f64).sqrt();
        rms / (0.5 / 2f64.sqrt())
    }

    #[test]
    fn butterworth_response() {
        // -3 dB at the cutoff, ~flat in the passband, ~-24 dB an octave up.
        let db = |g: f64| 20.0 * g.log10();
        assert!(db(gain_at(60.0, 4000)).abs() < 0.3);
        assert!((db(gain_at(250.0, 4000)) + 3.0).abs() < 0.4);
        assert!((db(gain_at(500.0, 4000)) + 24.0).abs() < 1.5);
    }

    #[test]
    fn stereo_channels_stay_separate_and_signs_survive() {
        let mut r = Renderer::new(&PLAIN);
        let mut src = tone(100.0, 0.5, 48_000);
        for _ in 0..50 {
            let p = r.render(Some(&mut src), 1.0);
            let (l, rr) = decode(&p);
            for (a, b) in l.iter().zip(&rr) {
                assert!((a + b).abs() < 0.02, "{a} {b}");
            }
        }
    }

    #[test]
    fn consumption_tracks_ratio() {
        for ratio in [0.99, 1.0, 1.01] {
            let mut r = Renderer::new(&PLAIN);
            let mut src: VecDeque<[f32; 2]> = vec![[0.0; 2]; 200_000].into();
            let before = src.len();
            for _ in 0..400 {
                r.render(Some(&mut src), ratio);
            }
            let used = (before - src.len()) as f64;
            let expect = 400.0 * 31.0 * 12.0 * ratio;
            assert!((used - expect).abs() <= 14.0, "{ratio}: {used} vs {expect}");
        }
    }

    #[test]
    fn what_is_too_loud_is_turned_down_and_keeps_its_shape() {
        // A bang of ten times full scale at 80 Hz: what is not at 80 Hz in the output is what cutting it off would add.
        let mut r = Renderer::new(&Config { gain: 2.5, lowpass_hz: 1300.0, ..PLAIN });
        let mut src = tone(80.0, 9.8, 48_000);
        let mut out = Vec::new();
        for _ in 0..100 {
            out.extend(decode(&r.render(Some(&mut src), 1.0)).0);
        }
        assert!(r.levels.peak_in > 9.7 && r.levels.peak_out > 0.9, "{}", r.levels.peak_out);
        let tail = &out[out.len() - 2000..];
        let part = |f: f64| {
            let w = std::f64::consts::TAU * f / 4000.0;
            let (s, c) = tail.iter().enumerate().fold((0.0, 0.0), |(s, c), (i, x)| (s + x * (w * i as f64).sin(), c + x * (w * i as f64).cos()));
            s.hypot(c) * 2.0 / tail.len() as f64
        };
        // (Cut off it is a square wave, whose third is a third.)
        assert!(part(80.0) > 0.85 && part(240.0) < 0.05 * part(80.0) && part(400.0) < 0.03 * part(80.0), "{} {} {}", part(80.0), part(240.0), part(400.0));
    }

    #[test]
    fn what_fits_is_not_touched_and_is_back_soon_after_a_bang() {
        let mut under = Ceiling::default();
        let falls = (-1000.0 / (Ceiling::FALLS_MS * SOURCE_RATE)).exp();
        assert_eq!(under.under(1.0, [0.3, -1.0], falls), [0.3, -1.0]);
        // Both grips alike, so a bang stays on its side.
        assert_eq!(under.under(1.0, [20.0, -5.0], falls), [1.0, -0.25]);
        let after = (0..48_000).position(|_| under.under(1.0, [0.02, 0.0], falls) == [0.02, 0.0]).unwrap();
        assert!((10_000..24_000).contains(&after), "{after} samples of 48,000 a second");
    }

    #[test]
    fn the_motors_have_their_room_beside_a_bang() {
        let mut r = Renderer::new(&PLAIN);
        r.set_rumble([1.0, 1.0]);
        let mut src = tone(80.0, 5.0, 48_000);
        let cut: Vec<u64> = (0..80)
            .map(|_| {
                let before = r.levels.clipped;
                r.render(Some(&mut src), 1.0);
                r.levels.clipped - before
            })
            .collect();
        assert!(r.levels.peak_out > 0.8 && cut[8..].iter().all(|&n| n == 0), "{} {cut:?}", r.levels.peak_out);
    }

    #[test]
    fn a_sample_that_is_no_number_does_not_stay() {
        let mut r = Renderer::new(&PLAIN);
        let mut src = tone(80.0, 0.6, 48_000);
        src[100] = [f32::NAN, f32::INFINITY];
        for _ in 0..80 {
            r.render(Some(&mut src), 1.0);
        }
        r.levels.take();
        r.render(Some(&mut src), 1.0);
        assert!(r.levels.peak_out > 0.4 && r.levels.peak_out < 0.7);
    }

    #[test]
    fn missing_input_reads_as_silence_and_is_counted() {
        let mut r = Renderer::new(&PLAIN);
        let mut src: VecDeque<[f32; 2]> = VecDeque::new();
        let p = r.render(Some(&mut src), 1.0);
        assert_eq!(p, silent_packet());
        assert_eq!((r.haptics, r.levels.peak_out), (0.0, 0.0));
        assert!(r.levels.missing >= 31 * 12 - 12);
    }

    #[test]
    fn haptics_stay_on_their_own_grip() {
        // Left-only waveform comes out on the left only, and the other way round.
        let mut r = Renderer::new(&PLAIN);
        let mut q: VecDeque<[f32; 2]> = tone(100.0, 0.5, 48_000).into_iter().map(|[a, _]| [a, 0.0]).collect();
        for _ in 0..60 {
            r.render(Some(&mut q), 1.0);
        }
        let lv = r.levels.take();
        assert!(lv.squares[0] > 1.0 && lv.squares[1] < 1e-6, "{:?}", lv.squares);
        let mut r = Renderer::new(&PLAIN);
        let mut q: VecDeque<[f32; 2]> = tone(100.0, 0.5, 48_000).into_iter().map(|[a, _]| [0.0, a]).collect();
        for _ in 0..60 {
            r.render(Some(&mut q), 1.0);
        }
        let lv = r.levels.take();
        assert!(lv.squares[1] > 1.0 && lv.squares[0] < 1e-6, "{:?}", lv.squares);
    }

    #[test]
    fn reset_discards_rumble_history_so_muted_effects_do_not_resume() {
        let mut r = Renderer::new(&PLAIN);
        r.set_rumble([1.0, 0.5]);
        for _ in 0..10 {
            r.render(None, 1.0);
        }
        assert!(r.rumble_active());
        r.reset();
        assert!(!r.rumble_active());
        for _ in 0..10 {
            assert_eq!(r.render(None, 1.0), silent_packet());
        }
    }

    #[test]
    fn rumble_plays_alone_on_its_grips_and_mixes_with_haptics() {
        let mut r = Renderer::new(&PLAIN);
        assert!(!r.rumble_active());
        assert_eq!(r.render(None, 1.0), silent_packet());
        // Large motor at full: the left grip carries an 80 Hz tone at 0.6, the right none.
        r.set_rumble([1.0, 0.0]);
        let mut left = Vec::new();
        let mut right = Vec::new();
        for _ in 0..40 {
            let p = r.render(None, 1.0);
            let (l, rr) = decode(&p);
            left.extend(l);
            right.extend(rr);
        }
        let tail = &left[left.len() / 2..];
        let peak = tail.iter().fold(0f64, |m, x| m.max(x.abs()));
        assert!((peak - 0.6).abs() < 0.03, "{peak}");
        // 80 Hz at 4 kHz: 50 samples a cycle, 2 zero crossings per cycle.
        let crossings = tail.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count();
        assert!((crossings as f64 - tail.len() as f64 / 50.0).abs() <= 1.0, "{crossings}");
        assert!(right.iter().all(|x| x.abs() < 0.001));
        // Stopped: it fades out and goes quiet.
        r.set_rumble([0.0, 0.0]);
        for _ in 0..20 {
            r.render(None, 1.0);
        }
        assert!(!r.rumble_active());
        // With haptics: both play.
        r.set_rumble([0.0, 0.5]);
        let mut src = tone(60.0, 0.2, 48_000);
        let mut both = 0;
        for _ in 0..40 {
            let p = r.render(Some(&mut src), 1.0);
            let (l, rr) = decode(&p);
            if l.iter().any(|x| x.abs() > 0.05) && rr.iter().any(|x| x.abs() > 0.2) {
                both += 1;
            }
        }
        assert!(both > 30);
    }

    #[test]
    fn group_delay_is_small() {
        // An impulse's energy centroid through filter + resampler, in ms.
        let mut r = Renderer::new(&PLAIN);
        let mut src: VecDeque<[f32; 2]> = vec![[0.0; 2]; 48_000].into();
        src[0] = [0.9, 0.9];
        let mut out = Vec::new();
        for _ in 0..20 {
            let p = r.render(Some(&mut src), 1.0);
            out.extend(decode(&p).0);
        }
        let e: f64 = out.iter().map(|x| x * x).sum();
        let c: f64 = out.iter().enumerate().map(|(i, x)| i as f64 * x * x).sum::<f64>() / e;
        let ms = c / 4.0;
        assert!(ms > 0.5 && ms < 3.5, "{ms} ms");
    }
}
