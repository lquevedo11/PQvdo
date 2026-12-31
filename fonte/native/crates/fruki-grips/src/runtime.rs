//! Which pad plays, and the thread that gives it a packet every 7.75 ms.
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

use windows_sys::Win32::Foundation::CloseHandle;
use windows_sys::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
use windows_sys::Win32::System::SystemInformation::GetTickCount64;
use windows_sys::Win32::System::Threading::{
    AvSetMmThreadCharacteristicsW, CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, CreateWaitableTimerExW, GetCurrentThread, INFINITE, SetThreadPriority, SetWaitableTimer,
    THREAD_PRIORITY_HIGHEST, TIMER_ALL_ACCESS, WaitForSingleObject,
};

use crate::capture::RING;
use crate::dsp::Source;
use crate::engine::{Counters, Engine, Sent, Sink};
use crate::feedback;
use crate::hid::Hid;
use crate::ring::Ring;
use crate::trackpad::{Trackpads, TriggerVibration};

/// A trigger's vibration at how far each is pressed (0 to 1).
type Triggers = fn([f32; 2]) -> [Option<TriggerVibration>; 2];

static TRIGGERS: OnceLock<Triggers> = OnceLock::new();
/// Where Windows has the pad, and SDL's handle of it.
static PATH: Mutex<Option<String>> = Mutex::new(None);
static PAD: AtomicUsize = AtomicUsize::new(0);
/// How often the pad changed.
static CHANGES: AtomicU64 = AtomicU64::new(0);
static TRIGGER_POSITIONS: AtomicU32 = AtomicU32::new(0);
/// Nothing streams, and rumble is SDL's; or it does, and SDL may still hold some; or SDL holds none.
static RUMBLE_STATE: AtomicU8 = AtomicU8::new(SDL_PLAYS);
const SDL_PLAYS: u8 = 0;
const STREAM_BEGAN: u8 = 1;
const STREAM_PLAYS: u8 = 2;
/// The last rumble SDL got for the pad was not a stop.
static SDL_RUMBLES: AtomicBool = AtomicBool::new(false);
/// The motors' speeds, until when they are asked for (`GetTickCount64`; 0: until the next word), and the player's setting then.
static MOTORS: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];
static MOTORS_UNTIL: AtomicU64 = AtomicU64::new(0);
static MOTORS_GENERATION: AtomicU32 = AtomicU32::new(0);
static STOP: AtomicBool = AtomicBool::new(false);
static THREAD: Mutex<Option<JoinHandle<()>>> = Mutex::new(None);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// From now on a pad that is opened plays. Nothing runs before one is.
pub fn begin(triggers: Triggers) {
    RING.get_or_init(|| Ring::new(1 << 14));
    let _ = TRIGGERS.set(triggers);
}

/// Nothing plays any more: the way out of the program.
pub fn stop() {
    STOP.store(true, Ordering::Release);
    let thread = lock(&THREAD).take();
    if let Some(thread) = thread {
        let _ = thread.join();
    }
}

/// The dongle of a Steam Controller of 2026. By cable and over Bluetooth it is another device, whose stream nobody has tried.
pub fn is_one(vendor: u16, product: u16) -> bool {
    vendor == 0x28de && matches!(product, 0x1304 | 0x1305)
}

pub fn has_pad() -> bool {
    PAD.load(Ordering::Acquire) != 0
}

/// How far the triggers are pressed, on SDL's thread.
pub fn trigger_positions(pad: usize, [left, right]: [i16; 2]) {
    if pad != 0 && PAD.load(Ordering::Acquire) == pad {
        TRIGGER_POSITIONS.store(u32::from(left.max(0) as u16) | u32::from(right.max(0) as u16) << 16, Ordering::Release);
    }
}

