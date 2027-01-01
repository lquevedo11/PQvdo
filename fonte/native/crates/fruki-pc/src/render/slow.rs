//! What held a long frame up (`docs/PC_RENDER.md`, "Long frames").
//!
//! A player feels the few long frames, not the many usual ones. Whatever of ours may hold one up notes how long it did, each kind in a sum of its own
//! ([`On`]). When the window shows a frame that took much longer than those before it, the log says how much of each kind there was since the last.
//! Together that can be more than the frame took, for many threads work on one; and what the engine itself was slow with is not in it: a long frame
//! with next to nothing noted is the engine's (or Windows').
use std::cell::Cell;
use std::fmt::Write as _;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// What can hold a frame up.
#[derive(Clone, Copy)]
pub(crate) enum On {
    /// A draw waits for its graphics program.
    Programs,
    /// Work the engine does only once waits for a texture of the files.
    Textures,
    /// A texture of the files gets its memory on the card.
    Making,
    /// Memory is shown to the card.
    Mapping,
    /// Heaps that had not been made ahead. (Part of [`On::Mapping`].)
    Heaps,
    /// The engine's buffers are followed.
    Buffers,
    /// A context gets a page for the frame's data.
    Pages,
    /// Lists go to the card.
    Lists,
    /// Copies and mappings go ahead of them. (Part of [`On::Lists`]; the rest is the driver's own call.)
    Ahead,
    /// A thread of the engine's sleeps until the card is so far.
    Card,
    /// The picture goes to the window.
    Screen,
    /// The engine gets memory from Windows, or gives it back.
    Memory,
    /// The driver takes its time with a draw or a dispatch (known only while its calls are timed).
    Driver,
    /// The driver compiles a pipeline that is not on disk. (A draw that waits for it is in [`On::Programs`] too.)
    Compiled,
    /// A pipeline from disk whose thread stood still most of the time: at the lock of Windows' file ([`super::driver`]).
    Stood,
    /// The renderer's many lines for the log are put together.
    Report,
    /// Somebody else has the books of the files' textures ([`super::files`]).
    Books,
    /// A thread of the engine's stands still for what it reads from the game's files.
    Reads,
    /// Somebody else has the books of the memory behind the card's addresses ([`super::space`]). (Part of [`On::Buffers`], if it is for one.)
    Space,
}

/// How many kinds there are.
pub(crate) const KINDS: usize = 19;

const NAMES: [&str; KINDS] = [
    "waiting for graphics programs",
    "waiting for textures",
    "making textures",
    "mapping memory",
    "making memory for that",
    "buffers",
    "pages",
    "handing lists over",
    "copies and mappings ahead of those",
    "asleep until the card was so far",
    "handing the picture over",
    "memory from Windows",
    "long calls of the driver",
    "compiling programs",
    "programs from disk that stood still",
    "lines for the log",
    "waiting for the textures' books",
    "waiting for the game's files",
    "waiting for the books of the card's memory",
];
/// How many of the longest are told of at a time.
const TOLD: usize = 4;
/// Less than this of anything is not worth a word.
const LITTLE: Duration = Duration::from_micros(300);

/// How long (nanoseconds), and how often, of each kind since the start.
static SPENT: [[AtomicU64; 2]; NAMES.len()] = [const { [const { AtomicU64::new(0) }; 2] }; NAMES.len()];

/// The longest of each kind (nanoseconds) since the last frame.
static LONGEST: [AtomicU64; NAMES.len()] = [const { AtomicU64::new(0) }; NAMES.len()];
/// A frame of the world that takes longer than this has a line of its own.
const FELT: Duration = Duration::from_millis(50);

/// The threads that make a tick of the engine's. What holds one of them up may hold the tick up; what holds up those that record or load does not.
#[derive(Clone, Copy)]
pub(crate) enum Makes {
    /// The one that has the tick.
    Tick,
    /// One of the workers that do its jobs.
    Jobs,
}

thread_local! {
    static MAKES: Cell<Option<Makes>> = const { Cell::new(None) };
}

/// The calling thread is one of those.
pub(crate) fn makes(what: Makes) {
    MAKES.set(Some(what));
}

/// What held those up since the last line: for the first and for all of the others, of each kind, how long (nanoseconds), how often and the longest.
struct Held([[[AtomicU64; 3]; KINDS]; 2]);

static HELD_UP: Held = Held::new();
/// The longest of each kind on any of them since the last frame.
static LONGEST_THERE: [AtomicU64; KINDS] = [const { AtomicU64::new(0) }; KINDS];

impl Held {
    const fn new() -> Held {
        Held([const { [const { [const { AtomicU64::new(0) }; 3] }; KINDS] }; 2])
    }

