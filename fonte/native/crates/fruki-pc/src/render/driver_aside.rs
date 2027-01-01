//! The driver's compiles behind the game go on on the slow cores of a processor that has two kinds (`FRUKI_MOTOR_DRIVER_ASIDE`).
//!
//! For minutes after pipelines were made or read the driver compiles their programs again, better fitted to how they are used, on idle threads of
//! Direct3D's ("D3D Background Thread N"). They run where a processor has nothing else to do: that may be the other half of a core the engine's
//! threads run on, and on a laptop the power they take is the card's too. So they are kept to the slow cores, in Windows' efficiency mode, by
//! themselves where there are [`ENOUGH`] of those or more: of fewer, the engine's own threads need each. A processor of one kind of core has none,
//! and nothing is moved there. No thread of the engine's or of ours is touched. The compiles end later, so for longer the card runs what the first
//! one made, and the driver's files are longer in memory: those go back to Windows only once these threads have been still for a while
//! ([`crate::system::trim`]).
//!
//! An RTX 4070 Laptop with 22 processors, measured by OreoFR: 1, 0 and 6 frames of a run's three laps over 50 ms with this, against 6, 3 and 13 in the
//! run before and 13, 6 and 28 in the one after, at as many frames a second. Nobody has measured it with this program.
//!
//! After OreoFR (Mandy), GPL-3.0-or-later.
//!
//! `FRUKI_MOTOR_DRIVER_ASIDE=one` is a trial of ours for any processor. On a Ryzen 5 5600X, whose cores are all alike, several of those threads were
//! ready to run at any moment of a tour through the city and took 0.45 of a processor's time between them. With it they all keep to one processor, the
//! last this program may use (of the slow ones, if there are any), in efficiency mode and at the lowest priority: one of them runs at a time, and the
//! other halves of all the other cores are the game's. A pipeline a draw waits for is compiled on the thread that asks the driver for it and not on
//! these, but what they make goes into Windows' file, and whoever looks for a program there waits at its lock (`docs/PC_RENDER.md`, "Pipelines before
//! play"). One of them could have it and stand in line for its processor. So while a draw waits for a pipeline they are as they were
//! ([`while_a_draw_waits`]), and the next look has them back on the one.
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, GetProcessAffinityMask, GetThreadPriority, OpenThread, SetThreadAffinityMask, SetThreadInformation, SetThreadPriority,
    THREAD_POWER_THROTTLING_CURRENT_VERSION, THREAD_POWER_THROTTLING_EXECUTION_SPEED, THREAD_POWER_THROTTLING_STATE, THREAD_PRIORITY_IDLE,
    THREAD_QUERY_LIMITED_INFORMATION, THREAD_SET_INFORMATION, ThreadPowerThrottling,
};

/// So many slow cores have room for them by themselves.
const ENOUGH: u32 = 4;

/// Where they go, of the processors this program may use with the slow ones `slow` among them. None: they stay where they are.
fn aside_of(said: Option<&str>, allowed: u64, slow: u64) -> Option<u64> {
    let to = allowed & slow;
    let wanted = match said.map(str::trim) {
        Some("0") => false,
        Some("1") => true,
        Some("one") => return (if to != 0 { to } else { allowed }).checked_ilog2().map(|last| 1 << last),
        _ => to.count_ones() >= ENOUGH,
    };
    (wanted && to != 0).then_some(to)
}

/// Whether they all keep to one processor.
fn alone() -> bool {
    static ALONE: OnceLock<bool> = OnceLock::new();
    *ALONE.get_or_init(|| std::env::var("FRUKI_MOTOR_DRIVER_ASIDE").is_ok_and(|v| v.trim() == "one"))
}

