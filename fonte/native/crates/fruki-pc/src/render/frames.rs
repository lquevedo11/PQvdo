//! The engine's frames as the rest of the program counts them: which one it is at, how many a second the player wants at the most, whether the world
//! is drawn yet, and how fast they are shown.
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use windows::Win32::System::Threading::{WaitOnAddress, WakeByAddressAll};

use super::meanwhile::Meanwhile;
use super::slow::Slow;

/// Films, menus and the pictures while the game loads have a few hundred draws; the world has thousands.
const WORLD: u64 = 1000;
/// How often the log hears of the rate.
const SAID: Duration = Duration::from_secs(5);

/// Nought: as many as the engine likes.
static MOST: AtomicU32 = AtomicU32::new(0);
static BEGUN: AtomicU64 = AtomicU64::new(0);
static IN_THE_WORLD: AtomicBool = AtomicBool::new(false);

/// At most so many frames a second from here on, as the engine's settings have it; none: as many as the engine likes.
pub fn limit(most: Option<u32>) {
    MOST.store(most.unwrap_or(0), Relaxed);
}

pub(crate) fn most() -> Option<u32> {
    if super::idle::rests() {
        return Some(super::idle::RATE);
    }
    let asked = Some(MOST.load(Relaxed)).filter(|&n| n > 0);
    let behind = held_behind(BEHIND.load(Relaxed), in_front, measuring);
    [asked, for_screen(), behind].into_iter().flatten().min()
}

/// The most while another window is in front (`background_fps`); nought: as many as in front.
static BEHIND: AtomicU32 = AtomicU32::new(0);

pub(crate) fn behind(most: Option<u32>) {
    BEHIND.store(most.unwrap_or(0), Relaxed);
}

/// That limit, if it holds now: asked for, another window in front and nothing measuring.
fn held_behind(most: u32, in_front: impl FnOnce() -> bool, measuring: impl FnOnce() -> bool) -> Option<u32> {
    Some(most).filter(|&n| n > 0 && !in_front() && !measuring())
}

/// VIrage's or PortWatch's run (their module), or F1's benchmark: whoever takes the focus then does not change what is measured.
fn measuring() -> bool {
    crate::bench_module::asked().is_some() || crate::scene::bench::runs()
}

/// Whether the window in front is one of this program's.
fn in_front() -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
    let mut whose = 0;
    // SAFETY: plain questions.
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), &mut whose) };
    whose == std::process::id()
}

/// How many pictures the window's screen shows a second; nought: not known.
static SCREEN: AtomicU32 = AtomicU32::new(0);
static UNDER_SCREEN: AtomicBool = AtomicBool::new(false);

/// The window is on a screen that shows so many a second. (Windows says 0 or 1 where it does not know.)
pub(crate) fn screen_shows(hertz: u32) {
    SCREEN.store(if hertz > 1 { hertz } else { 0 }, Relaxed);
}

/// Fewer frames where the finished ones, generated ones too, would be more than the screen shows (`stay_under_screen`).
pub(crate) fn keep_under_screen(on: bool) {
    UNDER_SCREEN.store(on, Relaxed);
}

/// The most of the engine's frames a second that a screen of `hertz` shows with `made` more to each: with a little to spare, for one that follows
/// the frames tears at its own rate (116 for 120 and 138 for 144, as `frame_rate` has them). Fewer than 30 nobody wants to play with.
fn under(hertz: u32, made: u32) -> u32 {
    const LEAST: u32 = 30;
    ((hertz - hertz.saturating_mul(hertz).div_ceil(3600).min(hertz)) / (made + 1)).max(LEAST)
}

/// That for this screen now, if the player wants it.
fn for_screen() -> Option<u32> {
    let hertz = Some(SCREEN.load(Relaxed)).filter(|&hertz| hertz > 0 && UNDER_SCREEN.load(Relaxed))?;
    Some(under(hertz, super::generate::to_a_frame()))
}

