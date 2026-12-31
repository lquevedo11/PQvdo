//! The hour and the weather of a run, held: with `FRUKI_MOTOR_BENCH_CLOCK=12:00` the clock is set again every second (the title's runs on much faster
//! than real time), with `FRUKI_MOTOR_BENCH_WEATHER=am_sunny` the weather is set, frozen, and put back if the title changes it. Two runs then differ by
//! neither. Without them the title keeps its own.
//!
//! It begins a few seconds after the player is in the world, not at the route's first frame, so that the change of light is over when the
//! record of the route starts. The weather is set as the trainer holds its own, without the title's aliases.

use std::sync::{Mutex, OnceLock, TryLockError};
use std::time::{Duration, Instant};

use crate::scripthook::{self, Native};
use crate::trainer;

const PLAYER_PED_ID: Native = Native { rva: 0x450_4480, hash: 0x6471_f11f_f69d_8a77 };
const GET_CLOCK_HOURS: Native = Native { rva: 0x3cd_0e10, hash: 0x3d4e_6e66_37d3_0df7 };
const GET_CLOCK_MINUTES: Native = Native { rva: 0x3cd_0e60, hash: 0x47dc_2440_b1e9_ddce };
const SET_CLOCK_TIME: Native = Native { rva: 0x3cd_69a0, hash: 0x04d2_1127_c5ad_3a60 };
const SET_WEATHER_TYPE: Native = Native { rva: 0x3e9_20d0, hash: 0x01f6_a4a5_a6e8_b0e5 };
const SET_WEATHER_TYPE_FROZEN: Native = Native { rva: 0x3e9_1fc0, hash: 0x247e_eb50_28b5_3208 };
const WEATHER_NOW: Native = Native { rva: 0x3e8_6810, hash: 0x09d5_557c_aefd_e2c9 };

const NATIVES: [Native; 7] =
    [PLAYER_PED_ID, GET_CLOCK_HOURS, GET_CLOCK_MINUTES, SET_CLOCK_TIME, SET_WEATHER_TYPE, SET_WEATHER_TYPE_FROZEN, WEATHER_NOW];

/// The player has been in the world for so long before anything is set.
const SETTLES: Duration = Duration::from_secs(5);
const AGAIN: Duration = Duration::from_secs(1);

/// What a run asked for.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Wanted {
    clock: Option<(u32, u32)>,
    /// By the number of its name.
    weather: Option<u32>,
}

impl Wanted {
    fn from(clock: Option<&str>, weather: Option<&str>) -> Result<Self, String> {
        let given = |s: Option<&str>| s.map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned);
        let clock = given(clock).map(|s| time(&s).ok_or(format!("FRUKI_MOTOR_BENCH_CLOCK `{s}` is not a time from 0:00 to 23:59"))).transpose()?;
        let weather = given(weather)
            .map(|s| match s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
                true => Ok(trainer::joaat(&s)),
                false => Err(format!("FRUKI_MOTOR_BENCH_WEATHER `{s}` is not a weather's name")),
            })
            .transpose()?;
        Ok(Self { clock, weather })
    }
}

fn time(s: &str) -> Option<(u32, u32)> {
    let (h, m) = s.split_once(':')?;
    let (h, m) = (h.parse().ok()?, m.parse().ok()?);
    (h < 24 && m < 60).then_some((h, m))
}

/// What is asked of the title.
trait Title {
    fn player_is_there(&self) -> bool;
    fn clock(&self) -> (u32, u32);
    fn set_clock(&self, h: u32, m: u32);
    fn weather(&self) -> u32;
    /// `at_once`: as a cut does, rain included.
    fn set_weather(&self, name: u32, at_once: bool);
}

#[derive(Default)]
struct Held {
    there_since: Option<Instant>,
    last: Option<Instant>,
    /// What the title called its weather once ours was set.
    seen: Option<u32>,
    clock_told: bool,
    /// How often the title changed the weather.
    changes: u32,
}

