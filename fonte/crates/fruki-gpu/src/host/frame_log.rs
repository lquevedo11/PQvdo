//! The frame meter's half of the benchmark record (`FRUKI_MOTOR_BENCH_CSV`,
//! `crate::bench`): the row of every frame the host presents, built on the
//! present thread from the layer's counters and handed to the record's
//! writer thread.
//!
//! Why here: the meter (`Meter::frame`) already runs once for every host
//! Present, under the presenter's lock, and it is the thread that swaps the
//! periodic lines' counters to zero; reading the run totals (`take`/`total`
//! in `host.rs`) on the same thread means no read falls between a swap and
//! what it took. Building is split in two so it can be tested without a
//! host: [`sample`] reads the live sources (relaxed loads, plus a process
//! memory query every `PROCESS_EVERY`th row and a system memory query every
//! `SYSTEM_EVERY`th), and [`FrameLog::build`] adds the identity and time
//! columns and turns the totals into the change since the last row
//! (`bench::deltas`). Nothing here locks a mutex a draw takes: the tags'
//! copy has a lock of its own, taken by the title's Present and here.
//!
//! The columns are those of `crate::bench`'s table, in its order, so the
//! bench kit's tools read the same file from every build. Of them, this
//! base has no source for some; those are written 0 on every row
//! ([`ZERO_HERE`]): the card meter's columns (no card meter), the texture
//! preparing at submission (`tex_refresh_*`: `PREPARING` here has only the
//! copies), the bindless texture pass, its census and what it served, the
//! host texture copies' made / let go / remade counts and sizes, the
//! levels on demand, the texture room test and its line, the live host
//! copies' and staging sizes, the PC-memory pressure flags, the idle
//! let-go, the list translators' processor time, `ab_phase` (no
//! `FRUKI_MOTOR_AB`), the `make_*` columns (no `FRUKI_MOTOR_MAKE_STALLS`) and the
//! `stage_*` columns (no
//! `FRUKI_MOTOR_STREAM_STAGES`). The reserved phase-2 columns stay empty, as in
//! every build. The card's memory readings are refreshed by the row itself
//! when the last reading is older than [`VRAM_REFRESH_MS`].

use std::sync::atomic::Ordering::{Acquire, Relaxed};
use std::time::{Duration, Instant};

use crate::bench::{self, Bench, C, Row};

/// What the host Present said of the frame the row is for.
#[derive(Clone, Copy, Debug)]
pub(super) struct Presented {
    /// The title's Present number (`queue.rs` `FRAMES`).
    pub(super) present: u64,
    /// The swap chain's answer, and the retry's when it was asked again.
    pub(super) first: i32,
    pub(super) retry: Option<i32>,
    /// The host Present call's µs, when it was timed.
    pub(super) call_us: Option<u64>,
}

/// present_status: 0 `S_OK`; 1 refused with tearing, `S_OK` from the
/// retry; 2 refused; 3 another success code (`DXGI_STATUS_OCCLUDED` and the
/// like: not refused, but maybe not shown), from either call.
fn status(first: i32, retry: Option<i32>) -> u64 {
    let (answer, retried) = match retry {
        _ if first >= 0 => (first, false),
        Some(r) if r >= 0 => (r, true),
        _ => return 2,
    };
    match (answer, retried) {
        (0, false) => 0,
        (0, true) => 1,
        _ => 3,
    }
}

pub(super) struct FrameLog {
    bench: &'static Bench,
    /// The last row's moment (at first, the meter's making).
    last: Instant,
    /// The run totals of the last row, for the Δ columns.
    prev: Row,
}

/// How old the card's memory readings may be before a row asks the card
/// again (`Host::video_memory`, which caches them for the record).
pub(super) const VRAM_REFRESH_MS: u64 = 250;

impl FrameLog {
    /// The record's half for a new frame meter, when `FRUKI_MOTOR_BENCH_CSV` is
    /// set and its file could be made (once a run: a second meter goes on
    /// writing the same file).
    pub(super) fn open(now: Instant) -> Option<Self> {
        let bench = bench::init(now)?;
        Some(Self::new(bench, now, sample(bench, 0, 0)))
    }

