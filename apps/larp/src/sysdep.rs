//! SysDependency futex (from larp-more-better `thread_policy.rs` + `hooks.rs`), Polar 0.2.3.
//! Worker sleep/wake on `WaitOnAddress`/`WakeByAddressSingle` instead of kernel events.
//! `LARP_JOB_FUTEX=0` turns it off. No run_phases tracking here, so the spin before a wait is 16.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering, fence};

const SYSDEP_SPIN_ITERS: u32 = 16;
const UPDATE_SPIN_ITERS: u32 = 128;
const MAX_EXACT_SLOTS: usize = 64;
const SLOT_POOL: usize = 0x08;
const POOL_QUEUES: usize = 0x08;
const POOL_TOP_PRIORITY: usize = 0x18;
const POOL_LINKED: usize = 0x30;
const QUEUE_STRIDE: usize = 0x6008;
const QUEUE_DEQUEUE: usize = 0x04;
const QUEUE_SEQS: usize = 0x08;
const QUEUE_MASK: u32 = 0x7FF;

fn parse_render_park(raw: Option<&str>) -> bool {
    raw.is_some_and(|value| {
        let value = value.trim();
        value == "1" || value.eq_ignore_ascii_case("on")
    })
}

fn parse_default_on(raw: Option<&str>) -> bool {
    !raw.is_some_and(|value| matches!(value.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no"))
}

fn render_park_enabled() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED
        .get_or_init(|| parse_render_park(std::env::var("LARP_SYSDEP_RENDER_PARK").ok().as_deref()))
}

fn phase_aware_enabled() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| parse_default_on(std::env::var("LARP_PHASE_AWARE_SPIN").ok().as_deref()))
}

pub(crate) fn exact_wake_enabled() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| parse_default_on(std::env::var("LARP_SYSDEP_EXACT_WAKE").ok().as_deref()))
}

pub(crate) fn linked_recheck_enabled() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| parse_default_on(std::env::var("LARP_SYSDEP_LINKED_RECHECK").ok().as_deref()))
}

unsafe fn queue_head_published(queue: usize) -> bool {
    let dequeue = unsafe { &*((queue + QUEUE_DEQUEUE) as *const AtomicU32) }.load(Ordering::Acquire);
    let seq = unsafe { &*((queue + QUEUE_SEQS + 4 * (dequeue & QUEUE_MASK) as usize) as *const AtomicU32) };
    seq.load(Ordering::Acquire) == dequeue.wrapping_add(1)
}

pub(crate) unsafe fn pool_has_published_job(pool: usize) -> bool {
    if pool == 0 {
        return false;
    }
    let top = unsafe { ((pool + POOL_TOP_PRIORITY) as *const i32).read_volatile() };
    let queues = unsafe { ((pool + POOL_QUEUES) as *const usize).read_volatile() };
    if top < 0 || queues == 0 {
        return false;
    }
    (0..=top as usize)
        .rev()
        .any(|priority| unsafe { queue_head_published(queues + priority * QUEUE_STRIDE) })
}

pub(crate) unsafe fn linked_job_waiting(slot: usize) -> bool {
    fence(Ordering::SeqCst);
    let pool = unsafe { ((slot + SLOT_POOL) as *const usize).read_volatile() };
    if pool == 0 {
        return false;
    }
    let linked = unsafe { &*((pool + POOL_LINKED) as *const AtomicUsize) }.load(Ordering::Acquire);
    unsafe { pool_has_published_job(linked) }
}

pub(crate) fn note_linked_recheck_hit() -> u64 {
    static HITS: AtomicU64 = AtomicU64::new(0);
    let hits = HITS.fetch_add(1, Ordering::Relaxed) + 1;
    if hits.is_power_of_two() {
        tracing::info!(hits, "SysDependency linked-pool recheck kept a worker awake for a queued linked-pool job");
    }
    hits
}

fn spin_iters(phase_aware: bool, render_park: bool, in_run_phases: bool) -> u32 {
    match (phase_aware, in_run_phases) {
        (true, true) => 0,
        (true, false) => UPDATE_SPIN_ITERS,
        (false, true) if render_park => 0,
        _ => SYSDEP_SPIN_ITERS,
    }
}

