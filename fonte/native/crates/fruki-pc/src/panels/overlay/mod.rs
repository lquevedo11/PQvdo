//! How the game runs, in a corner of the picture, as the base shows it: F3 has all of it or nothing, F9 goes through its sizes (one line, what one
//! looks at most, all of it, nothing). The look is that of the base's `overlay/` (GPL-3.0-or-later).
//!
//! All of it happens on the panels' thread, twice a second while it is open ([`EVERY`]). A panel that says the same as before is not painted again, and
//! so not copied for the card either. What this renderer does not know has no line: when the card itself was idle, what a frame copied.
//! In the place of the base's bar of a frame's phases is what [`render::slow`] notes: how long whatever of ours can hold a frame up took, for each
//! frame. That is the sum of all threads, so it is no part of the frame's own time.
mod draw;
pub(super) mod line;
mod look;
mod small;
mod specs;
mod stats;
pub(super) mod temps;

pub(super) fn pc() -> String {
    specs::line()
}

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, Instant};

use windows::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows_sys::Win32::System::Threading::GetCurrentProcess;

use super::Pane;
use super::figures::Figures;
use super::page::Colour;
use super::words::say;
use crate::render::figures::{Counted, Kept, Made};
use crate::render::rr::State;
use crate::render::slow::{KINDS, On};
use crate::{render, settings};
use draw::theme;
use look::{Look, Part};
#[allow(unused_imports, reason = "for Fruki's menu, which has these options")]
pub(crate) use look::set;
use small::{Pen, Said};
use stats::{FRAMES, GRAPHS, HISTORY, Piece, Row, Stats, largest_first, metric, small, strong, tone_in, toned};

/// How often there are new figures.
pub(super) const EVERY: Duration = Duration::from_millis(500);
/// How much there is of the figures.
pub(super) const NOTHING: u8 = 0;
pub(super) const SMALL: u8 = 1;
pub(super) const MEDIUM: u8 = 2;
pub(super) const ALL: u8 = 3;

/// ... after F3: all if there was nothing, else nothing.
pub(super) fn shown_or_not(now: u8) -> u8 {
    if now == NOTHING { ALL } else { NOTHING }
}

/// ... after F9.
pub(super) fn next_size(now: u8) -> u8 {
    if now >= ALL { NOTHING } else { now + 1 }
}

/// ... at the start, by what `FRUKI_MOTOR_PERF_OVERLAY` says.
pub(super) fn size_named(name: &str) -> u8 {
    match name.trim().to_ascii_lowercase().as_str() {
        "" | "0" | "off" => NOTHING,
        "mini" | "small" | "simple" => SMALL,
        "large" | "full" | "all" => ALL,
        _ => MEDIUM,
    }
}

/// The slowest hundredth of fewer frames than this says little.
const ENOUGH: usize = 100;
/// How much of what is new counts in the bar of what held frames up: one slow frame does not throw it about.
const SMOOTH: f32 = 0.25;
/// Parts of the bars smaller than this lie together: microseconds of a frame, bytes; and bytes that are worth a line.
const LEAST_TIME: u64 = 500;
const LEAST_BYTES: u64 = 100 << 20;
const LINE_BYTES: u64 = 64 << 20;
/// A frame at thirty a second, in microseconds.
const MARK: u64 = 33_333;

/// The kinds of [`render::slow`] on the bar. Not there: the driver's long calls, what it compiles and what stood still, which happen inside of others.
/// (None has a colour of its own: a part of a bar has the tone of its place in it, [`stats::largest_first`].)
const HELD: [(On, &str, &str); KINDS - 6] = [
    (On::Card, "GPU", "Waits for GPU"),
    (On::Programs, "PRG", "Waits for programs"),
    (On::Textures, "TXW", "Waits for textures"),
    (On::Making, "TXM", "Textures made"),
    (On::Mapping, "MAP", "Memory mappings"),
    (On::Heaps, "HEA", "Heaps made"),
    (On::Buffers, "BUF", "Buffers followed"),
    (On::Pages, "PAG", "Pages"),
    (On::Lists, "EXE", "Lists sent"),
    (On::Screen, "PRS", "Present"),
    (On::Memory, "WIN", "Windows' memory"),
    (On::Report, "LOG", "Log lines"),
    (On::Books, "TXB", "Textures' books"),
];

