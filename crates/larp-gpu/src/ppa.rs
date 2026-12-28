//! Polar Performance Architecture (PPA), Performance Intelligence: what a
//! long frame waited for, told in the session log.
//!
//! The base's hitch line says how long the frame waited for the threads that
//! translate its lists (`thin_wait_ms`) but not why, and up to a third of the
//! long frames had no owner at all. This module splits that wait by what the
//! thread waited for was doing, adds the title's own time before and between
//! its submissions, and the page faults: those served from RAM (a page that
//! Windows had compressed or set aside) and those read back from the disk.
//! It changes nothing about how a frame is made. The other parts of the PPA
//! are where the work is done; `docs/PPA.md` lists them.
//!
//! Always on, since a frame costs a few clock reads and one system query;
//! `LARP_PPA_LOG=0` turns it off.

use crate::stall::Doing;
use std::sync::atomic::{AtomicU8, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| crate::enabled_by_default("LARP_PPA_LOG"))
}

/// What a submission did or waited for until its lists were translated.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Wait {
    /// Translated a list itself.
    Own,
    /// The list was in the queue: no thread had taken it.
    Queued,
    /// Its translator was in the driver binding a pipeline, or waiting to.
    Driver,
    /// Its translator made a pipeline, or waited for one.
    Pipeline,
    /// Its translator noted another wait (a lock, the card, the disk).
    Noted,
    /// Its translator hardly ran: no processor for it, a page being read
    /// back, or a wait nobody notes.
    Stopped,
    /// Its translator ran, on a fast core (or a processor with one kind).
    Fast,
    /// Its translator ran, on an efficiency core.
    Slow,
    /// Another submission's list.
    Other,
}

const WAITS: usize = Wait::Other as usize + 1;
static WAITED_US: [AtomicU64; WAITS] = [const { AtomicU64::new(0) }; WAITS];

pub(crate) fn waited(what: Wait, time: Duration) {
    WAITED_US[what as usize].fetch_add(time.as_micros() as u64, Relaxed);
}

/// A translator as a waiting submission sees it. Only its own thread writes.
pub(crate) struct Seen {
    /// Its slot in `crate::stall`, plus one.
    noted: AtomicU32,
    slow: AtomicU8,
}

impl Seen {
    pub(crate) const fn new() -> Self {
        Self { noted: AtomicU32::new(0), slow: AtomicU8::new(0) }
    }

    pub(crate) fn started(&self) {
        self.noted.store(crate::stall::my_slot().map_or(0, |i| i + 1), Relaxed);
    }

    /// Before each chunk it translates.
    #[inline]
    pub(crate) fn here(&self) {
        let slow = u8::from(on_ecore());
        if self.slow.load(Relaxed) != slow {
            self.slow.store(slow, Relaxed);
        }
    }

    fn doing(&self) -> Doing {
        self.noted.load(Relaxed).checked_sub(1).map_or(Doing::Nothing, crate::stall::seen)
    }
}

/// One wait for a list. `owner`: the translator that has it, and its cycles.
pub(crate) struct Watch<'a> {
    at: Instant,
    clock: u64,
    owner: Option<(&'a Seen, Doing, Option<u64>)>,
}

