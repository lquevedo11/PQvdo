//! A PlayStation pad turned in the hands while its left trigger is held: the camera turns as far (`sdl/gyro.rs`, which does it for a Steam
//! Controller). Off unless the player asks for it (`ds_gyro`).
//!
//! Its reports carry both sensors and the pad's own clock. The full ones do; the short ones over Bluetooth do not. How fast a number is, each pad
//! says itself in its calibration report. Where the numbers lie is known from Linux's `hid-playstation`.
use crate::playstation::Sony;
use crate::sdl::gyro::Turning;

/// Degrees a second for one of its numbers where the calibration says nothing sensible: 2,000 at the end of the scale.
const USUAL: f32 = 2000.0 / 32768.0;
/// Metres a second a second for one: 8,192 are what pulls at everything.
const PULL: f32 = 9.81 / 8192.0;
/// So many readings (a quarter of a second to one) that hardly differ are a pad that lies still, and what they say is what it says at rest.
const STILL: u32 = 250;
const APART: f32 = 0.6;
const AT_REST: f32 = 5.0;

fn number(b: &[u8], at: usize) -> Option<f32> {
    Some(f32::from(i16::from_le_bytes(b.get(at..at + 2)?.try_into().ok()?)))
}

/// What one report says.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Reading {
    speeds: [f32; 3],
    pull: [f32; 3],
    /// The pad's clock, in thirds of a microsecond, and how far it counts.
    clock: u32,
    wraps: u32,
}

fn reading(pad: Sony, report: &[u8], bluetooth: bool) -> Option<Reading> {
    let (clock, speeds) = match (pad, *report.first()?, bluetooth) {
        (Sony::DualSense, 0x01, false) => (28, 16),
        (Sony::DualSense, 0x31, true) => (29, 17),
        // (The short report over Bluetooth has the same number and is shorter.)
        (Sony::DualShock4, 0x01, _) => (10, 13),
        (Sony::DualShock4, 0x11, _) => (12, 15),
        _ => return None,
    };
    let three = |at: usize| Some([number(report, at)?, number(report, at + 2)?, number(report, at + 4)?]);
    let ticks = |n: usize| report.get(clock..clock + n);
    let (clock, wraps) = match pad {
        Sony::DualSense => (u32::from_le_bytes(ticks(4)?.try_into().ok()?), u32::MAX),
        Sony::DualShock4 => (u32::from(u16::from_le_bytes(ticks(2)?.try_into().ok()?)) * 16, 0xf_ffff),
    };
    Some(Reading { speeds: three(speeds)?, pull: three(speeds + 6)?, clock, wraps })
}

/// What each axis says at rest, and how many degrees a second one more is.
fn calibration(report: &[u8]) -> [(f32, f32); 3] {
    let one = |axis: usize| {
        let at = |place: usize| number(report, 1 + place * 2);
        let rest = at(axis)?;
        // Both ends of each axis side by side, or (a DualShock 4's over USB) the upper three first.
        let beside = at(4)? < 0.0;
        let (upper, lower) = if beside { (at(3 + axis * 2)?, at(4 + axis * 2)?) } else { (at(3 + axis)?, at(6 + axis)?) };
        let scale = (at(9)? + at(10)?) / ((upper - rest).abs() + (lower - rest).abs());
        (rest.abs() < 200.0 && (USUAL / 2.0..=USUAL * 2.0).contains(&scale)).then_some((rest, scale))
    };
    std::array::from_fn(|axis| one(axis).unwrap_or((0.0, USUAL)))
}

/// The turning of one pad.
pub(crate) struct Gyro {
    axes: Option<[(f32, f32); 3]>,
    clock: Option<u32>,
    turning: Turning,
    /// The least and the most of each axis lately, their sums, and how many.
    still: ([(f32, f32); 3], [f32; 3], u32),
}

const NOTHING: ([(f32, f32); 3], [f32; 3], u32) = ([(f32::MAX, f32::MIN); 3], [0.0; 3], 0);

impl Gyro {
    pub(crate) fn new() -> Self {
        Self { axes: None, clock: None, turning: Turning::new(), still: NOTHING }
    }

