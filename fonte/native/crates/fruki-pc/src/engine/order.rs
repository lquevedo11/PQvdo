//! Which of a frame's recording jobs the engine's threads take first.
//!
//! The render thread cuts a frame into some fifty jobs, a stretch of its draws and dispatches each, and puts them into a ring in the frame's order; the
//! recording threads take the oldest there is. On the console recording is cheap and no job stands out. On a PC one does: in the city (583 frames of a
//! drive on a Ryzen 7 7800X3D, 54 ms of recording a frame on eight threads) the lighting's took 9.6 ms. It stands so far back in the ring that it was
//! begun 3.9 ms after the first one, and in 572 of those frames it was the last one done, after 13.9 ms, while the other threads had nothing left.
//!
//! So a thread that comes for a job gets the longest one that waits, if the others would hardly be done with the rest before it ([`choice`]). All the
//! others keep the frame's order, in which the card runs their lists. For the jobs of those frames that comes to 10.0 ms, and 9.6 would be the least.
//!
//! Some jobs cannot begin at once: all are queued together, and the thread stands in such a one until the engine knows what is seen of it. Taken too
//! early it is done no sooner, and its thread is missing for the others. So none is taken ahead of its turn before it can begin ([`ready_at`]). That and
//! how long a job takes is measured whenever one is recorded, so the choice follows the place, the settings and the PC.
//!
//! The engine hands the memory for commands out in the jobs' order: the first one that is not done can always go on, one far behind it waits until those
//! before it are done. Were every thread in a job it took ahead of its turn, the first one could wait in the ring for them, and they for it. So half of
//! the threads keep the order.
//!
//! Whoever records a job goes before the engine's other threads as long as it does ([`raise`]): the engine's workers stand above its recording
//! threads, and pushed the lighting's off its processor twelve times a frame. A short job needs it as much, as the card gets its list no sooner than
//! those before it. (In three pairs of flights through the city on 12 threads the slowest hundredth of the input's delay was 2 to 7 ms shorter.) It is
//! raised to the engine's highest and no further, also where a long one goes above that.
//!
//! Behind each job it goes back to its own rank, and asks for the next one from below the workers. With `FRUKI_MOTOR_PC_RECORDERS_STAY_UP` (on by
//! itself where [`crate::render::copies_measured`] says so) it keeps the engine's highest from its first job on. Between two jobs that can save what threads
//! are not at work there: the log has it, apart from what they do there. (A thread that is woken for a frame's first job stands higher then too, and that
//! is not counted.) It was measured together with the copies' quicker ways and nowhere else; the one time it was alone, whoever handed lists over took
//! longer for it, and frames were no shorter.
//!
//! The thread that draws and queues the jobs stands no higher than the workers. With `FRUKI_MOTOR_PC_DRAW_STANDS_UP=1` (on trial, not measured) it has
//! the engine's highest rank from the first frame on that it ended itself. Most likely that saves nothing: Windows lifts any thread it wakes, and takes
//! that back step by step with each turn at a processor the thread uses up, so just woken it should go before workers that have run for a while already.
//!
//! `FRUKI_MOTOR_PC_JOB_ORDER=0` leaves all of it but that thread as the engine has it. What was measured is in the log either way, and
//! costs the same either way: for each job Windows is asked twice how long the thread ran, once with the ring locked.
use std::cell::Cell;
use std::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering::*};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::Instant;

use fruki_game::hooks::{Hooks, PhaseRing};
use windows::Win32::System::Threading::{
    GetCurrentThread, GetThreadPriority, SetThreadPriority, THREAD_PRIORITY, THREAD_PRIORITY_HIGHEST, THREAD_PRIORITY_TIME_CRITICAL,
};

use crate::render::tick::{At, Sum};

/// The engine numbers its kinds of jobs; there are fewer than so many. And no more than so many wait at once.
const KINDS: usize = 256;
const MOST: usize = 128;

/// The least a job has to take to go ahead of its turn (microseconds): a shorter one cannot hold the frame up by much, wherever it stands.
const LONG: u32 = 3_000;

/// What is known of a kind of job, in microseconds; moments are counted from when the frame's first job was queued.
#[derive(Default)]
struct Kind {
    /// How long it takes to record, on average (nought: none was recorded yet).
    takes: AtomicU32,
    /// When a thread took it last, and from when on it can begin.
    taken: AtomicU32,
    ready: AtomicU32,
    /// When it begins, on average: for the log.
    begins: AtomicU32,
}

/// A job a thread took out of the ring.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Took {
    kind: usize,
    /// Others were before it.
    ahead: bool,
}

thread_local! {
    /// The job this thread is about to record.
    static TOOK: Cell<Option<Took>> = const { Cell::new(None) };
    /// When it was done with one, until it asks for the next.
    static DONE: Cell<Option<At>> = const { Cell::new(None) };
    /// What lay between that one and the job it took, until it records it: the ring is locked when it asks, and is not held for the sums.
    static APART: Cell<Option<(u64, u64)>> = const { Cell::new(None) };
    /// When it ended a frame, if it is the one that draws, until it queues the first job of the next.
    static ENDED: Cell<Option<At>> = const { Cell::new(None) };
}