/// SDL opened a pad. One plays at a time; another has SDL's rumble.
pub fn opened(pad: usize, vendor: u16, product: u16, path: Option<String>) {
    if !is_one(vendor, product) {
        return;
    }
    let Some(there) = path else {
        tracing::warn!("grips: Windows does not say where the Steam Controller is, it has ordinary rumble alone");
        return;
    };
    let mut path = lock(&PATH);
    if path.is_some() {
        tracing::info!("grips: another Steam Controller plays already, this one has ordinary rumble alone");
        return;
    }
    *path = Some(there);
    drop(path);
    TRIGGER_POSITIONS.store(0, Ordering::Release);
    PAD.store(pad, Ordering::Release);
    CHANGES.fetch_add(1, Ordering::AcqRel);
    let mut thread = lock(&THREAD);
    if thread.is_none()
        && !STOP.load(Ordering::Acquire)
        && let (Some(ring), Some(&triggers)) = (RING.get(), TRIGGERS.get())
    {
        let made = std::thread::Builder::new().name("fruki grips".into()).spawn(move || stream(ring, triggers));
        *thread = made.inspect_err(|e| tracing::warn!("grips: no thread for the Steam Controller's vibration: {e}")).ok();
    }
}

/// SDL is about to close a pad.
pub fn closed(pad: usize) {
    if pad == 0 || PAD.load(Ordering::Acquire) != pad {
        return;
    }
    PAD.store(0, Ordering::Release);
    *lock(&PATH) = None;
    TRIGGER_POSITIONS.store(0, Ordering::Release);
    RUMBLE_STATE.store(SDL_PLAYS, Ordering::Release);
    SDL_RUMBLES.store(false, Ordering::Release);
    MOTORS.iter().for_each(|m| m.store(0, Ordering::Relaxed));
    CHANGES.fetch_add(1, Ordering::AcqRel);
}

/// What becomes of a rumble that was asked of SDL.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rumble {
    /// It is SDL's.
    Pass,
    /// The stream plays it. Any rumble of SDL's would stop that.
    Withhold,
    /// As above, but SDL still holds one from before: a single stop.
    StopOnce,
}

fn ticks() -> u64 {
    // SAFETY: no arguments.
    unsafe { GetTickCount64() }
}

/// The motors' speeds for the next `ms` (0: until the next word).
pub fn rumble(pad: usize, low: u16, high: u16, ms: u32) -> Rumble {
    if pad == 0 || PAD.load(Ordering::Acquire) != pad {
        return Rumble::Pass;
    }
    MOTORS[0].store(low.into(), Ordering::Relaxed);
    MOTORS[1].store(high.into(), Ordering::Relaxed);
    MOTORS_UNTIL.store(if ms == 0 { 0 } else { ticks() + u64::from(ms) }, Ordering::Relaxed);
    MOTORS_GENERATION.store(feedback::current(), Ordering::Release);
    match RUMBLE_STATE.compare_exchange(STREAM_BEGAN, STREAM_PLAYS, Ordering::AcqRel, Ordering::Acquire) {
        Ok(_) if SDL_RUMBLES.swap(false, Ordering::AcqRel) => Rumble::StopOnce,
        Err(SDL_PLAYS) => {
            SDL_RUMBLES.store(low != 0 || high != 0, Ordering::Release);
            Rumble::Pass
        }
        _ => Rumble::Withhold,
    }
}

/// The motors' speeds now (0 to 1).
fn motors() -> [f64; 2] {
    let until = MOTORS_UNTIL.load(Ordering::Relaxed);
    if !feedback::accepts(MOTORS_GENERATION.load(Ordering::Acquire), feedback::current()) || until != 0 && ticks() >= until {
        return [0.0; 2];
    }
    [0, 1].map(|m| f64::from(MOTORS[m].load(Ordering::Relaxed)) / 65535.0)
}