#[inline]
pub(crate) fn sysdep_spin_iters() -> u32 {
    // Polar: the VODKA base has no run_phases tracking, so the legacy budget (16) applies.
    let _ = (phase_aware_enabled(), render_park_enabled());
    spin_iters(false, false, false)
}

pub(crate) fn wake_exact<'a>(
    n: usize,
    ask: i32,
    slot: impl Fn(usize) -> &'a AtomicU32,
    mut wake: impl FnMut(usize),
) -> Option<u32> {
    if n > MAX_EXACT_SLOTS {
        return None;
    }
    fence(Ordering::SeqCst);
    let mut need = i64::from(ask).min(n as i64);
    let mut asleep = [0u8; MAX_EXACT_SLOTS];
    let mut sleepers = 0;
    for i in 0..n {
        if slot(i).load(Ordering::SeqCst) != 0 {
            need -= 1;
        } else {
            asleep[sleepers] = i as u8;
            sleepers += 1;
        }
    }
    let mut woken = 0;
    for &i in &asleep[..sleepers] {
        if need <= 0 {
            break;
        }
        let i = usize::from(i);
        if slot(i).compare_exchange(0, 1, Ordering::SeqCst, Ordering::Relaxed).is_ok() {
            wake(i);
            woken += 1;
        }
        need -= 1;
    }
    Some(woken)
}

static SYSDEP_BASE: AtomicUsize = AtomicUsize::new(0);
static ORIG_SYSDEP_WAKE: AtomicUsize = AtomicUsize::new(0);
static SYSDEP_FUTEX_READY: AtomicBool = AtomicBool::new(false);
const SYSDEP_WAIT_TIMEOUT_MS: u32 = 50;

#[link(name = "api-ms-win-core-synch-l1-2-0", kind = "raw-dylib")]
unsafe extern "system" {
    fn WaitOnAddress(
        address: *const std::ffi::c_void,
        compare_address: *const std::ffi::c_void,
        address_size: usize,
        dw_milliseconds: u32,
    ) -> i32;
    fn WakeByAddressSingle(address: *const std::ffi::c_void);
}

fn job_futex_enabled() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        !matches!(
            std::env::var("LARP_JOB_FUTEX").ok().as_deref().map(str::trim),
            Some("0" | "false" | "off" | "no")
        )
    })
}

/// Replaces `GAME+0x4da4240` (`SysDependency::WakeWorkers(pool, count)`) with
/// `WakeByAddressSingle` on `[slot + 0x10]`. Count active workers first, then
/// wake only slots successfully claimed with the remaining wake budget.
extern "system" fn sysdep_wake_workers(pool: usize, mut count: i32) {
    if !job_futex_enabled() || !SYSDEP_FUTEX_READY.load(Ordering::Acquire) || pool == 0 {
        let orig: extern "system" fn(usize, i32) =
            unsafe { std::mem::transmute(ORIG_SYSDEP_WAKE.load(Ordering::Acquire)) };
        orig(pool, count);
        return;
    }
    // SAFETY: `pool` is the engine's `SysDependency` worker pool struct.
    unsafe {
        let n = ((pool + 0x14) as *const u32).read() as usize;
        if n == 0 {
            return;
        }
        let slots = (pool as *const usize).read();
        if slots == 0 {
            return;
        }
        if exact_wake_enabled()
            && wake_exact(
                n,
                count,
                |i| &*((slots + i * 0x40 + 0x10) as *const std::sync::atomic::AtomicU32),
                |i| WakeByAddressSingle((slots + i * 0x40 + 0x10) as *const std::ffi::c_void),
            )
            .is_some()
        {
            return;
        }
        if count > n as i32 {
            count = n as i32;
        }
        for i in 0..n {
            let awake = &*((slots + i * 0x40 + 0x10) as *const std::sync::atomic::AtomicU32);
            count -= awake.load(Ordering::Acquire) as i32;
        }
        if count <= 0 {
            return;
        }
        for i in 0..n {
            let awake = &*((slots + i * 0x40 + 0x10) as *const std::sync::atomic::AtomicU32);
            if awake.load(Ordering::Relaxed) == 0
                && awake
                    .compare_exchange(0, 1, Ordering::SeqCst, Ordering::Relaxed)
                    .is_ok()
            {
                WakeByAddressSingle((awake as *const std::sync::atomic::AtomicU32).cast());
                count -= 1;
                if count <= 0 {
                    break;
                }
            }
        }
    }
}