/// Not at work for longer than this between two jobs (microseconds), and the thread had lost its processor, or stood before a lock.
const LATE: u64 = 50;

/// The frames since the last line in the log.
struct Tally {
    frames: u32,
    jobs: u64,
    /// How many were done within each tenth of a millisecond.
    done: [u32; 600],
    /// Until the next frame's first job was queued, all together (microseconds), and until the frame's end, which is a part of it.
    rest: u64,
    to_end: u64,
    /// How often each kind was the last one done.
    last: [u32; KINDS],
}

impl Tally {
    const NONE: Tally = Tally { frames: 0, jobs: 0, done: [0; 600], rest: 0, to_end: 0, last: [0; KINDS] };

    /// So many of a hundred frames were done after so many milliseconds.
    fn within(&self, of_hundred: u32) -> f32 {
        let wanted = (self.frames * of_hundred).div_ceil(100);
        let mut seen = 0;
        let at = self.done.iter().position(|n| {
            seen += n;
            seen >= wanted
        });
        at.unwrap_or(self.done.len()) as f32 / 10.0
    }
}

struct State {
    ring: &'static PhaseRing,
    names: &'static [(u32, &'static str)],
    /// The engine's function that locks the ring, and its count of recording threads.
    lock: usize,
    threads: usize,
    /// Whether anything is changed.
    on: bool,
    kinds: [Kind; KINDS],
    since: Instant,
    /// The frame under way: when its first job was queued (microseconds after `since`), how many there are, and which was done last, and when: that times
    /// 256, and its kind.
    began: AtomicU64,
    jobs: AtomicU32,
    last: AtomicU32,
    /// When the frame ended (microseconds after `since`; nought: not yet).
    over: AtomicU64,
    /// How many threads are in a job they took ahead of its turn.
    ahead: AtomicU32,
    tally: Mutex<Tally>,
    /// From the end of a job until its thread has the next one, without the sleep of one that finds none. The thread may have work of the engine's there
    /// (and of ours, if a list ends), so how long it is says little: only while it is not at work may it wait for a processor.
    between: Sum,
    /// How often it was not at work for longer than [`LATE`] there.
    late: AtomicU64,
    /// From a frame's end until the first job of the next one is queued, where one thread does both.
    drawing: Sum,
    /// Whether a thread stands as high as the engine's highest behind its job too, and behind how many it did since the last line in the log.
    stay_up: bool,
    stayed: AtomicU64,
    /// Whether the thread that draws is given that rank, and how often it was (since the start: it keeps it).
    draw_up: bool,
    lifted: AtomicU64,
}

static STATE: OnceLock<State> = OnceLock::new();
/// The engine's functions these stand in for.
static RECORD: AtomicUsize = AtomicUsize::new(0);
static MADE: AtomicUsize = AtomicUsize::new(0);

/// A job that waits.
#[derive(Clone, Copy, Debug, Default)]
struct Waits {
    takes: u32,
    ready: bool,
}

/// Which of the jobs that wait (the oldest first) one of `threads` threads is to record now: the oldest, unless there is one that can begin and takes at
/// least [`LONG`], and at least half as long as the rest would keep the others busy. (How long a job takes has in it what its thread stood, so the rest
/// looks longer than it is, and what begins just in time ends the frame.) The longest of those, if there are several.
fn choice(waits: &[Waits], threads: u32) -> usize {
    let all: u64 = waits.iter().map(|w| u64::from(w.takes)).sum();
    let others = 2 * u64::from(threads.max(2) - 1);
    let mut chosen = (0, LONG - 1);
    for (k, w) in waits.iter().enumerate() {
        if w.ready && w.takes > chosen.1 && u64::from(w.takes) * others >= all - u64::from(w.takes) {
            chosen = (k, w.takes);
        }
    }
    chosen.0
}

/// From when on a job can begin, after one that was thought to at `before` was taken at `taken` and began at `began`. If its thread stood in between it could
/// not sooner. One that began at once may have been ready for longer: a little earlier is tried the next time.
fn ready_at(before: u32, taken: u32, began: u32) -> u32 {
    const STOOD: u32 = 300;
    if began > taken.saturating_add(STOOD) {
        if before == 0 { began } else { before - before / 4 + began / 4 }
    } else {
        let at = before.min(began);
        at - at.div_ceil(64)
    }
}

/// The average `before` (nought: there is none) with another reading: an eighth of it, and one far longer than usual counts as four times that.
fn average(before: u32, now: u32) -> u32 {
    if before == 0 {
        return now;
    }
    let now = now.min(before.saturating_mul(4).max(1_000));
    (before - before / 8).saturating_add(now / 8)
}

