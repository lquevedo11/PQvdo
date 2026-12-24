//! Reflex, the low latency mode of NVIDIA's driver: it holds the engine's update thread at the start of a tick until the card can take the frame that
//! tick makes, so what the player does is read as late as it can be, and no frame waits behind another.
//!
//! The driver has to be given two things: a call it may sleep in, right before a tick reads the player's input, and marks that say where a frame's
//! simulation, its lists and its present begin and end, each with the frame's number. A number is given at the tick and has to be the one of its
//! present, which another thread makes a tick or two later. It goes there with the frame:
//!
//! * The update thread has the frame heaps turn once in a tick, when the frame is built and the render thread is not in it yet ([`frame_built`]).
//! * The render thread begins a frame with an item for the thread that sends lists ([`frame_posted`]): the number joins a queue in their order.
//! * That thread waits for the frame's event in it ([`sending`], out of `pace.rs`) and takes the oldest number; its present has it.
//!
//! The way of the numbers is `larp_gpu::reflex`'s (Larp More Better), and so is what its functions are called in the driver.
//!
//! With the mode off the marks are made all the same: the driver then says how long a frame takes from its tick to the screen's buffer
//! ([`line`]), and on and off can be compared.
use std::collections::VecDeque;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, AtomicUsize, Ordering::*};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D12::ID3D12CommandQueue;
use windows::core::Interface;

use super::driver_profile::Driver;
use super::hold;

#[repr(C)]
struct SleepMode {
    version: u32,
    low_latency: u8,
    boost: u8,
    /// The shortest a frame may be, in microseconds.
    least: u32,
    by_marks: u8,
    least_queue: u8,
    rest: [u8; 30],
}

#[repr(C)]
struct Mark {
    version: u32,
    frame: u64,
    kind: u32,
    rest0: u64,
    rest: [u8; 56],
}

/// A mark of a queue that is not the engine's.
#[repr(C)]
struct MarkAside {
    version: u32,
    frame: u64,
    kind: u32,
    present: u64,
    rest: [u8; 56],
}

/// What the driver knows of one frame; the times in microseconds.
#[repr(C)]
#[derive(Clone, Copy)]
struct Report {
    frame: u64,
    input: u64,
    /// The begin and the end of: the simulation, the lists, the present, the driver, Windows' queue, the card.
    times: [[u64; 2]; 6],
    card_active: u32,
    card_frame: u32,
    camera: u64,
    rest: [u8; 112],
}

#[repr(C)]
struct Reports {
    version: u32,
    frames: [Report; 64],
    rest: [u8; 32],
}

const _: () = assert!(size_of::<SleepMode>() == 44 && size_of::<Mark>() == 88 && size_of::<Report>() == 240 && size_of::<Reports>() == 15_400);

const fn version<T>() -> u32 {
    size_of::<T>() as u32 | 1 << 16
}

#[derive(Clone, Copy)]
#[repr(u32)]
enum Kind {
    TickBegins = 0,
    TickEnds = 1,
    ListsBegin = 2,
    ListsEnd = 3,
    PresentBegins = 4,
    PresentEnds = 5,
}

struct Api {
    /// The card's device, which lives as long as the process.
    device: usize,
    mode: unsafe extern "C" fn(*mut c_void, *mut SleepMode) -> i32,
    sleep: unsafe extern "C" fn(*mut c_void) -> i32,
    mark: unsafe extern "C" fn(*mut c_void, *mut Mark) -> i32,
    reports: unsafe extern "C" fn(*mut c_void, *mut Reports) -> i32,
    aside: unsafe extern "C" fn(*mut c_void, u32) -> i32,
    mark_aside: unsafe extern "C" fn(*mut c_void, *mut MarkAside) -> i32,
}

const OFF: u8 = 0;
const ON: u8 = 1;
/// On, and the card stays at its highest clock.
const BOOST: u8 = 2;

static API: OnceLock<Result<Api, String>> = OnceLock::new();
/// What the player wants; what the driver was last told (the mode, and above it the shortest frame), and whether it took it.
static WANTED: AtomicU8 = AtomicU8::new(ON);
static TOLD: AtomicU64 = AtomicU64::new(u64::MAX);
static SLEEPS: AtomicBool = AtomicBool::new(false);
/// How long the engine and the player want a frame to be at least, in microseconds.
static LEAST: AtomicU32 = AtomicU32::new(0);
/// The engine's functions are followed.
static PLACED: AtomicBool = AtomicBool::new(false);