impl Held {
    /// After an update of the scripts, in the world.
    fn turn(&mut self, wanted: Wanted, title: &impl Title, now: Instant) {
        if self.last.is_some_and(|at| now.duration_since(at) < AGAIN) {
            return;
        }
        if !title.player_is_there() {
            // (Another save is being loaded: from the beginning, at once again.)
            *self = Self { changes: self.changes, ..Self::default() };
            return;
        }
        if now.duration_since(*self.there_since.get_or_insert(now)) < SETTLES {
            return;
        }
        let first = self.last.replace(now).is_none();
        if let Some((h, m)) = wanted.clock {
            let (was_h, was_m) = title.clock();
            title.set_clock(h, m);
            if first {
                tracing::info!("bench: the clock is held at {h}:{m:02} (it was {was_h}:{was_m:02})");
            } else if !self.clock_told {
                self.clock_told = true;
                tracing::info!("bench: a second later the clock was at {was_h}:{was_m:02}; it is set again every second");
            }
        }
        if let Some(name) = wanted.weather {
            let is = title.weather();
            if self.seen != Some(is) {
                title.set_weather(name, first);
                let now = title.weather();
                self.seen = Some(now);
                if first {
                    tracing::info!("bench: the weather is held at {name:#010x} (it was {is:#010x}; the title now says {now:#010x})");
                } else {
                    self.changes += 1;
                    if self.changes <= 10 {
                        tracing::warn!("bench: the title had changed the weather to {is:#010x}; it was put back");
                    }
                }
            }
        }
    }
}

/// The title's own script functions.
struct Script;

impl Script {
    fn call(native: Native, args: &[u64]) -> [u64; 4] {
        // SAFETY: only from `turn`, on the script thread after its update; the functions were checked in `install`.
        unsafe { scripthook::call(native, args) }
    }
}

impl Title for Script {
    fn player_is_there(&self) -> bool {
        Self::call(PLAYER_PED_ID, &[])[..2] != [0, 0]
    }
    fn clock(&self) -> (u32, u32) {
        (Self::call(GET_CLOCK_HOURS, &[])[0] as u32, Self::call(GET_CLOCK_MINUTES, &[])[0] as u32)
    }
    fn set_clock(&self, h: u32, m: u32) {
        Self::call(SET_CLOCK_TIME, &[u64::from(h), u64::from(m), 0, 0]);
    }
    fn weather(&self) -> u32 {
        Self::call(WEATHER_NOW, &[])[0] as u32
    }
    fn set_weather(&self, name: u32, at_once: bool) {
        trainer::without_weather_aliases(|| {
            Self::call(SET_WEATHER_TYPE, &[u64::from(name), 1, 1, 0, 0, u64::from(at_once), 1]);
        });
        Self::call(SET_WEATHER_TYPE_FROZEN, &[1]);
    }
}

static WANTED: OnceLock<Wanted> = OnceLock::new();
static HELD: Mutex<Option<Held>> = Mutex::new(None);

/// After [`scripthook::install`].
pub(super) fn install() {
    let var = |name| std::env::var(name).ok();
    let wanted = match Wanted::from(var("FRUKI_MOTOR_BENCH_CLOCK").as_deref(), var("FRUKI_MOTOR_BENCH_WEATHER").as_deref()) {
        Ok(wanted) => wanted,
        Err(why) => return tracing::error!("bench: neither hour nor weather is held: {why}"),
    };
    if wanted == Wanted::default() {
        return;
    }
    if !scripthook::check(&NATIVES) {
        return tracing::error!("bench: neither hour nor weather is held: the script update is not hooked or a script function is not where it should be");
    }
    if WANTED.set(wanted).is_ok() {
        scripthook::each_update(turn);
        tracing::info!("bench: hour and weather will be held once the player is in the world");
    }
}