/// Puts one of the pointers a ring of `len` at `slots` holds behind `read`, the one last taken, in front of the others there, which keep their order.
///
/// # Safety
/// `slots` points to `len` pointers that nobody else touches now, and `read` and `chosen` are below `len`.
unsafe fn put_first(slots: *mut usize, len: usize, read: usize, chosen: usize) {
    // SAFETY (all of it): below `len`, by contract.
    let at = |k: usize| unsafe { slots.add((read + 1 + k) % len) };
    unsafe {
        let job = at(chosen).read();
        for k in (0..chosen).rev() {
            at(k + 1).write(at(k).read());
        }
        at(0).write(job);
    }
}

/// The rank of a thread that goes before the engine's. (Where there are few processors the driver's own threads need one too, and the engine's stand lower.)
pub(crate) fn above_the_rest() -> THREAD_PRIORITY {
    static RANK: OnceLock<THREAD_PRIORITY> = OnceLock::new();
    *RANK.get_or_init(|| if std::thread::available_parallelism().map_or(1, |n| n.get()) > 12 { THREAD_PRIORITY_TIME_CRITICAL } else { THREAD_PRIORITY_HIGHEST })
}

/// The calling thread goes before the engine's others from now on. What it was before, if it has to be put back.
pub(crate) fn raise(long: bool) -> Option<i32> {
    let rank = if long { above_the_rest() } else { THREAD_PRIORITY_HIGHEST };
    // SAFETY: the calling thread's own.
    unsafe {
        let me = GetCurrentThread();
        let own = GetThreadPriority(me);
        ((-15..rank.0).contains(&own) && SetThreadPriority(me, rank).is_ok()).then_some(own)
    }
}

fn rank() -> i32 {
    // SAFETY: the calling thread's own.
    unsafe { GetThreadPriority(GetCurrentThread()) }
}

/// The calling thread asked for a job: it has `another`, or there is none, and it goes to sleep.
fn asked(another: bool) {
    APART.set(DONE.take().filter(|_| another).map(|done| At::now().since(&done)));
}

impl State {
    fn new(ring: &'static PhaseRing, names: &'static [(u32, &'static str)], lock: usize, threads: usize, on: bool) -> State {
        State {
            ring,
            names,
            lock,
            threads,
            on,
            kinds: [const { Kind { takes: AtomicU32::new(0), taken: AtomicU32::new(0), ready: AtomicU32::new(0), begins: AtomicU32::new(0) } }; KINDS],
            since: Instant::now(),
            began: AtomicU64::new(0),
            jobs: AtomicU32::new(0),
            last: AtomicU32::new(0),
            over: AtomicU64::new(0),
            ahead: AtomicU32::new(0),
            tally: Mutex::new(Tally::NONE),
            between: Sum::default(),
            late: AtomicU64::new(0),
            drawing: Sum::default(),
            stay_up: false,
            stayed: AtomicU64::new(0),
            draw_up: false,
            lifted: AtomicU64::new(0),
        }
    }

    fn clock(&self) -> u64 {
        self.since.elapsed().as_micros() as u64
    }

    /// Microseconds since the frame's first job was queued.
    fn now(&self) -> u32 {
        u32::try_from(self.clock().saturating_sub(self.began.load(Relaxed))).unwrap_or(u32::MAX)
    }

    /// The first job of another frame is queued: all of the one before are done.
    fn begins(&self) {
        let now = self.clock();
        let (before, last, jobs) = (self.began.swap(now, Relaxed), self.last.swap(0, Relaxed), self.jobs.swap(0, Relaxed));
        let over = self.over.swap(0, Relaxed);
        let done = last / 256;
        // (Not what lies between two worlds.)
        if done == 0 || now - before > 1_000_000 {
            return;
        }
        let mut t = self.tally.lock().unwrap_or_else(PoisonError::into_inner);
        t.frames += 1;
        t.jobs += u64::from(jobs);
        let slot = (done as usize / 100).min(t.done.len() - 1);
        t.done[slot] += 1;
        t.rest += (now - before).saturating_sub(u64::from(done));
        t.to_end += over.saturating_sub(before + u64::from(done));
        t.last[last as usize % 256] += 1;
    }

    /// The calling thread queues a frame's first job. It is the one that draws if it ended the frame before too.
    fn draws(&self) {
        let Some(ended) = ENDED.take() else { return };
        let apart = At::now().since(&ended);
        // (Not what lies between two worlds.)
        if apart.0 <= 1_000_000 {
            self.drawing.add(apart);
        }
        if self.draw_up && raise(false).is_some() {
            self.lifted.fetch_add(1, Relaxed);
        }
    }

    /// A thread has locked the ring at `ring` to take a job: puts the one it is to take in front. That one, unless there is none.
    ///
    /// # Safety
    /// The engine's ring, locked by the calling thread, and its jobs.
    unsafe fn take(&self, ring: usize) -> Option<Took> {
        let r = self.ring;
        let now = self.now();
        // SAFETY (all of it): by contract. A job is a record that stays, with its kind's number in it.
        unsafe {
            let count = ((ring + r.count_at) as *const u32).read_volatile() as usize;
            let read = ((ring + r.read_at) as *const u32).read_volatile() as usize;
            if !(1..=r.len).contains(&count) || read >= r.len {
                return None;
            }
            let slots = (ring - r.slots_before) as *mut usize;
            let job = |k: usize| slots.add((read + 1 + k) % r.len).read();
            let kind = |job: usize| ((job + r.task_id) as *const u32).read() as usize;
            // Up to the first that is none: behind a frame's jobs there is one for each thread, which sends it to sleep until the next frame.
            let mut waits = [Waits::default(); MOST];
            let mut n = 0;
            while n < count.min(MOST) && job(n) != 0 {
                if let Some(k) = self.kinds.get(kind(job(n))) {
                    waits[n] = Waits { takes: k.takes.load(Relaxed), ready: k.ready.load(Relaxed) <= now };
                }
                n += 1;
            }
            if n == 0 {
                return None;
            }
            let threads = (self.threads as *const u32).read_volatile();
            let chosen = if self.on && self.ahead.load(Relaxed) < threads / 2 { choice(&waits[..n], threads) } else { 0 };
            if chosen > 0 {
                put_first(slots, r.len, read, chosen);
                self.ahead.fetch_add(1, Relaxed);
            }
            let kind = kind(job(0));
            self.kinds.get(kind)?.taken.store(now, Relaxed);
            Some(Took { kind, ahead: chosen > 0 })
        }
    }

    /// The job a thread took is recorded now, by `f`.
    fn record<T>(&self, took: Took, f: impl FnOnce() -> T) -> T {
        let kind = &self.kinds[took.kind];
        let began = self.now();
        if let Some((all, ran)) = APART.take() {
            self.between.add((all, ran));
            self.late.fetch_add(u64::from(all.saturating_sub(ran) > LATE), Relaxed);
        }
        kind.ready.store(ready_at(kind.ready.load(Relaxed), kind.taken.load(Relaxed), began), Relaxed);
        kind.begins.store(average(kind.begins.load(Relaxed), began.max(1)), Relaxed);
        let own = if self.on { raise(kind.takes.load(Relaxed) >= LONG) } else { None };
        let answer = f();
        // (Before it has its own rank again, for then it may lose its processor.)
        DONE.set(Some(At::now()));
        if let Some(own) = own {
            let back = if self.stay_up { own.max(THREAD_PRIORITY_HIGHEST.0) } else { own };
            // SAFETY: the calling thread's own.
            let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY(back)) };
        }
        // (Windows may not have let it.)
        if self.on && self.stay_up && rank() >= THREAD_PRIORITY_HIGHEST.0 {
            self.stayed.fetch_add(1, Relaxed);
        }
        let ended = self.now();
        // (Two threads with jobs of the same kind may lose one of two readings: it is an average of many.)
        kind.takes.store(average(kind.takes.load(Relaxed), ended.saturating_sub(began).max(1)), Relaxed);
        self.last.fetch_max(ended.min(u32::MAX / 256) * 256 + took.kind as u32, Relaxed);
        if took.ahead {
            self.ahead.fetch_sub(1, Relaxed);
        }
        answer
    }

