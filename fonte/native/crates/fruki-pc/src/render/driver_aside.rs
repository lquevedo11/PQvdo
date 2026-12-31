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
use std::sync::OnceLock;

use windows_sys::Win32::Foundation::CloseHandle;
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, GetProcessAffinityMask, OpenThread, SetThreadAffinityMask, SetThreadInformation, THREAD_POWER_THROTTLING_CURRENT_VERSION,
    THREAD_POWER_THROTTLING_EXECUTION_SPEED, THREAD_POWER_THROTTLING_STATE, THREAD_QUERY_LIMITED_INFORMATION, THREAD_SET_INFORMATION, ThreadPowerThrottling,
};

/// So many slow cores have room for them by themselves.
const ENOUGH: u32 = 4;

/// Where they go, of the processors this program may use with the slow ones `slow` among them. None: they stay where they are.
fn aside_of(said: Option<&str>, allowed: u64, slow: u64) -> Option<u64> {
    let to = allowed & slow;
    let wanted = match said.map(str::trim) {
        Some("0") => false,
        Some("1") => true,
        _ => to.count_ones() >= ENOUGH,
    };
    (wanted && to != 0).then_some(to)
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
    let state = THREAD_POWER_THROTTLING_STATE {
        Version: THREAD_POWER_THROTTLING_CURRENT_VERSION,
        ControlMask: THREAD_POWER_THROTTLING_EXECUTION_SPEED,
        StateMask: THREAD_POWER_THROTTLING_EXECUTION_SPEED,
    };
    // SAFETY: a handle for these two wishes, closed behind them; `state` outlives its call.
    unsafe {
        let thread = OpenThread(THREAD_QUERY_LIMITED_INFORMATION | THREAD_SET_INFORMATION, 0, id);
        if thread.is_null() {
            return false;
        }
        let moved = SetThreadAffinityMask(thread, to as usize) != 0;
        // (An older Windows has no such mode: the place counts.)
        SetThreadInformation(thread, ThreadPowerThrottling, (&raw const state).cast(), size_of_val(&state) as u32);
        CloseHandle(thread);
        moved
    }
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
}
