//! The reports of a Steam Controller of 2026 ("Triton") for sound in its actuators, as iczero/steam-controller-stuff (MIT) and SDL's driver (zlib)
//! describe them, and what SMT saw on theirs.
//!
//! - `0x86` sets a stream: `[0x86, op, target, mode]`; op 2 begins and 1 ends it, target 2 is both grips, modes 8 to 11 are G.711's mu-law at 8, 4, 2
//!   and 1 kHz.
//! - `0x88` has 31 samples for each grip: `[0x88, 31, left.., right..]`.
//! - `0x44` is the pad's word on a stream: `[0x44, actuator, flags]`; 0 and 1 are the grips, 3 and 4 the touchpads.

pub const REPORT_LEN: usize = 64;
pub const SAMPLES: usize = 31;
pub const CONFIGURE: u8 = 0x86;
pub const PCM: u8 = 0x88;
pub const STATUS: u8 = 0x44;
/// `0x86` target: both internal (grip) actuators.
pub const TARGET_GRIPS: u8 = 2;

pub const FLAG_OVERRUN: u8 = 0x01;
pub const FLAG_STOPPED: u8 = 0x02;
pub const FLAG_NEEDS_MORE: u8 = 0x04;
pub const FLAG_ENOUGH: u8 = 0x08;
pub const FLAG_REJECTED_INVALID: u8 = 0x10;
pub const FLAG_ACCEPTED: u8 = 0x20;
pub const FLAG_ALREADY_ACTIVE: u8 = 0x40;

pub type Report = [u8; REPORT_LEN];

pub fn mulaw_mode(rate: u32) -> Option<u8> {
    match rate {
        8000 => Some(8),
        4000 => Some(9),
        2000 => Some(10),
        1000 => Some(11),
        _ => None,
    }
}

pub fn start(rate: u32) -> Report {
    let mut r = [0; REPORT_LEN];
    r[..4].copy_from_slice(&[CONFIGURE, 2, TARGET_GRIPS, mulaw_mode(rate).unwrap_or(9)]);
    r
}

pub fn stop() -> Report {
    let mut r = [0; REPORT_LEN];
    r[..4].copy_from_slice(&[CONFIGURE, 1, TARGET_GRIPS, 0]);
    r
}

pub fn pcm(left: &[u8; SAMPLES], right: &[u8; SAMPLES]) -> Report {
    let mut r = [0; REPORT_LEN];
    r[0] = PCM;
    r[1] = SAMPLES as u8;
    r[2..2 + SAMPLES].copy_from_slice(left);
    r[2 + SAMPLES..].copy_from_slice(right);
    r
}

/// `0x83` LFO tone: `[0x83, side, gain_db, freq u16, duration_ms u16,
/// lfo_freq u16, lfo_depth]` (SDL's `MsgHapticLfoTone`, little-endian). Its
/// sides, per iczero's dissector of Steam's own traffic: 0 left trackpad,
/// 1 right trackpad, 2 both (3, 4, 5 the grips).
pub const LFO_TONE: u8 = 0x83;
/// `0x82` haptic command: `[0x82, side, command, gain_db]`; command 0 stops
/// every effect on that side.
pub const HAPTIC_COMMAND: u8 = 0x82;
pub const SIDE_LEFT_TRACKPAD: u8 = 0;
pub const SIDE_RIGHT_TRACKPAD: u8 = 1;
/// The firmware clamps tone gains to this range (iczero's notes).
pub const TONE_GAIN_MIN_DB: i8 = -23;
pub const TONE_GAIN_MAX_DB: i8 = 24;

/// A steady tone (no LFO) on one actuator, for `duration_ms`.
pub fn lfo_tone(side: u8, gain_db: i8, hz: u16, duration_ms: u16) -> Report {
    let mut r = [0; REPORT_LEN];
    r[0] = LFO_TONE;
    r[1] = side;
    r[2] = gain_db.clamp(TONE_GAIN_MIN_DB, TONE_GAIN_MAX_DB) as u8;
    r[3..5].copy_from_slice(&hz.to_le_bytes());
    r[5..7].copy_from_slice(&duration_ms.to_le_bytes());
    r
}

