//! A Steam Controller of 2026 turned in the hands while the left trigger is held: the camera turns as far. (From SMT's patch for the base,
//! GPL-3.0-or-later.)
//!
//! SDL's thread adds up the angles, the camera takes them once a tick (`mouselook.rs`): angles, not a stick's speed, so that no frame rate and no
//! setting of the game's changes them.
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering::Relaxed};
use std::time::Instant;

use super::{Api, Gamepad};
use crate::options::{self, ControllerOption};
use crate::vehicle::{Seat, seat};

/// `SDL_SensorType`.
const ACCEL: i32 = 1;
const GYRO: i32 = 2;
/// The left trigger counts as held from a fifth of its way.
const HELD: f32 = 0.2;
/// No tick turns the camera further.
const MOST: f32 = 0.25;

/// By whose reader ([`note`]) there is one.
static THERE: AtomicU8 = AtomicU8::new(0);
/// SDL's, and our own of the PlayStation pads.
const SDL: u8 = 1;
pub(crate) const SONY: u8 = 2;
static ALLOWED: AtomicBool = AtomicBool::new(false);
static TURNED: Mutex<[f32; 2]> = Mutex::new([0.0; 2]);

/// Whether such a controller is there and is to turn the camera.
pub(crate) fn is_there() -> bool {
    THERE.load(Relaxed) != 0
}

/// Whether one of this reader's is there and is to turn the camera.
pub(crate) fn note(whose: u8, there: bool) {
    if there {
        THERE.fetch_or(whose, Relaxed);
    } else if THERE.fetch_and(!whose, Relaxed) & whose != 0 {
        take();
    }
}

/// Once a frame of the game's: whether its input is the game's. The driver's left trigger brakes and turns nothing.
pub(crate) fn allow(on: bool) {
    let on = on && is_there() && matches!(seat(), Seat::None | Seat::Passenger);
    if ALLOWED.swap(on, Relaxed) && !on {
        take();
    }
}

/// What was turned since the last call: left and up, in radians.
pub(crate) fn take() -> [f32; 2] {
    std::mem::take(&mut *super::lock(&TURNED))
}

/// The turning of one controller.
pub(super) struct Motion {
    /// The sensors were switched on, and which of them are.
    on: bool,
    gyro: bool,
    accel: bool,
    last: Instant,
    turning: Turning,
}

/// From what its sensors say to how far the camera turns: x to the right, y up out of its face, z towards the player.
pub(crate) struct Turning {
    /// Where up is for the controller, of its Y and Z.
    up: [f32; 2],
    smooth: [f32; 2],
    aiming: bool,
}

impl Turning {
    pub(crate) fn new() -> Self {
        Self { up: [1.0, 0.0], smooth: [0.0; 2], aiming: false }
    }

    /// Whether the camera is to follow a controller with its left trigger so far (0 to 1) now.
    pub(crate) fn is_wanted(left_trigger: f32) -> bool {
        left_trigger >= HELD && ALLOWED.load(Relaxed) && crate::frame::is_the_games()
    }

    /// The trigger is let go, or nothing is known of the turning.
    pub(crate) fn rest(&mut self) {
        if std::mem::take(&mut self.aiming) {
            take();
            self.smooth = [0.0; 2];
        }
    }

    /// `dt` seconds at `speeds` (radians a second), with what pulls at it (metres a second a second), if that is known.
    pub(crate) fn go(&mut self, [x, y, z]: [f32; 3], pull: Option<[f32; 3]>, dt: f32, gain: f32) {
        let by = self.by([x, y, z], pull, dt, gain);
        for (sum, by) in super::lock(&TURNED).iter_mut().zip(by) {
            *sum = (*sum + by).clamp(-MOST, MOST);
        }
    }