/// The screen's rate is what holds the frames back, and not the limit the player set.
pub(crate) fn screen_holds() -> bool {
    !super::idle::rests() && for_screen().is_some_and(|few| match MOST.load(Relaxed) {
        0 => true,
        asked => few < asked,
    })
}

/// For the menu's row.
pub(crate) fn screen_status() -> String {
    let (hertz, made) = (SCREEN.load(Relaxed), super::generate::to_a_frame());
    if hertz == 0 {
        return "Windows does not say how many pictures this screen shows a second, so nothing is held back".into();
    }
    let few = under(hertz, made);
    let all = few * (made + 1);
    let too_many = if all > hertz { ": still more than it shows, so choose a lower frame generation" } else { "" };
    match made {
        0 => format!("This screen shows {hertz} a second: at most {few} frames"),
        _ => format!("This screen shows {hertz} a second: at most {few} real frames, {all} with frame generation{too_many}"),
    }
}

/// What a screen of `hertz` has room for: so many of the engine's own frames a second with `made` more to each, where that is fewer than 30. (Windows
/// says 59 of a screen with 59.94.)
fn few_real(hertz: u32, made: u32) -> Option<u32> {
    (hertz > 0 && made > 0 && (hertz + 1) / (made + 1) < 30).then_some(hertz / (made + 1))
}

/// For the menu, where the finished frames wait for the screen's refresh: its rate, how many times the frames there are, and the few real ones. (What
/// `stay_under_screen` does is in its own row, [`screen_status`]: it leaves 30.)
pub(crate) fn few_real_now() -> Option<[u32; 3]> {
    if !super::screen::pictures_wait() {
        return None;
    }
    let (hertz, made) = (SCREEN.load(Relaxed), super::generate::to_a_frame());
    few_real(hertz, made).map(|few| [hertz, made + 1, few])
}

/// With fewer real frames a second than this, what moves has gone so far from one to the next that the pictures between them show torn faces, arms
/// and water (seen at 6 to 12 on an RTX 2060 Super, with MVFG at 3x).
const TOO_FEW: f32 = 20.0;

/// The real frames a second of the last ten seconds, where they are too few for the pictures that are generated between them.
pub(crate) fn too_few_now() -> Option<u32> {
    if !world_drawn() || super::generate::to_a_frame() == 0 {
        return None;
    }
    too_few(&last_minute())
}

fn too_few(times: &[f32]) -> Option<u32> {
    let mut took = 0.0;
    let lately = times.iter().rev().take_while(|&&ms| {
        let within = took < 10_000.0;
        took += if within { ms } else { 0.0 };
        within
    });
    let rate = 1000.0 * lately.count() as f32 / took;
    (rate < TOO_FEW).then_some(rate as u32)
}

/// All draws since the start, up to the frame that ended last.
pub(super) fn drawn() -> u64 {
    DRAWN.load(Relaxed)
}

/// The number of the frame the engine is at.
pub fn now() -> u64 {
    BEGUN.load(Relaxed)
}

/// The world has been drawn: the game is past its menus.
pub fn world_drawn() -> bool {
    IN_THE_WORLD.load(Relaxed)
}

/// A frame begins: its number.
pub(super) fn begins(_: Duration) -> u64 {
    BEGUN.fetch_add(1, Relaxed) + 1
}

/// All draws since the start.
static DRAWN: AtomicU64 = AtomicU64::new(0);

/// A frame is over; `draws`: all since the start.
pub(super) fn ends(draws: u64) {
    if draws.saturating_sub(DRAWN.swap(draws, Relaxed)) >= WORLD {
        if !IN_THE_WORLD.swap(true, Relaxed) {
            crate::settings::world_came();
            super::crawl::world_came();
        }
    }
}

/// How many the window has shown.
pub(super) fn so_far() -> u64 {
    SHOWN.all.load(Relaxed)
}