impl<'a> Watch<'a> {
    pub(crate) fn begin(owner: Option<(&'a Seen, Option<u64>)>) -> Option<Self> {
        on().then(|| Self {
            owner: owner.map(|(seen, cycles)| (seen, seen.doing(), cycles)),
            at: Instant::now(),
            clock: clock(),
        })
    }

    /// `cycles`: the same translator's now, if it still has the list.
    pub(crate) fn end(self, cycles: Option<u64>) -> Wait {
        let spent = clock().saturating_sub(self.clock);
        let what = match self.owner {
            None => Wait::Queued,
            Some((seen, before, first)) => {
                let ran = first.zip(cycles).map(|(a, b)| b.saturating_sub(a) as f64 / spent.max(1) as f64);
                kind([before, seen.doing()], ran, seen.slow.load(Relaxed) != 0)
            }
        };
        waited(what, self.at.elapsed());
        what
    }
}

/// `ran`: the part of the wait the translator was on a processor.
fn kind(doing: [Doing; 2], ran: Option<f64>, slow: bool) -> Wait {
    let any = |of: &[Doing]| doing.iter().any(|d| of.contains(d));
    if any(&[Doing::SetPipelineState, Doing::FirstBindWait]) {
        Wait::Driver
    } else if any(&[Doing::PipelineMake, Doing::PipelineWait]) {
        Wait::Pipeline
    } else if doing.iter().any(|d| !matches!(d, Doing::Nothing | Doing::Idle)) {
        Wait::Noted
    } else if ran.is_some_and(|ran| ran < 0.25) {
        Wait::Stopped
    } else if slow {
        Wait::Slow
    } else {
        Wait::Fast
    }
}

/// The clock `QueryThreadCycleTime` counts in.
fn clock() -> u64 {
    // SAFETY: every x86-64 processor has it.
    unsafe { std::arch::x86_64::_rdtsc() }
}

/// Whether this thread is on an efficiency core now (leaf 0x1A: 0x20 is one).
/// Asked once for each processor, since the instruction is slow.
fn on_ecore() -> bool {
    static KIND: [AtomicU8; 64] = [const { AtomicU8::new(0) }; 64];
    // SAFETY: a plain query.
    let now = || unsafe { windows_sys::Win32::System::Threading::GetCurrentProcessorNumber() } as usize;
    let cpu = now();
    let Some(known) = KIND.get(cpu) else { return false };
    match known.load(Relaxed) {
        0 => {
            let leaf = |n| std::arch::x86_64::__cpuid_count(n, 0);
            let slow = leaf(0).eax >= 0x1a && leaf(0x1a).eax >> 24 == 0x20;
            // (Moved in between: the answer may be another processor's.)
            if now() == cpu {
                known.store(1 + u8::from(slow), Relaxed);
            }
            slow
        }
        kind => kind == 2,
    }
}

/// The frame's submissions: when the first began, when the last had its lists,
/// and the time between one's end and the next one's begin.
#[derive(Clone, Copy, Default)]
struct Sent {
    first: Option<Instant>,
    last: Option<Instant>,
    between: Duration,
    count: u32,
}

static SENT: Mutex<Sent> = Mutex::new(Sent { first: None, last: None, between: Duration::ZERO, count: 0 });

/// A submission of the title that began at `began` has its lists.
pub(crate) fn sent(began: Instant) {
    if !on() {
        return;
    }
    let mut sent = SENT.lock().unwrap_or_else(|e| e.into_inner());
    sent.first.get_or_insert(began);
    if let Some(last) = sent.last {
        sent.between += began.saturating_duration_since(last);
    }
    sent.last = Some(Instant::now());
    sent.count += 1;
}

/// Page faults and pages read from the disk since the PC started (any
/// program), and the megabytes of RAM it can give out at once.
fn paging() -> Option<([u32; 2], u64)> {
    #[link(name = "ntdll", kind = "raw-dylib")]
    unsafe extern "system" {
        fn NtQuerySystemInformation(class: u32, info: *mut std::ffi::c_void, len: u32, ret_len: *mut u32) -> i32;
    }
    const SYSTEM_PERFORMANCE_INFORMATION: u32 = 2;
    // Of its 32-bit fields: `AvailablePages`, `PageFaultCount` and `PageReadCount`.
    const AVAILABLE: usize = 11;
    const FAULTS: usize = 15;
    const READ: usize = 20;
    let mut info = [0u64; 128];
    let mut len = 0;
    // SAFETY: a query into a buffer of the length given.
    let status = unsafe {
        NtQuerySystemInformation(SYSTEM_PERFORMANCE_INFORMATION, info.as_mut_ptr().cast(), size_of_val(&info) as u32, &mut len)
    };
    let field = |i: usize| (info[i / 2] >> (32 * (i % 2))) as u32;
    (status >= 0 && len as usize > (READ + 1) * 4).then(|| ([field(FAULTS), field(READ)], u64::from(field(AVAILABLE)) * 4096 >> 20))
}

/// The base's measures of one frame, in microseconds. Some lie within others:
/// a pipeline wait on a translator is part of `lists`.
#[derive(Clone, Copy, Default)]
pub(crate) struct Parts {
    pub(crate) frame: u64,
    pub(crate) present: u64,
    pub(crate) lists: u64,
    pub(crate) card: u64,
    pub(crate) prepare: u64,
    pub(crate) paced: u64,
}

/// What took the most of the frame, if that is at least 40 % of it.
fn owner(p: &Parts, before: u64, between: u64) -> &'static str {
    // The preparation of a submission lies between two of them.
    let parts = [
        ("tradutores", p.lists),
        ("apresentacao", p.present),
        ("espera_da_placa", p.card),
        ("preparacao", p.prepare),
        ("ritmo", p.paced),
        ("jogo_antes_de_enviar", before),
        ("jogo_entre_envios", between.saturating_sub(p.prepare + p.card)),
    ];
    let (name, most) = parts.into_iter().max_by_key(|p| p.1).unwrap_or_default();
    if most * 5 >= p.frame * 2 { name } else { "misto" }
}

