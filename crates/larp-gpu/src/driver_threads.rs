//! The driver's background work kept off the game's processors
//! (`LARP_DRIVER_THREADS`).
//!
//! The D3D12 runtime recompiles shaders in the background on threads named
//! "D3D Background Thread", at idle priority but several at once and for
//! minutes (three to four processors' worth on a Ryzen 7 7800X3D), beside the
//! threads that record the frame. Once the title's pipelines are made they are kept
//! on the last core, so the work still gets done and the frame's threads keep
//! the rest.
//!
//! Not on a hybrid Intel (P and E cores), unless `LARP_DRIVER_THREADS=1` asks:
//! there the last two processors are two E cores that also serve the storage
//! readers. On a Core 5 210H with driver 621.47 all six threads were busy on
//! them when the driver aborted inside `SetPipelineState` (Polar 0.3.0,
//! 24/12/2026). Suspected, not proven, to be the cause.
//!
//! Not on AMD either since Polar 0.3.3, unless asked ([`crate::amd_cpu`]).
//!
//! From LarpSandwich Native 0.1.7-beta (`hustler-pc/src/render/driver_threads.rs`,
//! GPL-3.0-or-later; there 25.3 ms a frame became 24.3). `LARP_DRIVER_THREADS=0`
//! leaves them where Windows puts them on every processor.

use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, LocalFree};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, GetProcessAffinityMask, GetThreadDescription, GetThreadId, SetThreadAffinityMask,
    THREAD_QUERY_INFORMATION, THREAD_SET_INFORMATION,
};

#[link(name = "ntdll", kind = "raw-dylib")]
unsafe extern "system" {
    /// The thread after `thread` (null: the first) of `process`, as a new
    /// handle with `access`; negative behind the last.
    fn NtGetNextThread(
        process: HANDLE,
        thread: HANDLE,
        access: u32,
        attributes: u32,
        flags: u32,
        next: *mut HANDLE,
    ) -> i32;
}

/// Of the processors `allowed` (a bit each), the last core's: the highest
/// two, which Windows numbers side by side for the two hardware threads of
/// one core. `None` with fewer than twelve, too few to give a core away.
fn last_core(allowed: usize) -> Option<usize> {
    if allowed.count_ones() < 12 {
        return None;
    }
    let highest = |mask: usize| 1usize << (usize::BITS - 1 - mask.leading_zeros());
    let first = highest(allowed);
    Some(first | highest(allowed & !first))
}

/// Whether to keep the threads on one core: as `LARP_DRIVER_THREADS` (`asked`)
/// says, else only on an Intel without E cores.
fn wanted(asked: Option<&str>, hybrid: bool, amd: bool) -> bool {
    match asked.map(str::trim) {
        Some("0" | "off") => false,
        Some("1" | "on") => true,
        _ => !hybrid && !amd,
    }
}

/// Whether `thread` is one of the runtime's background threads, by its name.
fn background(thread: HANDLE) -> bool {
    let mut text: windows_sys::core::PWSTR = std::ptr::null_mut();
    // SAFETY: an open handle; the text is ours to free.
    unsafe {
        if GetThreadDescription(thread, &mut text) < 0 || text.is_null() {
            return false;
        }
        let ours = "D3D Background Thread".encode_utf16().enumerate().all(|(i, c)| {
            // (the first character that differs, the text's end among them, ends the walk)
            *text.add(i) == c
        });
        LocalFree(text.cast());
        ours
    }
}

/// Puts the background threads not yet in `known` on the processors `core`,
/// and says how many there were.
fn keep(known: &mut Vec<u32>, core: usize) -> usize {
    let before = known.len();
    let mut at: HANDLE = std::ptr::null_mut();
    loop {
        let mut next: HANDLE = std::ptr::null_mut();
        // SAFETY: this process, and the last thread's handle, still open.
        let status = unsafe {
            NtGetNextThread(GetCurrentProcess(), at, THREAD_QUERY_INFORMATION | THREAD_SET_INFORMATION, 0, 0, &mut next)
        };
        if !at.is_null() {
            // SAFETY: a handle of this walk, used no more.
            unsafe { CloseHandle(at) };
        }
        if status < 0 || next.is_null() {
            return known.len() - before;
        }
        at = next;
        // SAFETY: an open handle.
        let id = unsafe { GetThreadId(at) };
        // SAFETY: an open handle with the right to set this.
        if background(at) && !known.contains(&id) && unsafe { SetThreadAffinityMask(at, core) } != 0 {
            known.push(id);
        }
    }
}