/// The PC's memory in bytes: what of the game's is in it, and all the game has; free, all of it, and what is left with the page file.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Memory {
    game: u64,
    committed: u64,
    free: u64,
    all: u64,
    left: u64,
}

impl Memory {
    fn now() -> Option<Memory> {
        let mut game = PROCESS_MEMORY_COUNTERS { cb: size_of::<PROCESS_MEMORY_COUNTERS>() as u32, ..Default::default() };
        // SAFETY: questions about this process and the system; both structures say how large they are.
        unsafe {
            let mut all: MEMORYSTATUSEX = std::mem::zeroed();
            all.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
            let known = K32GetProcessMemoryInfo(windows::Win32::Foundation::HANDLE(GetCurrentProcess()), &mut game, game.cb).as_bool() && GlobalMemoryStatusEx(&mut all) != 0;
            known.then(|| Memory {
                game: game.WorkingSetSize as u64,
                committed: game.PagefileUsage as u64,
                free: all.ullAvailPhys,
                all: all.ullTotalPhys,
                left: all.ullAvailPageFile,
            })
        }
    }
}

/// For each frame since the last figures: draws, those left out, and microseconds of each kind of [`render::slow`].
#[derive(Clone, Copy, Debug, PartialEq)]
struct Each {
    draws: f32,
    late: f32,
    held: [f32; KINDS],
}

impl Each {
    fn between(before: &Counted, now: &Counted) -> Option<Each> {
        let frames = now.frames.checked_sub(before.frames).filter(|&n| n > 0)? as f32;
        let each = |a: u64, b: u64| b.saturating_sub(a) as f32 / frames;
        let mut held: [f32; KINDS] = std::array::from_fn(|i| each(before.held[i], now.held[i]) / 1000.0);
        // (Heaps are made while memory is mapped, and noted there too.)
        held[On::Mapping as usize] = (held[On::Mapping as usize] - held[On::Heaps as usize]).max(0.0);
        Some(Each { draws: each(before.draws, now.draws), late: each(before.late, now.late), held })
    }
}

/// What the whole panel is made of.
#[derive(Clone, Debug, Default)]
struct Facts {
    numbers: Figures,
    size: [u32; 2],
    model: &'static str,
    build: &'static str,
    made: Made,
    each: Option<Each>,
    /// Milliseconds Reflex holds each frame back, if it is on.
    reflex: Option<f32>,
    pipelines: u64,
    /// Used and given: of the card's memory, of the PC's that the card reads.
    card: Option<[[u64; 2]; 2]>,
    kept: Kept,
    memory: Option<Memory>,
    warm: Option<(String, temps::Heat)>,
    /// Its lanes to the PC, if they are too few.
    lanes: Option<u32>,
    specs: Vec<String>,
    graphs: [Vec<f32>; GRAPHS],
    /// What the panel itself costs a frame (microseconds).
    cost: f32,
}

fn gigabytes(bytes: u64) -> f64 {
    bytes as f64 / f64::from(1 << 30)
}

/// What stands behind the upscaler's name of Ray Reconstruction, and whether something of it is missing. (The menu says why.)
fn reconstruction(state: &State) -> (&'static str, bool) {
    match state {
        State::Off => ("", false),
        State::Waits => (" + RR waits", false),
        State::Makes => (" + RR", false),
        State::Filtered { next: true } => (" + RR (restart)", true),
        State::Filtered { next: false } => (" + RR (filtered)", true),
        State::Not(_) => (", no RR", true),
    }
}

fn warmth(heat: temps::Heat) -> Colour {
    match heat {
        temps::Heat::Waiting => theme::TEXT_THIRD,
        temps::Heat::Normal => theme::TEXT_MAIN,
        temps::Heat::Hot => theme::WARNING,
    }
}

fn rate(ms: f32) -> String {
    format!("{:.1}", 1000.0 / ms.max(0.001))
}

