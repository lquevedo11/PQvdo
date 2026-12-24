//! The title's `Sleep`, passed to the host with the call's place in the
//! title noted for the frame's waits (`larp_gpu::framewaits`): its
//! polls sleep where its render thread ends a frame and where one of its
//! pools has run out, and only the place tells those apart.
#![allow(non_snake_case)]

use super::apu::workers;
use crate::{HleModule, hle_export, runtime};

/// `Sleep(ms)`: the return address is the place, and it is on the stack
/// only here, before any frame of ours.
#[unsafe(naked)]
extern "system" fn Sleep(_ms: u32) {
    core::arch::naked_asm!("mov rdx, [rsp]", "jmp {from}", from = sym sleep_from::<false>)
}

// Choose the entry point when registering imports. Regular Sleep calls
// have no audio bookkeeping, TLS lookups or extra timing checks.
#[unsafe(naked)]
extern "system" fn timed_Sleep(_ms: u32) {
    core::arch::naked_asm!("mov rdx, [rsp]", "jmp {from}", from = sym sleep_from::<true>)
}

/// `Sleep(ms)` called from `caller`.
extern "system" fn sleep_from<const TIMED: bool>(ms: u32, caller: usize) {
    // An offset past the image's end is a caller above the title, and
    // reads as one.
    let place = runtime::main_image()
        .and_then(|base| caller.checked_sub(base))
        .unwrap_or(0);
    // SAFETY: plain wait.
    let sleep = || unsafe { windows_sys::Win32::System::Threading::Sleep(ms) };
    larp_gpu::framewaits::title_sleep(place, ms, || {
        if TIMED {
            workers::timed_sleep(place, ms, sleep);
        } else {
            sleep();
        }
    });
}

/// `SetEvent(event)`, counted and timed (`LARP_EVENT_COUNTS=1` only), then the host's.
extern "system" fn SetEvent(event: windows_sys::Win32::Foundation::HANDLE) -> i32 {
    let t = std::time::Instant::now();
    // SAFETY: the title's handle, passed on as the host call takes it.
    let r = unsafe { windows_sys::Win32::System::Threading::SetEvent(event) };
    larp_gpu::framewaits::title_event(larp_gpu::framewaits::EventCall::SetEvent, t.elapsed().as_nanos() as u64);
    r
}

/// `WaitForSingleObject(object, ms)`, counted and timed (`LARP_EVENT_COUNTS=1`
/// only), then the host's: whether it returned at once is told by a first
/// poll (time-out 0) before the real wait.
extern "system" fn WaitForSingleObject(object: windows_sys::Win32::Foundation::HANDLE, ms: u32) -> u32 {
    use windows_sys::Win32::Foundation::WAIT_TIMEOUT;
    use windows_sys::Win32::System::Threading::WaitForSingleObject as wait;
    let t = std::time::Instant::now();
    // SAFETY: the title's handle, passed on as the host call takes it.
    let first = unsafe { wait(object, 0) };
    if first != WAIT_TIMEOUT || ms == 0 {
        larp_gpu::framewaits::title_event(larp_gpu::framewaits::EventCall::WaitReady, t.elapsed().as_nanos() as u64);
        return first;
    }
    // SAFETY: as above.
    let r = unsafe { wait(object, ms) };
    larp_gpu::framewaits::title_event(larp_gpu::framewaits::EventCall::WaitBlocked, t.elapsed().as_nanos() as u64);
    r
}

pub(crate) fn module() -> HleModule {
    let mut export = hle_export!(Sleep);
    if workers::timing_enabled() {
        export.address = timed_Sleep as *const () as usize;
    }
    let mut exports = vec![export];
    // 12-19: the game's event traffic, measured (CPU profile: its job
    // threads spend most of their time in these two). Off by default: the
    // title then binds the host's own.
    if std::env::var("LARP_EVENT_COUNTS").is_ok_and(|v| v.trim() == "1") {
        exports.push(hle_export!(SetEvent));
        exports.push(hle_export!(WaitForSingleObject));
    }
    HleModule {
        name: "waits",
        dlls: &["kernel32.dll", "kernelbase.dll", "api-ms-win-core-synch-*"],
        exports,
    }
}