    /// Whether the pad is to be asked for its calibration.
    pub(crate) fn is_new(&self) -> bool {
        self.axes.is_none()
    }

    pub(crate) fn calibrate(&mut self, report: &[u8]) {
        let axes = calibration(report);
        tracing::info!("pads: the PlayStation pad turns the camera while the left trigger is held; at rest and for one, in degrees a second: {axes:?}");
        self.axes = Some(axes);
    }

    /// Nothing is known of it, or the player does not want it.
    pub(crate) fn off(&mut self) {
        self.clock = None;
        self.turning.rest();
    }

    pub(crate) fn read(&mut self, pad: Sony, report: &[u8], bluetooth: bool, left_trigger: f32, gain: f32) {
        let Some((speeds, pull, dt)) = self.moved(pad, report, bluetooth) else { return self.off() };
        if Turning::is_wanted(left_trigger) {
            self.still = NOTHING;
            // (After a gap nobody knows where it was turned.)
            if dt > 0.0 && dt <= 0.05 {
                self.turning.go(speeds, Some(pull), dt, gain);
            }
        } else {
            self.turning.rest();
            self.look_for_rest(speeds);
        }
    }

    /// How fast it turns (radians a second), what pulls at it, and the seconds since the report before.
    fn moved(&mut self, pad: Sony, report: &[u8], bluetooth: bool) -> Option<([f32; 3], [f32; 3], f32)> {
        let r = reading(pad, report, bluetooth)?;
        let axes = self.axes.unwrap_or([(0.0, USUAL); 3]);
        let since = self.clock.replace(r.clock).map_or(0, |was| r.clock.wrapping_sub(was) & r.wraps);
        let speeds = std::array::from_fn(|i| ((r.speeds[i] - axes[i].0) * axes[i].1).to_radians());
        Some((speeds, r.pull.map(|n| n * PULL), since as f32 / 3e6))
    }

    /// A pad that lies still says what its sensors say at rest: that drifts with its warmth.
    fn look_for_rest(&mut self, speeds: [f32; 3]) {
        let (ends, sums, n) = &mut self.still;
        for i in 0..3 {
            let v = speeds[i].to_degrees();
            ends[i] = (ends[i].0.min(v), ends[i].1.max(v));
            sums[i] += v;
        }
        *n += 1;
        if ends.iter().any(|(least, most)| most - least > APART) {
            self.still = NOTHING;
        } else if *n >= STILL {
            let mean = sums.map(|s| s / *n as f32);
            if let Some(axes) = &mut self.axes
                && mean.iter().all(|m| m.abs() < AT_REST)
            {
                axes.iter_mut().zip(mean).for_each(|(axis, m)| axis.0 += m / axis.1);
            }
            self.still = NOTHING;
        }
    }
}