/// The player's choice, as the settings number it; `None`: ours.
pub(crate) fn ask(which: Option<f64>) {
    WANTED.store(which.map_or(ON, |v| (v as u8).min(BOOST)), Relaxed);
}

/// Why it cannot be chosen; `None`: it can.
pub(crate) fn why_not() -> Option<&'static str> {
    match API.get() {
        Some(Err(why)) => Some(why),
        _ => None,
    }
}

/// The driver's functions, once the engine's are followed.
fn api() -> Option<&'static Api> {
    if !PLACED.load(Relaxed) {
        return None;
    }
    API.get()?.as_ref().ok()
}

/// Tells the driver what is wanted, if that is something else than before. (Only the update thread does, between two ticks.)
fn tell(api: &Api) {
    // (Intel's frame generation has a wait of its own, and both would be in each other's way.)
    let intel = super::generate::wanted() > 0 && super::generate::by_intel();
    let (mode, least) = (if intel { OFF } else { WANTED.load(Relaxed) }, LEAST.load(Relaxed));
    let wanted = u64::from(mode) << 32 | u64::from(least);
    let told = TOLD.swap(wanted, Relaxed);
    if told == wanted || (told == u64::MAX && mode == OFF) {
        return;
    }
    let on = mode != OFF;
    let mut to = SleepMode {
        version: version::<SleepMode>(),
        low_latency: on.into(),
        boost: (mode == BOOST).into(),
        least: if on { least } else { 0 },
        by_marks: 1,
        least_queue: 0,
        rest: [0; 30],
    };
    // SAFETY: a live device, and a structure of the version it says.
    let answer = unsafe { (api.mode)(api.device as *mut c_void, &raw mut to) };
    SLEEPS.store(on && answer == 0, Relaxed);
    if answer != 0 {
        tracing::warn!("Reflex: the driver refused the low latency mode ({answer})");
    } else {
        let name = ["off", "on", "on, with boost"][usize::from(mode)];
        tracing::info!("Reflex: low latency mode {name}{}", if on { format!(", a frame every {least} microseconds at the most") } else { String::new() });
    }
}

/// The last number given; the first is 1.
static LAST: AtomicU64 = AtomicU64::new(0);

fn number() -> u64 {
    LAST.fetch_add(1, Relaxed) + 1
}

/// The frame of the tick the update thread is in, and the last whose heaps turned.
static TICK: AtomicU64 = AtomicU64::new(0);
static TURNED: AtomicU64 = AtomicU64::new(0);
/// Built, and not begun by the render thread (0: none).
static BUILT: AtomicU64 = AtomicU64::new(0);

/// Frames the render thread has begun and nobody has sent, the oldest first, and the one that is being sent.
#[derive(Default)]
struct Way {
    begun: VecDeque<u64>,
    sent: Option<u64>,
    /// When its lists began.
    since: Option<Instant>,
}

/// More than these are never on their way: the items of the older ones did not come to a wait.
const MOST: usize = 4;

static WAY: Mutex<Way> = Mutex::new(Way { begun: VecDeque::new(), sent: None, since: None });
/// The last frame the render thread began: what is recorded now is of it.
static DRAWING: AtomicU64 = AtomicU64::new(0);

impl Way {
    fn begins(&mut self, frame: u64) {
        self.begun.push_back(frame);
        while self.begun.len() > MOST {
            self.begun.pop_front();
        }
    }

    fn sends(&mut self) -> Option<u64> {
        self.sent = self.begun.pop_front();
        self.since = Some(Instant::now());
        self.sent
    }
}

fn way() -> MutexGuard<'static, Way> {
    WAY.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Sleeps, their microseconds, marks the driver refused, and the microseconds of our own ([`hold`]), since the last [`line`].
static SLEPT: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];