/// Sleeps until it has shown more than `shown`, for `time` at the most; how many then (none: no more than that).
pub(super) fn next(shown: u64, time: Duration) -> Option<u64> {
    let until = Instant::now() + time;
    loop {
        let now = so_far();
        if now != shown {
            return Some(now);
        }
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return None;
        }
        // (In whole milliseconds, and none would be no wait at all.)
        let left = (left.as_micros().div_ceil(1000)).min(1000) as u32;
        // SAFETY: the word, and what it was, for as long as the call takes. (It comes back at once if that is not what is there any more.)
        let _ = unsafe { WaitOnAddress(SHOWN.all.as_ptr().cast(), (&raw const shown).cast(), 8, Some(left)) };
    }
}

/// What the window was given in the last second, and whether it was generated.
static GIVEN: Mutex<Given> = Mutex::new(Given(VecDeque::new()));

struct Given(VecDeque<(Instant, bool)>);

impl Given {
    fn one(&mut self, now: Instant, generated: bool) {
        self.0.push_back((now, generated));
        self.old(now);
    }

    fn old(&mut self, now: Instant) {
        while self.0.front().is_some_and(|&(at, _)| now.saturating_duration_since(at) >= Duration::from_secs(1)) {
            self.0.pop_front();
        }
    }

    fn rate(&mut self, now: Instant) -> Option<u32> {
        self.old(now);
        self.0.iter().any(|&(_, generated)| generated).then_some(self.0.len() as u32)
    }
}

/// The window was given a picture: one of the engine's, or a generated one between two of them.
pub(super) fn given(generated: bool) {
    GIVEN.lock().unwrap_or_else(PoisonError::into_inner).one(Instant::now(), generated);
}

/// How many pictures it was given in the last second, the generated ones too (none: there were none of those).
pub fn with_generated() -> Option<u32> {
    GIVEN.lock().unwrap_or_else(PoisonError::into_inner).rate(Instant::now())
}

/// How long one takes lately (nought: nobody knows yet).
pub(super) fn usual() -> Duration {
    SHOWN.usual()
}

/// It shows another one.
pub(super) fn shown() {
    static RATE: Mutex<Option<Rate>> = Mutex::new(None);
    let (now, drawn) = (Instant::now(), DRAWN.load(Relaxed));
    #[cfg(feature = "bench-remote")]
    let gone;
    let (past, slow, felt) = {
        let mut rate = RATE.lock().unwrap_or_else(PoisonError::into_inner);
        let rate = rate.get_or_insert_with(|| Rate::from(now, Duration::ZERO, drawn));
        let (took, usual) = (now.saturating_duration_since(rate.last), SHOWN.usual());
        SHOWN.one(took);
        #[cfg(feature = "bench-remote")]
        {
            gone = took;
        }
        if world_drawn() {
            crate::engine::jobs::frame(took);
        }
        let since = rate.meanwhile.frame();
        // (What the engine's thread made is shown one or two frames later.)
        let felt = rate.slow.frame(so_far(), took, usual).filter(|_| world_drawn()).map(|line| {
            let parts = [super::tick::longest(took + 2 * usual), since.map(|s| s.to_string())];
            (line, parts.into_iter().flatten().map(|p| format!("; {p}")).collect::<String>())
        });
        let past = rate.one(now, drawn);
        let slow = if past.is_some() { rate.slow.told() } else { Vec::new() };
        (past, slow, felt)
    };
    #[cfg(feature = "bench-remote")]
    crate::bench_remote::shown(so_far(), gone, drawn, super::card::memory);
    if let Some((line, pc)) = felt {
        let memory = super::card::memory().map_or(String::new(), |memory| format!("; {}", super::card::memory_line(memory)));
        tracing::info!("{line}{memory}; the driver's own threads worked {:.1} ms a second lately{pc}", super::driver::lately());
    }
    if let Some(past) = past {
        let memory = super::card::memory();
        let all = with_generated().map_or(String::new(), |n| format!("; {n} fps with generated ones"));
        tracing::info!("{past}{all}{}", memory.map_or(String::new(), |memory| format!("; {}", super::card::memory_line(memory))));
        slow.iter().for_each(|long| tracing::info!("{long}"));
        let mut times: Vec<_> = SHOWN.back().take(past.frames as usize).map(ms).collect();
        crate::session::figures(&mut times, past.gone, past.draws, memory);
        super::others::looked_at();
    }
}