/// Replaces `0x221c3b9: mov rcx, [rsi+0x18]; call 0x1784d0` (`WaitForSingleObject`)
/// in `SysDependency` worker sleep with a short user-space spin + `WaitOnAddress`.
extern "system" fn sysdep_worker_wait(slot: usize) {
    if !job_futex_enabled() {
        let base = SYSDEP_BASE.load(Ordering::Relaxed);
        unsafe {
            let ev = ((slot + 0x18) as *const usize).read();
            let wait_fn: extern "system" fn(usize) = std::mem::transmute(base + 0x17_84D0);
            wait_fn(ev);
        }
        return;
    }
    unsafe {
        let awake = &*((slot + 0x10) as *const std::sync::atomic::AtomicU32);
        for _ in 0..sysdep_spin_iters() {
            if awake.load(Ordering::Acquire) != 0 {
                return;
            }
            std::hint::spin_loop();
        }
        if linked_recheck_enabled() && linked_job_waiting(slot) {
            awake.store(1, Ordering::SeqCst);
            note_linked_recheck_hit();
            return;
        }
        let zero: u32 = 0;
        let _ = WaitOnAddress(
            (awake as *const std::sync::atomic::AtomicU32).cast(),
            (&zero as *const u32).cast(),
            4,
            SYSDEP_WAIT_TIMEOUT_MS,
        );
    }
}


pub(crate) fn install(base: usize) {
    SYSDEP_BASE.store(base, Ordering::Release);
    const WAKE_ENTRY: &[u8] = &[
        0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x20, 0x8B, 0x71, 0x14, 0x48, 0x85, 0xF6,
    ];
    const WAIT_OLD: &[u8] = &[0x48, 0x8B, 0x4E, 0x18, 0xE8, 0x0E, 0xC1, 0xF5, 0xFD];
    let mut stub = vec![0x48, 0x89, 0xF1, 0xFF, 0x25, 0, 0, 0, 0];
    let wait = sysdep_worker_wait as extern "system" fn(usize);
    stub.extend((wait as *const () as usize as u64).to_le_bytes());
    unsafe {
        if let Err(e) = larp_loader::detour(
            base + 0x4DA_4240,
            WAKE_ENTRY,
            &[],
            sysdep_wake_workers as *const () as usize,
            &ORIG_SYSDEP_WAKE,
        ) {
            tracing::warn!("SysDependency futex: wake detour not placed: {e}");
            return;
        }
        if let Err(e) = larp_loader::call_stub(base + 0x221_C3B9, WAIT_OLD, &stub) {
            tracing::warn!("SysDependency futex: wait stub not placed: {e}");
            return;
        }
    }
    SYSDEP_FUTEX_READY.store(true, Ordering::Release);
    tracing::info!("SysDependency futex: installed (enabled={})", job_futex_enabled());
}


#[cfg(test)]
pub(crate) mod sysdep_fake {
    use std::cell::UnsafeCell;

    const SLOT_POOL: usize = 0x08;
    const SLOT_AWAKE: usize = 0x10;
    const POOL_QUEUES: usize = 0x08;
    const POOL_TOP_PRIORITY: usize = 0x18;
    const POOL_LINKED: usize = 0x30;
    const QUEUE_STRIDE: usize = 0x6008;
    const QUEUE_DEQUEUE: usize = 0x04;
    const QUEUE_SEQS: usize = 0x08;
    const QUEUE_ITEMS: usize = 0x2008;
    pub(crate) const QUEUE_SLOTS: u32 = 2048;

    struct Words(Box<[UnsafeCell<u64>]>);

    impl Words {
        fn new(count: usize) -> Self {
            Self((0..count).map(|_| UnsafeCell::new(0)).collect())
        }

        fn at(&self) -> usize {
            UnsafeCell::raw_get(self.0.as_ptr()) as usize
        }
    }

    fn read_u32(at: usize) -> u32 {
        unsafe { (at as *const u32).read_volatile() }
    }

    fn write_u32(at: usize, value: u32) {
        unsafe { (at as *mut u32).write_volatile(value) }
    }

    fn write_u64(at: usize, value: u64) {
        unsafe { (at as *mut u64).write_volatile(value) }
    }

    fn seq_at(queue: usize, pos: u32) -> usize {
        queue + QUEUE_SEQS + 4 * (pos % QUEUE_SLOTS) as usize
    }

