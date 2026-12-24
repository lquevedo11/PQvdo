//! Which rooms of the city's towers are lit at night (`LARP_WINDOW_ROOMS=0`: as the title has them, nearly all of them near by, and others in
//! the distance), and the camera of the far windows' glow. The programs that draw windows ask for these words
//! (`larp_shader::emit::WINDOW_PROGRAMS`). From crsN's Nightlight Fix (GPL-3.0-or-later).
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock, PoisonError};

use crate::title::get;

/// `larp_shader::emit::USER_WINDOW_NIGHT` and `USER_WINDOW_CAMERA` (`larp-pack` compares them).
pub const ROOMS: u32 = 0x113;
pub const CAMERA: u32 = 0x114;
/// The last word of the camera's: whether there is one.
pub(super) const CAMERA_THERE: u32 = CAMERA + 16;

/// So many rooms of a hundred are lit; 127: the title's own.
const SHARE: u32 = 15 << 17;
const TITLE: u32 = 127 << 17;

/// Bits 0 to 16: the night, 17 to 23: the share, 24 to 31: how far the distant windows take part.
static STATE: AtomicU32 = AtomicU32::new(TITLE);
/// The title's clock.
static CLOCK: AtomicUsize = AtomicUsize::new(0);

pub(super) fn state() -> u32 {
    STATE.load(Relaxed)
}

fn asked(value: Option<&str>) -> bool {
    !matches!(value.map(str::trim), Some("0" | "off" | "false" | "no"))
}

/// `clock`: where the title keeps its time of day; nought: this build's is not known.
pub(crate) fn install(clock: usize) {
    let on = clock != 0 && asked(std::env::var("LARP_WINDOW_ROOMS").ok().as_deref());
    CLOCK.store(if on { clock } else { 0 }, Relaxed);
    tracing::info!("night windows: {}", if on { "fewer rooms are lit, the same ones near and far" } else { "as the game has them" });
}

/// The title's time of day.
#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq)]
struct Time {
    weekday: i32,
    day: i32,
    /// From nought.
    month: i32,
    year: i32,
    hour: i32,
    minute: i32,
    second: i32,
    ms: i32,
}

impl Time {
    fn valid(&self) -> bool {
        (1970..2600).contains(&self.year)
            && (0..12).contains(&self.month)
            && (1..=31).contains(&self.day)
            && (0..24).contains(&self.hour)
            && (0..60).contains(&self.minute)
            && (0..60).contains(&self.second)
    }

    /// The number of the day whose noon was last, on 1 January and across leap days too.
    fn night(&self) -> u32 {
        const START: [i32; 12] = [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334];
        let y = self.year - 1;
        let leap = self.year % 4 == 0 && (self.year % 100 != 0 || self.year % 400 == 0);
        let date = 365 * y + y / 4 - y / 100 + y / 400 + START[self.month as usize] + i32::from(leap && self.month >= 2) + self.day;
        (date - i32::from(self.hour < 12)) as u32
    }

    /// The night, and how far the evening is: the distant windows keep the title's colours by day.
    fn state(&self) -> u32 {
        let hour = self.hour as f32 + self.minute as f32 / 60.0 + self.second as f32 / 3600.0;
        let t = (((hour - 12.0).abs() - 5.0) / 2.0).clamp(0.0, 1.0);
        self.night() | (((t * t * (3.0 - 2.0 * t) * 255.0).round() as u32) << 24)
    }
}

/// Trainers change the hour past midnight without the date: those midnights are counted here.
#[derive(Default)]
struct Nights {
    before: Option<(u32, i32)>,
    offset: i32,
}

impl Nights {
    fn sample(&mut self, t: &Time) -> u32 {
        let state = t.state();
        let night = state & 0xff_ffff;
        let day = night + u32::from(t.hour < 12);
        if let Some((before, hour)) = self.before.replace((day, t.hour)) {
            if day == before {
                if hour >= 18 && t.hour < 6 {
                    self.offset = self.offset.wrapping_add(1);
                } else if hour < 6 && t.hour >= 18 {
                    self.offset = self.offset.wrapping_sub(1);
                }
            } else if day.abs_diff(before) > 1 {
                self.offset = 0;
            }
        }
        state & 0xff00_0000 | night.wrapping_add_signed(self.offset) & 0xff_ffff
    }
}

fn word(sample: Option<u32>) -> u32 {
    // Without the time the two versions of a building cannot agree.
    sample.map_or(TITLE, |s| s & 0xff01_ffff | SHARE)
}