fn place() -> Option<u64> {
    static TO: OnceLock<Option<u64>> = OnceLock::new();
    *TO.get_or_init(|| {
        let (mut allowed, mut all) = (0, 0);
        // SAFETY: a plain question about this process, with two numbers for the answer. (Both stay 0 where it runs in several of Windows' groups.)
        unsafe { GetProcessAffinityMask(GetCurrentProcess(), &mut allowed, &mut all) };
        let slow = super::tick::slow_cores();
        let to = aside_of(std::env::var("FRUKI_MOTOR_DRIVER_ASIDE").ok().as_deref(), allowed as u64, slow);
        match to {
            Some(to) if alone() => tracing::info!(
                "PC renderer: what the driver compiles behind the game goes on on processor {} alone of {}, in efficiency mode and at the lowest priority, but for while a draw waits for a pipeline (FRUKI_MOTOR_DRIVER_ASIDE=one)",
                to.trailing_zeros(),
                allowed.count_ones()
            ),
            Some(to) => tracing::info!(
                "PC renderer: what the driver compiles behind the game goes on on {} slow cores of {} processors ({to:#x}; FRUKI_MOTOR_DRIVER_ASIDE=0: anywhere)",
                to.count_ones(),
                allowed.count_ones()
            ),
            None => tracing::info!("PC renderer: what the driver compiles behind the game stays where it is ({} slow cores)", slow.count_ones()),
        }
        to
    })
}

/// Puts those of the threads `now` aside that are not among `placed` yet, which has the ones still there after it.
pub(super) fn put(now: &[u32], placed: &mut Vec<u32>) {
    if alone() {
        return place().into_iter().for_each(|to| KEPT.put(now, to));
    }
    placed.retain(|id| now.contains(id));
    for &id in now {
        if !placed.contains(&id) {
            let Some(to) = place() else { return };
            if settle(id, to) {
                placed.push(id);
            }
        }
    }
}

fn settle(id: u32, to: u64) -> bool {
    // SAFETY: a handle for these two wishes, closed behind them.
    unsafe {
        let thread = OpenThread(THREAD_QUERY_LIMITED_INFORMATION | THREAD_SET_INFORMATION, 0, id);
        if thread.is_null() {
            return false;
        }
        let moved = SetThreadAffinityMask(thread, to as usize) != 0;
        thrifty(thread, THREAD_POWER_THROTTLING_EXECUTION_SPEED);
        CloseHandle(thread);
        moved
    }
}

/// Windows' efficiency mode for a thread, or with 0 whatever Windows thinks right. (An older Windows has no such mode: the place counts.)
///
/// # Safety
/// `thread` is open to be changed.
unsafe fn thrifty(thread: HANDLE, how: u32) {
    let state = THREAD_POWER_THROTTLING_STATE { Version: THREAD_POWER_THROTTLING_CURRENT_VERSION, ControlMask: how, StateMask: how };
    // SAFETY: the caller's; `state` outlives the call.
    unsafe { SetThreadInformation(thread, ThreadPowerThrottling, (&raw const state).cast(), size_of_val(&state) as u32) };
}

/// A thread on the one processor, and how it was before. It stays open, so that Windows gives its number to no other meanwhile.
struct Held {
    id: u32,
    /// (The handle. As it is it could not go from one thread of ours to another.)
    thread: usize,
    on: usize,
    rank: i32,
}

impl Held {
    fn take(id: u32, to: u64) -> Option<Held> {
        // SAFETY: a handle for a few wishes about the thread, closed with what is returned.
        unsafe {
            let thread = OpenThread(THREAD_QUERY_LIMITED_INFORMATION | THREAD_SET_INFORMATION, 0, id);
            if thread.is_null() {
                return None;
            }
            let held = Held { id, thread: thread as usize, on: SetThreadAffinityMask(thread, to as usize), rank: GetThreadPriority(thread) };
            if held.on == 0 {
                return None;
            }
            SetThreadPriority(thread, THREAD_PRIORITY_IDLE);
            thrifty(thread, THREAD_POWER_THROTTLING_EXECUTION_SPEED);
            Some(held)
        }
    }