    fn item_at(queue: usize, pos: u32) -> usize {
        queue + QUEUE_ITEMS + 8 * (pos % QUEUE_SLOTS) as usize
    }

    pub(crate) struct Pool {
        words: Words,
        queues: Words,
    }

    impl Pool {
        pub(crate) fn new(top: i32) -> Self {
            let count = usize::try_from(top + 1).unwrap_or(0).max(1);
            let pool = Self { words: Words::new(8), queues: Words::new(count * QUEUE_STRIDE / 8) };
            for queue in 0..count {
                for i in 0..QUEUE_SLOTS {
                    write_u32(seq_at(pool.queue(queue), i), i);
                }
            }
            write_u64(pool.at() + POOL_QUEUES, pool.queues.at() as u64);
            pool.set_top(top);
            pool
        }

        pub(crate) fn at(&self) -> usize {
            self.words.at()
        }

        fn queue(&self, priority: usize) -> usize {
            self.queues.at() + priority * QUEUE_STRIDE
        }

        pub(crate) fn set_top(&self, top: i32) {
            write_u32(self.at() + POOL_TOP_PRIORITY, top as u32);
        }

        pub(crate) fn clear_queues(&self) {
            write_u64(self.at() + POOL_QUEUES, 0);
        }

        pub(crate) fn link_to(&self, other: Option<&Pool>) {
            write_u64(self.at() + POOL_LINKED, other.map_or(0, |p| p.at() as u64));
        }

        pub(crate) fn reserve(&self, priority: usize) -> u32 {
            let queue = self.queue(priority);
            let pos = read_u32(queue);
            assert_eq!(read_u32(seq_at(queue, pos)), pos);
            write_u32(queue, pos.wrapping_add(1));
            pos
        }

        pub(crate) fn publish(&self, priority: usize, pos: u32, job: u64) {
            let queue = self.queue(priority);
            write_u64(item_at(queue, pos), job);
            write_u32(seq_at(queue, pos), pos.wrapping_add(1));
        }

        pub(crate) fn push(&self, priority: usize, job: u64) {
            let pos = self.reserve(priority);
            self.publish(priority, pos, job);
        }

        pub(crate) fn pop(&self, priority: usize) -> Option<u64> {
            let queue = self.queue(priority);
            let pos = read_u32(queue + QUEUE_DEQUEUE);
            if read_u32(seq_at(queue, pos)) != pos.wrapping_add(1) {
                return None;
            }
            write_u32(queue + QUEUE_DEQUEUE, pos.wrapping_add(1));
            let job = unsafe { (item_at(queue, pos) as *const u64).read_volatile() };
            write_u32(seq_at(queue, pos), pos.wrapping_add(QUEUE_SLOTS));
            Some(job)
        }
    }

    pub(crate) struct Worker {
        words: Words,
    }

    impl Worker {
        pub(crate) fn of(pool: Option<&Pool>) -> Self {
            let worker = Self { words: Words::new(8) };
            write_u64(worker.at() + SLOT_POOL, pool.map_or(0, |p| p.at() as u64));
            worker
        }

        pub(crate) fn at(&self) -> usize {
            self.words.at()
        }

        pub(crate) fn awake(&self) -> u32 {
            read_u32(self.at() + SLOT_AWAKE)
        }