impl Facts {
    /// How fast the game runs. What the engine draws is white, large; what is generated on top of that is green.
    fn head(&self, look: &Look) -> Vec<Row> {
        let n = &self.numbers;
        let mut rows = vec![strong("FPS", n.frame.map_or("-".into(), rate), theme::TEXT_MAIN), metric("Frame", n.frame.map_or("-".into(), |ms| format!("{ms:.1} ms")), theme::TEXT_MAIN)];
        // (How long each of the last frames took, as a line: with the graphs, and while there are frames.)
        if look.has(Part::Graphs) && !n.last.is_empty() {
            rows.push(Row::Trace(n.last[n.last.len().saturating_sub(FRAMES)..].to_vec()));
        }
        // (What the window gets, the engine's own among them. While none are made there is no line.)
        rows.extend(n.shown.map(|shown| metric("With frame gen", format!("{shown} FPS"), theme::ACCENT)));
        rows
    }

    /// Whether the card's memory is full.
    fn full(&self, [used, given]: [u64; 2]) -> bool {
        // (What only stays for later goes as soon as anything needs the room: with it alone the card is not full.)
        given > 0 && used.saturating_sub(self.kept.later) as f64 > given as f64 * 0.85
    }

    /// The upscaler's line.
    fn upscaler(&self) -> Row {
        let (rays, missing) = reconstruction(&self.made.reconstruction);
        match self.made.upscaler {
            Some((name, _)) => {
                // (Which FSR: on a Radeon that has no FSR 4 it is 3.1, and one should see that.)
                let name = self.made.fsr.as_ref().map_or(name.to_owned(), |number| format!("{name} {number}"));
                metric("Upscaler", name + rays, if missing { theme::WARNING } else { theme::ACCENT })
            }
            None => metric("Upscaler", "Title's own".to_owned() + rays, if missing { theme::WARNING } else { theme::TEXT_THIRD }),
        }
    }

    /// The medium panel: what one looks at most, to be read while playing.
    fn glance(&self, look: &Look) -> Stats {
        let n = &self.numbers;
        let mut parts: Vec<Vec<Row>> = Vec::new();
        if look.has(Part::Fps) {
            let mut rows = self.head(look);
            if let Some([hundredth, _, longest]) = n.slow.filter(|_| n.last.len() >= ENOUGH) {
                rows.push(metric("1% low", rate(hundredth) + " FPS", theme::TEXT_MAIN));
                rows.push(metric("Longest", format!("{longest:.0} ms"), theme::TEXT_THIRD));
            }
            parts.push(rows);
        }
        let share = |used: u64, all: u64| if all > 0 { used as f32 / all as f32 } else { 0.0 };
        let meter = |label, value, part, colour| Row::Meter { label, value, part, colour };
        let mut meters = Vec::new();
        if look.has(Part::Gpu) {
            meters.extend(n.card.map(|busy| meter("GPU", format!("{busy:.0}%"), busy / 100.0, theme::TEXT_MAIN)));
        }
        if let Some([own @ [used, given], _]) = self.card.filter(|_| look.has(Part::Memory)) {
            let colour = if self.full(own) { theme::ERROR } else { theme::TEXT_MAIN };
            if self.full(own) {
                meters.push(metric("Card memory", "Full: lower textures".into(), theme::WARNING));
            }
            meters.push(meter("VRAM", format!("{:.1}/{:.1} GB", gigabytes(used), gigabytes(given)), share(used, given), colour));
        }
        if look.has(Part::Cpu) {
            meters.extend(n.processor.map(|[_, all]| meter("CPU", format!("{all:.0}%"), all / 100.0, theme::TEXT_MAIN)));
        }
        if let Some(m) = self.memory.filter(|_| look.has(Part::Memory)) {
            let (used, colour) = (m.all.saturating_sub(m.free), if m.free < 3 << 30 { theme::WARNING } else { theme::TEXT_MAIN });
            meters.push(meter("RAM", format!("{:.1}/{:.0} GB", gigabytes(used), gigabytes(m.all)), share(used, m.all), colour));
        }
        parts.push(meters);
        if look.has(Part::Picture) {
            let [w, h] = self.made.output;
            let mut rows = vec![self.upscaler(), metric("Output", format!("{w}×{h}"), theme::TEXT_MAIN)];
            // (While some are being made, stutter and missing things come from that.)
            rows.extend((n.waiting > 0).then(|| metric("Shaders", format!("{} queued", n.waiting), theme::WARNING)));
            parts.push(rows);
        }
        if let Some((value, heat)) = self.warm.clone().filter(|_| look.has(Part::Warm)) {
            parts.push(vec![metric("GPU temp", value, warmth(heat))]);
        }
        parts.retain(|rows| !rows.is_empty());
        Stats { rows: parts.join(&Row::Divider), ..Stats::default() }
    }