/// Starts the watch, once, when the title's pipelines are made: before that
/// the player waits for those very threads.
pub(crate) fn start() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let hybrid = crate::host::STREAM_TOPOLOGY.get().is_some_and(|t| t.1 > 0);
        let on = wanted(std::env::var("LARP_DRIVER_THREADS").ok().as_deref(), hybrid, crate::amd_cpu());
        let (mut process, mut system) = (0usize, 0usize);
        // SAFETY: this process and two places to write to.
        let read = unsafe { GetProcessAffinityMask(GetCurrentProcess(), &mut process, &mut system) } != 0;
        let Some(core) = last_core(process).filter(|_| read && on) else {
            tracing::info!(on, hybrid, processors = process.count_ones(), "driver's background threads left as they are (LARP_DRIVER_THREADS)");
            return;
        };
        let watch = move || {
            let mut known = Vec::new();
            loop {
                let new = keep(&mut known, core);
                if new > 0 {
                    tracing::info!(new, "driver's background threads kept on processors {core:#x} (LARP_DRIVER_THREADS=0 frees them)");
                }
                std::thread::sleep(std::time::Duration::from_secs(5));
            }
        };
        if let Err(error) = std::thread::Builder::new().name("larp-driver-threads".into()).spawn(watch) {
            tracing::warn!(%error, "driver's background threads left as they are");
        }
    });
}

#[cfg(test)]
mod tests {
    use super::{background, keep, last_core, wanted};

    #[test]
    fn the_last_core_is_the_highest_two_processors_allowed() {
        assert_eq!(last_core(0xFFFF), Some(0xC000));
        assert_eq!(last_core(0x0FFF), Some(0x0C00));
        assert_eq!(last_core(0xFFFF_FFFF), Some(0xC000_0000));
        assert_eq!(last_core(usize::MAX), Some(0b11 << (usize::BITS - 2)));
        // A gap below the highest: still the highest two.
        assert_eq!(last_core(0b1011_1111_1111_1111), Some(0b1010_0000_0000_0000));
        // Too few to give a core away.
        assert_eq!(last_core(0x07FF), None);
        assert_eq!(last_core(0xFF), None);
        assert_eq!(last_core(0), None);
    }

    #[test]
    fn a_hybrid_processor_keeps_them_free_unless_asked() {
        assert!(!wanted(None, true, false));
        assert!(wanted(None, false, false));
        assert!(!wanted(None, false, true) && wanted(Some("1"), false, true));
        for hybrid in [false, true] {
            assert!(!wanted(Some("0"), hybrid, false));
            assert!(!wanted(Some(" off "), hybrid, false));
            assert!(wanted(Some("1"), hybrid, false));
            assert!(wanted(Some("on"), hybrid, false));
        }
    }

    #[test]
    fn finds_threads_by_their_name_once_each() {
        use std::sync::mpsc::channel;
        use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadDescription};

        let (named, ready) = channel();
        let mut hold = Vec::new();
        let mut made = Vec::new();
        for name in ["D3D Background Thread 0", "D3D Background Thread 1", "D3D Background", "larp-relay"] {
            let (go, wait) = channel::<()>();
            let named = named.clone();
            hold.push(go);
            made.push(std::thread::spawn(move || {
                let text: Vec<u16> = name.encode_utf16().chain([0]).collect();
                // SAFETY: this thread and a text that ends in zero.
                unsafe { SetThreadDescription(GetCurrentThread(), text.as_ptr()) };
                // SAFETY: the pseudo-handle of this thread.
                named.send(background(unsafe { GetCurrentThread() })).unwrap();
                let _ = wait.recv();
            }));
        }
        let mut answers: Vec<bool> = (0..4).map(|_| ready.recv().unwrap()).collect();
        answers.sort_unstable();
        assert_eq!(answers, [false, false, true, true]);

        let mut known = Vec::new();
        // SAFETY: the pseudo-handle of this process and two places to write to.
        let mut masks = (0usize, 0usize);
        assert_ne!(unsafe { super::GetProcessAffinityMask(super::GetCurrentProcess(), &mut masks.0, &mut masks.1) }, 0);
        assert_eq!(keep(&mut known, masks.0), 2);
        assert_eq!(keep(&mut known, masks.0), 0, "a thread known already is not set again");
        drop(hold);
        for t in made {
            t.join().unwrap();
        }
    }
}