impl Drop for Gyro {
    fn drop(&mut self) {
        crate::sdl::gyro::note(crate::sdl::gyro::SONY, false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report(pad: Sony, bluetooth: bool, speeds: [i16; 3], pull: [i16; 3], clock: u32) -> Vec<u8> {
        let (id, len, at, clock_at) = match (pad, bluetooth) {
            (Sony::DualSense, false) => (0x01, 64, 16, 28),
            (Sony::DualSense, true) => (0x31, 78, 17, 29),
            (Sony::DualShock4, false) => (0x01, 64, 13, 10),
            (Sony::DualShock4, true) => (0x11, 78, 15, 12),
        };
        let mut b = vec![0; len];
        b[0] = id;
        for (i, n) in speeds.into_iter().chain(pull).enumerate() {
            b[at + i * 2..at + i * 2 + 2].copy_from_slice(&n.to_le_bytes());
        }
        match pad {
            Sony::DualSense => b[clock_at..clock_at + 4].copy_from_slice(&clock.to_le_bytes()),
            Sony::DualShock4 => b[clock_at..clock_at + 2].copy_from_slice(&((clock / 16) as u16).to_le_bytes()),
        }
        b
    }

    /// `beside`: both ends of an axis side by side.
    fn told(rest: [i16; 3], end: i16, beside: bool) -> Vec<u8> {
        let ends: [i16; 6] = if beside { [end, -end, end, -end, end, -end] } else { [end, end, end, -end, -end, -end] };
        let mut b = vec![5];
        rest.into_iter().chain(ends).chain([540, 540]).for_each(|n| b.extend(n.to_le_bytes()));
        b.resize(41, 0);
        b
    }

    #[test]
    fn each_pad_says_how_fast_it_turns_over_both_ways() {
        // 8,848 of its numbers are 540 degrees a second.
        for (pad, bluetooth) in [(Sony::DualSense, false), (Sony::DualSense, true), (Sony::DualShock4, false), (Sony::DualShock4, true)] {
            let mut g = Gyro::new();
            g.calibrate(&told([0, 10, 0], 8848, pad == Sony::DualSense));
            // (Its clock turns over between the two.)
            let first = 0xffff_ffffu32 - 1499;
            g.moved(pad, &report(pad, bluetooth, [0; 3], [0; 3], first), bluetooth).unwrap();
            let now = report(pad, bluetooth, [0, 8858, 0], [0, 8192, 0], first.wrapping_add(12_000));
            let (speeds, pull, dt) = g.moved(pad, &now, bluetooth).unwrap();
            assert!((speeds[1].to_degrees() - 540.0).abs() < 0.8 && speeds[0].abs() < 0.01, "{pad:?} {speeds:?}");
            assert!((pull[1] - 9.81).abs() < 0.01 && (dt - 0.004).abs() < 1e-5, "{pad:?} {pull:?} {dt}");
        }
    }

    #[test]
    fn a_quarter_turn_of_the_pad_is_one_of_the_camera() {
        // Flat, and leaning far back: a turn round what is up is the same one. (Upright, that turn is one round its z.)
        for (speeds, pull) in [([0, 1475, 0], [0, 8192, 0]), ([0, 0, 1475], [0, 0, 8192])] {
            let mut g = Gyro::new();
            g.calibrate(&told([0; 3], 8848, true));
            let mut all = [0.0; 2];
            for i in 0..=250u32 {
                let (speeds, pull, dt) = g.moved(Sony::DualSense, &report(Sony::DualSense, false, speeds, pull, i * 12_000), false).unwrap();
                let by = g.turning.by(speeds, Some(pull), dt, 1.0);
                all = [all[0] + by[0], all[1] + by[1]];
            }
            assert!((all[0].to_degrees() - 90.0).abs() < 1.5 && all[1].abs() < 0.001, "{all:?}");
        }
    }

    #[test]
    fn what_says_nothing_of_it_is_left_alone() {
        assert_eq!(reading(Sony::DualSense, &[1; 10], true), None);
        assert_eq!(reading(Sony::DualShock4, &[1; 10], true), None);
        assert_eq!(reading(Sony::DualSense, &[], false), None);
        for len in 0..78 {
            _ = reading(Sony::DualSense, &vec![0x31; len], true);
            _ = calibration(&vec![0xff; len]);
        }
        for odd in [vec![], vec![0; 41], told([0; 3], 1, true), told([900; 3], 8848, true)] {
            assert_eq!(calibration(&odd), [(0.0, USUAL); 3]);
        }
    }

    #[test]
    fn a_pad_that_lies_still_says_what_is_nothing() {
        let mut g = Gyro::new();
        g.calibrate(&told([0; 3], 8848, true));
        let at_rest = |g: &mut Gyro, n: [i16; 3], wobble: i16| {
            for i in 0..STILL {
                let by = if i % 2 == 0 { wobble } else { -wobble };
                let r = report(Sony::DualSense, false, n.map(|n| n + by), [0, 8192, 0], i * 12_000);
                let speeds = g.moved(Sony::DualSense, &r, false).unwrap().0;
                g.look_for_rest(speeds);
            }
        };
        // In the hands it stays what it was, and so it does while it turns evenly and fast.
        at_rest(&mut g, [30, -20, 10], 40);
        at_rest(&mut g, [900, 0, 0], 1);
        assert_eq!(g.axes.unwrap()[0].0, 0.0);
        at_rest(&mut g, [30, -20, 10], 2);
        let found = g.axes.unwrap().map(|a| a.0);
        assert!(found.iter().zip([30.0, -20.0, 10.0]).all(|(a, b)| (a - b).abs() < 0.2), "{found:?}");
    }
}