/// Once a frame.
pub(super) fn frame() {
    static NIGHTS: Mutex<(Nights, Option<u32>)> = Mutex::new((Nights { before: None, offset: 0 }, None));
    let at = CLOCK.load(Relaxed);
    if at == 0 {
        return;
    }
    // SAFETY: a variable of the mapped program's.
    let (a, b) = unsafe { (get::<Time>(at), get::<Time>(at)) };
    let mut nights = NIGHTS.lock().unwrap_or_else(PoisonError::into_inner);
    // (The title writes it on a thread of its own. While it does the last answer stands, or every window would blink.)
    if (Time { ms: 0, ..a }) == (Time { ms: 0, ..b }) {
        nights.1 = a.valid().then(|| nights.0.sample(&a));
    }
    let now = word(nights.1);
    let was = STATE.swap(now, Relaxed);
    if (was ^ now) & 0xff_ffff != 0 {
        tracing::info!("night windows: night {}, {} of 100 rooms are lit, evening {}", now & 0x1_ffff, now >> 17 & 0x7f, now >> 24);
    }
}

// ---- The far windows' glow ----------------------------------------------------------------------------------------------------------------------

/// What a draw of the far windows sees through: its projection and the like, which tell the view and the frame, and the camera's matrix.
#[derive(Clone, PartialEq)]
pub(super) struct Seen {
    pub(super) view: Vec<u8>,
    pub(super) camera: [u32; 16],
}

/// The lit walls' last draws, one of each view. The title records them ahead of their glow.
static WALLS: Mutex<Vec<Seen>> = Mutex::new(Vec::new());
const VIEWS: usize = 4;

pub(super) fn walls(seen: Seen) {
    let mut kept = WALLS.lock().unwrap_or_else(PoisonError::into_inner);
    if kept.last() == Some(&seen) {
        return;
    }
    kept.retain(|w| w.view != seen.view);
    if kept.len() >= VIEWS {
        kept.remove(0);
    }
    kept.push(seen);
}

/// The camera of the lit walls in the same view of the same frame as `glow` (`LARP_WINDOW_STEADY=0`: none, it keeps its own).
pub(super) fn camera(glow: &Seen) -> Option<[u32; 16]> {
    static ON: OnceLock<bool> = OnceLock::new();
    if !*ON.get_or_init(|| asked(std::env::var("LARP_WINDOW_STEADY").ok().as_deref())) {
        return None;
    }
    WALLS.lock().unwrap_or_else(PoisonError::into_inner).iter().rev().find(|w| w.view == glow.view).map(|w| w.camera)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(day: i32, hour: i32) -> Time {
        Time { day, hour, month: 5, year: 2026, ..Default::default() }
    }

    #[test]
    fn a_night_lasts_from_noon_to_noon() {
        assert_eq!(at(3, 23).night(), at(4, 2).night());
        assert_eq!(at(4, 13).night(), at(4, 11).night() + 1);
        let new_year = Time { day: 1, month: 0, year: 2028, hour: 1, ..Default::default() };
        assert_eq!(new_year.night(), Time { day: 31, month: 11, year: 2027, hour: 22, ..Default::default() }.night());
    }

    #[test]
    fn the_distant_windows_take_part_at_night_only() {
        assert_eq!([12, 17, 18, 19, 23, 2].map(|h| at(3, h).state() >> 24), [0, 0, 128, 255, 255, 255]);
    }

    #[test]
    fn an_hour_set_past_midnight_is_the_same_night() {
        let mut n = Nights::default();
        let evening = n.sample(&at(3, 22)) & 0xff_ffff;
        assert_eq!(n.sample(&at(3, 1)) & 0xff_ffff, evening);
        assert_eq!(n.sample(&at(3, 22)) & 0xff_ffff, evening);
    }

    #[test]
    fn the_word_keeps_the_night_and_the_blend() {
        assert_eq!(word(Some(0xff02_0005)), 0xff00_0005 | SHARE);
        assert_eq!(word(None), TITLE);
        assert!(asked(None) && asked(Some("1")) && !asked(Some(" off ")));
    }

    #[test]
    fn the_glow_takes_the_camera_of_the_walls_in_its_view() {
        let seen = |view: u8, camera| Seen { view: vec![view; 8], camera: [camera; 16] };
        walls(seen(1, 10));
        walls(seen(2, 20));
        assert_eq!(camera(&seen(1, 11)), Some([10; 16]));
        assert_eq!(camera(&seen(3, 11)), None);
        (3..=5).for_each(|v| walls(seen(v, 0)));
        assert_eq!(camera(&seen(1, 11)), None);
    }
}