fn ms(microseconds: u32) -> f32 {
    microseconds as f32 / 1000.0
}

/// The frames the window has shown: how many, and how long the last of them took (microseconds), each in the place its number leaves over.
struct Shown {
    all: AtomicU64,
    took: [AtomicU32; 1 << 14],
}

static SHOWN: Shown = Shown { all: AtomicU64::new(0), took: [const { AtomicU32::new(0) }; 1 << 14] };

impl Shown {
    /// One more. (One thread shows them.)
    fn one(&self, took: Duration) {
        let n = self.all.load(Relaxed);
        self.took[n as usize % self.took.len()].store(took.as_micros().try_into().unwrap_or(u32::MAX), Relaxed);
        self.all.store(n + 1, Relaxed);
        // SAFETY: only the address counts.
        unsafe { WakeByAddressAll(self.all.as_ptr().cast()) };
    }

    /// The one in the middle of the last ninety, by how long they took: a few long ones do not change that.
    fn usual(&self) -> Duration {
        let mut last = [0; 90];
        let n = self.back().zip(&mut last).map(|(took, to)| *to = took).count();
        if n < last.len() / 3 {
            return Duration::ZERO;
        }
        Duration::from_micros(u64::from(*last[..n].select_nth_unstable(n / 2).1))
    }

    /// How long they took, from the last one back. (The first is left out: nobody knows how long it took. So is the one whose place the next gets.)
    fn back(&self) -> impl Iterator<Item = u32> {
        let all = self.all.load(Relaxed);
        (all.saturating_sub(self.took.len() as u64 - 1).max(1)..all).rev().map(|n| self.took[n as usize % self.took.len()].load(Relaxed))
    }

    fn last_minute(&self) -> Vec<f32> {
        let mut gone = 0;
        let within = |&t: &u32| {
            let within = gone < 60_000_000u64;
            gone += u64::from(t);
            within
        };
        let mut times: Vec<_> = self.back().take_while(within).map(ms).collect();
        times.reverse();
        times
    }
}

/// How long the frames of the last minute took, in milliseconds, the oldest first. (Of very many the last.)
pub fn last_minute() -> Vec<f32> {
    SHOWN.last_minute()
}

/// How fast frames come.
struct Rate {
    since: Instant,
    last: Instant,
    /// The draws there had been when it began.
    drawn: u64,
    frames: u32,
    longest: Duration,
    /// How long one took in the time before (nought: nobody knows), and how many have taken more than twice that since: what a player feels.
    usual: Duration,
    long: u32,
    slow: Slow,
    meanwhile: Meanwhile,
}

/// Some seconds of frames.
struct Past {
    frames: u32,
    gone: Duration,
    longest: Duration,
    long: u32,
    draws: u64,
}

impl std::fmt::Display for Past {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (each, longest) = (self.gone.as_secs_f64() / f64::from(self.frames), self.longest.as_secs_f64());
        write!(f, "{:.1} fps, {:.1} ms a frame, the longest {:.1} ms", 1.0 / each, each * 1000.0, longest * 1000.0)?;
        if self.long > 0 { write!(f, ", {} long", self.long) } else { Ok(()) }
    }
}

impl Rate {
    fn from(now: Instant, usual: Duration, drawn: u64) -> Rate {
        Rate { since: now, last: now, drawn, frames: 0, longest: Duration::ZERO, usual, long: 0, slow: Slow::default(), meanwhile: Meanwhile::default() }
    }