    fn add(&self, who: Makes, on: On, ns: u64) {
        let [all, times, longest] = &self.0[who as usize][on as usize];
        all.fetch_add(ns, Relaxed);
        times.fetch_add(1, Relaxed);
        longest.fetch_max(ns, Relaxed);
    }

    fn line(&self) -> Option<String> {
        let told = |n: u64| ms(Duration::from_nanos(n));
        let [tick, jobs] = self.0.each_ref().map(|kinds| {
            let mut held: Vec<_> = kinds.iter().zip(NAMES).map(|(n, name)| (n.each_ref().map(|n| n.swap(0, Relaxed)), name)).collect();
            held.retain(|(n, _)| Duration::from_nanos(n[0]) >= LITTLE);
            held.sort_by_key(|(n, _)| std::cmp::Reverse(n[0]));
            let all: Vec<_> = held.iter().map(|([all, times, longest], name)| format!("{name} {:.1} ms ({times}, the longest {:.1})", told(*all), told(*longest))).collect();
            all.join(", ")
        });
        let or_none = |all: String| if all.is_empty() { "nothing".to_owned() } else { all };
        (!tick.is_empty() || !jobs.is_empty()).then(|| {
            format!("the engine's ticks: since the last line ours held up the thread that has them with {}; its workers, all together, with {}", or_none(tick), or_none(jobs))
        })
    }
}

/// What of ours held up the threads that make the ticks, for the log.
pub(super) fn line() -> Option<String> {
    HELD_UP.line()
}

/// A frame may have been held up for so long.
pub(crate) fn spent(on: On, time: Duration) {
    LONGEST[on as usize].fetch_max(time.as_nanos() as u64, Relaxed);
    let [all, times] = &SPENT[on as usize];
    all.fetch_add(time.as_nanos() as u64, Relaxed);
    times.fetch_add(1, Relaxed);
    if let Some(who) = MAKES.get() {
        HELD_UP.add(who, on, time.as_nanos() as u64);
        LONGEST_THERE[on as usize].fetch_max(time.as_nanos() as u64, Relaxed);
    }
}

/// How long since the start, of each kind (nanoseconds, all threads together).
pub(super) fn sums() -> [u64; KINDS] {
    SPENT.each_ref().map(|[all, _]| all.load(Relaxed))
}

/// Whether the calls into the driver are timed.
static TIMED: AtomicBool = AtomicBool::new(false);
/// A call of the driver's that takes this long is one to tell of. (Usually it is a microsecond.)
const HELD: Duration = Duration::from_millis(1);
/// So many are told of one by one.
const MOST: u64 = 500;

/// From now on the calls into the driver are timed.
pub(super) fn time_calls() {
    TIMED.store(true, Relaxed);
}

/// A call into the driver begins: when, if anybody wants to know.
#[inline]
pub(super) fn begins() -> Option<Instant> {
    TIMED.load(Relaxed).then(Instant::now)
}

/// It is over. `says`: what it was, if it took long.
#[inline]
pub(super) fn is_over(began: Option<Instant>, says: impl FnOnce() -> String) {
    let Some(took) = began.map(|b| b.elapsed()).filter(|&t| t >= HELD) else { return };
    spent(On::Driver, took);
    if SPENT[On::Driver as usize][1].load(Relaxed) <= MOST {
        tracing::info!("PC renderer: the driver took {:.1} ms {}", ms(took), says());
    }
}

type Sums = [[u64; 2]; NAMES.len()];

/// A frame that took long.
struct Long {
    number: u64,
    took: Duration,
    /// When it was over, by the clock the log goes by.
    over: SystemTime,
    of: Sums,
}

/// The long frames of some seconds.
#[derive(Default)]
pub(super) struct Slow {
    before: Sums,
    longest: Vec<Long>,
    /// [`LONGEST_THERE`] of the last frames, the newest first. (What a tick made is shown one or two frames later.)
    there: [[u64; KINDS]; 3],
}

/// From when on a frame is one a player feels, when one usually takes `usual`.
pub(super) fn late(usual: Duration) -> Duration {
    (usual * 3 / 2).max(usual + Duration::from_millis(6))
}

/// Whether one that took so long is (nobody knows, if nobody knows what is usual: nought).
fn is_long(took: Duration, usual: Duration) -> bool {
    !usual.is_zero() && took > late(usual)
}