    fn stats(&self, look: &Look) -> Stats {
        let n = &self.numbers;
        let mut parts: Vec<Vec<Row>> = Vec::new();
        if look.has(Part::Fps) {
            let mut rows = self.head(look);
            // (More were asked for than the card or its driver makes.)
            rows.extend(n.less.map(|[asked, shown]| metric("Frame gen", format!("{shown}x / {asked}x"), theme::TEXT_MAIN)));
            match n.slow.filter(|_| n.last.len() >= ENOUGH) {
                Some([hundredth, thousandth, longest]) => rows.extend([
                    metric("1% low", rate(hundredth) + " FPS", theme::TEXT_MAIN),
                    metric("0.1% low", rate(thousandth) + " FPS", theme::TEXT_MAIN),
                    metric("Longest", format!("{longest:.0} ms"), theme::TEXT_THIRD),
                ]),
                None => rows.push(metric("Longest", "-".into(), theme::TEXT_THIRD)),
            }
            parts.push(rows);
        }
        if look.has(Part::Game) {
            parts.push(vec![
                metric("Console", self.model.trim_start_matches("Xbox ").to_owned(), theme::TEXT_MAIN),
                metric("Build", self.build.chars().take(28).collect(), theme::TEXT_THIRD),
            ]);
        }
        if look.has(Part::Picture) {
            let size = |[w, h]: [u32; 2]| format!("{w}×{h}");
            let on = |on: bool| if on { theme::ACCENT } else { theme::TEXT_THIRD };
            let mut rows = Vec::new();
            rows.extend(self.made.upscaler.map(|(_, drawn)| metric("Scene", size(drawn), theme::TEXT_MAIN)));
            rows.push(metric("Output", size(self.made.output) + if self.made.hdr { "  HDR" } else { "" }, theme::TEXT_MAIN));
            if self.made.output != self.size {
                rows.push(metric("Window", size(self.size), theme::TEXT_THIRD));
            }
            rows.push(self.upscaler());
            let reflex = ["Off", "On", "On + boost", "Rests (XeSS)"][usize::from(self.made.reflex.min(render::reflex::RESTING))];
            rows.push(metric("Reflex", reflex.into(), on(self.made.reflex > 0)));
            rows.push(metric("Ray tracing", if self.made.rays { "Hardware (DXR)" } else { "Off" }.into(), on(self.made.rays)));
            parts.push(rows);
        }
        if look.has(Part::Gpu) {
            let mut rows = Vec::new();
            if let Some(each) = &self.each {
                rows.extend([
                    metric("Waits for GPU", format!("{:.1} ms", each.held[On::Card as usize] / 1000.0), theme::TEXT_MAIN),
                ]);
                // (With Reflex on the wait for the card is there, before a frame begins, and none is left for the line above.)
                rows.extend(self.reflex.map(|ms| metric("Reflex waits", format!("{ms:.1} ms"), theme::TEXT_MAIN)));
                rows.extend([
                    metric("Draws", format!("{:.0}", each.draws), theme::TEXT_MAIN),
                    metric("Dropped", format!("{:.0}", each.late), if each.late >= 1.0 { theme::ERROR } else { theme::ACCENT }),
                ]);
            }
            rows.extend(n.card.map(|busy| small("GPU", format!("{busy:.0}%"), theme::TEXT_THIRD)));
            rows.extend(self.lanes.map(|lanes| metric("PCIe lanes", format!("x{lanes}"), theme::ERROR)));
            parts.push(rows);
        }
        if let Some((value, heat)) = self.warm.clone().filter(|_| look.has(Part::Warm)) {
            let row = metric("GPU temp", value, warmth(heat));
            // (With the card's other lines, if they are there.)
            match parts.last_mut().filter(|_| look.has(Part::Gpu)) {
                Some(rows) => rows.push(row),
                None => parts.push(vec![row]),
            }
        }
        if look.has(Part::Memory) {
            let mut rows = Vec::new();
            if let Some(m) = self.memory {
                rows.push(metric("Game RAM", format!("{:.1} GB", gigabytes(m.game)), theme::TEXT_MAIN));
                rows.push(small("Commit", format!("{:.1} GB", gigabytes(m.committed)), theme::TEXT_THIRD));
            }
            // (The textures' own store in the PC's memory.)
            let cache = render::host_cache::stats();
            if cache.limit > 0 || cache.used > 0 || cache.entries > 0 {
                let part = if cache.limit > 0 { (cache.used.saturating_mul(100) / cache.limit).min(100) } else { 0 };
                let value = format!("{:.2}/{:.2} GB ({part}%)", gigabytes(cache.used), gigabytes(cache.limit));
                rows.push(metric("RAM cache", value, if cache.limit == 0 { theme::TEXT_THIRD } else { theme::TEXT_MAIN }));
                let restores = if cache.restores >= 10_000 { format!("{}k", cache.restores / 1000) } else { cache.restores.to_string() };
                let errors = if cache.errors > 0 { format!(" · {} {}", cache.errors, say("errors")) } else { String::new() };
                let value = format!("{:.1} GB · {restores} {}{errors}", gigabytes(cache.saved), say("restores"));
                rows.push(small("Cache saved", value, if cache.errors > 0 { theme::WARNING } else { theme::TEXT_THIRD }));
                if cache.captures > 0 || cache.expired > 0 {
                    let late = if cache.expired_asked > 0 { format!(" · {} {}", cache.expired_asked, say("late")) } else { String::new() };
                    rows.push(small("Cache kept", format!("{} {} · {} {}{late}", cache.captures, say("captured"), cache.expired, say("expired")), theme::TEXT_THIRD));
                }
            }
            if let Some([own, beside]) = self.card {
                let of = |[used, given]: [u64; 2]| format!("{:.1}/{:.1} GB", gigabytes(used), gigabytes(given));
                rows.push(metric("VRAM", of(own), if self.full(own) { theme::ERROR } else { theme::TEXT_MAIN }));
                if self.full(own) {
                    rows.push(metric("Card memory", "Full: lower textures".into(), theme::WARNING));
                }
                rows.push(small("Shared", of(beside), theme::TEXT_THIRD));
                // (Windows counts it as the card's all the same: without this row a slow card looks as if it had room.)
                let strayed = render::strayed::bytes();
                if strayed >= render::strayed::WORTH_A_WORD {
                    rows.push(small("Moved out", format!("{:.1} GB", gigabytes(strayed)), theme::WARNING));
                }
            }
            parts.push(rows);
        }
        if look.has(Part::Cpu) {
            let mut rows = Vec::new();
            if let Some([game, all]) = n.processor {
                rows.push(metric("CPU game", format!("{game:.0}%"), theme::TEXT_MAIN));
                rows.push(metric("CPU PC", format!("{all:.0}%"), theme::TEXT_MAIN));
            }
            if let Some(m) = self.memory {
                let colour = if m.free < 3 << 30 { theme::WARNING } else { theme::TEXT_MAIN };
                rows.push(metric("Free RAM", format!("{:.1}/{:.0} GB", gigabytes(m.free), gigabytes(m.all)), colour));
                rows.push(small("RAM + page file left", format!("{:.1} GB", gigabytes(m.left)), theme::TEXT_THIRD));
            }
            // (While some are being made, stutter and missing things come from that.)
            rows.push(if n.waiting > 0 { metric("Shaders", format!("{} queued", n.waiting), theme::WARNING) } else { metric("Shaders", "Ready".into(), theme::TEXT_THIRD) });
            rows.push(small("Pipelines", self.pipelines.to_string(), theme::TEXT_THIRD));
            parts.push(rows);
        }
        if look.has(Part::Specs) {
            parts.push(self.specs.iter().cloned().map(Row::Line).collect());
        }
        if look.has(Part::Cost) {
            parts.push(vec![small("This panel", format!("{:.0} µs a frame", self.cost), theme::TEXT_THIRD)]);
        }
        parts.retain(|rows| !rows.is_empty());
        let graphs = look.has(Part::Graphs);
        Stats {
            rows: parts.join(&Row::Divider),
            graphs: graphs.then(|| self.graphs.clone()),
            below: if graphs { self.held().into_iter().chain(self.on_card()).collect() } else { Vec::new() },
        }
    }