        pub(crate) fn set_awake(&self, value: u32) {
            write_u32(self.at() + SLOT_AWAKE, value);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::AtomicUsize;
    use std::time::Duration;

    fn linked_pair(top: i32) -> (sysdep_fake::Pool, sysdep_fake::Pool, sysdep_fake::Worker) {
        let local = sysdep_fake::Pool::new(top);
        let linked = sysdep_fake::Pool::new(top);
        local.link_to(Some(&linked));
        let worker = sysdep_fake::Worker::of(Some(&local));
        (local, linked, worker)
    }

    #[test]
    fn linked_recheck_sees_a_published_linked_job_at_every_priority() {
        for priority in 0..=3usize {
            let (_local, linked, worker) = linked_pair(3);
            assert!(!unsafe { linked_job_waiting(worker.at()) });
            linked.push(priority, 0x1000 + priority as u64);
            assert!(unsafe { linked_job_waiting(worker.at()) }, "priority {priority}");
            assert_eq!(linked.pop(priority), Some(0x1000 + priority as u64));
            assert!(!unsafe { linked_job_waiting(worker.at()) }, "priority {priority} after pop");
        }
    }

    #[test]
    fn linked_recheck_ignores_a_reserved_slot_the_guest_pop_cannot_take_yet() {
        let (_local, linked, worker) = linked_pair(2);
        let pos = linked.reserve(1);
        assert!(!unsafe { linked_job_waiting(worker.at()) });
        assert_eq!(linked.pop(1), None);
        linked.publish(1, pos, 7);
        assert!(unsafe { linked_job_waiting(worker.at()) });
        assert_eq!(linked.pop(1), Some(7));
    }

    #[test]
    fn linked_recheck_looks_only_at_the_linked_pool_while_linked() {
        let (local, linked, worker) = linked_pair(1);
        local.push(0, 1);
        assert!(!unsafe { linked_job_waiting(worker.at()) });
        linked.push(0, 2);
        local.link_to(None);
        assert!(!unsafe { linked_job_waiting(worker.at()) });
        local.link_to(Some(&linked));
        assert!(unsafe { linked_job_waiting(worker.at()) });
        let orphan = sysdep_fake::Worker::of(None);
        assert!(!unsafe { linked_job_waiting(orphan.at()) });
    }

    #[test]
    fn linked_recheck_follows_the_queue_across_its_ring_wrap() {
        let (_local, linked, worker) = linked_pair(0);
        for job in 0..(3 * u64::from(sysdep_fake::QUEUE_SLOTS) + 5) {
            linked.push(0, job);
            assert!(unsafe { linked_job_waiting(worker.at()) }, "job {job}");
            assert_eq!(linked.pop(0), Some(job));
            assert!(!unsafe { linked_job_waiting(worker.at()) }, "job {job} after pop");
        }
    }

    #[test]
    fn linked_recheck_scans_every_queue_up_to_the_pool_top_priority() {
        let (_local, linked, worker) = linked_pair(19);
        linked.push(19, 5);
        assert!(unsafe { linked_job_waiting(worker.at()) });
        assert_eq!(linked.pop(19), Some(5));
        assert!(!unsafe { linked_job_waiting(worker.at()) });
    }

    #[test]
    fn linked_recheck_declines_a_pool_without_queues() {
        let (_local, linked, worker) = linked_pair(1);
        linked.push(1, 9);
        linked.set_top(0);
        assert!(!unsafe { linked_job_waiting(worker.at()) });
        linked.set_top(-1);
        assert!(!unsafe { linked_job_waiting(worker.at()) });
        linked.set_top(1);
        assert!(unsafe { linked_job_waiting(worker.at()) });
        linked.clear_queues();
        assert!(!unsafe { linked_job_waiting(worker.at()) });
        assert!(!unsafe { pool_has_published_job(0) });
    }

    #[test]
    fn render_park_is_opt_in() {
        for value in [None, Some(""), Some("0"), Some("off"), Some("typo")] {
            assert!(!parse_render_park(value), "{value:?}");
        }
        for value in [Some("1"), Some("on"), Some(" ON ")] {
            assert!(parse_render_park(value), "{value:?}");
        }
    }

    #[test]
    fn phase_aware_and_exact_wake_default_on_with_zero_fallback() {
        for value in [None, Some(""), Some("1"), Some("on"), Some("typo")] {
            assert!(parse_default_on(value), "{value:?}");
        }
        for value in [Some("0"), Some(" OFF "), Some("false"), Some("no")] {
            assert!(!parse_default_on(value), "{value:?}");
        }
    }

    #[test]
    fn legacy_spin_budget_changes_only_during_render_with_render_park() {
        for active in [false, true, false] {
            assert_eq!(spin_iters(false, false, active), 16);
            assert_eq!(spin_iters(false, true, active), if active { 0 } else { 16 });
        }
    }

    #[test]
    fn phase_aware_spin_is_long_in_update_and_zero_in_render() {
        for render_park in [false, true] {
            assert_eq!(spin_iters(true, render_park, false), UPDATE_SPIN_ITERS);
            assert_eq!(spin_iters(true, render_park, true), 0);
        }
        assert!((64..=128).contains(&UPDATE_SPIN_ITERS));
    }

    fn slots(awake: &[u32]) -> Vec<AtomicU32> {
        awake.iter().map(|&a| AtomicU32::new(a)).collect()
    }

    fn woken_by(awake: &[u32], ask: i32) -> (Option<u32>, Vec<usize>, Vec<u32>) {
        let s = slots(awake);
        let mut hit = Vec::new();
        let r = wake_exact(s.len(), ask, |i| &s[i], |i| hit.push(i));
        (r, hit, s.iter().map(|a| a.load(Ordering::SeqCst)).collect())
    }

    #[test]
    fn exact_wake_claims_only_ask_minus_awake_sleepers() {
        assert_eq!(woken_by(&[1, 0, 0, 1, 0], 2), (Some(0), vec![], vec![1, 0, 0, 1, 0]));
        assert_eq!(woken_by(&[1, 0, 0, 1, 0], 4), (Some(2), vec![1, 2], vec![1, 1, 1, 1, 0]));
        assert_eq!(woken_by(&[1, 0, 0, 1, 0], 99), (Some(3), vec![1, 2, 4], vec![1; 5]));
        assert_eq!(woken_by(&[0, 0, 0], 0), (Some(0), vec![], vec![0, 0, 0]));
        assert_eq!(woken_by(&[0, 0, 0], -3), (Some(0), vec![], vec![0, 0, 0]));
        assert_eq!(woken_by(&[], 5), (Some(0), vec![], vec![]));
    }

    #[test]
    fn exact_wake_counts_a_slot_that_woke_after_the_scan_toward_the_ask() {
        let s = slots(&[0, 0, 0]);
        let calls = std::cell::Cell::new(0);
        let mut hit = Vec::new();
        let woken = wake_exact(
            s.len(),
            1,
            |i| {
                if calls.replace(calls.get() + 1) == s.len() {
                    s[i].store(1, Ordering::SeqCst);
                }
                &s[i]
            },
            |i| hit.push(i),
        );
        assert_eq!(woken, Some(0));
        assert!(hit.is_empty());
        assert_eq!([1u32, 0, 0], [0, 1, 2].map(|i| s[i].load(Ordering::SeqCst)));
    }

    #[test]
    fn exact_wake_declines_pools_larger_than_its_table() {
        let s = slots(&[0; MAX_EXACT_SLOTS + 1]);
        let mut calls = 0;
        assert_eq!(wake_exact(s.len(), 1, |i| &s[i], |_| calls += 1), None);
        assert_eq!(calls, 0);
        assert!(s.iter().all(|a| a.load(Ordering::SeqCst) == 0));
    }

    #[test]
    fn exact_wake_with_dekker_fence_never_loses_a_wake_under_contention() {
        const WORKERS: usize = 12;
        const BATCHES: usize = 4000;
        let awake = Arc::new((0..WORKERS).map(|_| AtomicU32::new(1)).collect::<Vec<_>>());
        let signaled = Arc::new((0..WORKERS).map(|_| std::sync::atomic::AtomicBool::new(false)).collect::<Vec<_>>());
        let pushed = Arc::new(AtomicUsize::new(0));
        let taken = Arc::new(AtomicUsize::new(0));
        let lost = Arc::new(AtomicUsize::new(0));
        let done = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let take = |pushed: &AtomicUsize, taken: &AtomicUsize| loop {
            let t = taken.load(Ordering::SeqCst);
            if t >= pushed.load(Ordering::SeqCst) {
                return false;
            }
            if taken.compare_exchange(t, t + 1, Ordering::SeqCst, Ordering::SeqCst).is_ok() {
                return true;
            }
        };
        let signaled_before_done = |flag: &std::sync::atomic::AtomicBool, done: &std::sync::atomic::AtomicBool| {
            while !flag.load(Ordering::SeqCst) && !done.load(Ordering::SeqCst) {
                std::thread::yield_now();
            }
            flag.load(Ordering::SeqCst)
        };
        let handles: Vec<_> = (0..WORKERS)
            .map(|i| {
                let (awake, signaled, pushed, taken, lost, done) = (
                    Arc::clone(&awake),
                    Arc::clone(&signaled),
                    Arc::clone(&pushed),
                    Arc::clone(&taken),
                    Arc::clone(&lost),
                    Arc::clone(&done),
                );
                std::thread::spawn(move || {
                    while !done.load(Ordering::SeqCst) {
                        if take(&pushed, &taken) {
                            continue;
                        }
                        signaled[i].store(false, Ordering::SeqCst);
                        awake[i].swap(0, Ordering::SeqCst);
                        if take(&pushed, &taken) {
                            awake[i].store(1, Ordering::SeqCst);
                            continue;
                        }
                        let mut pushed_before = None;
                        let mut gave_up = false;
                        while awake[i].load(Ordering::SeqCst) == 0 && !done.load(Ordering::SeqCst) {
                            std::thread::park_timeout(Duration::from_millis(200));
                            if awake[i].load(Ordering::SeqCst) != 0 {
                                break;
                            }
                            if pushed_before.is_some_and(|p| taken.load(Ordering::SeqCst) < p) {
                                lost.fetch_add(1, Ordering::SeqCst);
                                awake[i].store(1, Ordering::SeqCst);
                                gave_up = true;
                                break;
                            }
                            pushed_before = Some(pushed.load(Ordering::SeqCst));
                        }
                        if !gave_up && awake[i].load(Ordering::SeqCst) != 0 && !signaled_before_done(&signaled[i], &done) {
                            lost.fetch_add(1, Ordering::SeqCst);
                        }
                    }
                })
            })
            .collect();
        let threads: Vec<_> = handles.iter().map(|h| h.thread().clone()).collect();
        let mut woken_total = 0u64;
        for batch in 0..BATCHES {
            let k = 1 + batch % 5;
            let p = pushed.load(Ordering::Relaxed);
            pushed.store(p + k, Ordering::Relaxed);
            let woken = wake_exact(WORKERS, k as i32, |i| &awake[i], |i| {
                signaled[i].store(true, Ordering::SeqCst);
                threads[i].unpark();
            })
            .unwrap();
            assert!(woken as usize <= k);
            woken_total += u64::from(woken);
            if batch % 64 == 0 {
                std::thread::yield_now();
            }
        }
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while taken.load(Ordering::SeqCst) < pushed.load(Ordering::SeqCst) && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(1));
        }
        done.store(true, Ordering::SeqCst);
        for t in &threads {
            t.unpark();
        }
        for h in handles {
            h.join().unwrap();
        }
        println!("exact wake stress: pushed={} woken={woken_total} lost={}", pushed.load(Ordering::SeqCst), lost.load(Ordering::SeqCst));
        assert_eq!(taken.load(Ordering::SeqCst), pushed.load(Ordering::SeqCst));
        assert_eq!(lost.load(Ordering::SeqCst), 0, "a sleeping worker missed queued work");
    }
}

