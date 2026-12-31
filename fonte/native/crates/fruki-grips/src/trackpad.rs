//! A trigger's vibration as a tone of the touchpad on its side.
use crate::protocol::{self, Report};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TriggerVibration {
    /// In Hz.
    pub frequency: u8,
    /// 1 to 8, as an adaptive trigger's.
    pub amplitude: u8,
}

const SIDES: [u8; 2] = [protocol::SIDE_LEFT_TRACKPAD, protocol::SIDE_RIGHT_TRACKPAD];
const DURATION_MS: u16 = 120;
const REFRESH_MS: f64 = 80.0;
const CHANGE_MS: f64 = 24.0;

#[derive(Default)]
pub(crate) struct Trackpads {
    playing: [Option<(TriggerVibration, f64)>; 2],
    pub tones: u64,
    pub stops: u64,
}

impl Trackpads {
    pub fn tick(&mut self, now: f64, effects: [Option<TriggerVibration>; 2], mut send: impl FnMut(&Report) -> bool) {
        for ((playing, effect), side) in self.playing.iter_mut().zip(effects).zip(SIDES) {
            if let Some(effect) = effect {
                if let Some((previous, at)) = *playing {
                    let interval = if previous == effect { REFRESH_MS } else { CHANGE_MS };
                    if now - at < interval {
                        continue;
                    }
                }
                let gain = (6.0 + 20.0 * (f64::from(effect.amplitude) / 8.0).log10()).round() as i8;
                if send(&protocol::lfo_tone(side, gain, u16::from(effect.frequency), DURATION_MS)) {
                    *playing = Some((effect, now));
                    self.tones += 1;
                }
            } else if playing.is_some() && send(&protocol::haptic_stop(side)) {
                *playing = None;
                self.stops += 1;
            }
        }
    }

    pub fn reset(&mut self) {
        self.playing = [None; 2];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sides_start_independently_and_retry_unwritten_stops() {
        let mut pads = Trackpads::default();
        let left = Some(TriggerVibration { frequency: 37, amplitude: 2 });
        let right = Some(TriggerVibration { frequency: 69, amplitude: 8 });
        let mut reports = Vec::new();
        pads.tick(0.0, [None, right], |report| { reports.push(*report); true });
        pads.tick(8.0, [left, right], |report| { reports.push(*report); true });
        pads.tick(9.0, [None, right], |_| false);
        pads.tick(10.0, [None, right], |report| { reports.push(*report); true });
        assert_eq!(reports, [
            protocol::lfo_tone(protocol::SIDE_RIGHT_TRACKPAD, 6, 69, DURATION_MS),
            protocol::lfo_tone(protocol::SIDE_LEFT_TRACKPAD, -6, 37, DURATION_MS),
            protocol::haptic_stop(protocol::SIDE_LEFT_TRACKPAD),
        ]);
    }
}