    fn name(&self, kind: usize) -> String {
        self.names.iter().find(|(id, _)| *id as usize == kind).map_or_else(|| format!("job {kind}"), |(_, name)| name.to_string())
    }

    fn line(&self) -> Option<String> {
        let t = std::mem::replace(&mut *self.tally.lock().unwrap_or_else(PoisonError::into_inner), Tally::NONE);
        if t.frames == 0 {
            return None;
        }
        let mut last: Vec<_> = t.last.iter().enumerate().filter(|(_, n)| **n > 0).collect();
        last.sort_by_key(|(_, n)| std::cmp::Reverse(**n));
        let last: Vec<_> = last.iter().take(4).map(|(k, n)| format!("{} {:.0} %", self.name(*k), f64::from(**n) * 100.0 / f64::from(t.frames))).collect();
        let ms = |us: &AtomicU32| f64::from(us.load(Relaxed)) / 1000.0;
        let mut long: Vec<_> = self.kinds.iter().enumerate().collect();
        long.sort_by_key(|(_, k)| std::cmp::Reverse(k.takes.load(Relaxed)));
        let long: Vec<_> = long.iter().take(6).map(|(n, k)| format!("{} {:.1} ms from {:.1}", self.name(*n), ms(&k.takes), ms(&k.begins))).collect();
        let (times, [each, works, waits, longest]) = self.between.take();
        let a_frame = |n: u64| n as f64 / f64::from(t.frames);
        let between = format!(
            "from a job's end until its thread had the next {:.0} us, {:.0} of them at work and {:.0} not ({:.0} times a frame, {:.1} of them not at work for over {LATE} us, \
             the longest {longest:.1} ms)",
            each * 1000.0,
            works * 1000.0,
            waits * 1000.0,
            a_frame(times),
            a_frame(self.late.swap(0, Relaxed)),
        );
        let drawing = match self.drawing.take() {
            (0, _) => "no thread ended a frame and queued the next one's first job".to_string(),
            (n, [each, works, ..]) => {
                format!("from a frame's end until its thread queued the next one's first job {each:.1} ms, {works:.1} of them at work ({n} times)")
            }
        };
        let stay = if self.stay_up { format!("on, {} jobs ended so", self.stayed.swap(0, Relaxed)) } else { "off".to_string() };
        let draw = if self.draw_up { format!("on, raised {} times since the start", self.lifted.load(Relaxed)) } else { "off".to_string() };
        Some(format!(
            "recording{}: {} frames of {:.0} jobs; all done {:.1} ms after the first was queued (half of the frames; 9 of 10 {:.1}, 99 of 100 {:.1}), and {:.1} ms until the \
             next frame's, {:.1} of them before the frame's end; last done: {}; the longest: {}; {between}; {drawing}; threads stay up behind a job: {stay}; \
             the one that draws stands up: {draw}",
            if self.on { "" } else { " in the engine's order" },
            t.frames,
            t.jobs as f64 / f64::from(t.frames),
            t.within(50),
            t.within(90),
            t.within(99),
            a_frame(t.rest) / 1000.0,
            a_frame(t.to_end) / 1000.0,
            last.join(", "),
            long.join(", "),
        ))
    }
}

