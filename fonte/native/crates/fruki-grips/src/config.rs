//! What the grips play, and how the stream is kept.

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Config {
    /// The stream's samples in a second ([`crate::protocol::mulaw_mode`]).
    pub rate: u32,
    /// Times the engine's haptics.
    pub gain: f32,
    /// Above this an actuator only hums.
    pub lowpass_hz: f32,
    /// A motor at full speed, of all an actuator can do.
    pub rumble: f32,
    /// The tones of the large motor (left grip) and the small one (right grip).
    pub rumble_hz: [f32; 2],
    /// What is kept in hand of the engine's sound where the least of it is left, just behind a packet. The delay is this and 10 to 15 ms.
    pub margin_ms: f64,
    /// The stream ends after so long without haptics: the pad's battery, and SDL's rumble works again.
    pub hangover_ms: f64,
    /// The least that counts as haptics.
    pub least: f32,
}

/// As SMT set it by the feel of a DualSense beside it. The gain is 8 dB.
pub(crate) const USUAL: Config = Config {
    rate: 4000,
    gain: 2.511_886_4,
    lowpass_hz: 1300.0,
    rumble: 0.5,
    rumble_hz: [60.0, 160.0],
    margin_ms: 4.0,
    hangover_ms: 250.0,
    least: 1.0 / 32767.0,
};

/// [`USUAL`], but what is above `hz` (`FRUKI_MOTOR_GRIPS_LOWPASS_HZ`, 60 to 1300) is taken away: the actuators make tones that can be heard. The motors' own
/// tones stay as they are.
pub(crate) fn asked(hz: Option<&str>) -> Config {
    let Some(text) = hz.map(str::trim).filter(|text| !text.is_empty()) else { return USUAL };
    match text.parse::<f32>() {
        Ok(hz) if hz.is_finite() => Config { lowpass_hz: hz.clamp(60.0, USUAL.lowpass_hz), ..USUAL },
        _ => {
            tracing::warn!("FRUKI_MOTOR_GRIPS_LOWPASS_HZ is a number from 60 to 1300, not `{text}`");
            USUAL
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_too_high_to_feel_may_be_taken_away() {
        let hz = |text| asked(text).lowpass_hz;
        assert_eq!([None, Some(""), Some("much"), Some("NaN")].map(asked), [USUAL; 4]);
        assert_eq!([Some("150"), Some(" 180.5 "), Some("5"), Some("9000")].map(hz), [150.0, 180.5, 60.0, 1300.0]);
        assert_eq!(Config { lowpass_hz: USUAL.lowpass_hz, ..asked(Some("150")) }, USUAL);
    }
}