    pub(crate) fn by(&mut self, [x, y, z]: [f32; 3], pull: Option<[f32; 3]>, dt: f32, gain: f32) -> [f32; 2] {
        // However far it leans towards the player, a turn to the side is one round what is up.
        if let Some([_, ay, az]) = pull
            && let len = ay.hypot(az)
            && (4.0..=14.0).contains(&len)
        {
            let blend = if self.aiming { 1.0 - (-dt / 0.08).exp() } else { 1.0 };
            for (axis, value) in self.up.iter_mut().zip([ay, az]) {
                *axis += blend * (value / len - *axis);
            }
        }
        self.aiming = true;
        turn(&mut self.smooth, [y * self.up[0] + z * self.up[1], x], dt, gain)
    }
}

impl Motion {
    pub(super) fn new() -> Self {
        Self { on: false, gyro: false, accel: false, last: Instant::now(), turning: Turning::new() }
    }

    /// The sensors on or off, as the row of the menu has it.
    fn switch(&mut self, api: &Api, pad: Gamepad, on: bool) {
        if self.on == on {
            return;
        }
        // SAFETY: SDL's thread, with the pad open.
        let (gyro, accel) = unsafe { ((api.set_sensor)(pad, GYRO, on), (api.set_sensor)(pad, ACCEL, on)) };
        (self.on, self.gyro, self.accel) = (on, on && gyro, on && accel);
        note(SDL, self.gyro);
        if !on {
            tracing::info!("pads: the Steam Controller turns the camera no more");
        } else if gyro {
            tracing::info!(accel, "pads: the Steam Controller turns the camera while the left trigger is held");
        } else {
            tracing::warn!("pads: SDL does not switch the Steam Controller's gyro on: {}", api.error());
        }
    }

    pub(super) fn read(&mut self, api: &Api, pad: Gamepad, left_trigger: i16) {
        let gain = options::chosen(ControllerOption::GyroAim).unwrap_or(1.0);
        self.switch(api, pad, gain != 0.0);
        if self.gyro {
            // (Another one may have gone.)
            note(SDL, true);
        }
        let now = Instant::now();
        let dt = now.duration_since(std::mem::replace(&mut self.last, now)).as_secs_f32();
        let read = |sensor| {
            let mut v = [0.0f32; 3];
            // SAFETY: SDL's thread, with the pad open, and room for the three.
            let ok = unsafe { (api.sensor_data)(pad, sensor, v.as_mut_ptr(), 3) };
            (ok && v.iter().all(|n| n.is_finite())).then_some(v)
        };
        let held = self.gyro && dt <= 0.05 && Turning::is_wanted(f32::from(left_trigger) / 32767.0);
        match held.then(|| read(GYRO)).flatten() {
            Some(speeds) => self.turning.go(speeds, if self.accel { read(ACCEL) } else { None }, dt, gain),
            None => self.turning.rest(),
        }
    }
}

impl Drop for Motion {
    fn drop(&mut self) {
        note(SDL, false);
    }
}

/// How far `dt` seconds at `speeds` (radians a second) turn: smoothed over 10 ms, nothing below half a degree a second, all of it from 3 on, or a
/// controller that is held still would drift.
fn turn(smooth: &mut [f32; 2], speeds: [f32; 2], dt: f32, gain: f32) -> [f32; 2] {
    let alpha = 1.0 - (-dt / 0.010).exp();
    std::array::from_fn(|i| {
        smooth[i] += alpha * (speeds[i] - smooth[i]);
        smooth[i] * ((smooth[i].abs().to_degrees() - 0.5) / 2.5).clamp(0.0, 1.0) * dt * gain
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_still_hand_turns_nothing() {
        assert_eq!(turn(&mut [0.0; 2], [0.006, -0.006], 0.02, 1.0), [0.0; 2]);
    }

    #[test]
    fn a_turn_is_as_far_at_any_rate_of_readings() {
        for hz in [125, 250, 1000] {
            let mut smooth = [1.0, -0.5];
            let mut all = [0.0; 2];
            for _ in 0..hz {
                let by = turn(&mut smooth, [1.0, -0.5], 1.0 / hz as f32, 1.5);
                (all[0], all[1]) = (all[0] + by[0], all[1] + by[1]);
            }
            assert!((all[0] - 1.5).abs() < 0.001 && (all[1] + 0.75).abs() < 0.001, "{hz}: {all:?}");
        }
    }
}