/// How the recording of the frames since the last time went, for the log.
pub(crate) fn line() -> Option<String> {
    STATE.get()?.line()
}

/// The thread that draws is through with a frame: the calling one.
pub(crate) fn frame_ended() {
    ENDED.set(Some(At::now()));
    if let Some(s) = STATE.get() {
        s.over.store(s.clock(), Relaxed);
    }
}

/// In place of the engine's `(job, record, number, index, count)`: a job is about to be queued, as the frame's `index`th.
extern "system" fn made(job: usize, record: usize, number: u32, index: u32, count: u32) {
    // SAFETY: the function this stands in for, with its arguments.
    unsafe { std::mem::transmute::<usize, extern "system" fn(usize, usize, u32, u32, u32)>(MADE.load(Acquire))(job, record, number, index, count) };
    if let Some(s) = STATE.get() {
        if index == 0 {
            super::object_room::look();
            s.begins();
            s.draws();
        }
        s.jobs.fetch_add(1, Relaxed);
    }
}

/// In place of the call a recording thread locks the ring with to take a job.
extern "system" fn lock_to_take(ring: usize) -> usize {
    let s = STATE.get().expect("there before the engine runs");
    // SAFETY: the function the call was to, with its argument.
    let answer = unsafe { std::mem::transmute::<usize, extern "system" fn(usize) -> usize>(s.lock)(ring) };
    // SAFETY: the engine's ring, locked now.
    let took = unsafe { s.take(ring) };
    asked(took.is_some());
    TOOK.set(took);
    answer
}

/// In place of the engine's call of a job.
extern "system" fn record(what: usize) -> u64 {
    // SAFETY: the function this stands in for, with its argument.
    let engines = || unsafe { std::mem::transmute::<usize, extern "system" fn(usize) -> u64>(RECORD.load(Acquire))(what) };
    // (The render thread has some of its own, which never were in the ring.)
    match (STATE.get(), TOOK.take()) {
        (Some(s), Some(took)) => s.record(took, engines),
        _ => engines(),
    }
}