    /// What held frames up: a bar as long as a frame and a half at thirty a second, or as all of it, and a line for each kind.
    fn held(&self) -> Vec<Row> {
        let Some(each) = &self.each else { return Vec::new() };
        let mut all: Vec<Piece> = HELD.iter().map(|&(on, short, name)| Piece { short, name, amount: each.held[on as usize].round() as u64, colour: theme::TEXT_THIRD }).collect();
        all.sort_by_key(|p| std::cmp::Reverse(p.amount));
        let sum: u64 = all.iter().map(|p| p.amount).sum();
        let time = |us: u64| format!("{:.1} ms", us as f64 / 1000.0);
        let pieces = largest_first(&all, LEAST_TIME);
        // (Each line below has the mark of its part in the bar.)
        let lines: Vec<Row> = all.iter().filter(|p| p.amount >= 50).map(|p| Row::Part { label: p.name, value: time(p.amount), colour: tone_in(&pieces, p.short) }).collect();
        let bar = Row::Bar { name: "Held up", pieces, whole: sum.max(MARK * 3 / 2), mark: MARK, over: true };
        let head = Row::Metric { label: "Held up, all threads", value: time(sum), colour: theme::TEXT_MAIN, bold: true, small: true };
        [bar, head].into_iter().chain(lines).collect()
    }