    /// With `baseline` as the totals the first row's Δ columns start from.
    fn new(bench: &'static Bench, now: Instant, baseline: Row) -> Self {
        FrameLog { bench, last: now, prev: baseline }
    }

    /// The row of a host Present at `now`, handed to the writer (never
    /// waiting for it).
    pub(super) fn row(&mut self, host: &super::Host, now: Instant, presented: Presented) {
        let at = super::VIDEO_MEMORY_AT.load(Acquire);
        if at == 0 || (super::now_ms() + 1).saturating_sub(at) > VRAM_REFRESH_MS {
            let _ = host.video_memory();
        }
        let host_row = self.bench.next_row();
        let sample = sample(self.bench, host_row, presented.present);
        let row = self.build(now, host_row, presented, sample);
        self.bench.send(row);
    }

    /// `sample` (run totals and gauges) as the row of `host_row` at `now`.
    fn build(&mut self, now: Instant, host_row: u64, presented: Presented, mut row: Row) -> Row {
        let ns = |d: Duration| d.as_nanos() as u64;
        row.set(C::Present, presented.present);
        row.set(C::HostRow, host_row);
        row.set(C::UnixUs, self.bench.unix_us(now));
        row.set(C::ElapsedMs, ns(now.saturating_duration_since(self.bench.epoch())));
        row.set(C::FrameMs, ns(now.saturating_duration_since(self.last)));
        row.set_opt(C::PresentCallMs, presented.call_us);
        row.set(C::PresentStatus, status(presented.first, presented.retry));
        bench::deltas(&mut row, &mut self.prev);
        self.last = now;
        row
    }

    /// Asks for the rows so far to reach the file (the presenter is
    /// dropped), without waiting: the writer flushes within its next sleep.
    pub(super) fn flush(&self) {
        self.bench.flush(Duration::ZERO);
    }
}

/// The columns this base has no source for, written 0 on every row (see
/// the module's notes; the `stage_*` columns, `bench::STAGE_COLUMNS`, too).
pub(super) const ZERO_HERE: &[C] = &[
    C::TexRefreshMs,
    C::TexRefreshReadMb,
    C::CardListsMs,
    C::CardLists,
    C::CardSyncMs,
    C::CardCheckMs,
    C::CardReadUptoPresent,
    C::TexPassMs,
    C::TexPasses,
    C::TexCensusPace,
    C::TexQueue,
    C::TexDue,
    C::TexDueLayerLate,
    C::TexDueTitleLate,
    C::TexHeldNow,
    C::TexQueueTitleMem,
    C::TexPartial,
    C::TexOldestDueFrames,
    C::TexUploaded,
    C::TexUploadedMb,
    C::TexServedFirstLook,
    C::TexServedFirstLookDueFrames,
    C::TexServedAfterAbsent,
    C::TexServedAfterAbsentWriteFrames,
    C::TexLetGo,
    C::TexLetGoMb,
    C::TexRemade,
    C::TexRemadeMb,
    C::TexMade,
    C::TexStreamedOut,
    C::LvlLeftEmpty,
    C::LvlRequeued,
    C::TexLineMb,
    C::TexWeighedMb,
    C::Room,
    C::HostTexCopiesMb,
    C::TitleCopiesMb,
    C::StagingMb,
    C::HostPressured,
    C::UploadRefused,
    C::IdleLetGoRuns,
    C::IdleLetGoMs,
    C::ListCpuMs,
    C::AbPhase,
    C::MakeFrameN,
    C::MakeFrameMs,
    C::MakeLongMs,
    C::CopytableLockWaitMs,
];

/// The process's memory in bytes: working set, private commit (also the
/// compile memory guard's, `crate::compilemem`).
pub(crate) fn process_memory() -> (u64, u64) {
    use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    let mut c = PROCESS_MEMORY_COUNTERS { cb: size_of::<PROCESS_MEMORY_COUNTERS>() as u32, ..Default::default() };
    // SAFETY: our own process and a sized structure.
    if unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut c, c.cb) } == 0 {
        return (0, 0);
    }
    (c.WorkingSetSize as u64, c.PagefileUsage as u64)
}