/// # Safety
/// See [`super::install`].
pub(super) unsafe fn install(base: usize, hooks: &'static Hooks) -> Result<(), String> {
    const WHAT: &str = "the recording jobs' order";
    let phases = super::known(hooks.render_phases.as_ref(), WHAT)?;
    let ring = &phases.ring;
    let on = std::env::var("FRUKI_MOTOR_PC_JOB_ORDER").map_or(true, |v| v.trim() != "0");
    let to = i32::from_le_bytes(ring.take.bytes[1..].try_into().expect("four bytes"));
    let lock = (base + ring.take.rva + 5).wrapping_add_signed(to as isize);
    let asked = |name: &str| std::env::var(name).is_ok_and(|v| v.trim() == "1");
    let mut state = State::new(ring, phases.names, lock, base + ring.threads, on);
    state.stay_up = crate::render::switched("FRUKI_MOTOR_PC_RECORDERS_STAY_UP", crate::render::copies_measured());
    state.draw_up = asked("FRUKI_MOTOR_PC_DRAW_STANDS_UP");
    let _ = STATE.set(state);
    // SAFETY (all of it): by contract; ours take and give what the engine's do.
    unsafe {
        super::before(base, &phases.invoke, record as *const () as usize, &RECORD, WHAT)?;
        super::before(base, &ring.task_init, made as *const () as usize, &MADE, WHAT)?;
        fruki_loader::call_site(base + ring.take.rva, &ring.take.bytes, lock_to_take as *const () as usize)
            .map_err(|e| format!("the engine: {WHAT} at +{:#x}: {e}", ring.take.rva))?;
    }
    tracing::info!("the engine: {}", if on { "the longest recording jobs go first" } else { "its recording jobs keep their order" });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ready(takes: &[u32]) -> Vec<Waits> {
        takes.iter().map(|&takes| Waits { takes, ready: true }).collect()
    }

    /// Eight threads that each take their next job when they are done with one: when the last is done, and when the first dozen of the ring are. Each job:
    /// how long it takes, and from when on it can begin.
    fn frame(jobs: &[(u32, u32)], order: bool) -> (u32, u32) {
        let mut waits: Vec<_> = jobs.iter().copied().enumerate().collect();
        // Until when each is busy, and whether with a job taken ahead of its turn.
        let mut threads = [(0u32, false); 8];
        let mut first = 0;
        while !waits.is_empty() {
            let free = (0..8).min_by_key(|&i| threads[i].0).unwrap();
            let now = threads[free].0;
            threads[free].1 = false;
            let asked: Vec<_> = waits.iter().map(|&(_, (takes, from))| Waits { takes, ready: from <= now }).collect();
            let k = if order && threads.iter().filter(|t| t.1).count() < 4 { choice(&asked, 8) } else { 0 };
            let (place, (takes, from)) = waits.remove(k);
            threads[free] = (now.max(from) + takes, k > 0);
            if place < 12 {
                first = first.max(threads[free].0);
            }
        }
        (threads.iter().map(|t| t.0).max().unwrap(), first)
    }

    #[test]
    fn the_lighting_no_longer_ends_the_frame() {
        // The city as measured (tenths of a millisecond), in the ring's order: the lighting (98) and the water (65), which can begin after 2.7 ms.
        let city = [
            20, 7, 2, 7, 8, 16, 31, 5, 10, 36, 19, 14, 11, 7, 5, 29, 23, 3, 2, 5, 5, 5, 5, 27, 11, 4, 23, 16, 98, 11, 65, 22, 21, 14, 17, 5,
        ];
        let jobs: Vec<_> = city.iter().map(|&t| (t * 100, if t == 65 { 2_700 } else { 0 })).collect();
        let ((before, first_before), (after, first_after)) = (frame(&jobs, false), frame(&jobs, true));
        assert!(before >= 12_000, "{before}");
        assert!(after <= 10_300, "{after}: no longer than its longest job, or hardly");
        assert!(first_after <= first_before + 1_500, "what the card runs first is not much later: {first_after} and {first_before}");
    }

    #[test]
    fn the_longest_goes_first_and_the_rest_keep_their_order() {
        let mut waits = ready(&[1_600, 500, 5_200, 900, 11_000, 1_200, 8_300, 2_700, 3_300]);
        for next in [11_000, 8_300, 5_200, 3_300] {
            let k = choice(&waits, 8);
            assert_eq!(waits.remove(k).takes, next);
        }
        assert_eq!(choice(&waits, 8), 0, "then the engine's own");
        // One that cannot begin yet is not taken for it.
        let mut waits = ready(&[1_600, 9_000, 4_000]);
        waits[1].ready = false;
        assert_eq!(choice(&waits, 8), 2);
    }

    #[test]
    fn nothing_is_moved_without_need() {
        let choice = |takes: &[u32], threads: u32| choice(&ready(takes), threads);
        assert_eq!(choice(&[], 8), 0);
        assert_eq!(choice(&[500], 8), 0);
        assert_eq!(choice(&[0, 0, 0], 8), 0, "nothing is known yet");
        assert_eq!(choice(&[200, 2_900], 8), 0, "short ones, however few there are");
        assert_eq!(choice(&[4_000; 16], 8), 0, "the others are busy for longer still");
        assert_eq!(choice(&[4_000, 4_000], 8), 0, "the oldest of equally long ones");
        assert_eq!(choice(&[100, 4_000, 4_000], 8), 1);
        assert_eq!(choice(&[100, 4_000], 0), 1, "a count of threads that cannot be");
    }

    #[test]
    fn when_a_job_can_begin_is_learnt() {
        assert_eq!(ready_at(0, 100, 150), 0, "it began when it was taken: no reason to think it has to wait");
        assert_eq!(ready_at(0, 100, 4_100), 4_100, "its thread stood for 4 ms");
        assert_eq!(ready_at(4_000, 100, 4_400), 4_100);
        let at = ready_at(4_000, 4_050, 4_100);
        assert!((3_900..4_000).contains(&at), "{at}: taken when it could begin: a little earlier next time");
        assert_eq!(ready_at(4_000, 9_000, 9_010), at);
        for start in [0, 9_000] {
            let mut ready = start;
            for _ in 0..200 {
                ready = ready_at(ready, ready, ready.max(4_000));
            }
            assert!((3_500..=4_000).contains(&ready), "{ready} from {start}: it settles near the moment it can");
        }
    }

    #[test]
    fn the_average_follows_and_one_hitch_does_not_throw_it() {
        assert_eq!((average(0, 5_000), average(8_000, 8_000), average(8_000, 1_000_000)), (5_000, 8_000, 11_000));
        let after = |from: u32, to: u32, n: u32| (0..n).fold(from, |a, _| average(a, to));
        assert!((9_500..=10_000).contains(&after(2_000, 10_000, 40)));
        assert!(after(1, 6_000, 60) > 5_000, "from next to nothing it still grows");
    }

    /// A ring as the engine has it, and jobs that say no more than their kind.
    struct Ring {
        words: Vec<usize>,
        jobs: Vec<Box<[u32; 4]>>,
        state: State,
    }

    impl Ring {
        fn new(read: u32, on: bool) -> Ring {
            let phases = super::super::places().unwrap().render_phases.as_ref().unwrap();
            let threads = Box::leak(Box::new(8u32));
            let state = State::new(&phases.ring, phases.names, 0, std::ptr::from_ref(threads) as usize, on);
            let mut ring = Ring { words: vec![0; phases.ring.len + 8], jobs: Vec::new(), state };
            ring.set(phases.ring.read_at, read);
            ring
        }

        fn lock(&self) -> usize {
            self.words.as_ptr() as usize + self.state.ring.slots_before
        }

        fn at(&self, offset: usize) -> u32 {
            // SAFETY: words of ours.
            unsafe { ((self.lock() + offset) as *const u32).read() }
        }

        fn set(&mut self, offset: usize, value: u32) {
            let at = (self.words.as_mut_ptr() as usize + self.state.ring.slots_before + offset) as *mut u32;
            // SAFETY: as above.
            unsafe { at.write(value) };
        }

        /// As the render thread queues them; `None`: a thread that takes it is to sleep.
        fn queue(&mut self, kinds: &[Option<u32>]) {
            let r = self.state.ring;
            for kind in kinds {
                let (read, count) = (self.at(r.read_at) as usize, self.at(r.count_at));
                self.words[(read + 1 + count as usize) % r.len] = kind.map_or(0, |kind| {
                    let mut job = Box::new([0u32; 4]);
                    job[r.task_id / 4] = kind;
                    let at = job.as_ptr() as usize;
                    self.jobs.push(job);
                    at
                });
                self.set(r.count_at, count + 1);
            }
        }

        /// What a thread of the engine's does once it has the lock: the kind of job it has then, and what we think it has.
        fn take(&mut self) -> (Option<u32>, Option<Took>) {
            let r = self.state.ring;
            // SAFETY: a ring of ours.
            let took = unsafe { self.state.take(self.lock()) };
            let read = (self.at(r.read_at) + 1) % r.len as u32;
            self.set(r.read_at, read);
            self.set(r.count_at, self.at(r.count_at) - 1);
            let job = self.words[read as usize];
            // SAFETY: a job of ours.
            ((job != 0).then(|| unsafe { ((job + r.task_id) as *const u32).read() }), took)
        }

        fn takes(&self, kinds: &[(usize, u32)]) {
            kinds.iter().for_each(|&(kind, us)| self.state.kinds[kind].takes.store(us, Relaxed));
        }
    }

    #[test]
    fn threads_get_the_longest_across_the_rings_end_and_never_one_of_the_next_frame() {
        for read in [0, 60, 124, 127] {
            let mut ring = Ring::new(read, true);
            ring.takes(&[(1, 10_000), (11, 7_000), (90, 400), (68, 700), (4, 3_100)]);
            ring.queue(&[Some(90), Some(68), Some(68), Some(11), Some(90), Some(1), Some(4), None, None, Some(1)]);
            let kinds: Vec<_> = (0..10).map(|_| ring.take()).collect();
            let took = |kind: usize, ahead| (Some(kind as u32), Some(Took { kind, ahead }));
            assert_eq!(
                kinds,
                [took(1, true), took(11, true), took(4, true), took(90, false), took(68, false), took(68, false), took(90, false), (None, None), (None, None), took(1, false)],
                "from {read}"
            );
            assert_eq!(ring.state.ahead.load(Relaxed), 3);
        }
        // Switched off, nothing moves.
        let mut ring = Ring::new(3, false);
        ring.takes(&[(1, 10_000)]);
        ring.queue(&[Some(90), Some(1)]);
        assert_eq!([ring.take().0, ring.take().0], [Some(90), Some(1)]);
    }

    #[test]
    fn half_of_the_threads_keep_the_order() {
        let mut ring = Ring::new(9, true);
        ring.takes(&[(1, 9_000), (2, 8_000), (3, 7_000), (4, 6_000), (5, 5_000), (90, 10)]);
        ring.queue(&[Some(90), Some(90), Some(5), Some(4), Some(3), Some(2), Some(1)]);
        let took: Vec<_> = (0..4).map(|_| ring.take().1.unwrap()).collect();
        assert_eq!(took.iter().map(|t| t.kind).collect::<Vec<_>>(), [1, 2, 3, 4]);
        assert_eq!(ring.take().1, Some(Took { kind: 90, ahead: false }), "four of eight are ahead");
        // One of them is done.
        ring.state.record(took[2], || ());
        assert_eq!(ring.take().1, Some(Took { kind: 5, ahead: true }));
        assert_eq!(ring.take().1, Some(Took { kind: 90, ahead: false }));
    }

    #[test]
    fn whoever_records_a_job_goes_before_others_until_it_is_done() {
        let ring = Ring::new(0, true);
        ring.takes(&[(1, LONG), (2, LONG - 1)]);
        let own = rank();
        for (kind, raised) in [(1, above_the_rest()), (2, THREAD_PRIORITY_HIGHEST)] {
            assert_eq!(ring.state.record(Took { kind, ahead: false }, rank), raised.0);
            assert_eq!(rank(), own);
        }
        let off = Ring::new(0, false);
        off.takes(&[(1, LONG)]);
        assert_eq!(off.state.record(Took { kind: 1, ahead: false }, rank), own);
    }

    #[test]
    fn whoever_stays_up_keeps_the_engines_highest_behind_a_job() {
        // (On a thread of its own, which keeps that rank.)
        let stays = || {
            let mut ring = Ring::new(0, true);
            ring.state.stay_up = true;
            ring.takes(&[(1, LONG), (2, LONG - 1)]);
            assert!(rank() < THREAD_PRIORITY_HIGHEST.0);
            for (kind, raised) in [(2, THREAD_PRIORITY_HIGHEST), (1, above_the_rest()), (2, THREAD_PRIORITY_HIGHEST)] {
                assert_eq!(ring.state.record(Took { kind, ahead: false }, rank), raised.0);
                assert_eq!(rank(), THREAD_PRIORITY_HIGHEST.0, "and never above it between two");
            }
            // One that does not stand there behind its job is not counted.
            // SAFETY: the calling thread's own.
            let lowered = || unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY(0)) };
            ring.state.record(Took { kind: 2, ahead: false }, lowered).unwrap();
            assert_eq!(rank(), 0);
            ring.state.stayed.load(Relaxed)
        };
        assert_eq!(std::thread::spawn(stays).join().unwrap(), 3);
    }

    #[test]
    fn only_a_thread_that_ends_frames_stands_up_to_draw() {
        // (As above.)
        let draws = || {
            let mut ring = Ring::new(0, true);
            let own = rank();
            assert!(own < THREAD_PRIORITY_HIGHEST.0);
            frame_ended();
            ring.state.draws();
            assert_eq!(rank(), own, "switched off");
            ring.state.draw_up = true;
            ring.state.draws();
            assert_eq!(rank(), own, "it ended no frame since");
            for _ in 0..3 {
                frame_ended();
                ring.state.draws();
                assert_eq!(rank(), THREAD_PRIORITY_HIGHEST.0);
            }
            ring.state.lifted.load(Relaxed)
        };
        assert_eq!(std::thread::spawn(draws).join().unwrap(), 1, "once: it stays there");
    }

    #[test]
    fn the_log_says_what_ended_the_frames() {
        let ring = Ring::new(0, true);
        let s = &ring.state;
        assert_eq!(s.line(), None);
        for _ in 0..4 {
            s.begins();
            s.jobs.store(2, Relaxed);
            s.record(Took { kind: 200, ahead: false }, || ());
            s.record(Took { kind: 1, ahead: false }, || std::thread::sleep(std::time::Duration::from_millis(3)));
        }
        s.begins();
        let line = s.line().unwrap();
        assert!(line.starts_with("recording: 4 frames of 2 jobs; all done "), "{line}");
        assert!(line.contains("last done: lighting 100 %; the longest: lighting "), "{line}");
        assert_eq!(s.line(), None);
    }

    #[test]
    fn the_log_says_how_long_threads_are_without_a_job() {
        let ring = Ring::new(0, true);
        let s = &ring.state;
        let pause = || std::thread::sleep(std::time::Duration::from_millis(3));
        let job = || s.record(Took { kind: 200, ahead: false }, || ());
        // The thread has a job, and stands before it has another; then there is none, and it sleeps until the next frame.
        s.begins();
        asked(true);
        job();
        pause();
        asked(true);
        job();
        asked(false);
        pause();
        asked(true);
        job();
        assert_eq!(s.late.load(Relaxed), 1, "only what lay between the two");
        // Another works there for longer than that, and hardly stands; a third stands.
        for (apart, late) in [((400, 390), 1), ((400, 340), 2)] {
            APART.set(Some(apart));
            job();
            assert_eq!(s.late.load(Relaxed), late, "{apart:?}");
        }
        // The frame ends some time behind its last job, and this thread queues the next one's first; another thread that queues ended none.
        pause();
        frame_ended();
        s.over.store(s.clock(), Relaxed);
        std::thread::scope(|scope| scope.spawn(|| s.draws()).join()).unwrap();
        pause();
        s.draws();
        s.draws();
        s.begins();
        let (rest, to_end) = {
            let t = s.tally.lock().unwrap();
            (t.rest, t.to_end)
        };
        assert!(to_end >= 2_900 && rest >= to_end + 2_900, "{to_end} of {rest}: both stretches, and no more");
        let line = s.line().unwrap();
        assert!(line.contains(" not (3 times a frame, 2.0 of them not at work for over 50 us, the longest "), "{line}");
        assert!(line.contains("; from a frame's end until its thread queued the next one's first job "), "{line}");
        assert!(line.contains(" of them at work (1 times)"), "{line}");
    }
}