    fn back(self) {
        let thread = self.thread as HANDLE;
        // SAFETY: open until this is over.
        unsafe {
            SetThreadAffinityMask(thread, self.on);
            SetThreadPriority(thread, self.rank);
            thrifty(thread, 0);
        }
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        // SAFETY: opened in `take`, and nobody else has it.
        unsafe { CloseHandle(self.thread as HANDLE) };
    }
}

/// Those on the one processor.
struct Kept {
    held: Mutex<Vec<Held>>,
    /// Draws that wait for a pipeline now.
    waiting: AtomicU32,
    /// So many times such a draw had them go back to how they were.
    let_go: AtomicU64,
}

static KEPT: Kept = Kept::new();

impl Kept {
    const fn new() -> Kept {
        Kept { held: Mutex::new(Vec::new()), waiting: AtomicU32::new(0), let_go: AtomicU64::new(0) }
    }

    fn held(&self) -> MutexGuard<'_, Vec<Held>> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Has those of `now` that are not there yet go to `to`, unless a draw waits.
    fn put(&self, now: &[u32], to: u64) {
        let mut held = self.held();
        // (One that is not among them has ended, or Windows did not say this time that it is there. Such a one goes back to how it was: else the next look
        // would take the one processor for how it was before. To one that has ended this does nothing.)
        held.extract_if(.., |h| !now.contains(&h.id)).for_each(Held::back);
        // (Looked at with the lock: a draw that begins to wait now comes to it behind this, and lets all of them go.)
        if self.waiting.load(Relaxed) == 0 {
            for &id in now {
                if held.iter().all(|h| h.id != id) {
                    held.extend(Held::take(id, to));
                }
            }
        }
    }

    fn while_a_draw_waits(&self, waits: impl FnOnce() -> bool) -> bool {
        self.waiting.fetch_add(1, Relaxed);
        let held = std::mem::take(&mut *self.held());
        if !held.is_empty() {
            self.let_go.fetch_add(1, Relaxed);
        }
        held.into_iter().for_each(Held::back);
        let there = waits();
        self.waiting.fetch_sub(1, Relaxed);
        there
    }
}

/// Does `waits`, with which a draw waits for its pipeline, and says what that says. Meanwhile none of those threads is kept to the one processor.
pub(super) fn while_a_draw_waits(waits: impl FnOnce() -> bool) -> bool {
    if alone() { KEPT.while_a_draw_waits(waits) } else { waits() }
}