    /// Another frame, with so many draws since the start; what the last seconds were like, if it is time to say so.
    fn one(&mut self, now: Instant, drawn: u64) -> Option<Past> {
        let took = now.saturating_duration_since(self.last);
        // (The one it begins with took no time that anybody knows of.)
        self.frames += u32::from(now != self.since);
        self.last = now;
        self.longest = self.longest.max(took);
        self.long += u32::from(!self.usual.is_zero() && took > 2 * self.usual);
        let gone = now.saturating_duration_since(self.since);
        if gone < SAID || self.frames == 0 {
            return None;
        }
        let past = Past { frames: self.frames, gone, longest: self.longest, long: self.long, draws: drawn.saturating_sub(self.drawn) };
        let (slow, meanwhile) = (std::mem::take(&mut self.slow), std::mem::take(&mut self.meanwhile));
        *self = Rate { slow, meanwhile, ..Rate::from(now, gone / past.frames, drawn) };
        Some(past)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn another_window_in_front_holds_frames_back_only_when_asked_and_nothing_measures() {
        let of = |most, front, measures| held_behind(most, || front, || measures);
        assert_eq!(of(30, false, false), Some(30));
        assert_eq!([of(0, false, false), of(30, true, false), of(30, false, true)], [None; 3]);
    }

    #[test]
    fn the_rate_is_said_every_few_seconds_with_the_longest_frame() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut rate = Rate::from(start, Duration::ZERO, 700);
        // (Each frame has five draws.)
        let mut drawn = 700;
        let mut one = |rate: &mut Rate, now| {
            drawn += 5;
            rate.one(now, drawn).map(|past| (past.to_string(), past.frames, past.draws))
        };
        assert_eq!(one(&mut rate, start), None);
        // Twenty a second, one of them late. (Nobody knows yet what is usual.)
        let said: Vec<_> = (1..=97).map(|i| i * 50).chain([4990, 5000, 5050]).filter_map(|ms| one(&mut rate, at(ms))).collect();
        assert_eq!(said, [("19.8 fps, 50.5 ms a frame, the longest 140.0 ms".to_owned(), 99, 500)]);
        // The next count begins where that one ended, and knows what is usual.
        assert_eq!((rate.since, rate.frames, rate.usual), (at(5000), 1, Duration::from_millis(5000) / 99));
        let said: Vec<_> = [5140, 5200, 5310].into_iter().chain((7..=100).map(|i| 5010 + i * 50)).filter_map(|ms| one(&mut rate, at(ms))).collect();
        assert_eq!(said, [("19.6 fps, 51.1 ms a frame, the longest 110.0 ms, 1 long".to_owned(), 98, 490)]);
        assert_eq!(one(&mut rate, at(17000)), Some(("0.1 fps, 6990.0 ms a frame, the longest 6990.0 ms, 1 long".to_owned(), 1, 5)));
    }