fn mark(api: &Api, frame: u64, kind: Kind) {
    let mut mark = Mark { version: version::<Mark>(), frame, kind: kind as u32, rest0: 0, rest: [0; 56] };
    // SAFETY: a live device, and a structure of the version it says.
    if unsafe { (api.mark)(api.device as *mut c_void, &raw mut mark) } != 0 {
        SLEPT[2].fetch_add(1, Relaxed);
    }
}

static TICKS: AtomicUsize = AtomicUsize::new(0);
static TOKEN: AtomicUsize = AtomicUsize::new(0);

/// In place of the engine's tick of the running game, on its update thread.
extern "system" fn ticking(state: usize) -> usize {
    let api = api();
    if let Some(api) = api {
        tell(api);
        let frame = number();
        if SLEEPS.load(Relaxed) {
            SLEPT[0].fetch_add(1, Relaxed);
            let began = Instant::now();
            // SAFETY: a live device.
            let answer = unsafe { (api.sleep)(api.device as *mut c_void) };
            SLEPT[1].fetch_add(began.elapsed().as_micros() as u64, Relaxed);
            SLEPT[2].fetch_add((answer != 0).into(), Relaxed);
            // (Behind it, with frame generation: the driver does not hold a tick then.)
            SLEPT[3].fetch_add(hold::tick().as_micros() as u64, Relaxed);
        }
        TICK.store(frame, Relaxed);
        mark(api, frame, Kind::TickBegins);
        let mut all = BEGAN.lock().unwrap_or_else(PoisonError::into_inner);
        all.push_back((frame, Instant::now()));
        if all.len() > 2 * MOST {
            all.pop_front();
        }
    }
    // SAFETY: the function this stands in for, with its argument.
    let done = unsafe { std::mem::transmute::<usize, extern "system" fn(usize) -> usize>(TICKS.load(Acquire)) }(state);
    if let (Some(api), frame @ 1..) = (api, TICK.swap(0, Relaxed)) {
        mark(api, frame, Kind::TickEnds);
    }
    done
}

/// The frame heaps turn: the tick has built its frame. (Nothing outside of a tick, and at a second turn in one.)
pub(super) fn frame_built() {
    let frame = TICK.load(Relaxed);
    if frame != 0 && TURNED.swap(frame, Relaxed) != frame {
        BUILT.store(frame, Relaxed);
    }
}

/// The render thread begins a frame. One that has its token already is shown again: nobody waits for an event of it.
pub(super) fn frame_posted(token: u64) {
    let built = BUILT.swap(0, Relaxed);
    if token == 0 && api().is_some() {
        let frame = if built != 0 { built } else { number() };
        DRAWING.store(frame, Relaxed);
        way().begins(frame);
    }
}

/// In place of the engine's function where the render thread begins a frame, if nobody else is there already.
extern "system" fn posting(token: u64) -> u64 {
    frame_posted(token);
    // SAFETY: the function this stands in for, with its argument.
    let own = unsafe { std::mem::transmute::<usize, extern "system" fn(u64) -> u64>(TOKEN.load(Acquire)) };
    own(token)
}

/// When the ticks of the last few frames began, by their numbers.
static BEGAN: Mutex<VecDeque<(u64, Instant)>> = Mutex::new(VecDeque::new());

/// When the tick of a frame began.
pub(super) fn began(frame: u64) -> Option<Instant> {
    let all = BEGAN.lock().unwrap_or_else(PoisonError::into_inner);
    all.iter().find(|(n, _)| *n == frame).map(|(_, when)| *when)
}

/// The number of the frame that is recorded now (0: nobody counts).
pub(super) fn drawing() -> u64 {
    DRAWING.load(Relaxed)
}

/// And of the one that is being sent, until it is presented.
pub(super) fn sent() -> Option<u64> {
    way().sent
}

/// When the lists of the frame began that is being sent.
pub(super) fn sent_since() -> Option<Instant> {
    way().since
}

/// The engine's frames have numbers.
pub(super) fn follows() -> bool {
    api().is_some()
}

/// The window's buffers were made anew: the driver is told once more what is wanted.
pub(super) fn again() {
    TOLD.store(u64::MAX, Relaxed);
}

/// The lists of a frame begin, which should take so long at least.
pub(super) fn sending(least: Duration) {
    LEAST.store(least.as_micros().min(1_000_000) as u32, Relaxed);
    let Some(api) = api() else { return };
    let frame = way().sends();
    if let Some(frame) = frame {
        mark(api, frame, Kind::ListsBegin);
    }
}

