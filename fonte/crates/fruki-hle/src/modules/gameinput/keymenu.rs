//! the base's MAP KEY SPEED (F1 > Controls, `FRUKI_MOTOR_KEY_STICK_MENU`, live):
//! while a menu, the world map, the pause screen or a dialog is up
//! (`crate::mousehook::is_menu_or_paused`), the sticks that KEYS push (WASD,
//! the look keys) are multiplied by a factor, so a selection or the map's
//! cursor moves slower; on foot they stay full. 0.1 to 1, 0.5 by default
//! (1 is the full push, as the title has it). Triggers, buttons, the mouse
//! and real pads are not touched.

use std::sync::atomic::{AtomicU32, Ordering};

use super::PadState;

/// The factor when the switch is unset or not a number: half a push, which
/// one player found right for the map and menus with keys (1.0 moved the
/// selection too fast to stop on a point).
pub(super) const DEFAULT: f32 = 0.5;

/// The factor's bits; 0: not read from the environment yet.
static FACTOR_BITS: AtomicU32 = AtomicU32::new(0);

/// A value of `FRUKI_MOTOR_KEY_STICK_MENU` (or of the F1 row) as a factor:
/// [`DEFAULT`] when unset, empty or not a finite number, else clamped to
/// 0.1..=1.
pub(super) fn parse(value: Option<&str>) -> f32 {
    value
        .and_then(|s| s.trim().parse::<f32>().ok())
        .filter(|f| f.is_finite())
        .map_or(DEFAULT, |f| f.clamp(0.1, 1.0))
}

/// The factor now: the F1 row's last value, else the environment's.
pub(super) fn factor() -> f32 {
    match FACTOR_BITS.load(Ordering::Relaxed) {
        0 => {
            let f = parse(std::env::var("FRUKI_MOTOR_KEY_STICK_MENU").ok().as_deref());
            FACTOR_BITS.store(f.to_bits(), Ordering::Relaxed);
            f
        }
        bits => f32::from_bits(bits),
    }
}

/// Sets the factor from the F1 row's value (empty: the default), at once.
pub fn set_key_stick_menu(value: &str) {
    FACTOR_BITS.store(parse(Some(value)).to_bits(), Ordering::Relaxed);
}

/// What keys' sticks are multiplied by now: the factor in a menu, 1 in play.
/// The title's flags are read only when the factor would change something.
pub(super) fn now() -> f32 {
    let f = factor();
    if f >= 1.0 || !crate::mousehook::is_menu_or_paused() { 1.0 } else { f }
}

/// `pad` with its left stick, and its right one when `right` (the keys push
/// it too), multiplied by `factor`.
pub(super) fn scale(mut pad: PadState, factor: f32, right: bool) -> PadState {
    if factor >= 1.0 {
        return pad;
    }
    let f = if factor.is_finite() { factor.clamp(0.1, 1.0) } else { 1.0 };
    pad.left_x *= f;
    pad.left_y *= f;
    if right {
        pad.right_x *= f;
        pad.right_y *= f;
    }
    pad
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The factor is one for the process: the tests that set it take turns.
    static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[test]
    fn parse_defaults_to_half_and_clamps() {
        assert_eq!(parse(None), 0.5);
        assert_eq!(parse(Some("")), 0.5);
        assert_eq!(parse(Some("fast")), 0.5);
        assert_eq!(parse(Some("NaN")), 0.5);
        assert_eq!(parse(Some("inf")), 0.5);
        assert_eq!(parse(Some("0.25")), 0.25);
        assert_eq!(parse(Some(" 0.75 ")), 0.75);
        assert_eq!(parse(Some("0")), 0.1);
        assert_eq!(parse(Some("3")), 1.0);
    }

    #[test]
    fn scale_touches_sticks_only_and_the_right_one_when_asked() {
        let pad = PadState {
            buttons: 0x10,
            left_trigger: 1.0,
            right_trigger: 1.0,
            left_x: 1.0,
            left_y: -1.0,
            right_x: 1.0,
            right_y: 1.0,
        };
        let s = scale(pad, 0.5, false);
        assert_eq!((s.left_x, s.left_y, s.right_x, s.right_y), (0.5, -0.5, 1.0, 1.0));
        assert_eq!((s.buttons, s.left_trigger, s.right_trigger), (0x10, 1.0, 1.0));
        let s = scale(pad, 0.25, true);
        assert_eq!((s.right_x, s.right_y), (0.25, 0.25));
        assert_eq!(scale(pad, 1.0, true), pad);
    }

    #[test]
    fn live_value_wins_and_a_bad_one_is_the_default() {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        set_key_stick_menu("0.4");
        assert_eq!(factor(), 0.4);
        set_key_stick_menu("");
        assert_eq!(factor(), DEFAULT);
    }

    /// The F1 row is set on the menu's thread while the poll thread reads the
    /// factor: every read is one of the values set, never a torn one.
    #[test]
    fn set_and_read_from_two_threads() {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        let writer = std::thread::spawn(|| {
            for i in 0..2000 {
                set_key_stick_menu(if i % 2 == 0 { "0.25" } else { "0.75" });
            }
        });
        for _ in 0..2000 {
            let f = factor();
            assert!([0.25, 0.75, 0.4, DEFAULT].contains(&f), "{f}");
        }
        writer.join().unwrap();
    }
}