#[derive(Default)]
struct Totals {
    since: Option<Instant>,
    frames: u64,
    long: u64,
    /// Faults and pages read, in the other frames and in the long ones.
    pages: [[u64; 2]; 2],
    waits: [u64; WAITS],
    before_us: u64,
    between_us: u64,
}

struct State {
    presented: Option<Instant>,
    read: Option<[u32; 2]>,
    totals: Totals,
}

static STATE: Mutex<State> = Mutex::new(State {
    presented: None,
    read: None,
    totals: Totals { since: None, frames: 0, long: 0, pages: [[0; 2]; 2], waits: [0; WAITS], before_us: 0, between_us: 0 },
});

/// A frame ends at `now`. `long`: the base says so too (`LARP_HITCH_MS`).
pub(crate) fn frame(now: Instant, parts: Parts, long: bool) {
    if !on() {
        return;
    }
    let waits = WAITED_US.each_ref().map(|n| n.swap(0, Relaxed));
    let sent = std::mem::take(&mut *SENT.lock().unwrap_or_else(|e| e.into_inner()));
    let paging = paging();
    let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let before = state.presented.replace(now).zip(sent.first).map_or(0, |(from, first)| {
        (first.saturating_duration_since(from).as_micros() as u64).saturating_sub(parts.present)
    });
    let between = sent.between.as_micros() as u64;
    let pages = paging.map_or([0; 2], |(now, _)| {
        state.read.replace(now).map_or([0; 2], |last| std::array::from_fn(|i| now[i].wrapping_sub(last[i])))
    });
    let ms = |us: u64| us as f64 / 1e3;
    if long {
        let [own, queued, driver, pipeline, noted, stopped, fast, slow, other] = waits.map(ms);
        let storage = crate::list::dstorage_backlog().unwrap_or_default();
        tracing::info!(
            dono = owner(&parts, before, between),
            quadro_ms = ms(parts.frame), tradutores_ms = ms(parts.lists),
            propria_ms = own, fila_ms = queued, driver_ms = driver, pipeline_ms = pipeline, anotada_ms = noted,
            parado_ms = stopped, rodando_p_ms = fast, rodando_e_ms = slow, outro_envio_ms = other,
            antes_de_enviar_ms = ms(before), entre_envios_ms = ms(between), envios = sent.count,
            faltas_de_pagina = pages[0], paginas_do_disco = pages[1], ram_livre_mb = paging.map_or(0, |p| p.1),
            leituras_na_fila = storage.0, leitura_mais_velha_ms = storage.1,
            vram_acima_mb = crate::cardmem::figures().map_or(0, |f| (f.used as i64 - f.budget as i64) >> 20),
            "Polar PPA: pausa"
        );
    }
    let t = &mut state.totals;
    let since = *t.since.get_or_insert(now);
    t.frames += 1;
    t.long += u64::from(long);
    t.pages[usize::from(long)].iter_mut().zip(pages).for_each(|(sum, n)| *sum += u64::from(n));
    t.waits.iter_mut().zip(waits).for_each(|(sum, us)| *sum += us);
    t.before_us += before;
    t.between_us += between;
    if now.saturating_duration_since(since) < Duration::from_secs(60) {
        return;
    }
    let t = std::mem::take(t);
    drop(state);
    let [own, queued, driver, pipeline, noted, stopped, fast, slow, other] = t.waits.map(|us| ms(us) / t.frames as f64);
    let each = |pages: u64, frames: u64| pages as f64 / frames.max(1) as f64;
    tracing::info!(
        quadros = t.frames, pausas = t.long,
        propria_ms = own, fila_ms = queued, driver_ms = driver, pipeline_ms = pipeline, anotada_ms = noted,
        parado_ms = stopped, rodando_p_ms = fast, rodando_e_ms = slow, outro_envio_ms = other,
        antes_de_enviar_ms = ms(t.before_us) / t.frames as f64, entre_envios_ms = ms(t.between_us) / t.frames as f64,
        faltas_por_quadro = each(t.pages[0][0], t.frames - t.long), faltas_por_pausa = each(t.pages[1][0], t.long),
        paginas_por_quadro = each(t.pages[0][1], t.frames - t.long), paginas_por_pausa = each(t.pages[1][1], t.long),
        "Polar PPA: minuto, por quadro"
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wait_is_told_by_what_the_translator_did() {
        let quiet = [Doing::Nothing; 2];
        assert_eq!(kind([Doing::Nothing, Doing::SetPipelineState], Some(0.0), true), Wait::Driver);
        assert_eq!(kind([Doing::FirstBindWait, Doing::Nothing], None, false), Wait::Driver);
        assert_eq!(kind([Doing::PipelineWait, Doing::Nothing], Some(0.1), false), Wait::Pipeline);
        assert_eq!(kind([Doing::GuardsLock, Doing::Nothing], Some(1.0), false), Wait::Noted);
        assert_eq!(kind(quiet, Some(0.1), true), Wait::Stopped);
        assert_eq!(kind(quiet, Some(0.9), true), Wait::Slow);
        assert_eq!(kind(quiet, None, false), Wait::Fast);
    }

    #[test]
    fn the_owner_has_two_fifths_of_the_frame() {
        let p = Parts { frame: 100, lists: 40, present: 30, ..Parts::default() };
        assert_eq!(owner(&p, 0, 0), "tradutores");
        assert_eq!(owner(&p, 50, 0), "jogo_antes_de_enviar");
        assert_eq!(owner(&Parts { lists: 39, ..p }, 10, 20), "misto");
        // What prepares a submission is not the title's time.
        assert_eq!(owner(&Parts { lists: 0, prepare: 45, ..p }, 0, 60), "preparacao");
        assert_eq!(owner(&Parts::default(), 0, 0), "jogo_entre_envios");
    }

    #[test]
    fn the_system_tells_its_free_ram_and_page_reads() {
        use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
        let (read, free) = paging().unwrap();
        let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
        // SAFETY: `dwLength` is set.
        assert_ne!(unsafe { GlobalMemoryStatusEx(&mut m) }, 0);
        assert!(free.abs_diff(m.ullAvailPhys >> 20) < 1024, "{free} against {}", m.ullAvailPhys >> 20);
        // 16 MB written for the first time are 4096 faults.
        let len = 16 << 20;
        // SAFETY: a fresh allocation, written within its length, then given back.
        unsafe {
            use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_READWRITE, VirtualAlloc, VirtualFree};
            let at = VirtualAlloc(std::ptr::null(), len, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE);
            assert!(!at.is_null());
            std::ptr::write_bytes(at.cast::<u8>(), 1, len);
            VirtualFree(at, 0, MEM_RELEASE);
        }
        let [faults, pages] = std::array::from_fn(|i| paging().unwrap().0[i].wrapping_sub(read[i]));
        assert!((4096..1 << 24).contains(&faults) && pages < 1 << 24, "{faults} {pages}");
    }

    /// The cost, in the release build: `cargo test --release ppa_cost -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn ppa_cost() {
        let us = |n: u32, work: &mut dyn FnMut()| {
            let start = Instant::now();
            (0..n).for_each(|_| work());
            start.elapsed().as_secs_f64() * 1e6 / f64::from(n)
        };
        let seen = Seen::new();
        println!("frame {:.3} us", us(20_000, &mut || frame(Instant::now(), Parts::default(), false)));
        println!("submission {:.3} us", us(20_000, &mut || sent(Instant::now())));
        println!("chunk {:.4} us", us(1_000_000, &mut || seen.here()));
        println!("wait {:.3} us", us(20_000, &mut || { Watch::begin(Some((&seen, Some(1)))).unwrap().end(Some(2)); }));
    }
}