fn turn() {
    let Some(&wanted) = WANTED.get().filter(|_| crate::render::frames::world_drawn()) else { return };
    // (Several workers run updates: one of them is enough.)
    let mut held = match HELD.try_lock() {
        Ok(held) => held,
        Err(TryLockError::Poisoned(held)) => held.into_inner(),
        Err(TryLockError::WouldBlock) => return,
    };
    held.get_or_insert_with(Held::default).turn(wanted, &Script, Instant::now());
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};

    use super::*;

    #[derive(Default)]
    struct Fake {
        away: Cell<bool>,
        clock: Cell<(u32, u32)>,
        weather: Cell<u32>,
        did: RefCell<Vec<String>>,
    }

    impl Title for Fake {
        fn player_is_there(&self) -> bool {
            !self.away.get()
        }
        fn clock(&self) -> (u32, u32) {
            self.clock.get()
        }
        fn set_clock(&self, h: u32, m: u32) {
            self.clock.set((h, m));
            self.did.borrow_mut().push(format!("clock {h}:{m}"));
        }
        fn weather(&self) -> u32 {
            self.weather.get()
        }
        fn set_weather(&self, name: u32, at_once: bool) {
            self.weather.set(name);
            self.did.borrow_mut().push(format!("weather {name}{}", if at_once { " at once" } else { "" }));
        }
    }

    const NOON: Wanted = Wanted { clock: Some((12, 0)), weather: Some(7) };

    #[test]
    fn hour_and_weather_are_held_from_when_the_world_has_settled() {
        let (title, mut held, start) = (Fake::default(), Held::default(), Instant::now());
        let mut at = |ms: u64, title: &Fake| {
            held.turn(NOON, title, start + Duration::from_millis(ms));
            title.did.take()
        };
        assert!(at(0, &title).is_empty());
        assert!(at(4_900, &title).is_empty());
        assert_eq!(at(5_000, &title), ["clock 12:0", "weather 7 at once"]);
        // Several updates in a frame: once a second is enough.
        assert!(at(5_010, &title).is_empty());
        // The clock ran on, the weather stayed.
        title.clock.set((12, 1));
        assert_eq!(at(6_000, &title), ["clock 12:0"]);
        // The title changes the weather, twice.
        title.weather.set(3);
        assert_eq!(at(7_000, &title), ["clock 12:0", "weather 7"]);
        title.weather.set(4);
        assert!(at(7_500, &title).is_empty());
        assert_eq!(at(8_000, &title), ["clock 12:0", "weather 7"]);
        // Another save is loaded: from the beginning.
        title.away.set(true);
        assert!(at(9_000, &title).is_empty());
        title.away.set(false);
        assert!(at(10_000, &title).is_empty());
        assert_eq!(at(15_000, &title), ["clock 12:0", "weather 7 at once"]);
    }

    #[test]
    fn a_title_that_names_the_weather_otherwise_is_not_asked_again_and_again() {
        struct Other(Cell<u32>, Cell<u32>);
        impl Title for Other {
            fn player_is_there(&self) -> bool {
                true
            }
            fn clock(&self) -> (u32, u32) {
                (0, 0)
            }
            fn set_clock(&self, _: u32, _: u32) {
                panic!("nobody asked for an hour");
            }
            fn weather(&self) -> u32 {
                self.0.get()
            }
            fn set_weather(&self, _: u32, _: bool) {
                self.0.set(99);
                self.1.set(self.1.get() + 1);
            }
        }
        let (title, mut held, start) = (Other(Cell::new(1), Cell::new(0)), Held::default(), Instant::now());
        for s in 0..60 {
            held.turn(Wanted { clock: None, ..NOON }, &title, start + Duration::from_secs(s));
        }
        assert_eq!(title.1.get(), 1);
    }

    #[test]
    fn what_a_run_asks_for_is_read_whole_or_not_at_all() {
        assert_eq!(Wanted::from(None, None), Ok(Wanted::default()));
        assert_eq!(Wanted::from(Some(""), Some(" ")), Ok(Wanted::default()));
        assert_eq!(Wanted::from(Some("12:00"), Some("am_sunny")), Ok(Wanted { clock: Some((12, 0)), weather: Some(0x57f5_3c65) }));
        assert_eq!(Wanted::from(Some("7:05"), None), Ok(Wanted { clock: Some((7, 5)), weather: None }));
        for wrong in ["24:00", "12:60", "12", "noon", "-1:00"] {
            assert!(Wanted::from(Some(wrong), Some("am_sunny")).is_err(), "{wrong}");
        }
        assert!(Wanted::from(None, Some("am sunny")).is_err());
    }
}