    /// The card's memory by what it is for, with a mark at what Windows gives, and what nobody has a name for at the end.
    fn on_card(&self) -> Vec<Row> {
        let Some([[used, given], _]) = self.card else { return Vec::new() };
        let k = &self.kept;
        let pool = |short, name, amount| Piece { short, name, amount, colour: theme::TEXT_THIRD };
        let mut all = vec![
            pool("FIL", "Files' textures", k.files),
            pool("KPT", "Kept for later", k.later),
            pool("DRW", "Drawn textures", k.drawn),
            pool("BUF", "Buffers", k.buffers),
            pool("FRE", "Heaps' free space", k.free),
        ];
        let mut pieces = largest_first(&all, LEAST_BYTES);
        let named: u64 = all.iter().map(|p| p.amount).sum();
        if used > named {
            let rest = pool("DRV", "Named by no pool", used - named);
            pieces.push(rest.clone());
            toned(&mut pieces);
            all.push(rest);
        }
        all.sort_by_key(|p| std::cmp::Reverse(p.amount));
        // (Each line below has the mark of its part in the bar.)
        let lines: Vec<Row> =
            all.iter().filter(|p| p.amount >= LINE_BYTES).map(|p| Row::Part { label: p.name, value: format!("{:.2} GB", gigabytes(p.amount)), colour: tone_in(&pieces, p.short) }).collect();
        let bar = Row::Bar { name: "VRAM", pieces, whole: named.max(given).max(used), mark: given, over: false };
        [bar].into_iter().chain(lines).collect()
    }
}

/// What a panel was painted from.
#[derive(Clone, Debug, PartialEq)]
enum Says {
    Little(Said),
    Medium(Stats),
    All(Stats),
}

/// The panel while it is open.
#[derive(Default)]
pub(super) struct Overlay {
    pen: Option<Pen>,
    counted: Option<Counted>,
    each: Option<Each>,
    sampled: Option<Instant>,
    graphs: [VecDeque<f32>; GRAPHS],
    cost: f32,
    /// What was painted last, for which picture and in which size, and how it came out.
    before: Option<(Says, Look, [u32; 2], u32, Arc<Pane>)>,
    failed: bool,
}

impl Overlay {
    /// The panel with these figures in one of its sizes, for a picture of this size. None: it cannot be painted.
    pub(super) fn pane(&mut self, numbers: &Figures, how: u8, picture: [u32; 2], now: Instant) -> Option<Arc<Pane>> {
        let (began, look) = (Instant::now(), look::now());
        let says = match how {
            ALL => Says::All(self.facts(numbers, picture, now, &look).stats(&look)),
            MEDIUM => Says::Medium(self.facts(numbers, picture, now, &look).glance(&look)),
            _ => {
                let slow = numbers.slow.filter(|_| numbers.last.len() >= ENOUGH).map(|s| s[0]);
                Says::Little(Said::of(numbers.frame, slow, numbers.shown, look.detail))
            }
        };
        let pane = self.painted(says, look, picture, settings::panel_scale(), !settings::panel_left());
        if let (true, Some(ms)) = (how == ALL, numbers.frame) {
            let cost = began.elapsed().as_micros() as f32 * ms / EVERY.as_millis() as f32;
            self.cost += SMOOTH * (cost - self.cost);
        }
        match pane {
            Ok(pane) => Some(pane),
            Err(why) => {
                if !std::mem::replace(&mut self.failed, true) {
                    tracing::warn!("panels: the figures: {why}");
                }
                None
            }
        }
    }