/// Where they are kept to one processor the log says once a minute how that goes. `took`: the time all of them have had until now.
pub(super) fn say(took: Duration) {
    static LAST: Mutex<Option<(Instant, Duration)>> = Mutex::new(None);
    if !alone() {
        return;
    }
    let Some(to) = place() else { return };
    let mut last = LAST.lock().unwrap_or_else(PoisonError::into_inner);
    let (when, was) = *last.get_or_insert((Instant::now(), took));
    let past = when.elapsed();
    if past < Duration::from_secs(60) {
        return;
    }
    *last = Some((Instant::now(), took));
    let ranks: Vec<i32> = KEPT.held().iter().map(|h| h.rank).collect();
    tracing::info!(
        "PC renderer: {} threads of the driver's are on processor {} alone now (their priorities before: {ranks:?}); all of its threads worked {:.1} ms a second in the last {:.0} s; let go {} times by now for a draw that waited",
        ranks.len(),
        to.trailing_zeros(),
        took.saturating_sub(was).as_secs_f64() * 1000.0 / past.as_secs_f64(),
        past.as_secs_f64(),
        KEPT.let_go.load(Relaxed)
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn they_get_the_slow_cores_where_there_are_enough() {
        // 6 fast cores of two threads and 10 slow ones; 2 slow ones; none; 8 the program may not use.
        let of = |said| [(0x3f_ffff, 0x3f_f000), (0x3fff, 0x3000), (0xffff_ffff, 0), (0xff, 0xff00)].map(|(allowed, slow)| aside_of(said, allowed, slow));
        assert_eq!(of(None), [Some(0x3f_f000), None, None, None]);
        assert_eq!(of(Some("0")), [None; 4]);
        assert_eq!(of(Some("1")), [Some(0x3f_f000), Some(0x3000), None, None]);
        assert_eq!(aside_of(None, 0x0f_ffff, 0x3f_f000), Some(0x0f_f000), "only what the program may use");
        assert_eq!(aside_of(None, 0x7fff, 0x3f_f000), None, "three are left of them");
    }

    #[test]
    fn a_thread_goes_where_it_is_told() {
        use windows_sys::Win32::System::Threading::{GetCurrentThread, GetCurrentThreadId};
        let (tell, told) = std::sync::mpsc::channel::<()>();
        let (id, its) = std::sync::mpsc::channel();
        let waits = std::thread::spawn(move || {
            // SAFETY: plain questions about this thread.
            id.send(unsafe { GetCurrentThreadId() }).unwrap();
            told.recv().unwrap();
            // SAFETY: as above; the answer is what it could run on before.
            unsafe { SetThreadAffinityMask(GetCurrentThread(), 1) }
        });
        assert!(settle(its.recv().unwrap(), 1));
        tell.send(()).unwrap();
        assert_eq!(waits.join().unwrap(), 1);
        assert!(!settle(0, 1), "no such thread");
    }

    #[test]
    fn one_processor_is_the_last_the_program_may_use() {
        let of = |allowed, slow| aside_of(Some("one"), allowed, slow);
        // 12 of one kind; 6 fast cores of two threads and 10 slow ones; slow ones the program may not use; the most there are; nobody knows.
        assert_eq!([of(0xfff, 0), of(0x3f_ffff, 0x3f_f000), of(0x0f, 0xf0), of(u64::MAX, 0), of(0, 0)], [Some(1u64 << 11), Some(1 << 21), Some(1 << 3), Some(1 << 63), None]);
    }

    /// A thread's priority, and the processors it may run on.
    fn how(id: u32) -> (i32, usize) {
        // SAFETY: a handle for this, closed behind it.
        unsafe {
            let thread = OpenThread(THREAD_QUERY_LIMITED_INFORMATION | THREAD_SET_INFORMATION, 0, id);
            // (Windows only says it to who tells it another.)
            let on = SetThreadAffinityMask(thread, 1);
            SetThreadAffinityMask(thread, on);
            let rank = GetThreadPriority(thread);
            CloseHandle(thread);
            (rank, on)
        }
    }

    #[test]
    fn they_are_on_one_processor_but_for_while_a_draw_waits() {
        let (tell, told) = std::sync::mpsc::channel::<()>();
        let (id, its) = std::sync::mpsc::channel();
        let stands = std::thread::spawn(move || {
            // SAFETY: a plain question about this thread.
            id.send(unsafe { windows_sys::Win32::System::Threading::GetCurrentThreadId() }).unwrap();
            let _ = told.recv();
        });
        let id = its.recv().unwrap();
        let (kept, before, there) = (Kept::new(), how(id), (THREAD_PRIORITY_IDLE, 1usize));
        kept.put(&[id], 1);
        assert_eq!(how(id), there);
        let waited = kept.while_a_draw_waits(|| {
            assert_eq!(how(id), before);
            kept.put(&[id], 1);
            assert_eq!(how(id), before, "not while it waits");
            // (Another draw beside it.)
            assert!(!kept.while_a_draw_waits(|| false));
            kept.put(&[id], 1);
            assert_eq!(how(id), before, "the first one waits still");
            true
        });
        assert!(waited && how(id) == before);
        kept.put(&[id], 1);
        assert_eq!((how(id), kept.let_go.load(Relaxed)), (there, 1));
        // A look that does not see it, though it is there; the next one does, and it still goes back to how it was at first.
        kept.put(&[], 1);
        assert!(kept.held().is_empty());
        assert_eq!(how(id), before);
        kept.put(&[id], 1);
        assert_eq!(how(id), there);
        assert!(kept.while_a_draw_waits(|| how(id) == before));
        drop(tell);
        stands.join().unwrap();
    }
}
