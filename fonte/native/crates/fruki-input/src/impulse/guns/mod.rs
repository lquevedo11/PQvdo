//! Gunfire on the right trigger of an Xbox pad (build b99f876b).
mod gunfire;
mod rumble;
mod weapon;

use crate::ps5_trigger::Trigger;
use crate::vibration::{self, Source};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{LazyLock, Mutex, PoisonError};

const HOLD_MS: u64 = 3000;
static BASE: AtomicUsize = AtomicUsize::new(0);
static EFFECTS: Mutex<[Option<Trigger>; 2]> = Mutex::new([None; 2]);
static APPLIED_AT: AtomicU64 = AtomicU64::new(0);
static SEEN: AtomicBool = AtomicBool::new(false);
static GRIP: AtomicU64 = AtomicU64::new(0);
static SHOTS: LazyLock<Mutex<(gunfire::Shots, rumble::Source)>> = LazyLock::new(Default::default);

pub(crate) fn wanted() -> bool {
    super::enabled() && vibration::on(Source::Gunfire)
}
pub(crate) fn begin(base: usize) {
    BASE.store(base, Ordering::Release);
}
pub(crate) fn applied() {
    APPLIED_AT.store(super::now_ms(), Ordering::Release);
}
pub(crate) fn heard(right: bool, effect: Trigger) {
    EFFECTS.lock().unwrap_or_else(PoisonError::into_inner)[usize::from(right)] = Some(effect);
    SEEN.store(true, Ordering::Relaxed);
}
pub(crate) fn grip(low: f32, high: f32) {
    GRIP.store(
        u64::from(low.max(high).clamp(0.0, 1.0).to_bits()),
        Ordering::Relaxed,
    );
}
fn felt(effect: Option<Trigger>, pull: f32, ms: u64) -> f64 {
    let zone = (pull.clamp(0.0, 1.0) * 10.0).min(9.0) as usize;
    let (amplitude, hertz) = match effect {
        Some(Trigger::Vibration {
            position,
            amplitude,
            frequency,
        }) if zone >= usize::from(position) => (amplitude, frequency),
        Some(Trigger::MultiVibration {
            frequency,
            amplitudes,
        }) => (amplitudes[zone], frequency),
        _ => return 0.0,
    };
    if hertz == 0 || (hertz <= 15 && (ms * u64::from(hertz) * 2 / 1000) % 2 == 1) {
        return 0.0;
    }
    f64::from(amplitude.min(8)) / 8.0
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Kick {
    pub left: f32,
    pub right: f32,
}

pub(crate) fn kick(now: u64, vehicle: bool, pull_left: f32, pull: f32) -> Kick {
    if vehicle || !wanted() || !vibration::on(Source::Game) {
        return Kick::default();
    }
    let effects = {
        let held = *EFFECTS.lock().unwrap_or_else(PoisonError::into_inner);
        if now.saturating_sub(APPLIED_AT.load(Ordering::Acquire)) > HOLD_MS {
            [None; 2]
        } else {
            held
        }
    };
    let (gun, hertz, amplitude) = match effects[1] {
        Some(Trigger::Weapon {
            start,
            end,
            strength,
        }) => (
            gunfire::Gun::Weapon {
                start,
                end,
                strength,
            },
            0,
            0,
        ),
        Some(Trigger::Vibration {
            amplitude,
            frequency,
            ..
        }) => (gunfire::Gun::Vibration, frequency, amplitude),
        Some(Trigger::MultiVibration {
            frequency,
            amplitudes,
        }) => (
            gunfire::Gun::Vibration,
            frequency,
            amplitudes.into_iter().max().unwrap_or(0),
        ),
        _ => (gunfire::Gun::None, 0, 0),
    };
    let base = BASE.load(Ordering::Acquire);
    let weapon = if gun == gunfire::Gun::None || base == 0 {
        0
    } else {
        weapon::held(base).unwrap_or(0)
    };
    let level = f64::from(f32::from_bits(GRIP.load(Ordering::Relaxed) as u32));
    let mut state = SHOTS.lock().unwrap_or_else(PoisonError::into_inner);
    let (shots, source) = &mut *state;
    let fresh = if base == 0 {
        gunfire::Fresh::default()
    } else {
        source.update(base)
    };
    let (shot, _) = shots.update(
        &gunfire::Input {
            fresh,
            ms: now,
            pull,
            grip: level,
            gun,
            own: felt(effects[1], pull, now),
            hertz,
            amplitude,
            weapon,
            effects: SEEN.load(Ordering::Relaxed),
        },
        &gunfire::Gains {
            foot: 1.0,
            click: 0.5,
            auto: 1.0,
            recoil: 1.0,
        },
    );
    Kick {
        left: felt(effects[0], pull_left, now) as f32,
        right: shot as f32,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn reset() {
        BASE.store(0, Ordering::Release);
        *EFFECTS.lock().unwrap_or_else(PoisonError::into_inner) = [None; 2];
        APPLIED_AT.store(0, Ordering::Release);
        SEEN.store(false, Ordering::Release);
        GRIP.store(0, Ordering::Release);
        *SHOTS.lock().unwrap_or_else(PoisonError::into_inner) = Default::default();
        vibration::reset_for_test();
    }
    #[test]
    fn kick_leaves_out_the_titles_own_vibration_between_automatic_kicks() {
        let _lock = vibration::TEST_LOCK
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        reset();
        vibration::set_on(Source::Gunfire, true);
        let now = crate::impulse::now_ms();
        applied();
        heard(
            true,
            Trigger::Vibration {
                position: 0,
                amplitude: 4,
                frequency: 12,
            },
        );
        assert!(kick(now, false, 0.0, 1.0).right > 0.0);
        assert_eq!(kick(now + 80, false, 0.0, 1.0).right, 0.0);
        reset();
    }
    #[test]
    fn kick_returns_nothing_in_a_vehicle() {
        let _lock = vibration::TEST_LOCK
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        reset();
        vibration::set_on(Source::Gunfire, true);
        let now = crate::impulse::now_ms();
        applied();
        heard(
            false,
            Trigger::Vibration {
                position: 0,
                amplitude: 8,
                frequency: 20,
            },
        );
        heard(
            true,
            Trigger::Vibration {
                position: 0,
                amplitude: 8,
                frequency: 20,
            },
        );
        grip(0.8, 0.8);
        assert_eq!(kick(now, true, 1.0, 1.0), Kick::default());
        reset();
    }

    #[test]
    fn kick_drives_single_shot_recoil_from_weapon_effect_and_grip_pulse() {
        let _lock = vibration::TEST_LOCK
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        reset();
        vibration::set_on(Source::Gunfire, true);
        let now = crate::impulse::now_ms();
        applied();
        heard(
            true,
            Trigger::Weapon {
                start: 2,
                end: 3,
                strength: 2,
            },
        );
        grip(0.75, 0.75);
        let out = kick(now, false, 0.0, 1.0);
        assert!(out.right >= 0.75);
        reset();
    }
}