    #[test]
    fn generated_ones_are_counted_beside_the_engine_s() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut given = Given(VecDeque::new());
        (0..100).for_each(|i| given.one(at(i * 20), false));
        assert_eq!(given.rate(at(1980)), None, "none of them is generated");
        (0..200).for_each(|i| given.one(at(2000 + i * 10), i % 2 == 0));
        assert_eq!(given.rate(at(3990)), Some(100));
        assert_eq!(given.rate(at(9000)), None);
    }

    #[test]
    fn the_last_minute_is_kept_frame_by_frame() {
        let shown = Shown { all: AtomicU64::new(0), took: [const { AtomicU32::new(0) }; 1 << 14] };
        let one = |ms| shown.one(Duration::from_millis(ms));
        assert!(shown.last_minute().is_empty());
        one(9000);
        assert!(shown.last_minute().is_empty(), "nobody knows how long the first took");
        [16, 17, 300].into_iter().for_each(one);
        assert_eq!(shown.last_minute(), [16.0, 17.0, 300.0]);
        // Seconds long each: no more of them than a minute has.
        (0..100).for_each(|_| one(7000));
        assert_eq!(shown.last_minute(), [7000.0; 9]);
        // Very fast ones: the last there is room for.
        (0..40_000).for_each(|i| one(1 + i / 39_999));
        let fast = shown.last_minute();
        assert_eq!((fast.len(), fast[0], fast[fast.len() - 1]), ((1 << 14) - 1, 1.0, 2.0));
    }

    #[test]
    fn what_is_usual_a_few_long_ones_do_not_change() {
        let shown = Shown { all: AtomicU64::new(0), took: [const { AtomicU32::new(0) }; 1 << 14] };
        let some = |n, ms| (0..n).for_each(|_| shown.one(Duration::from_millis(ms)));
        some(30, 16);
        assert_eq!(shown.usual(), Duration::ZERO, "too few");
        some(1, 16);
        assert_eq!(shown.usual(), Duration::from_millis(16));
        some(20, 300);
        some(60, 17);
        assert_eq!(shown.usual(), Duration::from_millis(17));
        // It follows when they get longer for good.
        some(44, 40);
        assert_eq!(shown.usual(), Duration::from_millis(17));
        some(2, 40);
        assert_eq!(shown.usual(), Duration::from_millis(40));
    }

    #[test]
    fn who_waits_for_the_next_wakes_when_it_is_shown_or_late() {
        let shown = so_far();
        let began = Instant::now();
        assert_eq!(next(shown, Duration::from_millis(30)), None);
        assert!(began.elapsed() >= Duration::from_millis(30));
        let waits = std::thread::spawn(move || next(shown, Duration::from_secs(20)));
        std::thread::sleep(Duration::from_millis(20));
        SHOWN.one(Duration::from_millis(16));
        assert_eq!(waits.join().unwrap(), Some(shown + 1));
        assert_eq!(next(shown, Duration::ZERO), Some(shown + 1));
    }

    #[test]
    fn the_world_is_a_frame_of_many_draws() {
        for draws in [300, 900, 1899] {
            ends(draws);
            assert!(!world_drawn());
        }
        ends(2899);
        ends(2900);
        assert!(world_drawn());
        limit(Some(75));
        assert_eq!(most(), Some(75));
        limit(None);
        assert_eq!(most(), None);
        // A screen that shows fewer than that (no pictures are generated in tests).
        screen_shows(60);
        assert_eq!(most(), None);
        keep_under_screen(true);
        assert_eq!((most(), screen_holds()), (Some(59), true));
        limit(Some(40));
        assert_eq!((most(), screen_holds()), (Some(40), false));
        assert_eq!(screen_status(), "This screen shows 60 a second: at most 59 frames");
        // One nothing is known of.
        screen_shows(1);
        assert_eq!((most(), screen_holds()), (Some(40), false));
        keep_under_screen(false);
        limit(None);
    }

    #[test]
    fn too_many_pictures_for_the_screen_leave_few_real_frames() {
        assert_eq!([(75, 2), (60, 2), (60, 3), (144, 5), (165, 5)].map(|(hertz, made)| few_real(hertz, made)), [Some(25), Some(20), Some(15), Some(24), Some(27)]);
        // Thirty are enough, one of 59.94 Hz has them at 2x, and nothing is said without generated ones or of a screen nobody knows.
        assert_eq!([(60, 1), (59, 1), (119, 3), (144, 3), (240, 5), (24, 0), (0, 3)].map(|(hertz, made)| few_real(hertz, made)), [None; 7]);
    }

    #[test]
    fn pictures_between_too_few_real_frames_are_told_of() {
        assert_eq!(too_few(&[100.0; 200]), Some(10));
        assert_eq!([too_few(&[50.0; 400]), too_few(&[33.3; 900]), too_few(&[])], [None; 3]);
        // Only the last ten seconds count: a slow time before them is over, and one that has begun is told of.
        assert_eq!(too_few(&[[100.0; 200], [25.0; 200], [25.0; 200]].concat()), None);
        assert_eq!(too_few(&[[25.0; 100], [160.0; 100]].concat()), Some(6));
    }

    #[test]
    fn the_finished_frames_stay_under_the_screens_rate() {
        assert_eq!([60, 120, 144, 165, 240].map(|hertz| under(hertz, 0)), [59, 116, 138, 157, 224]);
        assert_eq!([(144, 1), (144, 3), (240, 3), (165, 2)].map(|(hertz, made)| under(hertz, made)), [69, 34, 56, 52]);
        // Four to each of 30 are more than a screen of 60 shows: the game still gets its 30.
        assert_eq!((under(60, 3), under(24, 0), under(5000, 0)), (30, 30, 30));
    }
}