impl Slow {
    /// A frame is over. If a player felt it: what it went to, in a line.
    pub(super) fn frame(&mut self, number: u64, took: Duration, usual: Duration) -> Option<String> {
        let longest = LONGEST.each_ref().map(|n| Duration::from_nanos(n.swap(0, Relaxed)));
        let now = SPENT.each_ref().map(|s| s.each_ref().map(|n| n.load(Relaxed)));
        let mut of = now;
        for (new, old) in of.iter_mut().flatten().zip(self.before.iter().flatten()) {
            *new -= old;
        }
        self.before = now;
        self.there.rotate_right(1);
        self.there[0] = LONGEST_THERE.each_ref().map(|n| n.swap(0, Relaxed));
        if !is_long(took, usual) {
            return None;
        }
        let at = self.longest.partition_point(|l| l.took >= took);
        if at < TOLD {
            self.longest.insert(at, Long { number, took, over: SystemTime::now(), of });
            self.longest.truncate(TOLD);
        }
        (took > FELT).then(|| went_to(number, took, usual, &longest, &of))
    }

    /// Of the last frames, what held up threads that make the ticks, for a long frame's line: the longest of each kind.
    pub(super) fn in_ticks(&self) -> Option<String> {
        let longest = |kind: usize| Duration::from_nanos(self.there.iter().map(|frame| frame[kind]).max().unwrap_or(0));
        let mut held: Vec<_> = NAMES.into_iter().enumerate().map(|(kind, name)| (longest(kind), name)).filter(|h| h.0 >= LITTLE).collect();
        held.sort_by_key(|h| std::cmp::Reverse(h.0));
        let all: Vec<_> = held.iter().map(|(time, name)| format!("{name} {:.1} ms", ms(*time))).collect();
        (!all.is_empty()).then(|| format!("the longest of those on a thread that makes the ticks: {}", all.join(", ")))
    }

    /// The longest since the last call, one a line.
    pub(super) fn told(&mut self) -> Vec<String> {
        std::mem::take(&mut self.longest).iter().map(Long::to_string).collect()
    }
}

/// What a long frame's time went to: of each kind the longest one, for those side by side do not add up, and how many there were. What is left when
/// the usual time and the longest of all are taken away is the engine's own, the card's or Windows'. (Reads are named, but take nothing away: threads
/// that do nothing else than load stand still for theirs too, and the frame may not have waited for any.)
fn went_to(number: u64, took: Duration, usual: Duration, longest: &[Duration; NAMES.len()], of: &Sums) -> String {
    let mut held: Vec<_> = longest.iter().zip(of).zip(NAMES).map(|((&time, &[_, n]), name)| (time, n, name)).filter(|h| h.0 >= LITTLE).collect();
    held.sort_by_key(|h| std::cmp::Reverse(h.0));
    let most = held.iter().find(|h| h.2 != NAMES[On::Reads as usize]).map_or(Duration::ZERO, |h| h.0);
    let left = took.saturating_sub(usual).saturating_sub(most);
    let mut line = format!("long frame {number}: {:.1} ms, usual {:.1}; the longest of each kind:", ms(took), ms(usual));
    for (time, n, name) in &held {
        let _ = write!(line, " {name} {:.1} ms ({n}),", ms(*time));
    }
    let _ = write!(line, " unexplained {:.1} ms", ms(left));
    line
}

impl std::fmt::Display for Long {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let day = self.over.duration_since(UNIX_EPOCH).unwrap_or_default().as_micros() % 86_400_000_000;
        let (s, us) = (day / 1_000_000, day % 1_000_000);
        write!(f, "frame {} took {:.1} ms and was over at {:02}:{:02}:{:02}.{us:06}", self.number, ms(self.took), s / 3600, s / 60 % 60, s % 60)?;
        let mut held: Vec<_> = self.of.iter().zip(NAMES).map(|(&[ns, n], name)| (Duration::from_nanos(ns), n, name)).filter(|h| h.0 >= LITTLE).collect();
        held.sort_by_key(|h| std::cmp::Reverse(h.0));
        if held.is_empty() {
            return f.write_str("; nothing of ours held it up");
        }
        let mut all = String::new();
        for (time, n, name) in held {
            let _ = write!(all, ", {name} {:.1} ms ({n})", ms(time));
        }
        write!(f, "; meanwhile, all threads together: {}", &all[2..])
    }
}