/// The PC's memory: free RAM, commit left under the current limit, the
/// current limit; `None` when it could not be asked.
fn system_memory() -> Option<[u64; 3]> {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    // SAFETY: plain data the call fills in.
    let mut m: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
    m.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
    // SAFETY: a sized structure.
    (unsafe { GlobalMemoryStatusEx(&mut m) } != 0).then_some([m.ullAvailPhys, m.ullAvailPageFile, m.ullTotalPageFile])
}

/// The live sources of a row: run totals for the Δ columns, and gauges.
/// `host_row` 0 is the baseline, which reads no memory figures; `present`
/// is the title Present the row is for, whose tag record it takes.
fn sample(bench: &Bench, host_row: u64, present: u64) -> Row {
    let mut r = Row::EMPTY;
    let get = |a: &std::sync::atomic::AtomicU64| a.load(Relaxed);
    for &c in ZERO_HERE.iter().chain(&bench::STAGE_COLUMNS) {
        r.set(c, 0);
    }
    r.set(C::RowsLost, bench.lost());
    r.set(C::PaceFrame, crate::frame::current());
    if let Some((at, tags)) = crate::remote::tags(present) {
        r.set(C::TagPresent, at);
        r.set(C::TagSeq, u64::from(tags[0]));
        r.set(C::TagSeg, u64::from(tags[1]));
        let floats = [C::TagX, C::TagY, C::TagZ, C::TagHeading, C::TagSpeed, C::TagSpare];
        for (c, &bits) in floats.into_iter().zip(&tags[2..]) {
            r.set(c, u64::from(bits));
        }
    }
    let [presents, interval_us, held_us] = bench::TITLE.totals();
    r.set(C::TitlePresents, presents);
    r.set(C::TitleIntervalMs, interval_us);
    r.set(C::TitleInPresentMs, held_us);

    // The layer's preparing and the card, as run totals.
    r.set(C::SubmitBeforePrepMs, get(&super::SUBMIT_BEFORE_PREP_US));
    let submission = |i: usize| super::total(&super::SUBMISSION_US[i], &super::SUBMISSION_TAKEN[i]);
    r.set(C::PrepMs, submission(0));
    r.set(C::WaitedCardMs, submission(1));
    let preparing = |i: usize| super::total(&super::PREPARING[i], &super::PREPARING_TAKEN[i]);
    r.set(C::CopiesMs, preparing(0));
    r.set(C::CopiesMb, preparing(1));
    let back = |i: usize| super::total(&super::COPY_BACK[i], &super::COPY_BACK_TAKEN[i]);
    r.set(C::CopybackMs, back(0));
    r.set(C::CopybackMb, back(1));
    r.set(C::WorkedMs, super::worked());
    let clock = |i: usize| super::total(&super::CARD_CLOCK_US[i], &super::CARD_CLOCK_TAKEN[i]);
    r.set(C::CardIdleMs, clock(0));
    r.set(C::CardIdleBehindMs, clock(1));
    let idle_since = get(&super::IDLE_SINCE_US);
    let idle_open = if idle_since != 0 { (super::now_us() + 1).saturating_sub(idle_since) } else { 0 };
    r.set(C::CardIdleOpenMs, idle_open);
    let late = |i: usize| super::total(&super::LATE_STATS[i], &super::LATE_STATS_TAKEN[i]);
    r.set(C::Settles, late(1));
    r.set(C::SettleMs, late(12));

    // Draws and pipelines.
    r.set(C::Draws, crate::draw::drawn());
    r.set(C::Dispatches, crate::draw::dispatched());
    r.set(C::Dropped, crate::draw::dropped_all());
    r.set(C::PipeQueued, crate::pipeline::making());
    let [made, made_us, loaded, loaded_us] = crate::pipeline::library_counts();
    r.set(C::PipeMade, made);
    r.set(C::PipeMadeMs, made_us);
    r.set(C::PipeLoaded, loaded);
    r.set(C::PipeLoadedMs, loaded_us);
    r.set(C::CompilePutOff, crate::memguard::refused_all());
    crate::bench::PIPELINE_WAITS.set_totals(&mut r);
    let (hits, misses) = crate::shader_cache::counts();
    r.set(C::ShaderHits, hits);
    r.set(C::ShaderMisses, misses);

    // Memory: the cached readings of the card's, and the system's every Nth row.
    let memory_at = super::VIDEO_MEMORY_AT.load(Acquire);
    if memory_at != 0 {
        let [budget, used, shared_used, shared_budget] = super::VIDEO_MEMORY.each_ref().map(get);
        r.set(C::VramAgeMs, (super::now_ms() + 1).saturating_sub(memory_at));
        r.set(C::VramUsedMb, used);
        r.set(C::VramBudgetMb, budget);
        r.set(C::SharedUsedMb, shared_used);
        r.set(C::SharedBudgetMb, shared_budget);
    }
    if host_row != 0 && host_row.is_multiple_of(bench::PROCESS_EVERY) {
        let (working_set, private) = process_memory();
        r.set(C::ProcPrivateMb, private);
        r.set(C::ProcWsMb, working_set);
    }
    if host_row != 0
        && host_row.is_multiple_of(bench::SYSTEM_EVERY)
        && let Some([avail, commit_left, commit_limit]) = system_memory()
    {
        r.set(C::SysAvailPhysMb, avail);
        r.set(C::SysCommitLeftMb, commit_left);
        r.set(C::SysCommitLimitMb, commit_limit);
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicU64;

    fn shown(present: u64) -> Presented {
        Presented { present, first: 0, retry: None, call_us: Some(1_250) }
    }

    /// The cells of a CSV line, by column.
    fn cells(line: &str) -> Vec<String> {
        line.split(',').map(str::to_owned).collect()
    }

    #[test]
    fn csv_records_intervals_and_draw_deltas_without_replacing_a_capture() {
        let dir = bench::TempDir::new("frame-log");
        let path = dir.path().join("frames.csv");
        let start = Instant::now();
        let bench: &'static Bench = Box::leak(Box::new(Bench::start(&path, start).unwrap()));
        assert!(Bench::start(&path, start).is_err(), "an existing capture is never replaced");
        let mut baseline = Row::EMPTY;
        baseline.set(C::Draws, 10);
        baseline.set(C::PrepMs, 1_000);
        baseline.set(C::RowsLost, 0);
        let mut log = FrameLog::new(bench, start, baseline);
        let totals = |draws: u64, prep_us: u64| {
            let mut r = Row::EMPTY;
            r.set(C::Draws, draws);
            r.set(C::PrepMs, prep_us);
            r.set(C::RowsLost, 0);
            r.set(C::TexQueue, 7);
            r
        };
        let first = log.build(start + Duration::from_millis(12), 1, shown(40), totals(14, 3_000));
        // Present 41 never reached the host: 42 is the next row.
        let mut refused = shown(42);
        refused.first = -1;
        refused.retry = Some(0);
        // Prep went back (a submitting thread took back time it had added).
        let second = log.build(start + Duration::from_millis(27), 2, refused, totals(19, 2_500));
        bench.send(first);
        bench.send(second);
        assert!(bench.flush(Duration::from_secs(10)));
        let csv = std::fs::read_to_string(&path).unwrap();
        let lines: Vec<&str> = csv.lines().collect();
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0], bench::header());
        let col = |c: C| c as usize;
        let (a, b) = (cells(lines[1]), cells(lines[2]));
        let identity = [C::Present, C::HostRow, C::ElapsedMs, C::FrameMs, C::Draws];
        assert_eq!(identity.map(|c| a[col(c)].as_str()), ["40", "1", "12.000", "12.000", "4"]);
        assert_eq!(identity.map(|c| b[col(c)].as_str()), ["42", "2", "27.000", "15.000", "5"]);
        let both = |c: C| (a[col(c)].as_str(), b[col(c)].as_str());
        assert_eq!(both(C::PrepMs), ("2.000", "0.000"), "a total that went back writes 0");
        assert_eq!(both(C::PresentStatus), ("0", "1"));
        assert_eq!(a[col(C::PresentCallMs)], "1.250");
        assert_eq!(a[col(C::TexQueue)], "7", "a gauge as it is");
        assert_eq!(a[col(C::RowsLost)], "0");
        // unix_us is the epoch's plus the time since it.
        let unix: u64 = a[col(C::UnixUs)].parse().unwrap();
        assert_eq!(unix, bench.unix_us(start) + 12_000);
        // Unsampled memory, absent tags and the reserved phase-2 columns are empty.
        let empty = [C::ProcPrivateMb, C::SysAvailPhysMb, C::TagPresent, C::TagX, C::TagSeq];
        for c in empty.into_iter().chain(bench::PHASE_TWO) {
            assert_eq!(a[col(c)], "", "{:?}", c);
        }
        // A third row continues from the larger prep total, not the one that went back.
        let third = log.build(start + Duration::from_millis(40), 3, shown(43), totals(19, 3_100));
        assert_eq!(third.get(C::PrepMs), Some(100));
    }

    #[test]
    fn columns_without_a_source_here_are_zero_and_the_rest_are_not_touched() {
        let dir = bench::TempDir::new("frame-log-zero");
        let bench = Bench::start(&dir.path().join("rows.csv"), Instant::now()).unwrap();
        let mut baseline = sample(&bench, 0, 0);
        let mut row = sample(&bench, 1, 1);
        bench::deltas(&mut row, &mut baseline);
        for &c in ZERO_HERE.iter().chain(&bench::STAGE_COLUMNS) {
            assert_eq!(row.get(c), Some(0), "{c:?}");
        }
        // Not sampled on row 1, and no remote block in a test: empty.
        for c in [C::ProcPrivateMb, C::SysAvailPhysMb, C::TagPresent, C::TagSeq] {
            assert_eq!(row.get(c), None, "{c:?}");
        }
        for c in bench::PHASE_TWO {
            assert_eq!(row.get(c), None, "{c:?} stays reserved");
            assert!(!ZERO_HERE.contains(&c));
        }
        // Sampled on their rows.
        let every = sample(&bench, bench::PROCESS_EVERY * bench::SYSTEM_EVERY, 1);
        assert!(every.get(C::ProcWsMb).is_some_and(|v| v > 0));
        assert!(every.get(C::SysCommitLimitMb).is_some_and(|v| v > 0));
    }

    #[test]
    fn present_status_tells_shown_retried_refused_and_other_success() {
        /// `DXGI_STATUS_OCCLUDED`: a success code for a frame not shown.
        const OCCLUDED: i32 = 0x087A_0001;
        assert_eq!(status(0, None), 0);
        assert_eq!(status(-5, Some(0)), 1);
        assert_eq!(status(-5, Some(-5)), 2);
        assert_eq!(status(-5, None), 2);
        assert_eq!(status(OCCLUDED, None), 3, "not refused, and not said to be shown");
        assert_eq!(status(1, None), 3);
        assert_eq!(status(-5, Some(OCCLUDED)), 3);
    }

    #[test]
    fn a_taken_counter_keeps_a_monotonic_total() {
        let (counter, taken) = (AtomicU64::new(0), AtomicU64::new(0));
        let mut totals = Vec::new();
        counter.fetch_add(5, Relaxed);
        totals.push(super::super::total(&counter, &taken));
        // The periodic line takes what it holds, as its swap did.
        assert_eq!(super::super::take(&counter, &taken), 5);
        totals.push(super::super::total(&counter, &taken));
        counter.fetch_add(3, Relaxed);
        counter.fetch_add(4, Relaxed);
        totals.push(super::super::total(&counter, &taken));
        assert_eq!(super::super::take(&counter, &taken), 7);
        assert_eq!(super::super::take(&counter, &taken), 0);
        totals.push(super::super::total(&counter, &taken));
        assert_eq!(totals, [5, 5, 12, 12], "monotonic, and the sum of every add");
        // A take-back under zero (`PREPARING`) wraps the live counter; the
        // total still comes out right.
        counter.fetch_sub(2, Relaxed);
        super::super::take(&counter, &taken);
        counter.fetch_add(2, Relaxed);
        assert_eq!(super::super::total(&counter, &taken), 12);
    }
}