/// Stops every effect on one actuator.
pub fn haptic_stop(side: u8) -> Report {
    let mut r = [0; REPORT_LEN];
    r[..4].copy_from_slice(&[HAPTIC_COMMAND, side, 0, 0]);
    r
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Status {
    pub actuator: u8,
    pub flags: u8,
}

impl Status {
    pub fn parse(bytes: &[u8]) -> Option<Self> {
        (bytes.len() >= 3 && bytes[0] == STATUS && matches!(bytes[1], 0 | 1 | 3 | 4))
            .then(|| Self { actuator: bytes[1], flags: bytes[2] })
    }

    pub fn is_grip(&self) -> bool {
        self.actuator <= 1
    }

    pub fn describe(&self) -> String {
        let name = match self.actuator {
            0 => "left grip",
            1 => "right grip",
            3 => "left trackpad",
            4 => "right trackpad",
            _ => "?",
        };
        let mut bits = Vec::new();
        for (bit, what) in [
            (FLAG_OVERRUN, "overrun"),
            (FLAG_STOPPED, "stopped/underrun"),
            (FLAG_NEEDS_MORE, "needs-more"),
            (FLAG_ENOUGH, "has-enough"),
            (FLAG_REJECTED_INVALID, "rejected-invalid"),
            (FLAG_ACCEPTED, "accepted"),
            (FLAG_ALREADY_ACTIVE, "already-active"),
            (0x80, "bit7"),
        ] {
            if self.flags & bit != 0 {
                bits.push(what);
            }
        }
        format!("{name}: 0x{:02x} [{}]", self.flags, bits.join(","))
    }
}

/// G.711 mu-law of a 16-bit sample.
pub fn mulaw(sample: i16) -> u8 {
    const BIAS: i32 = 0x84;
    const CLIP: i32 = 32635;
    let mut x = sample as i32;
    let sign = if x < 0 {
        x = -x;
        0x80
    } else {
        0
    };
    x = x.min(CLIP) + BIAS;
    let exponent = (31 - (x as u32).leading_zeros()) as i32 - 7;
    let mantissa = (x >> (exponent + 3)) & 0x0f;
    !(sign | (exponent << 4) | mantissa) as u8
}

/// The inverse.
#[cfg(test)]
pub fn mulaw_decode(byte: u8) -> i16 {
    let u = !byte;
    let exponent = (u >> 4) & 7;
    let mantissa = (u & 0x0f) as i32;
    let x = (((mantissa << 3) + 0x84) << exponent) - 0x84;
    if u & 0x80 != 0 {
        -x as i16
    } else {
        x as i16
    }
}

pub const MULAW_SILENCE: u8 = 0xff;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands() {
        assert_eq!(&start(4000)[..4], &[0x86, 2, 2, 9]);
        assert_eq!(&start(8000)[..4], &[0x86, 2, 2, 8]);
        assert_eq!(&stop()[..4], &[0x86, 1, 2, 0]);
        assert!(start(4000)[4..].iter().all(|&b| b == 0));
    }

    #[test]
    fn pcm_layout() {
        let r = pcm(&[1; 31], &[2; 31]);
        assert_eq!(r[0], 0x88);
        assert_eq!(r[1], 31);
        assert!(r[2..33].iter().all(|&b| b == 1));
        assert!(r[33..64].iter().all(|&b| b == 2));
    }

    #[test]
    fn trackpad_tone_and_stop_layout() {
        let r = lfo_tone(SIDE_RIGHT_TRACKPAD, -6, 150, 250);
        assert_eq!(&r[..10], &[0x83, 1, 0xfa, 150, 0, 250, 0, 0, 0, 0]);
        assert!(r[10..].iter().all(|&b| b == 0));
        assert_eq!(lfo_tone(0, 100, 150, 1)[2], 24);
        assert_eq!(lfo_tone(0, -100, 150, 1)[2] as i8, -23);
        assert_eq!(&haptic_stop(SIDE_LEFT_TRACKPAD)[..4], &[0x82, 0, 0, 0]);
    }

    #[test]
    fn status_parse() {
        assert_eq!(Status::parse(&[0x44, 1, 0x20, 9]), Some(Status { actuator: 1, flags: 0x20 }));
        assert_eq!(Status::parse(&[0x44, 2, 0x20]), None);
        assert_eq!(Status::parse(&[0x45, 0, 0x20]), None);
        assert_eq!(Status::parse(&[0x44, 0]), None);
        assert!(Status { actuator: 3, flags: 0x50 }.describe().contains("rejected-invalid,already-active"));
    }

    #[test]
    fn mulaw_matches_g711_endpoints_and_round_trips() {
        assert_eq!(mulaw(0), 0xff);
        assert_eq!(mulaw(i16::MAX), 0x80);
        assert_eq!(mulaw(i16::MIN), 0x00);
        assert_eq!(mulaw(-1), 0x7f);
        for s in (-32768i32..=32767).step_by(7) {
            let s = s as i16;
            let back = mulaw_decode(mulaw(s)) as i32;
            let err = (back - s as i32).abs();
            // Half a quantization step of the segment, which doubles per segment.
            let seg = (31 - ((s as i32).abs().min(32635) as u32 + 0x84).leading_zeros()) as i32 - 7;
            assert!(err <= (8 << seg), "{s} -> {back}");
        }
    }
}