#[cfg(test)]
mod sysdep_linked_recheck_tests {
    use super::{job_futex_enabled, sysdep_worker_wait};
    use super::linked_recheck_enabled;
    use super::sysdep_fake::{Pool, Worker};

    fn sleeper(linked: &Pool) -> (Pool, Worker) {
        assert!(
            job_futex_enabled() && linked_recheck_enabled(),
            "run with LARP_JOB_FUTEX and LARP_SYSDEP_LINKED_RECHECK unset or 1"
        );
        let local = Pool::new(1);
        local.link_to(Some(linked));
        let worker = Worker::of(Some(&local));
        worker.set_awake(0);
        (local, worker)
    }

    #[test]
    fn a_worker_about_to_sleep_stays_awake_for_a_published_linked_job() {
        let linked = Pool::new(1);
        let (_local, worker) = sleeper(&linked);
        linked.push(1, 0xABC);
        sysdep_worker_wait(worker.at());
        assert_eq!(worker.awake(), 1);
        assert_eq!(linked.pop(1), Some(0xABC));
    }

    #[test]
    fn a_worker_with_only_an_unpublished_linked_slot_goes_to_sleep() {
        let linked = Pool::new(1);
        let (_local, worker) = sleeper(&linked);
        let _pos = linked.reserve(0);
        sysdep_worker_wait(worker.at());
        assert_eq!(worker.awake(), 0);
    }

    #[test]
    fn a_worker_whose_pool_is_unlinked_goes_to_sleep() {
        let linked = Pool::new(1);
        let (local, worker) = sleeper(&linked);
        linked.push(0, 1);
        local.link_to(None);
        sysdep_worker_wait(worker.at());
        assert_eq!(worker.awake(), 0);
    }
}