fn ms(time: Duration) -> f64 {
    time.as_secs_f64() * 1000.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_call_into_the_driver_is_told_of_once_somebody_asks() {
        let sum = || SPENT[On::Driver as usize].each_ref().map(|n| n.load(Relaxed));
        // How long, and how often.
        let after = |took: Duration| {
            let (before, began) = (sum(), begins());
            std::thread::sleep(took);
            is_over(began, || "for a test".to_owned());
            let now = sum();
            (began.is_some(), [now[0] - before[0], now[1] - before[1]])
        };
        // (Nobody else in here asks for it.)
        assert_eq!(after(2 * HELD), (false, [0, 0]));
        time_calls();
        let (timed, [time, times]) = after(2 * HELD);
        assert!(timed && times >= 1 && time >= 2 * HELD.as_nanos() as u64);
    }

    #[test]
    fn a_long_frame_is_told_of_with_what_held_it_up() {
        let ms = Duration::from_millis;
        // (The sums are everybody's: other tests may add to them, so only what is told of the kinds used here is looked at.)
        let mut slow = Slow::default();
        slow.frame(1, ms(500), Duration::ZERO);
        assert!(slow.told().is_empty(), "nobody knows yet what is usual");
        spent(On::Programs, ms(7));
        slow.frame(2, ms(17), ms(16));
        assert!(slow.told().is_empty(), "a usual frame");
        // What was spent in the usual one is not the next one's.
        spent(On::Programs, ms(20));
        spent(On::Programs, ms(5));
        spent(On::Pages, Duration::from_micros(40));
        slow.frame(3, ms(48), ms(16));
        slow.frame(4, ms(70), ms(16));
        // One that is felt has a line at once, with the longest of each kind and not the sum. (Others' tests may add to what is unexplained here.)
        spent(On::Compiled, ms(300));
        spent(On::Compiled, ms(290));
        spent(On::Reads, ms(320));
        let line = slow.frame(5, ms(340), ms(16)).expect("a line");
        assert!(line.starts_with("long frame 5: 340.0 ms, usual 16.0; the longest of each kind: waiting for the game's files 320.0 ms ("), "{line}");
        assert!(line.contains(" compiling programs 300.0 ms (2),"), "{line}");
        // (A thread that loads may have stood still for that long, and the frame not.)
        assert!(line.ends_with(" unexplained 24.0 ms"), "{line}");
        assert!(slow.frame(6, ms(45), ms(16)).is_none(), "long, but not felt");
        slow.longest.retain(|l| l.number < 5);
        let told = slow.told();
        assert_eq!(told.len(), 2);
        assert!(told[0].starts_with("frame 4 took 70.0 ms and was over at "), "the longest comes first: {}", told[0]);
        assert!(!told[0].contains("graphics programs"), "{}", told[0]);
        assert!(told[1].contains("frame 3 took 48.0 ms") && told[1].contains("waiting for graphics programs 25.0 ms (2)"), "{}", told[1]);
        assert!(!told[1].contains("pages"), "too little for a word: {}", told[1]);
        assert!(slow.told().is_empty());
        // Only the longest few.
        (0..9).for_each(|i| drop(slow.frame(10 + i, ms(40 + i), ms(16))));
        let told = slow.told();
        assert_eq!(told.len(), TOLD);
        assert!(told[0].starts_with("frame 18 ") && told[TOLD - 1].starts_with("frame 15 "));
    }

    #[test]
    fn what_holds_up_the_threads_of_the_ticks_is_told_apart() {
        let held = Held::new();
        assert_eq!(held.line(), None);
        for (who, on, micros) in [(Makes::Jobs, On::Buffers, 2000), (Makes::Jobs, On::Space, 9000), (Makes::Jobs, On::Buffers, 8000), (Makes::Tick, On::Pages, 40)] {
            held.add(who, on, micros * 1000);
        }
        assert_eq!(
            held.line().unwrap(),
            "the engine's ticks: since the last line ours held up the thread that has them with nothing; its workers, all together, with buffers 10.0 ms (2, \
             the longest 8.0), waiting for the books of the card's memory 9.0 ms (1, the longest 9.0)"
        );
        assert_eq!(held.line(), None, "told once");
        // Only a thread that said it is one of them counts.
        let times = || HELD_UP.0[Makes::Jobs as usize][On::Space as usize][1].load(Relaxed);
        spent(On::Space, Duration::from_micros(1));
        assert_eq!(times(), 0);
        let worker = || {
            makes(Makes::Jobs);
            spent(On::Space, Duration::from_micros(1));
        };
        std::thread::spawn(worker).join().unwrap();
        assert_eq!(times(), 1);
        // A long frame hears of the two before it too.
        let mut slow = Slow::default();
        assert_eq!(slow.in_ticks(), None);
        (slow.there[2][On::Buffers as usize], slow.there[0][On::Buffers as usize]) = (7_000_000, 2_000_000);
        assert_eq!(slow.in_ticks().unwrap(), "the longest of those on a thread that makes the ticks: buffers 7.0 ms");
    }

    #[test]
    fn a_frame_is_long_when_one_feels_it() {
        let ms = Duration::from_millis;
        assert!(!is_long(ms(30), ms(24)) && is_long(ms(40), ms(24)));
        // At many frames a second half as much again is still little.
        assert!(!is_long(ms(10), ms(5)) && is_long(ms(12), ms(5)));
        assert!(!is_long(ms(900), Duration::ZERO));
    }
}