    fn facts(&mut self, numbers: &Figures, size: [u32; 2], now: Instant, look: &Look) -> Facts {
        let (card, memory, counted) = (render::figures::memory(), Memory::now(), render::figures::counted());
        // (Another picture or size of the panel comes in between, and is no new sample.)
        if self.sampled.is_none_or(|at| now.saturating_duration_since(at) >= EVERY * 9 / 10) {
            self.sampled = Some(now);
            let new = self.counted.replace(counted).and_then(|before| Each::between(&before, &counted));
            self.each = match (self.each, new) {
                (Some(old), Some(new)) => Some(Each { held: std::array::from_fn(|i| old.held[i] + SMOOTH * (new.held[i] - old.held[i])), ..new }),
                (old, new) => new.or(old),
            };
            let part = |used: u64, all: u64| if all > 0 { used as f32 / all as f32 } else { 0.0 };
            let samples = [
                numbers.frame.map_or(0.0, |ms| 1000.0 / ms.max(0.001) / 60.0),
                numbers.processor.map_or(0.0, |p| p[0] / 100.0),
                memory.map_or(0.0, |m| 1.0 - part(m.free, m.all)),
                card.map_or(0.0, |[[used, given], _]| part(used, given)),
            ];
            for (graph, sample) in self.graphs.iter_mut().zip(samples) {
                graph.push_back(sample.clamp(0.0, 1.0));
                if graph.len() > HISTORY {
                    graph.pop_front();
                }
            }
        }
        Facts {
            numbers: numbers.clone(),
            size,
            model: crate::system::model(),
            build: option_env!("FRUKI_MOTOR_BUILD_ID").unwrap_or("dev"),
            made: render::figures::made(size),
            each: self.each,
            reflex: render::reflex::holds(),
            pipelines: counted.pipelines,
            card,
            kept: render::figures::kept(),
            memory,
            warm: if look.has(Part::Warm) { temps::row(temps::gpu()) } else { None },
            lanes: temps::few_lanes(),
            specs: specs::lines(memory.map_or(0, |m| m.all)),
            graphs: self.graphs.each_ref().map(|g| g.iter().copied().collect()),
            cost: self.cost,
        }
    }

    /// `scale`: how much larger than usual the player wants it; `right`: on which side, unless `look` says it.
    fn painted(&mut self, says: Says, mut look: Look, picture: [u32; 2], scale: f32, right: bool) -> Result<Arc<Pane>, String> {
        let [width, height] = picture;
        let percent = (scale * 100.0).round() as u32;
        let corner = look.corner.unwrap_or([right, false]);
        look.corner = Some(corner);
        if let Some((said, looked, over, large, pane)) = &self.before
            && (said, looked, over, large) == (&says, &look, &picture, &percent)
        {
            return Ok(pane.clone());
        }
        let margin = (14 * height).div_ceil(941);
        let (size, texels) = match &says {
            Says::Little(said) => {
                let pen = match &mut self.pen {
                    Some(pen) => pen,
                    none => none.insert(Pen::new()?),
                };
                said.paint(pen, height, scale, look::strength(look.opacity), look.colours())
            }
            Says::Medium(stats) | Says::All(stats) => {
                let mut stats = stats.clone();
                let usual = look.percent.unwrap_or_else(|| draw::scale_for(height));
                let room = [width, height].map(|n| n.saturating_sub(2 * margin));
                let percent = stats::fit(&mut stats, usual, (usual as f32 * scale).round() as u32, room);
                stats::paint(&stats, percent, look.see)?
            }
        };
        let at = std::array::from_fn(|i| {
            let free = picture[i].saturating_sub(size[i]);
            if corner[i] { free.saturating_sub(margin) } else { margin.min(free) }
        });
        let pane = Arc::new(Pane { at, size, texels });
        self.before = Some((says, look, picture, percent, pane.clone()));
        Ok(pane)
    }
}

#[cfg(test)]
mod tests;