/// `present` is the present of the frame that is being sent.
pub(super) fn presenting<T>(present: impl FnOnce() -> T) -> T {
    let Some((api, frame)) = api().and_then(|api| Some((api, way().sent.take()?))) else { return present() };
    mark(api, frame, Kind::ListsEnd);
    mark(api, frame, Kind::PresentBegins);
    let done = present();
    mark(api, frame, Kind::PresentEnds);
    done
}

/// Tells the driver that `queue` draws and presents pictures the engine knows nothing of. Whether it took that.
pub(super) fn aside(queue: &ID3D12CommandQueue) -> bool {
    const DRAWS_AND_PRESENTS: u32 = 3;
    // SAFETY: a live queue.
    api().is_some_and(|api| unsafe { (api.aside)(queue.as_raw(), DRAWS_AND_PRESENTS) } == 0)
}

/// `present` is a present on such a queue, of `frame` or of a picture before it.
pub(super) fn presenting_aside<T>(queue: &ID3D12CommandQueue, frame: u64, present: impl FnOnce() -> T) -> T {
    static ALL: AtomicU64 = AtomicU64::new(0);
    let Some(api) = api() else { return present() };
    let number = ALL.fetch_add(1, Relaxed) + 1;
    let mark = |kind| {
        let mut mark = MarkAside { version: version::<MarkAside>(), frame, kind, present: number, rest: [0; 56] };
        // SAFETY: a live queue, and a structure of the version it says.
        let answer = unsafe { (api.mark_aside)(queue.as_raw(), &raw mut mark) };
        SLEPT[2].fetch_add((answer != 0).into(), Relaxed);
    };
    mark(11);
    let done = present();
    mark(12);
    done
}

/// How long the card was through with frames after their ticks began, in milliseconds: the one in the middle of those behind `after`. And the last.
fn delay(frames: &[Report], after: u64) -> Option<(f32, u64)> {
    let whole = |r: &&Report| r.frame > after && r.times[0][0] != 0 && r.times[5][1] > r.times[0][0];
    let mut all: Vec<_> = frames.iter().filter(whole).map(|r| r.times[5][1] - r.times[0][0]).collect();
    let last = frames.iter().filter(whole).map(|r| r.frame).max()?;
    all.sort_unstable();
    Some((all[all.len() / 2] as f32 / 1000.0, last))
}

/// For people: the mode, and how long a frame takes from its tick until the card is through with it. Looked at once a second at the most.
pub(crate) fn line() -> Option<String> {
    static LAST: Mutex<(Option<Instant>, u64, Option<String>)> = Mutex::new((None, 0, None));
    let api = api()?;
    let mut last = LAST.lock().unwrap_or_else(PoisonError::into_inner);
    if last.0.is_some_and(|at| at.elapsed() < Duration::from_secs(1)) {
        return last.2.clone();
    }
    last.0 = Some(Instant::now());
    // SAFETY: numbers throughout, for which noughts are fine.
    let mut all: Box<Reports> = unsafe { Box::new(std::mem::zeroed()) };
    all.version = version::<Reports>();
    // SAFETY: a live device, and a structure of the version it says.
    let answer = unsafe { (api.reports)(api.device as *mut c_void, &raw mut *all) };
    let [sleeps, slept, refused, ours] = SLEPT.each_ref().map(|n| n.swap(0, Relaxed));
    let mode = match (SLEEPS.load(Relaxed), WANTED.load(Relaxed)) {
        (true, BOOST) => "boost",
        (true, _) => "on",
        _ => "off",
    };
    let found = if answer == 0 { delay(&all.frames, last.1) } else { None };
    // (With generated pictures a frame waits for its turn after it is drawn, which the driver does not count.)
    // (And with a queue it counts apart it has no reports at all.)
    let found = match (super::generate::delay(), found) {
        (Some(ms), found) => Some((ms, found.map_or(last.1, |(_, frame)| frame))),
        (None, found) => found,
    };
    last.2 = found.map(|(ms, frame)| {
        last.1 = frame;
        let [held, ours] = [slept, ours].map(|all| all as f32 / 1000.0 / sleeps.max(1) as f32);
        tracing::info!("Reflex {mode}: {ms:.1} ms from a tick until its frame is drawn; ticks held {held:.1} ms each by the driver and {ours:.1} by us, {refused} calls refused");
        format!("{ms:.0} ms   Reflex {mode}")
    });
    last.2.clone()
}

