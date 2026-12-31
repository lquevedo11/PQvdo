//! The gas from a key: a key is all or nothing, so a car starts with spinning wheels. With `[mouse] gas_rise_ms` it rises to full gas in that time.
//!
//! Let go, there is no gas at once. How far it had come falls as fast as it rose, so a key pressed again soon goes on from there: with short lifts a
//! speed is held. (A player's wish; other ports have a setting for the same.)

/// The first of it: a car takes less for nothing.
const FIRST: f32 = 0.15;
/// A longer pause between two frames counts as this one.
const STEP: u64 = 100;

#[derive(Clone, Copy, Debug, Default)]
pub struct Gas {
    /// How far it has come, 0 to 1.
    come: f32,
    last: Option<u64>,
}

impl Gas {
    pub const NONE: Gas = Gas { come: 0.0, last: None };

    /// How much of full gas there is at `now` (milliseconds) if the key is `held`. `rise`: milliseconds until all of it; 0: at once.
    pub fn step(&mut self, now: u64, held: bool, rise: u16) -> f32 {
        if rise == 0 {
            *self = Gas::NONE;
            return if held { 1.0 } else { 0.0 };
        }
        let by = self.last.replace(now).map_or(0, |last| now.saturating_sub(last).min(STEP)) as f32 / f32::from(rise);
        self.come = (if held { self.come + by } else { self.come - by }).clamp(0.0, 1.0);
        if held { FIRST + (1.0 - FIRST) * self.come } else { 0.0 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn without_a_time_a_key_is_all_or_nothing() {
        let mut gas = Gas::default();
        assert_eq!([(0, true), (5, true), (10, false), (15, true)].map(|(now, held)| gas.step(now, held, 0)), [1.0, 1.0, 0.0, 1.0]);
    }

    #[test]
    fn it_rises_in_its_time_and_a_short_lift_goes_on_from_there() {
        let mut gas = Gas::default();
        let mut at = |now, held| (gas.step(now, held, 500) * 1000.0).round();
        assert_eq!(at(1000, true), 150.0);
        let risen: [f32; 5] = [1100, 1200, 1300, 1400, 1500].map(|now| at(now, true));
        assert!(risen.is_sorted() && risen[4] == 1000.0, "{risen:?}");
        assert_eq!(at(1600, true), 1000.0);
        // Nothing while it is let go; then four fifths of the way.
        assert_eq!(at(1700, false), 0.0);
        assert_eq!(at(1700, true), 830.0);
        for now in (1800..=2300).step_by(100) {
            assert_eq!(at(now, false), 0.0);
        }
        assert_eq!(at(2300, true), 150.0);
    }

    #[test]
    fn a_long_pause_is_no_full_gas() {
        let mut gas = Gas::default();
        gas.step(0, true, 1000);
        assert!(gas.step(60_000, true, 1000) < 0.3);
    }
}