struct Blocks(&'static Ring);

impl Source for Blocks {
    fn available(&self) -> usize {
        self.0.available()
    }
    fn pop(&mut self) -> Option<[f32; 2]> {
        self.0.pop()
    }
    fn skip(&mut self, n: usize) -> usize {
        self.0.skip(n)
    }
}

/// Milliseconds since it was made.
struct Clock {
    from: i64,
    a_second: f64,
}

impl Clock {
    fn count() -> i64 {
        let mut t = 0;
        // SAFETY: room for the count.
        unsafe { QueryPerformanceCounter(&mut t) };
        t
    }
    fn new() -> Clock {
        let mut a_second = 0;
        // SAFETY: room for the number.
        unsafe { QueryPerformanceFrequency(&mut a_second) };
        Clock { from: Clock::count(), a_second: a_second as f64 }
    }
    fn now(&self) -> f64 {
        (Clock::count() - self.from) as f64 * 1000.0 / self.a_second
    }
}

/// So long between two lines of figures, in ms.
const LINES: f64 = 60_000.0;

/// The figures of the last minute, if anything was played in it.
fn say(engine: &mut Engine, was: Counters, dropped: u64, late: u64, pads: (u64, u64)) {
    let (now, levels) = (engine.counters, engine.levels());
    if now.packets == was.packets && pads == (0, 0) {
        return;
    }
    tracing::info!(
        "grips: {} packets ({} silent, {} the pad had no room for), begun {} times ({} asked again, {} never confirmed, {} ended by the pad, {} refused); \
         the engine's blocks: {dropped} without room, {} times too late, {:.0} ms left out; {late} late turns; loudest {:.2} in, {:.2} out, {} samples cut; \
         touchpads: {} tones, {} stops",
        now.packets - was.packets,
        now.silent_packets - was.silent_packets,
        now.busy - was.busy,
        now.arms - was.arms,
        now.retries - was.retries,
        now.unconfirmed - was.unconfirmed,
        now.firmware_stops - was.firmware_stops,
        now.rejected - was.rejected,
        now.starved - was.starved,
        (now.trimmed_frames - was.trimmed_frames) as f64 / 48.0,
        levels.peak_in,
        levels.peak_out,
        levels.clipped,
        pads.0,
        pads.1,
    );
}

fn stream(ring: &'static Ring, triggers: Triggers) {
    // SAFETY: this thread's own scheduling, and a timer of its own.
    let timer = unsafe {
        let mut task = 0;
        if AvSetMmThreadCharacteristicsW(windows_sys::core::w!("Pro Audio"), &mut task).is_null() {
            SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
        }
        CreateWaitableTimerExW(std::ptr::null(), std::ptr::null(), CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, TIMER_ALL_ACCESS)
    };
    if timer.is_null() {
        tracing::warn!("grips: no fine timer in this Windows, the Steam Controller has ordinary rumble alone");
        return;
    }
    let clock = Clock::new();
    let config = crate::config::asked(std::env::var("FRUKI_MOTOR_GRIPS_LOWPASS_HZ").ok().as_deref());
    tracing::info!("grips: what is above {} Hz is left out", config.lowpass_hz);
    let mut engine = Engine::new(&config);
    let mut touchpads = Trackpads::default();
    let mut blocks = Blocks(ring);
    let mut device: Option<Hid> = None;
    let mut statuses = Vec::new();
    let (mut changes, mut generation) = (0, feedback::current());
    let (mut again_at, mut next, mut said_at, mut late) = (0.0, clock.now(), clock.now(), 0);
    let (mut was, mut was_dropped, mut was_pads) = (engine.counters, 0, (0, 0));
    // (Why the last try failed: said once, not every two seconds.)
    let mut why = String::new();

    while !STOP.load(Ordering::Acquire) {
        let now = clock.now();
        let (generation_now, changes_now) = (feedback::current(), CHANGES.load(Ordering::Acquire));
        if generation_now != generation || changes_now != changes {
            if let Some(d) = device.as_mut() {
                touchpads.tick(now, [None; 2], |r| d.send(r) == Sent::Ok);
                engine.shutdown(d);
            }
            engine.reset();
            ring.skip(ring.available());
            generation = generation_now;
        }
        if changes_now != changes {
            touchpads.reset();
            device = None;
            changes = changes_now;
            again_at = now;
            why.clear();
            RUMBLE_STATE.store(SDL_PLAYS, Ordering::Release);
        }
        if device.is_none() && now >= again_at {
            let path = lock(&PATH).clone();
            match path.map(|path| Hid::open(&path)) {
                Some(Ok(d)) => {
                    tracing::info!("grips: the Steam Controller's grips play the engine's haptics");
                    device = Some(d);
                    why.clear();
                }
                Some(Err(e)) => {
                    if e != why {
                        tracing::warn!("grips: the Steam Controller has ordinary rumble alone for now: {e}");
                        why = e;
                    }
                    again_at = now + 2000.0;
                }
                None => {}
            }
        }
        let Some(d) = device.as_mut() else {
            engine.discard(&mut blocks);
            RUMBLE_STATE.store(SDL_PLAYS, Ordering::Release);
            std::thread::sleep(Duration::from_millis(20));
            next = clock.now();
            continue;
        };

        // (Outside the stream the motors are SDL's.)
        engine.set_rumble(if engine.streaming() { motors() } else { [0.0; 2] });
        statuses.clear();
        let off = feedback::is_off(generation);
        let gone = match d.poll(&mut statuses) {
            Err(e) => Some(e),
            Ok(()) if off => {
                ring.skip(ring.available());
                None
            }
            Ok(()) if engine.tick(now, &mut blocks, &statuses, d) => {
                let at = TRIGGER_POSITIONS.load(Ordering::Acquire);
                let effects = triggers([at as u16, (at >> 16) as u16].map(|v| f32::from(v) / 32767.0));
                touchpads.tick(now, effects, |r| d.send(r) == Sent::Ok);
                None
            }
            Ok(()) => Some("a write failed".into()),
        };
        if let Some(gone) = gone {
            tracing::info!("grips: the Steam Controller is gone: {gone}");
            device = None;
            engine.reset();
            touchpads.reset();
            again_at = now + 1000.0;
        }
        if device.is_none() || !engine.streaming() {
            RUMBLE_STATE.store(SDL_PLAYS, Ordering::Release);
        } else {
            let _ = RUMBLE_STATE.compare_exchange(SDL_PLAYS, STREAM_BEGAN, Ordering::AcqRel, Ordering::Acquire);
        }

        if now - said_at >= LINES {
            let (dropped, pads) = (ring.dropped_blocks.load(Ordering::Relaxed), (touchpads.tones, touchpads.stops));
            say(&mut engine, was, dropped - was_dropped, late, (pads.0 - was_pads.0, pads.1 - was_pads.1));
            (was, was_dropped, was_pads, late, said_at) = (engine.counters, dropped, pads, 0, now);
        }

        let period = engine.period_ms();
        next += period;
        let after = clock.now();
        if after > next + 2.0 * period {
            late += 1;
            next = after;
        } else if next > after {
            let due = -(((next - after) * 10_000.0) as i64).max(1);
            // SAFETY: our timer; a time from now in steps of 100 ns.
            unsafe {
                if SetWaitableTimer(timer, &due, 0, None, std::ptr::null(), 0) != 0 {
                    WaitForSingleObject(timer, INFINITE);
                }
            }
        }
    }
    if let Some(d) = device.as_mut() {
        touchpads.tick(clock.now(), [None; 2], |r| d.send(r) == Sent::Ok);
        engine.shutdown(d);
    }
    drop(device);
    // SAFETY: our timer.
    unsafe { CloseHandle(timer) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_dongle_is_one() {
        assert_eq!([(0x28de, 0x1304), (0x28de, 0x1305), (0x28de, 0x1102), (0x054c, 0x1304)].map(|(v, p)| is_one(v, p)), [true, true, false, false]);
    }

    #[test]
    fn rumble_of_a_pad_that_does_not_play_is_sdls() {
        assert_eq!(rumble(0, 1, 1, 0), Rumble::Pass);
        assert_eq!(rumble(77, 1, 1, 0), Rumble::Pass);
    }
}
