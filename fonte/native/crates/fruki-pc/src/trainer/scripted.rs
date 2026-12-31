//! The trainer's switches and held values by their names in `trainer.ini`, for a scene's `trainer NAME VALUE` ([`crate::scene`]). Actions that happen
//! once are left out, and so are values that change by themselves (the weather's cycle) or cannot be put back (the time of day; a scene has `clock`).

use std::sync::atomic::Ordering;

use super::{ACTIONS, RAIN_STRENGTH, SEA_LEVELS, SEA_NORMAL, SEA_PICK, SEAS, WAVES_PICK, WEATHER_NAMES, WEATHER_PICK, WEATHER_STEPS, WIND_PICK, WINDS};

/// An option and what it is set to: a switch's 0 or 1, else the place in its row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Set {
    option: usize,
    to: usize,
}

impl Set {
    /// `on`, `off`; a weather's name in F1 in small letters with `_`; metres a second, percent, Beaufort, metres; `own` for the title's own.
    pub(crate) fn from(name: &str, value: &str) -> Result<Self, String> {
        let option = super::action_index(name).ok_or_else(|| format!("the trainer has no option `{name}`"))?;
        let own = value.eq_ignore_ascii_case("own");
        let number = value.parse::<f32>().ok();
        let of = |levels: Vec<f32>| number.and_then(|n| levels.iter().position(|&level| level == n));
        let (to, want) = match ACTIONS[option].key {
            _ if ACTIONS[option].toggle => (["off", "on"].iter().position(|w| value.eq_ignore_ascii_case(w)), "on or off".to_owned()),
            "weather" => {
                let names = || (1..WEATHER_STEPS).map(|i| WEATHER_NAMES[i].to_lowercase().replace(' ', "_"));
                let to = if own { Some(0) } else { names().position(|name| value.eq_ignore_ascii_case(&name)).map(|at| at + 1) };
                (to, format!("own, {}", names().collect::<Vec<_>>().join(", ")))
            }
            "weather_rain" => (if own { Some(0) } else { of((1..=10).map(|s| s as f32 * 10.0).collect()).map(|at| at + 1) }, "own or 10, 20 to 100 (percent)".to_owned()),
            "wind" => (if own { Some(0) } else { of(WINDS[1..].to_vec()).map(|at| at + 1) }, "own or 2.5, 5 to 25 (m/s, at least)".to_owned()),
            "waves" => (if own { Some(0) } else { of((0..SEAS.len()).map(|b| b as f32).collect()).map(|at| at + 1) }, "own or 0 to 12 (Beaufort)".to_owned()),
            "sea_level" => (if own { Some(SEA_NORMAL) } else { of(SEA_LEVELS.to_vec()) }, "own, -100, -95 to 0, or 0.5 to 2 (metres)".to_owned()),
            key => return Err(format!("`{key}` is neither a switch nor a value the trainer holds")),
        };
        to.map(|to| Self { option, to }).ok_or_else(|| format!("{}: `{value}`: want {want}", ACTIONS[option].key))
    }

    pub(crate) fn key(self) -> &'static str {
        ACTIONS[self.option].key
    }

    /// What this option is set to now.
    pub(crate) fn now(self) -> Self {
        let to = match self.key() {
            "weather" => Some(WEATHER_PICK.load(Ordering::Relaxed)).filter(|&pick| pick < WEATHER_STEPS).unwrap_or_else(super::weather),
            "weather_rain" => RAIN_STRENGTH.load(Ordering::Relaxed),
            "wind" => WIND_PICK.load(Ordering::Relaxed),
            "waves" => WAVES_PICK.load(Ordering::Relaxed),
            "sea_level" => SEA_PICK.load(Ordering::Relaxed),
            _ => usize::from(super::is_on(self.option)),
        };
        Self { to, ..self }
    }

    /// Asks for it: the trainer does it at its next turn, and holds it.
    pub(crate) fn put(self) {
        match self.key() {
            "weather" => WEATHER_PICK.store(self.to, Ordering::Relaxed),
            "weather_rain" => RAIN_STRENGTH.store(self.to, Ordering::Relaxed),
            "wind" => WIND_PICK.store(self.to, Ordering::Relaxed),
            "waves" => WAVES_PICK.store(self.to, Ordering::Relaxed),
            "sea_level" => SEA_PICK.store(self.to, Ordering::Relaxed),
            _ => super::set_on(self.option, self.to == 1),
        }
    }
}

/// The trainer does what it is asked.
pub(crate) fn works() -> Result<(), String> {
    match (super::ready(), super::locked()) {
        (false, _) => Err("the trainer is off: the script update is not hooked, or the player function is not where it should be".into()),
        (_, true) => Err("the trainer is locked (dont_tempt_me in trainer.ini)".into()),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_scene_sets_switches_and_held_values_by_name_and_nothing_else() {
        let to = |name: &str, value: &str| Set::from(name, value).map(|set| set.to);
        assert_eq!((to("no_traffic", "on"), to("No_Traffic", "OFF")), (Ok(1), Ok(0)));
        assert_eq!((to("weather", "own"), to("weather", "sunny"), to("weather", "heavy_rain")), (Ok(0), Ok(1), Ok(9)));
        assert_eq!((to("weather_rain", "own"), to("weather_rain", "10"), to("weather_rain", "100")), (Ok(0), Ok(1), Ok(10)));
        assert_eq!((to("wind", "own"), to("wind", "2.5"), to("wind", "25")), (Ok(0), Ok(1), Ok(10)));
        assert_eq!((to("waves", "own"), to("waves", "0"), to("waves", "12")), (Ok(0), Ok(1), Ok(13)));
        assert_eq!((to("sea_level", "own"), to("sea_level", "-100"), to("sea_level", "2")), (Ok(SEA_NORMAL), Ok(0), Ok(24)));
        for (name, value) in [("no_cars", "on"), ("no_traffic", "1"), ("weather", "rainy"), ("weather_rain", "15"), ("wind", "3"), ("waves", "13"), ("sea_level", "3")] {
            assert!(Set::from(name, value).is_err(), "{name} {value}");
        }
        // Money, a teleport, a cycle, rows of switches and what happens once.
        for key in ["add_cash", "waypoint", "weather_cycle", "time_of_day", "proofs", "all_off", "nuke_waypoint", "jason_profile"] {
            assert!(Set::from(key, "on").is_err(), "{key}");
        }
    }

    #[test]
    fn a_value_put_back_is_what_it_was() {
        // (Two that no other test touches.)
        for (name, value) in [("night_vision", "on"), ("waves", "7")] {
            let set = Set::from(name, value).unwrap();
            let before = set.now();
            assert_ne!(before, set);
            set.put();
            assert_eq!(set.now(), set);
            before.put();
            assert_eq!(set.now(), before);
        }
    }
}