fn load() -> Result<Api, String> {
    let device = super::card::get().ok_or("there is no card")?.device.as_raw() as usize;
    let of = |why: super::driver_profile::Refused| why.0;
    let driver = Driver::load().map_err(of)?;
    // SAFETY: the driver's functions of these numbers, as its header has them.
    unsafe {
        Ok(Api {
            device,
            mode: driver.get(0xac1c_a9e0).map_err(of)?,
            sleep: driver.get(0x852c_d1d2).map_err(of)?,
            mark: driver.get(0xd998_4c05).map_err(of)?,
            reports: driver.get(0x1a58_7f9c).map_err(of)?,
            aside: driver.get(0x03d6_e8cb).map_err(of)?,
            mark_aside: driver.get(0x13c9_8f73).map_err(of)?,
        })
    }
}

/// Follows the engine's frames for the driver. Without it (another card) the game runs as it did.
///
/// # Safety
/// The program of this build is mapped at `base` and nothing of it runs yet. Behind [`super::card`] and [`super::upscaler`].
pub unsafe fn install(base: usize) {
    let done = match API.get_or_init(load) {
        // SAFETY: the caller's.
        Ok(_) => unsafe { place(base) },
        Err(why) => Err(why.clone()),
    };
    match done {
        Ok(()) => tracing::info!("Reflex: the driver has it, and the engine's frames are followed"),
        Err(why) => tracing::info!("Reflex: not here: {why}"),
    }
}

/// # Safety
/// As [`install`].
unsafe fn place(base: usize) -> Result<(), String> {
    let hooks = larp_game::hooks::hooks(crate::title::BUILD).ok_or("nothing is known of this build")?;
    let (tick, token) = hooks.ingame_tick.as_ref().zip(hooks.post_frame_token.as_ref()).ok_or("the engine's functions are not in the table for this build")?;
    let mut all = vec![(tick, ticking as *const () as usize, &TICKS)];
    // (The upscaler is there already, and tells us.)
    if !super::upscaler::placed() {
        all.push((token, posting as *const () as usize, &TOKEN));
    }
    for (f, ours, original) in all {
        // SAFETY: by contract; the bytes are compared.
        unsafe { larp_loader::detour(base + f.rva, f.entry, f.rip_relative, ours, original) }.map_err(|e| format!("the engine's function at +{:#x}: {e}", f.rva))?;
    }
    PLACED.store(true, Relaxed);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_present_gets_the_number_of_its_tick() {
        let mut way = Way::default();
        (1..=2).for_each(|n| way.begins(n));
        assert_eq!((way.sends(), way.sent), (Some(1), Some(1)));
        way.begins(3);
        assert_eq!((way.sends(), way.sends(), way.sends()), (Some(2), Some(3), None));
        // Items that never came to a wait do not pile up.
        (4..=20).for_each(|n| way.begins(n));
        assert_eq!((way.begun.len(), way.sends()), (MOST, Some(17)));
    }

    #[test]
    fn the_delay_is_of_whole_new_frames() {
        let of = |frame, begins, ends| {
            // SAFETY: numbers throughout.
            let mut r: Report = unsafe { std::mem::zeroed() };
            (r.frame, r.times[0][0], r.times[5][1]) = (frame, begins, ends);
            r
        };
        let all = [of(1, 1000, 90_000), of(2, 1000, 31_000), of(3, 1000, 41_000), of(4, 1000, 21_000), of(5, 1000, 0), of(0, 0, 0)];
        assert_eq!(delay(&all, 1), Some((30.0, 4)));
        assert_eq!(delay(&all, 4), None);
    }

    #[test]
    fn nothing_is_marked_without_the_driver() {
        frame_posted(0);
        sending(Duration::from_micros(16_666));
        assert_eq!((presenting(|| 5), LEAST.load(Relaxed), way().begun.len()), (5, 16_666, 0));
    }
}
