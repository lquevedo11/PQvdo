//! The window shown while a start makes what the game needs (`native::making`, `native::prepare`): what step it is at, how far, about how long it
//! still takes, and its buttons: play now, where the game can begin with what is made (the work stops, what it made is kept, and the rest goes on
//! later), and quit (nothing starts; the next start goes on from there).
//! A box, "Start the game when the preload is done", is checked by default (the window closes when the work ends and the game starts); unchecked, the
//! window stays at 100 % saying "Done" until Play now or Quit. The choice is kept for this run only.
//!
//! The work is a process of its own (`fruki-motor native-...`); this reads the [`step_line`]s it prints (they still go to the console too, when there is
//! one) and shows them as a bar.
//!
//! The window says what is done as well as how far: the time in the step, and a note when the count of pipelines has stood still for a minute (a large
//! pipeline, not a hang). The lines, printed and logged, are also written to `<Fruki folder>\logs\fruki-motor-preload-<time>-<pid>.log`, which a
//! player can attach to a report.
//!
//! `FRUKI_MOTOR_PRELOAD_WINDOW=0` (Fruki's launcher): no window. The launcher shows the progress from the lines printed, and has the window's
//! two buttons as files it writes into `native` beside this program ([`PLAY_SIGN`], [`QUIT_SIGN`]).
//!
//! Drawn by hand in Fruki's look, the one its launcher and the game's panels have: deep black running into night blue, green for what is live,
//! Inter (the program has its own), the S. The shapes are put into the window's own pixels, soft-edged; GDI writes the text. So it needs no manifest
//! and no common controls. One dark look whatever Windows' app theme is: Fruki has no light one.

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::time::{Duration, Instant};

use fruki_core::i18n::{format as tr_format, text as tr};

/// What the window says of the work it shows, and which of its controls that work has.
pub(crate) struct Look {
    pub(crate) title: &'static str,
    pub(crate) about: &'static str,
    /// The button that stops the work and starts the game, where the game can begin without the rest.
    pub(crate) play: Option<&'static str>,
    /// What becomes of what is made when the work is stopped.
    pub(crate) kept: &'static str,
    /// The box "Start the game when the preload is done".
    pub(crate) check: bool,
}

/// The game's pipelines.
pub(crate) static PREPARING: Look =
    Look { title: "preload.title", about: "preload.description", play: Some("preload.play_now"), kept: "native.prepare.play_about", check: true };
static LOOK: Mutex<&'static Look> = Mutex::new(&PREPARING);

fn look() -> &'static Look {
    *lock(&LOOK)
}

/// How the preload ended.
pub(crate) enum Outcome {
    /// It ran to its end (or could not be started).
    Finished(std::io::Result<ExitStatus>),
    /// "Play now": stopped by the player; what was made is kept.
    PlayNow,
    /// The window was closed or "Quit" pressed: nothing is started.
    Quit,
}

/// What the preload is doing, from the last line that said.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Activity {
    None,
    /// Making pipelines; a slow one takes seconds.
    Building,
}

/// A count of pipelines standing still this long gets a note.
const STILL_AFTER: Duration = Duration::from_secs(60);

/// The time left follows the pace of the last this long to twice this long: what the cache
/// already had goes by at once at the start, and big pipelines come in runs.
const PACE_OVER: Duration = Duration::from_secs(60);
/// No time left is said before the pace has been taken over this long.
const PACE_AFTER: f64 = 20.0;
/// Nor before one in this many is made: the slowest pipelines tend to come first (a player's window
/// said over 90 minutes where the whole step took about 9).
const PACE_SHARE: u64 = 20;

#[derive(Clone)]
struct Progress {
    /// 0 before the first line.
    step: usize,
    done: u64,
    total: u64,
    /// The counts the pace is taken from, for the time left: when, and how many were done. The
    /// first is one to two [`PACE_OVER`] old, once the step has run that long.
    pace: [Option<(Instant, u64)>; 2],
    /// When the step began, for the time in it.
    step_since: Option<Instant>,
    /// When the count last changed.
    changed: Option<Instant>,
    activity: Activity,
    /// The work's last line ([`STEPS_DONE`]) was seen.
    finished: bool,
    /// What the step is, as the work says it ([`step_line`]).
    named: Option<Named>,
}

/// A step: of how many, what it is called, and what is counted where that is not what the bar goes by.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Named {
    steps: usize,
    label: &'static str,
    pipelines: Option<(u64, u64)>,
}

impl Progress {
    const NEW: Progress =
        Progress { step: 0, done: 0, total: 0, pace: [None; 2], step_since: None, changed: None, activity: Activity::None, finished: false, named: None };
}

static PROGRESS: Mutex<Progress> = Mutex::new(Progress::NEW);
/// The log file of this preload, for the window.
static LOG_PATH: Mutex<String> = Mutex::new(String::new());
/// The preload's process ended by itself.
static ENDED: AtomicBool = AtomicBool::new(false);
/// 0: nothing chosen; 1: play now; 2: quit.
static CHOICE: AtomicU8 = AtomicU8::new(0);
/// The button under the pointer: 0 none, 1 play now, 2 quit, 8 the box.
static HOVER: AtomicU8 = AtomicU8::new(0);
/// The window's box "Start the game when the preload is done". Checked is what a start did
/// before the box existed (the window closed when the preload ended and the game started), so
/// that is the default; the choice is kept for this run only, as the presets are.
static START_WHEN_DONE: AtomicBool = AtomicBool::new(true);

/// Whether a window whose preload process has `ended` stays open at its end: only for a preload
/// that really `finished` (its last line came), with the box unchecked. A preload that ended
/// otherwise (it failed) closes the window, as it always did, and the start goes on.
fn stays_open(ended: bool, finished: bool, start_when_done: bool) -> bool {
    ended && finished && !start_when_done
}

/// What the start does with a `choice` (0 none, 1 play now, 2 quit) made when the preload
/// process had `ended` or not. "Play now" after the end is not a stop: everything was made,
/// so it is the finished preload's outcome, not a kept partial one.
fn resolve(choice: u8, ended: bool) -> Resolved {
    match choice {
        1 if !ended => Resolved::PlayNow,
        2 => Resolved::Quit,
        _ => Resolved::Finished,
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Resolved {
    Finished,
    PlayNow,
    Quit,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// The window's buttons for a start without it: empty files a launcher writes into `native` beside this program. Play now, and quit.
const PLAY_SIGN: &str = "preload.play";
const QUIT_SIGN: &str = "preload.quit";

/// Where those files are looked for, if this start has no window (`FRUKI_MOTOR_PRELOAD_WINDOW=0`).
fn signs() -> Option<[PathBuf; 2]> {
    if !std::env::var("FRUKI_MOTOR_PRELOAD_WINDOW").is_ok_and(|v| v.trim() == "0") {
        return None;
    }
    let folder = std::env::current_exe().ok()?.parent()?.join("native");
    Some([folder.join(PLAY_SIGN), folder.join(QUIT_SIGN)])
}

/// What the files ask for, as [`CHOICE`] has it; each is taken away as it is read. Quit goes first, and play now counts only for work that has the
/// button (`has_play`): asked of other work it is forgotten, not kept for the next.
fn asked([play, quit]: &[PathBuf; 2], has_play: bool) -> u8 {
    let taken = |sign: &Path| {
        let there = sign.exists();
        if there {
            let _ = std::fs::remove_file(sign);
        }
        there
    };
    match (taken(play), taken(quit)) {
        (_, true) => 2,
        (true, false) if has_play => 1,
        _ => 0,
    }
}

/// In the window's place: returns once the work ended or a file made the choice.
fn wait_for(signs: &[PathBuf; 2], has_play: bool) {
    while !ENDED.load(Ordering::Relaxed) {
        let choice = asked(signs, has_play);
        if choice != 0 {
            CHOICE.store(choice, Ordering::Relaxed);
            let _ = writeln!(std::io::stdout(), "preload        the launcher asked: {}", if choice == 1 { "play now" } else { "quit" });
            return;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

fn progress() -> Progress {
    lock(&PROGRESS).clone()
}

/// The preload is at `step` with `done` of `total`.
fn at(step: usize, done: u64, total: u64, p: &mut Progress) {
    let now = Instant::now();
    if p.step != step {
        p.pace = [None; 2];
        p.step_since = Some(now);
        p.changed = Some(now);
    }
    if done > 0 {
        match p.pace {
            [None, _] => p.pace = [Some((now, done)); 2],
            [_, Some((when, _))] if now.duration_since(when) >= PACE_OVER => p.pace = [p.pace[1], Some((now, done))],
            _ => {}
        }
    }
    if (p.done, p.total) != (done, total) {
        p.changed = Some(now);
    }
    (p.step, p.done, p.total) = (step, done, total);
}

/// The steps the work may name.
const LABELS: [&str; 2] = ["native.step.programs", "preload.step.build"];
const STEP: &str = "step ";
/// Its last line, and the one that says why it stopped.
pub(crate) const STEPS_DONE: &str = "steps done";
pub(crate) const FAILED: &str = "failed: ";
/// Why the work shown last stopped, as it said itself.
static WHY: Mutex<Option<String>> = Mutex::new(None);

pub(crate) fn why() -> Option<String> {
    lock(&WHY).clone()
}

/// The line that says how far the work is: step `step` of `steps`, called `label` (one of [`LABELS`]), `done` of `total` by
/// what it costs, and the pipelines made of those there are, where it makes some.
pub(crate) fn step_line(step: usize, steps: usize, label: &str, (done, total): (u64, u64), pipelines: Option<(u64, u64)>) -> String {
    let counted = pipelines.map_or(String::new(), |(made, of)| format!(" {made} {of}"));
    format!("{STEP}{step} {steps} {label} {done} {total}{counted}")
}

fn read_step(text: &str, p: &mut Progress) -> Option<()> {
    let words: Vec<&str> = text.split(' ').collect();
    let (&[step, steps, label, done, total], rest) = words.split_first_chunk::<5>()?;
    let label = LABELS.into_iter().find(|l| *l == label)?;
    let (step, steps, done, total) = (step.parse().ok()?, steps.parse().ok()?, done.parse().ok()?, total.parse().ok()?);
    let pipelines = match rest {
        [made, of] => Some((made.parse().ok()?, of.parse().ok()?)),
        _ => None,
    };
    at(step, done, total, p);
    p.activity = if pipelines.is_some() && total > 0 { Activity::Building } else { Activity::None };
    p.named = Some(Named { steps, label, pipelines });
    Some(())
}

/// What a line of the work says of its progress; any other line changes nothing.
fn note(line: &str, p: &mut Progress) {
    let line = line.trim_end();
    if let Some(step) = line.strip_prefix(STEP) {
        let _ = read_step(step, p);
    } else if let Some(why) = line.strip_prefix(FAILED) {
        *lock(&WHY) = Some(why.to_owned());
    } else if line == STEPS_DONE {
        p.finished = true;
    }
}

/// `n` with a comma every three digits.
fn grouped(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// "about 32 min left" from the step's recent pace, once there is enough of it to go by.
fn time_left(p: &Progress, now: Instant) -> Option<String> {
    let (when, was) = p.pace[0]?;
    let secs = now.duration_since(when).as_secs_f64();
    if secs < PACE_AFTER || p.done <= was || p.total <= p.done || p.done.saturating_mul(PACE_SHARE) < p.total {
        return None;
    }
    let left = secs * (p.total - p.done) as f64 / (p.done - was) as f64;
    Some(if left < 90.0 {
        tr("preload.progress.minute_left").to_owned()
    } else {
        tr_format("preload.progress.minutes_left", &[&format!("{:.0}", left / 60.0)])
    })
}

/// "7:05" or "1:02:09".
fn clock(secs: u64) -> String {
    let (h, m, s) = (secs / 3600, secs / 60 % 60, secs % 60);
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m}:{s:02}") }
}

/// For how long the count has stood still, once that is [`STILL_AFTER`].
fn still(p: &Progress, now: Instant) -> Option<Duration> {
    p.changed.map(|c| now.duration_since(c)).filter(|q| *q >= STILL_AFTER)
}

/// The line naming what the preload is doing, for the window; `None` when it has nothing to
/// say. After [`STILL_AFTER`] without a new count of pipelines one in the making is said to
/// be slow, not stuck.
fn activity_line(p: &Progress, now: Instant) -> Option<String> {
    match p.activity {
        Activity::None => None,
        Activity::Building => Some(match still(p, now) {
            Some(quiet) => tr_format("preload.activity.still_working", &[&quiet.as_secs()]),
            None => tr("preload.activity.building").to_owned(),
        }),
    }
}

/// The lines of the window for `p`: the step with the time in it, the count under the bar,
/// and what it is doing.
fn lines(p: &Progress, now: Instant) -> (String, String, String) {
    if p.finished {
        return (tr("preload.done").to_owned(), "100 %".to_owned(), String::new());
    }
    let activity = activity_line(p, now).unwrap_or_default();
    let Some(named) = p.named else {
        return (tr("preload.progress.starting").to_owned(), tr("preload.progress.reading_cache").to_owned(), activity);
    };
    let mut step = tr_format("preload.progress.step", &[&p.step, &named.steps, &tr(named.label)]);
    if let Some(began) = p.step_since {
        step = tr_format("preload.progress.step_time", &[&step, &clock(now.duration_since(began).as_secs())]);
    }
    if p.total == 0 {
        return (step, tr("preload.progress.counting").to_owned(), activity);
    }
    let part = p.done.min(p.total) * 100 / p.total;
    let mut count = match named.pipelines {
        Some((made, of)) => tr_format("preload.progress.count", &[&grouped(made), &grouped(of), &tr("preload.progress.pipelines"), &part]),
        None => format!("{part} %"),
    };
    if let Some(left) = time_left(p, now) {
        count.push_str("  ");
        count.push_str(&left);
    }
    (step, count, activity)
}

/// `seconds` since 1970 as `YYYYMMDD-HHMMSS` (UTC), for a log's name.
fn stamp(seconds: u64) -> String {
    let (days, rest) = (seconds / 86_400, seconds % 86_400);
    // (Howard Hinnant's civil-from-days.)
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (day, month) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}{month:02}{day:02}-{:02}{:02}{:02}", rest / 3600, rest % 3600 / 60, rest % 60)
}

/// The log file prefix; the five newest of them are kept.
const LOG_PREFIX: &str = "fruki-motor-preload-";

/// Where this preload's log goes: `<logs>\fruki-motor-preload-<time>-<pid>.log`, the five newest
/// of those kept. `None` when the folder cannot be made (the lines then go to the console only).
fn log_path_in(logs: &Path, now: u64, pid: u32) -> Option<PathBuf> {
    std::fs::create_dir_all(logs).ok()?;
    let mut old: Vec<_> = std::fs::read_dir(logs)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| {
            e.file_name().to_str().is_some_and(|n| n.starts_with(LOG_PREFIX) && n.ends_with(".log"))
                && e.file_type().is_ok_and(|t| t.is_file())
        })
        .map(|e| (e.file_name(), e.path()))
        .collect();
    // The stamp in the name sorts by time.
    old.sort();
    for (_, gone) in old.iter().rev().skip(4) {
        let _ = std::fs::remove_file(gone);
    }
    Some(logs.join(format!("{LOG_PREFIX}{}-{pid}.log", stamp(now))))
}

/// The log of this preload in the Fruki folder's `logs` (`fruki_core::folders::home`).
fn log_path() -> Option<PathBuf> {
    let logs = fruki_core::folders::home()?.join("logs");
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    log_path_in(&logs, now, std::process::id())
}

/// Reads `from` line by line: each line goes to `echo` (the console and the progress), and
/// to the log file. The preload logs to its stderr only, so both streams go to the file.
fn read_lines(from: impl std::io::Read, file: Option<&Mutex<std::fs::File>>, mut echo: impl FnMut(&str)) {
    for line in BufReader::new(from).lines().map_while(Result::ok) {
        echo(&line);
        if let Some(file) = file {
            let _ = writeln!(fruki_core::masked::Masked::new(&mut *lock(file)), "{line}");
        }
    }
}

/// Runs a process that prints [`step_line`]s and shows its window until it ends or the player chooses. Without a window (none could be made) it runs to
/// its end.
pub(crate) fn show(mut command: Command, look: &'static Look) -> Outcome {
    *lock(&LOOK) = look;
    *lock(&WHY) = None;
    *lock(&PROGRESS) = Progress::NEW;
    ENDED.store(false, Ordering::Relaxed);
    CHOICE.store(0, Ordering::Relaxed);
    HOVER.store(0, Ordering::Relaxed);
    START_WHEN_DONE.store(true, Ordering::Relaxed);
    let log = log_path();
    *lock(&LOG_PATH) = log.as_ref().map(|p| p.display().to_string()).unwrap_or_default();
    let signs = signs();
    // (What was asked of earlier work is not for this.)
    for sign in signs.iter().flatten() {
        let _ = std::fs::remove_file(sign);
    }
    command.stdin(Stdio::null());
    {
        use std::os::windows::process::CommandExt;
        use windows_sys::Win32::System::Console::GetConsoleWindow;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        // Translating the shaders takes every core in the preload itself (its children, which
        // make the pipelines, run at idle priority): the player's other programs go first.
        const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x4000;
        command.creation_flags(BELOW_NORMAL_PRIORITY_CLASS);
        // Without a console of ours the preload would open one of its own: its lines are
        // shown here, so it gets none. With one it shares ours (Ctrl+C ends both).
        // SAFETY: a plain query.
        if unsafe { GetConsoleWindow() }.is_null() {
            command.creation_flags(CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS);
        }
    }
    let child = command.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn();
    let mut child = match child {
        Ok(child) => child,
        Err(e) => return Outcome::Finished(Err(e)),
    };
    let file = log
        .as_ref()
        .and_then(|p| std::fs::OpenOptions::new().create(true).append(true).open(p).ok())
        .map(|f| std::sync::Arc::new(Mutex::new(f)));
    let err_file = file.clone();
    // `writeln!`, not `println!`: a console that is gone must not end the start.
    let reader = child.stdout.take().map(|out| {
        std::thread::spawn(move || {
            read_lines(out, file.as_deref(), |line| {
                let _ = writeln!(std::io::stdout(), "{line}");
                note(line, &mut lock(&PROGRESS));
            });
            ENDED.store(true, Ordering::Relaxed);
        })
    });
    let err_reader = child.stderr.take().map(|err| {
        std::thread::spawn(move || {
            read_lines(err, err_file.as_deref(), |line| {
                let _ = writeln!(std::io::stderr(), "{line}");
            });
        })
    });
    match &signs {
        Some(signs) => wait_for(signs, look.play.is_some()),
        None => window::show(),
    }
    let choice = CHOICE.load(Ordering::Relaxed);
    // Stopping the child closes stdout and sets ENDED too. Keep the state at the decision.
    let ended = ENDED.load(Ordering::Relaxed);
    if choice != 0 && !ended {
        // The preload makes pipelines in processes of its own: all of them go.
        let _ = Command::new("taskkill")
            .args(["/PID", &child.id().to_string(), "/T", "/F"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    let status = child.wait();
    if let Some(reader) = reader {
        let _ = reader.join();
    }
    if let Some(reader) = err_reader {
        let _ = reader.join();
    }
    if let Some(log) = &log {
        let _ = writeln!(std::io::stdout(), "{}", tr_format("preload.log", &[&log.display()]));
    }
    match resolve(choice, ended) {
        Resolved::PlayNow => Outcome::PlayNow,
        Resolved::Quit => Outcome::Quit,
        Resolved::Finished => Outcome::Finished(status),
    }
}

/// (The choice of a player, `profile_pick.rs`, is drawn with what this window is: its colours, its face, its shapes.)
pub(crate) mod window {
    use crate::marca;
    use super::{CHOICE, ENDED, HOVER, Ordering, Progress, START_WHEN_DONE, lines, look, progress, stays_open, still, time_left, tr, tr_format};
    use std::sync::atomic::AtomicI32;
    use std::sync::{Mutex, OnceLock};
    use std::time::Instant;
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, SIZE as SIZE_T, WPARAM};
    use windows_sys::Win32::Graphics::Gdi::{
        AddFontMemResourceEx, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BeginPaint, BitBlt, CreateCompatibleDC, CreateDIBSection, CreateFontW,
        DIB_RGB_COLORS, DeleteDC, DeleteObject, DrawTextW, EndPaint, GdiFlush, GetDC, GetTextExtentPoint32W, GetTextFaceW, HBITMAP, HDC, HFONT,
        HGDIOBJ, InvalidateRect, PAINTSTRUCT, ReleaseDC, SRCCOPY, SelectObject, SetBkMode, SetTextCharacterExtra, SetTextColor,
    };
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_SYSTEM_AWARE, GetDpiForSystem, SetThreadDpiAwarenessContext};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        AdjustWindowRect, CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetClientRect,
        GetMessageW, GetSystemMetrics, HICON, IDC_ARROW, IMAGE_ICON, KillTimer, LoadCursorW, LoadImageW, MSG, PostQuitMessage, RegisterClassExW,
        SM_CXICON, SM_CXSCREEN, SM_CXSMICON, SM_CYSCREEN, SW_SHOW, SW_SHOWNOACTIVATE, SetForegroundWindow, SetTimer, ShowWindow, TranslateMessage, WM_CLOSE,
        WM_DESTROY, WM_ERASEBKGND, WM_LBUTTONUP, WM_MOUSEMOVE, WM_PAINT, WM_TIMER, WNDCLASSEXW, WS_CAPTION, WS_MINIMIZEBOX, WS_SYSMENU,
    };

    /// The client area's width at 96 dots an inch. How high it is, the work shown and its language say ([`Lay`]).
    pub(super) const WIDTH: i32 = 600;
    pub(super) const MARGIN: i32 = 28;
    /// What is at the same place for every work, each a top and a bottom at 96 dots an inch: the S and the program's name, the rule under them,
    /// what the work is, its step, the bar, and how far it is.
    const HEAD: [i32; 2] = [18, 40];
    const RULE: i32 = 52;
    const TITLE: [i32; 2] = [62, 92];
    const STEP: [i32; 2] = [94, 114];
    const BAR: [i32; 2] = [126, 132];
    const COUNT: [i32; 2] = [142, 162];
    /// The text's sizes: what the work is; its step, its count, the box's label and the buttons'; notes and what is said of the work; the
    /// program's name and its build; the log's path.
    pub(super) const LARGE: i32 = 22;
    pub(super) const BODY: i32 = 14;
    pub(super) const SMALL: i32 = 13;
    const TINY: i32 = 12;
    const LEAST: i32 = 11;
    /// The switch of the box "start the game when done": how wide and how high.
    pub(super) const SWITCH: (i32, i32) = (40, 22);
    /// The room left and right of Play now's label, and around Quit's for the pointer.
    const PAD: i32 = 22;
    const HOLD: i32 = 10;
    /// The gap between the buttons, and between two texts on a line.
    pub(super) const GAP: i32 = 8;
    /// Whose window it is, beside the S. (A name: the same in every language.)
    const NAME: &str = "FRUKI";

    /// Where what is under the count is, each a top and a bottom at 96 dots an inch. A long language's texts are broken into lines and push
    /// what is under them down, and the window is as high as it all needs.
    #[derive(Clone, Copy)]
    pub(super) struct Lay {
        /// What the work is doing, or why it stopped.
        note: [i32; 2],
        about: [i32; 2],
        kept: [i32; 2],
        /// Where the log is: the last of what is only said, a rule under it.
        log: [i32; 2],
        rule: i32,
        /// The box's row (nothing high where the work has no box), and the buttons'.
        check: [i32; 2],
        foot: [i32; 2],
        pub(super) height: i32,
    }

    /// The places for the work shown, in the language and for the screen of now; kept, as none of those changes while the window is there.
    static LAID: Mutex<Option<Lay>> = Mutex::new(None);

    pub(super) fn lay() -> Lay {
        *super::lock(&LAID).get_or_insert_with(lay_out)
    }

    /// Forgets the places: another work, language or screen.
    pub(super) fn lay_anew() {
        *super::lock(&LAID) = None;
    }

    fn lay_out() -> Lay {
        let wide = WIDTH - 2 * MARGIN;
        let under = |top: i32, high: i32| [top, top + high];
        // Only work that makes pipelines has notes: the higher of the two has its room from the start, so nothing moves when one comes. Why
        // any work stopped has a line.
        let notes = if look().play.is_some() {
            let still = tr_format("preload.activity.still_working", &[&9999]);
            tall(tr("preload.activity.building"), SMALL, wide - 14).max(tall(&still, SMALL, wide - 14))
        } else {
            0
        };
        let note = under(COUNT[1] + 4, notes.max(18));
        let about = under(note[1] + 10, tall(tr(look().about), SMALL, wide));
        let kept = under(about[1] + 2, tall(tr(look().kept), SMALL, wide));
        let log = under(kept[1] + 6, 16);
        let rule = log[1] + 12;
        let check = if look().check { under(rule + 8, 32) } else { [rule; 2] };
        let foot = under(check[1] + if look().check { 6 } else { 14 }, 36);
        Lay { note, about, kept, log, rule, check, foot, height: foot[1] + 20 }
    }

    /// The width of `what` as [`text`] draws it, at 96 dots an inch.
    pub(super) fn label_width(what: &str, size: i32, bold: bool, spacing: i32) -> i32 {
        // SAFETY: a screen DC taken and given back here; the font is selected out and deleted.
        unsafe {
            let dc = GetDC(std::ptr::null_mut());
            let font = font(size, bold, what);
            let old = SelectObject(dc, font);
            SetTextCharacterExtra(dc, scaled(spacing));
            let w = wide(what);
            let mut extent = SIZE_T { cx: 0, cy: 0 };
            GetTextExtentPoint32W(dc, w.as_ptr(), w.len() as i32 - 1, &mut extent);
            SelectObject(dc, old);
            DeleteObject(font);
            ReleaseDC(std::ptr::null_mut(), dc);
            (extent.cx * 96 + dpi() - 1) / dpi()
        }
    }

    /// How high `what` is, broken into lines `width` wide as [`text`] breaks it (96 dots an inch both).
    pub(super) fn tall(what: &str, size: i32, width: i32) -> i32 {
        // SAFETY: as `label_width`'s; the RECT is a local DrawTextW only measures into.
        unsafe {
            let dc = GetDC(std::ptr::null_mut());
            let font = font(size, false, what);
            let old = SelectObject(dc, font);
            let mut r = RECT { left: 0, top: 0, right: scaled(width), bottom: 0 };
            let w = wide(what);
            DrawTextW(dc, w.as_ptr(), -1, &mut r, DT_CALCRECT | DT_WORDBREAK | DT_NOPREFIX);
            SelectObject(dc, old);
            DeleteObject(font);
            ReleaseDC(std::ptr::null_mut(), dc);
            (r.bottom * 96 + dpi() - 1) / dpi()
        }
    }

    /// Play now's (where there is one) and Quit's places (96 dpi; left, top, right, bottom), as the launcher has the two buttons of a
    /// question: play now at the right, a pill as wide as its label and [`PAD`] either side; quit at the left, its label alone, with [`HOLD`]
    /// around it for the pointer. Quit is there for every work, so that it does not move from one to the next.
    pub(super) fn buttons() -> (Option<[i32; 4]>, [i32; 4]) {
        let [top, bottom] = lay().foot;
        let right = WIDTH - MARGIN;
        let play = look().play.map(|label| [right - label_width(tr(label), BODY, true, 0) - 2 * PAD, top, right, bottom]);
        (play, [MARGIN - HOLD, top, MARGIN + label_width(tr("preload.quit"), BODY, true, 0) + HOLD, bottom])
    }

    /// The switch of the "start the game when the preload is done" box, and the row it can be clicked in.
    fn check_places() -> ([i32; 4], [i32; 4]) {
        let [top, bottom] = lay().check;
        let (mid, right) = ((top + bottom) / 2, WIDTH - MARGIN);
        ([right - SWITCH.0, mid - SWITCH.1 / 2, right, mid + SWITCH.1 / 2], [MARGIN, top, right, bottom])
    }
    const DT_LEFT: u32 = 0x0;
    const DT_CENTER: u32 = 0x1;
    const DT_RIGHT: u32 = 0x2;
    const DT_VCENTER: u32 = 0x4;
    const DT_WORDBREAK: u32 = 0x10;
    const DT_SINGLELINE: u32 = 0x20;
    const DT_CALCRECT: u32 = 0x400;
    const DT_NOPREFIX: u32 = 0x800;
    const DT_PATH_ELLIPSIS: u32 = 0x4000;
    const DT_END_ELLIPSIS: u32 = 0x8000;

    /// A colour (sRGB, 0 to 255 each).
    pub(crate) type Rgb = (u8, u8, u8);

    /// The colours of the window: Fruki's, as its launcher and the game's panels have them (the table for what is drawn in and around
    /// the game; `native` `panels` has the same). One dark look, whatever Windows' app theme is: Fruki has no light one.
    pub(crate) struct Theme {
        /// The ground runs from the first at the top into the second at the bottom.
        pub(crate) ink: Rgb,
        pub(crate) night: Rgb,
        /// Thin rules; a bar or a switch with nothing in it; the line under a button that is only its label; the ring of a switch's knob.
        pub(crate) line: Rgb,
        pub(crate) track: Rgb,
        pub(crate) rim: Rgb,
        pub(crate) ring: Rgb,
        /// On, live, and how far: green.
        pub(crate) accent: Rgb,
        /// The second colour of the brand.
        pub(crate) amber: Rgb,
        /// Text: what matters, what goes with it, and what matters less.
        pub(crate) white: Rgb,
        pub(crate) text: Rgb,
        pub(crate) dim: Rgb,
        /// The one white button from its top to its bottom, and the text on it.
        pub(crate) silver: [Rgb; 2],
        pub(crate) on_silver: Rgb,
        /// The dot of a note that the work is slow, and of why it stopped.
        pub(crate) warn: Rgb,
        pub(crate) error: Rgb,
    }

    pub(crate) const THEME: Theme = Theme {
        ink: (5, 10, 11),
        night: (11, 23, 24),
        line: (46, 76, 78),
        track: (50, 82, 83),
        rim: (95, 144, 142),
        ring: (13, 60, 56),
        accent: (45, 217, 196),
        amber: (249, 178, 58),
        white: (247, 251, 250),
        text: (196, 213, 211),
        dim: (148, 169, 167),
        silver: [(75, 232, 212), (28, 185, 167)],
        on_silver: (2, 10, 10),
        warn: (249, 178, 58),
        error: (242, 160, 168),
    };

    /// Inter, the launcher's face (SIL Open Font License; `assets/fonts`): Windows has none, so the program has its own, regular and semibold.
    static INTER: [&[u8]; 2] =
        [include_bytes!("../../../assets/fonts/Inter-Regular.ttf"), include_bytes!("../../../assets/fonts/Inter-SemiBold.ttf")];
    /// The names GDI knows those two by, and their weights.
    const FACE: [(&str, i32); 2] = [("Inter", 400), ("Inter SemiBold", 600)];
    /// The face the window had before, for where Inter cannot be had; and one with the signs of Chinese, which Inter has not.
    const FACE_BEFORE: &str = "Bahnschrift";
    const FACE_CJK: &str = "Microsoft YaHei UI";
    const FACE_LINKED: &str = "Segoe UI";
    /// How GDI smooths the text: in greys (`ANTIALIASED_QUALITY`), as the game's panels have theirs. ClearType's coloured edges show on
    /// a ground this dark, and are wrong on a screen whose dots are not side by side in its order.
    const SMOOTH: u32 = 4;

    /// Whether Inter is this process's to write with: taken into it once, and then asked for by name, as GDI gives another face without a word
    /// where it has not the one asked for.
    fn inter() -> bool {
        static THERE: OnceLock<bool> = OnceLock::new();
        *THERE.get_or_init(|| {
            let taken = INTER.iter().all(|font| {
                let mut faces = 0u32;
                // SAFETY: the font's own bytes with their length; GDI copies them, and the count is a local it writes.
                let held = unsafe { AddFontMemResourceEx(font.as_ptr().cast(), font.len() as u32, std::ptr::null(), (&raw mut faces).cast_const()) };
                !held.is_null() && faces > 0
            });
            taken && FACE.iter().all(|(name, _)| has_face(name))
        })
    }

    /// Whether GDI gives the face `name` when asked for it.
    fn has_face(name: &str) -> bool {
        // SAFETY: a DC and a font of our own, the font selected out again and both deleted; `given` is as long as GetTextFaceW is told.
        unsafe {
            let dc = CreateCompatibleDC(std::ptr::null_mut());
            let font = CreateFontW(-16, 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 0, 0, wide(name).as_ptr());
            let old = SelectObject(dc, font);
            let mut given = [0u16; 64];
            let count = GetTextFaceW(dc, given.len() as i32, given.as_mut_ptr());
            SelectObject(dc, old);
            DeleteObject(font);
            DeleteDC(dc);
            // (The count has the name's end in it.)
            count > 0 && String::from_utf16_lossy(&given[..count as usize - 1]).eq_ignore_ascii_case(name)
        }
    }

    /// The font `what` is written in, `size` high at 96 dots an inch: Inter; Chinese in a face that has its signs (what is only Latin, the
    /// name and the figures, stays in Inter).
    fn font(size: i32, bold: bool, what: &str) -> HFONT {
        font_of(scaled(size), bold, what)
    }

    /// ... `high` pixels high. A name a player or a file has may be in letters Inter has not: Windows' own face, which borrows them, has those.
    pub(crate) fn font_of(high: i32, bold: bool, what: &str) -> HFONT {
        let borrowed = |c: char| c > '\u{52F}' && !matches!(c, '\u{1E00}'..='\u{23FF}' | '\u{25A0}'..='\u{25FF}');
        let (face, weight) = if !what.is_ascii() && fruki_core::i18n::language().starts_with("zh") {
            (FACE_CJK, if bold { 600 } else { 400 })
        } else if what.contains(borrowed) {
            (FACE_LINKED, if bold { 600 } else { 400 })
        } else if inter() {
            FACE[usize::from(bold)]
        } else {
            (FACE_BEFORE, if bold { 700 } else { 400 })
        };
        // SAFETY: the face's name is NUL-ended and lives through the call.
        unsafe { CreateFontW(-high, 0, 0, 0, weight, 0, 0, 0, 1, 0, 0, SMOOTH, 0, wide(face).as_ptr()) }
    }

    /// The room between the letters of a title, as [`text`] takes it: Latin ones sit a little closer than the face has them, as the launcher's
    /// titles do; others, which are wider or have more to them, as they are.
    pub(super) fn tight(title: &str) -> i32 {
        if title.chars().all(|c| c < '\u{370}') { -1 } else { 0 }
    }

    /// `a` towards `b` by `t` (0 to 1).
    pub(crate) fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
        let m = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8;
        (m(a.0, b.0), m(a.1, b.1), m(a.2, b.2))
    }
    /// GDI's COLORREF.
    pub(crate) fn col((r, g, b): Rgb) -> u32 {
        u32::from(r) | u32::from(g) << 8 | u32::from(b) << 16
    }

    pub(crate) fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    /// The dots an inch the window is laid out and drawn for: the system's, taken when the window is made.
    pub(super) static DPI: AtomicI32 = AtomicI32::new(96);

    fn dpi() -> i32 {
        DPI.load(Ordering::Relaxed)
    }

    fn scaled(v: i32) -> i32 {
        v * dpi() / 96
    }

    fn rect(at: [i32; 4]) -> RECT {
        RECT { left: scaled(at[0]), top: scaled(at[1]), right: scaled(at[2]), bottom: scaled(at[3]) }
    }

    /// The same in pixels, for the shapes.
    fn spot(at: [i32; 4]) -> [f32; 4] {
        at.map(|v| scaled(v) as f32)
    }

    /// The button at a point of the client area (pixels): 1 play now, 2 quit, 8 the "start the game when done" box, 0 none.
    fn button_at(x: i32, y: i32) -> u8 {
        let inside = |r: RECT| x >= r.left && x < r.right && y >= r.top && y < r.bottom;
        let (play, quit) = buttons();
        if play.is_some_and(|play| inside(rect(play))) {
            1
        } else if inside(rect(quit)) {
            2
        } else if look().check && inside(rect(check_places().1)) {
            8
        } else {
            0
        }
    }

    /// `colour` over the pixel `under`, as much of it as `cover` (0 to 1).
    fn over(under: u32, colour: Rgb, cover: f32) -> u32 {
        let m = |shift: u32, c: u8| {
            let u = (under >> shift & 255) as f32;
            ((u + (f32::from(c) - u) * cover).round() as u32) << shift
        };
        m(16, colour.0) | m(8, colour.1) | m(0, colour.2)
    }

    /// The ground of a picture `w` by `h`: `top` at the top running into `bottom`, with a grain in it, as the few steps between two dark
    /// colours are seen as bands without.
    pub(crate) fn ground(pixels: &mut [u32], w: usize, h: usize, top: Rgb, bottom: Rgb) {
        const GRAIN: [[f32; 4]; 4] = [[0.0, 8.0, 2.0, 10.0], [12.0, 4.0, 14.0, 6.0], [3.0, 11.0, 1.0, 9.0], [15.0, 7.0, 13.0, 5.0]];
        for y in 0..h {
            let t = y as f32 / (h.max(2) - 1) as f32;
            let at = |a: u8, b: u8| f32::from(a) + (f32::from(b) - f32::from(a)) * t;
            let (r, g, b) = (at(top.0, bottom.0), at(top.1, bottom.1), at(top.2, bottom.2));
            for x in 0..w {
                let grain = (GRAIN[y & 3][x & 3] + 0.5) / 16.0;
                let v = |c: f32| (c + grain).floor().clamp(0.0, 255.0) as u32;
                pixels[y * w + x] = v(r) << 16 | v(g) << 8 | v(b);
            }
        }
    }

    /// The picture the window is drawn into before it is copied to the screen, so nothing flickers. It has its pixels to itself: the shapes
    /// are put into them with soft edges, which GDI's own have not, and GDI writes the text over them.
    pub(crate) struct Canvas {
        dc: HDC,
        bitmap: HBITMAP,
        old: HGDIOBJ,
        /// `w` by `h` pixels from the top row down, each 0x00RRGGBB; the bitmap's, there for as long as it is.
        bits: *mut u32,
        pub(super) w: i32,
        pub(super) h: i32,
    }

    impl Canvas {
        /// `None` for a client area with nothing in it (the window is made small), or where Windows gives no bitmap.
        pub(crate) fn new(w: i32, h: i32) -> Option<Canvas> {
            if w <= 0 || h <= 0 {
                return None;
            }
            // SAFETY: a memory DC and a bitmap of our own; `info` and `bits` are locals the call reads and fills. What is made is deleted
            // here where the bitmap could not be had, and in `drop` otherwise.
            unsafe {
                let dc = CreateCompatibleDC(std::ptr::null_mut());
                let mut info: BITMAPINFO = std::mem::zeroed();
                info.bmiHeader = BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    // (From the top down.)
                    biHeight: -h,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB,
                    ..std::mem::zeroed()
                };
                let mut bits = std::ptr::null_mut();
                let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
                if bitmap.is_null() || bits.is_null() {
                    DeleteDC(dc);
                    return None;
                }
                let old = SelectObject(dc, bitmap);
                SetBkMode(dc, 1);
                Some(Canvas { dc, bitmap, old, bits: bits.cast(), w, h })
            }
        }

        pub(crate) fn pixels(&mut self) -> &mut [u32] {
            // SAFETY: the bitmap's own `w` by `h` pixels, which live as long as `self`; GDI has done with them once flushed.
            unsafe {
                GdiFlush();
                std::slice::from_raw_parts_mut(self.bits, (self.w * self.h) as usize)
            }
        }

        fn ground(&mut self, top: Rgb, bottom: Rgb) {
            let (w, h) = (self.w as usize, self.h as usize);
            ground(self.pixels(), w, h, top, bottom);
        }

        /// A box with round corners and soft edges (pixels; left, top, right, bottom), each pixel in the colour `ink` gives it for how far
        /// across and down the box it is (0 to 1): filled, or with `ring` only an outline that thick inside its edge.
        pub(crate) fn round(&mut self, at: [f32; 4], radius: f32, ring: Option<f32>, ink: impl Fn(f32, f32) -> Rgb) {
            let [l, t, r, b] = at;
            let (cx, cy, hx, hy) = ((l + r) / 2.0, (t + b) / 2.0, (r - l) / 2.0, (b - t) / 2.0);
            let radius = radius.min(hx).min(hy).max(0.0);
            let (w, h) = (self.w, self.h);
            let pixels = self.pixels();
            let inside = |d: f32| (0.5 - d).clamp(0.0, 1.0);
            for y in (t.floor() as i32).max(0)..(b.ceil() as i32).min(h) {
                for x in (l.floor() as i32).max(0)..(r.ceil() as i32).min(w) {
                    let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                    // How far outside the box the pixel's middle is (inside it, less than nothing).
                    let (qx, qy) = ((px - cx).abs() - (hx - radius), (py - cy).abs() - (hy - radius));
                    let d = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - radius;
                    let cover = inside(d) - ring.map_or(0.0, |thick| inside(d + thick));
                    if cover > 0.0 {
                        let pixel = &mut pixels[(y * w + x) as usize];
                        *pixel = over(*pixel, ink((px - l) / (r - l), (py - t) / (b - t)), cover);
                    }
                }
            }
        }

        /// A rule a pixel high across the window's text, `y` down (96 dots an inch).
        fn rule(&mut self, y: i32, colour: Rgb) {
            let y = scaled(y) as f32;
            self.round([scaled(MARGIN) as f32, y, scaled(WIDTH - MARGIN) as f32, y + 1.0], 0.0, None, |_, _| colour);
        }

        /// Fruki's name as its mark has it, `high` pixels high with its upper left corner at `(x, y)`. How wide it is.
        pub(crate) fn brand_name(&mut self, at: (f32, f32), high: f32) -> f32 {
            let size = (self.w as usize, self.h as usize);
            let pixels = self.pixels();
            marca::draw(marca::NAME, at, high, size, |x, y, second, covers| {
                let pixel = &mut pixels[y * size.0 + x];
                *pixel = over(*pixel, if second { THEME.amber } else { THEME.accent }, covers);
            });
            high * marca::NAME_WIDE / marca::HIGH
        }

        pub(crate) fn dc(&self) -> HDC {
            self.dc
        }

        /// The picture's pixels as red, green and blue, row after row: for a test that keeps it.
        #[cfg(test)]
        pub(crate) fn rgb(&mut self) -> Vec<u8> {
            self.pixels().iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8]).collect()
        }
    }

    impl Drop for Canvas {
        fn drop(&mut self) {
            // SAFETY: the DC and the bitmap `new` made; the bitmap is selected out before it is deleted.
            unsafe {
                SelectObject(self.dc, self.old);
                DeleteObject(self.bitmap);
                DeleteDC(self.dc);
            }
        }
    }

    /// `what` in the box `at` (96 dots an inch): on one line, or broken into lines with `DT_WORDBREAK`.
    #[allow(clippy::too_many_arguments)]
    fn text(c: &Canvas, what: &str, at: [i32; 4], size: i32, bold: bool, colour: Rgb, format: u32, spacing: i32) {
        // SAFETY: the canvas's DC is valid for as long as it is. `w` (NUL-ended by `wide`) outlives the DrawTextW call that reads it; length -1
        // tells DrawTextW to stop at the NUL. `r` is a local RECT, writable for DrawTextW. The font is selected out (`old` restored) before
        // DeleteObject, and the character extra is reset.
        unsafe {
            let font = font(size, bold, what);
            let old = SelectObject(c.dc, font);
            SetTextColor(c.dc, col(colour));
            SetTextCharacterExtra(c.dc, scaled(spacing));
            let mut r = rect(at);
            let w = wide(what);
            let lines = if format & DT_WORDBREAK == 0 { DT_SINGLELINE } else { 0 };
            DrawTextW(c.dc, w.as_ptr(), -1, &mut r, format | lines | DT_NOPREFIX);
            SetTextCharacterExtra(c.dc, 0);
            SelectObject(c.dc, old);
            DeleteObject(font);
        }
    }

    /// Play now: the one white button, a pill from white at its top to a cold silver, with dark text. `hot`: under the pointer.
    fn primary(c: &mut Canvas, at: [i32; 4], label: &str, hot: bool) {
        let [top, bottom] = THEME.silver;
        let bottom = if hot { mix(bottom, top, 0.6) } else { bottom };
        let r = spot(at);
        c.round(r, (r[3] - r[1]) / 2.0, None, |_, y| mix(top, bottom, y));
        text(c, label, at, BODY, true, THEME.on_silver, DT_CENTER | DT_VCENTER, 0);
    }

    /// Quit: its label alone, with a thin line under it that turns green under the pointer.
    fn link(c: &mut Canvas, at: [i32; 4], label: &str, hot: bool) {
        text(c, label, at, BODY, true, if hot { THEME.white } else { THEME.text }, DT_CENTER | DT_VCENTER, 0);
        let (mid, half) = ((at[0] + at[2]) / 2, (label_width(label, BODY, true, 0) + 1) / 2);
        let y = scaled((at[1] + at[3]) / 2 + 11) as f32;
        let colour = if hot { THEME.accent } else { THEME.rim };
        c.round([scaled(mid - half) as f32, y, scaled(mid + half) as f32, y + 1.0], 0.0, None, |_, _| colour);
    }

    /// The "start the game when the preload is done" box: its label, and at the right a switch, green with its knob at the right when on.
    fn switch(c: &mut Canvas, on: bool, hot: bool) {
        let (at, row) = check_places();
        text(c, tr("preload.start_when_done"), [row[0], row[1], at[0] - GAP, row[3]], BODY, false, THEME.white, DT_LEFT | DT_VCENTER | DT_END_ELLIPSIS, 0);
        let r = spot(at);
        let high = r[3] - r[1];
        let ground = if on { THEME.accent } else { THEME.track };
        let ground = if hot { mix(ground, THEME.white, 0.14) } else { ground };
        c.round(r, high / 2.0, None, |_, _| ground);
        // The knob: 3 of the switch's 22 from its edge.
        let edge = (high * 3.0 / SWITCH.1 as f32).round();
        let knob = high - 2.0 * edge;
        let left = if on { r[2] - edge - knob } else { r[0] + edge };
        if on {
            c.round([left - 1.0, r[1] + edge - 1.0, left + knob + 1.0, r[3] - edge + 1.0], knob, None, |_, _| THEME.ring);
        }
        c.round([left, r[1] + edge, left + knob, r[3] - edge], knob, None, |_, _| THEME.white);
    }

    /// What the window shows: everything [`paint`] reads, so a test can draw any state.
    pub(super) struct View {
        pub(super) progress: Progress,
        pub(super) log: String,
        /// The button under the pointer ([`button_at`]).
        pub(super) hover: u8,
        pub(super) start_when_done: bool,
        /// Why the work stopped, once it has said so.
        pub(super) why: Option<String>,
        pub(super) now: Instant,
    }

    impl View {
        fn current() -> View {
            View {
                progress: progress(),
                log: super::lock(&super::LOG_PATH).clone(),
                hover: HOVER.load(Ordering::Relaxed),
                start_when_done: START_WHEN_DONE.load(Ordering::Relaxed),
                why: super::why(),
                now: Instant::now(),
            }
        }
    }

    /// Draws the window into `c`, which is the size of its client area.
    pub(super) fn paint(c: &mut Canvas, v: &View) {
        let p = &v.progress;
        let (step, count, activity) = lines(p, v.now);
        let (lay, right, hover) = (lay(), WIDTH - MARGIN, v.hover);
        // Deep black running into night blue.
        c.ground(THEME.ink, THEME.night);
        // The brand, whose it is, and at the right its build; a rule under them.
        let wide = c.brand_name((scaled(MARGIN) as f32, scaled(HEAD[0]) as f32), scaled(HEAD[1] - HEAD[0]) as f32);
        let whose = MARGIN + wide.ceil() as i32 * 96 / dpi() + 14;
        text(c, "For Padre Quevedo", [whose, HEAD[0], right, HEAD[1]], TINY, false, THEME.text, DT_LEFT | DT_VCENTER, 1);
        text(c, crate::header::build_name(), [MARGIN, HEAD[0], right, HEAD[1]], TINY, false, THEME.dim, DT_RIGHT | DT_VCENTER, 0);
        c.rule(RULE, THEME.line);
        let title = tr(look().title);
        text(c, title, [MARGIN, TITLE[0], right, TITLE[1]], LARGE, true, THEME.white, DT_LEFT | DT_VCENTER | DT_END_ELLIPSIS, tight(title));
        let step_colour = if p.finished { THEME.accent } else { THEME.text };
        text(c, &step, [MARGIN, STEP[0], right, STEP[1]], BODY, false, step_colour, DT_LEFT | DT_VCENTER | DT_END_ELLIPSIS, 0);
        // The bar: thin, white running into green on a track that is not lit. Whatever is made shows, were it only as a dot.
        let bar = spot([MARGIN, BAR[0], right, BAR[1]]);
        let (long, high) = (bar[2] - bar[0], bar[3] - bar[1]);
        c.round(bar, high / 2.0, None, |_, _| THEME.track);
        let part = match (p.finished, p.total) {
            (_, 0) => 0.0,
            (true, _) => 1.0,
            (false, total) => p.done.min(total) as f32 / total as f32,
        };
        if part > 0.0 {
            // (Once the work has stopped it is not lit any more: a tone over the track, as far as it came.)
            let [from, to] = if v.why.is_some() { [THEME.rim; 2] } else { [THEME.white, THEME.accent] };
            c.round([bar[0], bar[1], bar[0] + (long * part).max(high), bar[3]], high / 2.0, None, |x, _| mix(from, to, x));
        }
        // The count at the left and the time left at the right, where the line has room for both apart.
        let left = time_left(p, v.now);
        let alone = left.as_deref().and_then(|left| count.strip_suffix(left)).map(str::trim_end);
        match (alone, &left) {
            (Some(alone), Some(left)) if v.why.is_none() && label_width(alone, BODY, false, 0) + label_width(left, BODY, false, 0) + 2 * GAP <= right - MARGIN => {
                text(c, alone, [MARGIN, COUNT[0], right, COUNT[1]], BODY, false, THEME.white, DT_LEFT | DT_VCENTER, 0);
                text(c, left, [MARGIN, COUNT[0], right, COUNT[1]], BODY, false, THEME.text, DT_RIGHT | DT_VCENTER, 0);
            }
            // (What has stopped has no time left.)
            (Some(alone), _) if v.why.is_some() => text(c, alone, [MARGIN, COUNT[0], right, COUNT[1]], BODY, false, THEME.white, DT_LEFT | DT_VCENTER, 0),
            _ => text(c, &count, [MARGIN, COUNT[0], right, COUNT[1]], BODY, false, THEME.white, DT_LEFT | DT_VCENTER | DT_END_ELLIPSIS, 0),
        }
        // What it is doing, behind a dot: green, amber once the count has stood still, and red before why the work stopped.
        let note = match &v.why {
            Some(why) => Some((THEME.error, THEME.white, why.as_str())),
            None if activity.is_empty() => None,
            None => Some((if still(p, v.now).is_some() { THEME.warn } else { THEME.accent }, THEME.text, activity.as_str())),
        };
        if let Some((dot, ink, what)) = note {
            let mid = lay.note[0] + 8;
            c.round(spot([MARGIN, mid - 3, MARGIN + 6, mid + 3]), scaled(3) as f32, None, |_, _| dot);
            // (A note has the room its lines need. Why the work stopped is as long as it likes: one line of it, and the log has it whole.)
            let lines = if v.why.is_some() { DT_END_ELLIPSIS } else { DT_WORDBREAK };
            text(c, what, [MARGIN + 14, lay.note[0], right, lay.note[1]], SMALL, false, ink, DT_LEFT | lines, 0);
        }
        text(c, tr(look().about), [MARGIN, lay.about[0], right, lay.about[1]], SMALL, false, THEME.dim, DT_LEFT | DT_WORDBREAK, 0);
        text(c, tr(look().kept), [MARGIN, lay.kept[0], right, lay.kept[1]], SMALL, false, THEME.dim, DT_LEFT | DT_WORDBREAK, 0);
        if !v.log.is_empty() {
            // Where the log is, small. A path longer than the line loses its middle to "..."; what says that it is the log, before it, is
            // kept whole.
            let shown = tr_format("preload.log", &[&v.log]);
            let (label, path) = shown.strip_suffix(v.log.as_str()).map_or(("", shown.as_str()), |label| (label, v.log.as_str()));
            let from = MARGIN + if label.is_empty() { 0 } else { label_width(label, LEAST, false, 0) };
            text(c, label, [MARGIN, lay.log[0], from, lay.log[1]], LEAST, false, THEME.dim, DT_LEFT | DT_VCENTER, 0);
            text(c, path, [from, lay.log[0], right, lay.log[1]], LEAST, false, THEME.dim, DT_LEFT | DT_VCENTER | DT_PATH_ELLIPSIS, 0);
        }
        c.rule(lay.rule, THEME.line);
        if look().check {
            switch(c, v.start_when_done, hover == 8);
        }
        let (play, quit) = buttons();
        if let (Some(at), Some(label)) = (play, look().play) {
            primary(c, at, tr(label), hover == 1);
        }
        link(c, quit, tr("preload.quit"), hover == 2);
    }

    // SAFETY: as Windows declares it (`dwmapi.h`): a window, a number, a pointer to a value and its size.
    #[link(name = "dwmapi", kind = "raw-dylib")]
    unsafe extern "system" {
        fn DwmSetWindowAttribute(hwnd: HWND, attribute: u32, value: *const core::ffi::c_void, size: u32) -> i32;
    }

    /// The title bar and the window's edge in Fruki's colours, where Windows lets a program choose them (11); a dark title bar where not.
    ///
    /// # Safety
    /// `hwnd` is the window's.
    unsafe fn dress(hwnd: HWND) {
        /// `DWMWA_BORDER_COLOR`, `DWMWA_CAPTION_COLOR` and `DWMWA_TEXT_COLOR`.
        const EDGE: u32 = 34;
        const BAR: u32 = 35;
        const WORDS: u32 = 36;
        // SAFETY: the caller's window; each value is a local as long as the call says.
        unsafe {
            fruki_hle::modules::theme::set_title_dark(hwnd, true);
            for (what, colour) in [(EDGE, mix(THEME.ink, THEME.accent, 0.6)), (BAR, THEME.ink), (WORDS, THEME.text)] {
                let value = col(colour);
                DwmSetWindowAttribute(hwnd, what, std::ptr::from_ref(&value).cast(), 4);
            }
        }
    }

    unsafe extern "system" fn proc(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        let point = || ((lparam & 0xFFFF) as i16 as i32, (lparam >> 16 & 0xFFFF) as i16 as i32);
        // SAFETY: the system calls this window procedure on the thread that made the window, with the `hwnd` of
        // that window, which stays valid for the whole call (DestroyWindow's WM_DESTROY comes through here before it
        // goes). `ps` and `client` are zeroed locals (plain C structs, valid all-zero) that BeginPaint and
        // GetClientRect fill and that outlive their uses; BeginPaint and EndPaint are paired in WM_PAINT. The canvas
        // is the client's size, as `paint` requires, and is there until it is copied. Nothing else holds a pointer past
        // its call; null RECT for InvalidateRect means the whole client area. Unhandled messages go to DefWindowProcW
        // with the original arguments.
        unsafe {
            match message {
                WM_ERASEBKGND => return 1,
                WM_PAINT => {
                    let mut ps: PAINTSTRUCT = std::mem::zeroed();
                    let dc = BeginPaint(hwnd, &mut ps);
                    let mut client: RECT = std::mem::zeroed();
                    GetClientRect(hwnd, &mut client);
                    // Drawn off screen and copied over, so nothing flickers.
                    if let Some(mut canvas) = Canvas::new(client.right, client.bottom) {
                        paint(&mut canvas, &View::current());
                        BitBlt(dc, 0, 0, client.right, client.bottom, canvas.dc, 0, 0, SRCCOPY);
                    }
                    EndPaint(hwnd, &ps);
                    return 0;
                }
                WM_TIMER => {
                    if ENDED.load(Ordering::Relaxed) && !stays_open(true, progress().finished, START_WHEN_DONE.load(Ordering::Relaxed)) {
                        DestroyWindow(hwnd);
                    } else {
                        InvalidateRect(hwnd, std::ptr::null(), 0);
                    }
                    return 0;
                }
                WM_MOUSEMOVE => {
                    let (x, y) = point();
                    let over = button_at(x, y);
                    if HOVER.swap(over, Ordering::Relaxed) != over {
                        InvalidateRect(hwnd, std::ptr::null(), 0);
                    }
                    return 0;
                }
                WM_LBUTTONUP => {
                    let (x, y) = point();
                    let pressed = button_at(x, y);
                    if pressed == 8 {
                        // The box: the window stays.
                        START_WHEN_DONE.fetch_xor(true, Ordering::Relaxed);
                        InvalidateRect(hwnd, std::ptr::null(), 0);
                    } else if pressed != 0 {
                        CHOICE.store(pressed, Ordering::Relaxed);
                        DestroyWindow(hwnd);
                    }
                    return 0;
                }
                // No key plays now: the window comes to the front when it opens, and an Enter
                // meant for another window (2026-12-10: 2.3 min into 83,495 pipelines) skipped
                // the preload and left them all to the game's loading screen. Play now is a click.
                WM_CLOSE => {
                    CHOICE.store(2, Ordering::Relaxed);
                    DestroyWindow(hwnd);
                    return 0;
                }
                WM_DESTROY => {
                    KillTimer(hwnd, 1);
                    PostQuitMessage(0);
                    return 0;
                }
                _ => {}
            }
            DefWindowProcW(hwnd, message, wparam, lparam)
        }
    }

    /// Where a test has the window shown: there, and without coming to the front (the one who runs it is at work on the main screen).
    #[cfg(test)]
    pub(super) static ASIDE: Mutex<Option<(i32, i32)>> = Mutex::new(None);
    #[cfg(test)]
    fn aside() -> Option<(i32, i32)> {
        *super::lock(&ASIDE)
    }
    #[cfg(not(test))]
    fn aside() -> Option<(i32, i32)> {
        None
    }
    /// The program's own icon (the first in its resources, `build.rs`), large and small: of each the picture that has as many dots as Windows
    /// shows there. (`LoadIconW` knows only the large one, which is then shrunk for the title bar.)
    pub(crate) fn icons() -> [HICON; 2] {
        // SAFETY: plain questions, and the thread's awareness put back; the icons are the windows' until the program ends.
        unsafe {
            let before = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_SYSTEM_AWARE);
            let made = [SM_CXICON, SM_CXSMICON].map(|which| {
                let size = GetSystemMetrics(which);
                LoadImageW(GetModuleHandleW(std::ptr::null()), std::ptr::without_provenance(1), IMAGE_ICON, size, size, 0)
            });
            if !before.is_null() {
                SetThreadDpiAwarenessContext(before);
            }
            made
        }
    }

    /// The window's class.
    pub(super) const CLASS: &str = "FrukiNativePreload";

    /// Shows the window and returns once it is gone: the preload ended, or a choice was made.
    /// Without a window it waits for the preload's end.
    pub(super) fn show() {
        // SAFETY: a window of our own class on this thread, with its message loop.
        let made = unsafe {
            // The window is drawn for the screen's own dots. The program says nowhere that it can be, so without this Windows has it drawn
            // for 96 an inch and stretches that, blurred, on a screen that has more. Only for this window: the thread is as before after it.
            let before = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_SYSTEM_AWARE);
            DPI.store((GetDpiForSystem() as i32).max(96), Ordering::Relaxed);
            lay_anew();
            let instance = GetModuleHandleW(std::ptr::null());
            let class = wide(CLASS);
            let [large, small] = icons();
            let wc = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(proc),
                hInstance: instance,
                hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
                hIcon: large,
                hIconSm: small,
                lpszClassName: class.as_ptr(),
                ..std::mem::zeroed()
            };
            RegisterClassExW(&wc);
            let style = WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
            let mut r = RECT { left: 0, top: 0, right: scaled(WIDTH), bottom: scaled(lay().height) };
            AdjustWindowRect(&mut r, style, 0);
            let (w, h) = (r.right - r.left, r.bottom - r.top);
            let (x, y) = ((GetSystemMetrics(SM_CXSCREEN) - w) / 2, (GetSystemMetrics(SM_CYSCREEN) - h) / 2);
            let aside = aside();
            let (x, y) = aside.unwrap_or((x.max(0), y.max(0)));
            let title = wide(&format!("FRUKI {}", crate::header::build_name()));
            let hwnd = CreateWindowExW(
                0,
                class.as_ptr(),
                title.as_ptr(),
                style,
                x,
                y,
                w,
                h,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                instance,
                std::ptr::null(),
            );
            if hwnd.is_null() {
                use std::io::Write;
                let _ = writeln!(
                    std::io::stdout(),
                    "(The preload's window could not be made: {}. It goes on here.)",
                    std::io::Error::last_os_error()
                );
            } else {
                dress(hwnd);
                SetTimer(hwnd, 1, 250, None);
                if aside.is_some() {
                    ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                } else {
                    ShowWindow(hwnd, SW_SHOW);
                    SetForegroundWindow(hwnd);
                }
                let mut msg: MSG = std::mem::zeroed();
                while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            if !before.is_null() {
                SetThreadDpiAwarenessContext(before);
            }
            !hwnd.is_null()
        };
        if !made {
            while !ENDED.load(Ordering::Relaxed) {
                std::thread::sleep(std::time::Duration::from_millis(200));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_box_decides_whether_a_finished_preload_closes_the_window() {
        // checked (the default, as before the box): the end closes the window and the game starts
        assert!(START_WHEN_DONE.load(Ordering::Relaxed));
        assert!(!stays_open(true, true, true));
        // unchecked: it stays open at 100 % until Play now or Quit
        assert!(stays_open(true, true, false));
        // still running: nothing to close, either way
        assert!(!stays_open(false, false, false));
        assert!(!stays_open(false, true, false));
        // a preload that ended without its last line (it failed) closes the window whatever the box says
        assert!(!stays_open(true, false, false));
    }

    /// WCAG relative luminance and contrast ratio of two sRGB colours.
    fn contrast(a: (u8, u8, u8), b: (u8, u8, u8)) -> f64 {
        let lum = |(r, g, b): (u8, u8, u8)| {
            let lin = |c: u8| {
                let c = f64::from(c) / 255.0;
                if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
            };
            0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b)
        };
        let (x, y) = (lum(a), lum(b));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }

    #[test]
    fn the_theme_reads_at_wcag_aa() {
        let t = &window::THEME;
        // every text colour, and the dots that say how the work goes, on the ground it is drawn on: that runs from ink at its top into night
        // at its bottom
        for (what, ink) in [("white", t.white), ("text", t.text), ("dim", t.dim), ("accent", t.accent), ("warn", t.warn), ("error", t.error)] {
            for ground in [t.ink, t.night] {
                let c = contrast(ink, ground);
                assert!(c >= 4.5, "{what} {ink:?} on {ground:?}: {c:.2}");
            }
        }
        // Play now's label on its button, from the button's top to its bottom
        for silver in t.silver {
            let c = contrast(t.on_silver, silver);
            assert!(c >= 4.5, "on_silver on {silver:?}: {c:.2}");
        }
        // what is no text has only to be seen: the line under quit and the empty track on the ground, and on the track what is made and
        // the switch's knob
        for ground in [t.ink, t.night] {
            assert!(contrast(t.rim, ground) >= 3.0, "rim on {ground:?}");
            assert!(contrast(t.track, ground) >= 1.8, "track on {ground:?}");
        }
        assert!(contrast(t.accent, t.track) >= 3.0 && contrast(t.white, t.track) >= 3.0);
    }

    #[test]
    fn the_one_theme_is_dark_and_has_frukis_accent() {
        let t = &window::THEME;
        // dark from its top to its bottom, whatever Windows' app theme is: there is no other theme to take
        for ground in [t.ink, t.night] {
            assert!(contrast(ground, (255, 255, 255)) > 15.0, "{ground:?}");
        }
        assert!(contrast(t.white, t.night) > 10.0);
        // Fruki's green for what is on and how far, and its cold white on the one white button's top
        assert_eq!(t.accent, (45, 217, 196));
        assert_eq!((t.white, t.silver[0]), ((247, 251, 250), (75, 232, 212)));
    }

    #[test]
    fn a_choice_and_the_end_make_the_outcome() {
        assert_eq!(resolve(0, true), Resolved::Finished);
        assert_eq!(resolve(0, false), Resolved::Finished);
        // Play now while it runs stops it; after the end it is the finished preload
        assert_eq!(resolve(1, false), Resolved::PlayNow);
        assert_eq!(resolve(1, true), Resolved::Finished);
        assert_eq!(resolve(2, false), Resolved::Quit);
        assert_eq!(resolve(2, true), Resolved::Quit);
    }

    fn after(lines_in: &[&str]) -> Progress {
        let mut p = Progress::NEW;
        for line in lines_in {
            note(line, &mut p);
        }
        p
    }

    #[test]
    fn other_work_says_its_own_steps() {
        let now = Instant::now();
        let p = after(&[&step_line(2, 2, "native.step.programs", (30, 120), None)]);
        assert_eq!((p.step, p.done, p.total, p.activity), (2, 30, 120, Activity::None));
        assert_eq!(lines(&p, now).1, "25 %");
        assert!(lines(&p, now).0.starts_with("Step 2 of 2: "));
        // (The bar goes by the work, the count by the pipelines.)
        let p = after(&[&step_line(1, 1, "preload.step.build", (500, 1000), Some((7000, 99000)))]);
        assert_eq!((lines(&p, now).1.as_str(), p.activity), ("7,000 of 99,000 pipelines  (50 %)", Activity::Building));
        let p = after(&["step 1 1 no.such.step 1 2", "step 1", "step 1 1 preload.step.build x 2"]);
        assert_eq!((p.step, p.named), (0, None));
        let p = after(&[&step_line(1, 1, "preload.step.build", (1, 1), None), STEPS_DONE]);
        assert_eq!(lines(&p, now), ("Done".into(), "100 %".into(), String::new()));
    }

    #[test]
    fn the_window_says_how_far_and_how_long() {
        assert_eq!(grouped(83559), "83,559");
        assert_eq!(grouped(999), "999");
        assert_eq!(grouped(1000000), "1,000,000");
        let now = Instant::now();
        // (All of those there are, counted one by one.)
        let made = |made: u64, of: u64| Some(Named { steps: 1, label: "preload.step.build", pipelines: Some((made, of)) });
        let p = Progress::NEW;
        assert_eq!(lines(&p, now).0, "Getting started");
        let from = |secs, was| [now.checked_sub(Duration::from_secs(secs)).map(|when| (when, was)), None];
        // Only what was done since the pace began counts, not what the cache had.
        let p = Progress { step: 1, named: made(21000, 84000), done: 21000, total: 84000, pace: from(100, 17500), ..Progress::NEW };
        let (step, count, _) = lines(&p, now);
        assert_eq!(step, "Step 1 of 1: Building pipelines");
        assert_eq!(count, "21,000 of 84,000 pipelines  (25 %)  about 30 min left");
        let p = Progress { named: made(0, 0).map(|n| Named { pipelines: None, ..n }), step: 1, done: 812, total: 2410, ..Progress::NEW };
        assert_eq!(lines(&p, now), ("Step 1 of 1: Building pipelines".into(), "33 %".into(), String::new()));
        // too early to say
        let p = Progress { step: 1, named: made(100, 84000), done: 100, total: 84000, pace: from(2, 1), ..Progress::NEW };
        assert_eq!(lines(&p, now).1, "100 of 84,000 pipelines  (0 %)");
        // the slow ones at the start say nothing about the rest
        let p = Progress { step: 1, named: made(1056, 88945), done: 1056, total: 88945, pace: from(100, 1), ..Progress::NEW };
        assert_eq!(lines(&p, now).1, "1,056 of 88,945 pipelines  (1 %)");
        // nothing new since the pace began
        let p = Progress { step: 1, named: made(21000, 84000), done: 21000, total: 84000, pace: from(90, 21000), ..Progress::NEW };
        assert_eq!(lines(&p, now).1, "21,000 of 84,000 pipelines  (25 %)");
        let p = Progress { step: 1, named: made(0, 0), ..Progress::NEW };
        assert_eq!(lines(&p, now).1, "Counting");
    }

    #[test]
    fn the_step_has_its_time_and_a_still_count_its_note() {
        assert_eq!(clock(5), "0:05");
        assert_eq!(clock(725), "12:05");
        assert_eq!(clock(3729), "1:02:09");
        let now = Instant::now();
        let ago = |s: u64| now.checked_sub(Duration::from_secs(s));
        let named = Some(Named { steps: 1, label: "preload.step.build", pipelines: Some((0, 822)) });
        let p = Progress { step: 1, named, total: 822, step_since: ago(125), changed: ago(30), activity: Activity::Building, ..Progress::NEW };
        let (step, count, activity) = lines(&p, now);
        assert_eq!(step, "Step 1 of 1: Building pipelines  (2:05 in this step)");
        assert_eq!(count, "0 of 822 pipelines  (0 %)");
        assert_eq!(activity, "Making pipelines. A slow one can take seconds.");
        let p = Progress { changed: ago(90), ..p };
        assert_eq!(activity_line(&p, now).unwrap(), "Still working: no new count for 90 s. Large pipelines take a while.");
        assert_eq!(activity_line(&Progress::NEW, now), None);
    }

    #[test]
    fn the_logs_name_has_its_time_and_five_are_kept() {
        assert_eq!(stamp(0), "19700101-000000");
        assert_eq!(stamp(1_796_385_600), "20261204-120000");
        let dir = std::env::temp_dir().join(format!("fruki-preload-ui-logs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for i in 0..7 {
            std::fs::write(dir.join(format!("{LOG_PREFIX}2026120{i}-000000-1.log")), "x").unwrap();
        }
        std::fs::write(dir.join("play.log"), "kept").unwrap();
        let report = format!("{LOG_PREFIX}20261201-report.zip");
        std::fs::write(dir.join(&report), "saved report").unwrap();
        let path = log_path_in(&dir, 1_796_385_600, 42).unwrap();
        let mut left: Vec<String> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        left.sort();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(path.file_name().unwrap(), "fruki-motor-preload-20261204-120000-42.log");
        // Four old preload logs, the play log and the report ZIP.
        assert_eq!(left.len(), 6, "{left:?}");
        assert!(left.contains(&report));
        assert!(left.contains(&"play.log".to_owned()));
        assert!(!left.contains(&format!("{LOG_PREFIX}20261202-000000-1.log")));
        assert!(left.contains(&format!("{LOG_PREFIX}20261206-000000-1.log")));
    }

    #[test]
    fn a_launchers_files_are_the_buttons_of_a_start_without_the_window() {
        let dir = std::env::temp_dir().join(format!("fruki-preload-ui-signs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let signs = [dir.join(PLAY_SIGN), dir.join(QUIT_SIGN)];
        assert_eq!(asked(&signs, true), 0);
        std::fs::write(&signs[0], "").unwrap();
        assert_eq!(asked(&signs, true), 1);
        // Taken away as it is read: asked once, not at every look.
        assert!(!signs[0].exists());
        assert_eq!(asked(&signs, true), 0);
        // Work without the button (the game's programs): play now is forgotten, not kept for the pipelines after it.
        std::fs::write(&signs[0], "").unwrap();
        assert_eq!(asked(&signs, false), 0);
        assert!(!signs[0].exists());
        // Quit counts for any work, and before play now.
        std::fs::write(&signs[0], "").unwrap();
        std::fs::write(&signs[1], "").unwrap();
        assert_eq!(asked(&signs, true), 2);
        assert!(!signs[0].exists() && !signs[1].exists());
        std::fs::write(&signs[1], "").unwrap();
        assert_eq!(asked(&signs, false), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn every_line_reaches_the_log_and_the_echo() {
        let path = std::env::temp_dir().join(format!("fruki-preload-ui-test-{}.log", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let file = Mutex::new(std::fs::OpenOptions::new().create(true).append(true).open(&path).unwrap());
        let text = "2026-12-09T10:00:00.000000Z  INFO fruki: hello\nError: creating C:/cache/shaders\n\nCaused by:\n";
        let mut echoed = 0;
        read_lines(text.as_bytes(), Some(&file), |_| echoed += 1);
        drop(file);
        let log = std::fs::read_to_string(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        assert_eq!(echoed, 4);
        assert_eq!(log.lines().count(), 4);
        assert_eq!(log.matches("INFO fruki: hello").count(), 1);
        assert_eq!(log.matches("Error: creating C:/cache/shaders").count(), 1);
    }
}

#[cfg(test)]
pub(crate) mod demo {
    use super::*;

    /// The work that has no play button, as `native.rs` shows it (its own two are private to it).
    static MAKING: Look = Look { title: "native.make.title", about: "native.make.about", play: None, kept: "native.make.kept", check: false };
    static MAKING_FIRST: Look = Look { about: "native.make.first", ..MAKING };

    /// A picture as a PNG file (not packed), `rgb` its pixels row after row.
    pub(crate) fn png(path: &Path, [w, h]: [u32; 2], rgb: &[u8]) {
        let mut rows = Vec::new();
        for row in rgb.chunks(w as usize * 3) {
            rows.push(0u8);
            rows.extend(row);
        }
        let crc = |bytes: &[u8]| {
            !bytes.iter().fold(!0u32, |c, &b| (0..8).fold(c ^ u32::from(b), |c, _| if c & 1 != 0 { c >> 1 ^ 0xedb8_8320 } else { c >> 1 }))
        };
        let (a, b) = rows.iter().fold((1u32, 0u32), |(a, b), &v| ((a + u32::from(v)) % 65521, (b + (a + u32::from(v)) % 65521) % 65521));
        let mut packed = vec![0x78, 1];
        let last = rows.chunks(65535).count() - 1;
        for (i, part) in rows.chunks(65535).enumerate() {
            packed.push(u8::from(i == last));
            packed.extend((part.len() as u16).to_le_bytes());
            packed.extend((!(part.len() as u16)).to_le_bytes());
            packed.extend(part);
        }
        packed.extend((b << 16 | a).to_be_bytes());
        let mut file = b"\x89PNG\r\n\x1a\n".to_vec();
        let head = [&w.to_be_bytes()[..], &h.to_be_bytes(), &[8, 2, 0, 0, 0]].concat();
        for (kind, data) in [(b"IHDR", head), (b"IDAT", packed), (b"IEND", Vec::new())] {
            let chunk = [&kind[..], &data].concat();
            file.extend((data.len() as u32).to_be_bytes());
            file.extend(&chunk);
            file.extend(crc(&chunk).to_be_bytes());
        }
        std::fs::write(path, file).unwrap();
    }

    /// The window as it is for `look` in the language `tag` on a screen of `dpi` dots an inch.
    fn set(look: &'static Look, tag: &str, dpi: i32) {
        fruki_core::i18n::set_language(Some(tag));
        *lock(&LOOK) = look;
        window::DPI.store(dpi, Ordering::Relaxed);
        window::lay_anew();
    }

    /// What the window shows in each of the states there are pictures of: the state's name, the work, and the view.
    fn states(now: Instant) -> Vec<(&'static str, &'static Look, window::View)> {
        let ago = |secs: u64| now.checked_sub(Duration::from_secs(secs));
        let view = |progress: Progress| window::View {
            progress,
            log: r"C:\Users\player\AppData\Local\Fruki\native\logs\fruki-motor-preload-20261226-194500-4242.log".into(),
            hover: 0,
            start_when_done: true,
            why: None,
            now,
        };
        let built = |made: u64, of: u64| Some(Named { steps: 1, label: "preload.step.build", pipelines: Some((made, of)) });
        let pack = Progress {
            step: 1,
            named: Some(Named { steps: 1, label: "native.step.programs", pipelines: None }),
            done: 812,
            total: 2410,
            step_since: ago(47),
            ..Progress::NEW
        };
        let zero =
            Progress { step: 1, named: built(0, 83559), total: 83559, step_since: ago(4), changed: ago(4), activity: Activity::Building, ..Progress::NEW };
        let half = Progress {
            named: built(41200, 83559),
            done: 41780,
            pace: [ago(100).map(|when| (when, 38500)), None],
            step_since: ago(640),
            changed: ago(1),
            ..zero.clone()
        };
        let done = Progress { named: built(83559, 83559), done: 83559, finished: true, ..half.clone() };
        vec![
            ("starting", &PREPARING, view(Progress::NEW)),
            ("making", &MAKING, view(pack.clone())),
            ("making-first", &MAKING_FIRST, view(pack.clone())),
            ("zero", &PREPARING, view(zero.clone())),
            ("half", &PREPARING, view(half.clone())),
            ("still", &PREPARING, view(Progress { changed: ago(95), ..half.clone() })),
            (
                "failed",
                &PREPARING,
                window::View { why: Some(r"writing D:\Games\native\render.cache: There is not enough space on the disk. (os error 112)".into()), ..view(half.clone()) },
            ),
            ("making-failed", &MAKING, window::View { why: Some("its process ended early".into()), ..view(pack) }),
            ("done", &PREPARING, window::View { start_when_done: false, ..view(done) }),
            ("over-play", &PREPARING, window::View { hover: 1, ..view(half.clone()) }),
            ("over-quit", &PREPARING, window::View { hover: 2, ..view(half.clone()) }),
            ("over-box-off", &PREPARING, window::View { hover: 8, start_when_done: false, ..view(half) }),
        ]
    }

    /// `FRUKI_MOTOR_PRELOAD_PICTURES=<folder>`: the window's states as PNG files, drawn as the window draws them but into no window, so nothing
    /// comes up on the screen. The name says the state, the language and Windows' scale in percent. Every state in five languages, the two
    /// with the most text in all of them, and some at the scales above 100 %.
    #[test]
    #[ignore = "writes pictures, and changes the language of the whole process: run alone, with FRUKI_MOTOR_PRELOAD_PICTURES"]
    fn pictures_of_the_window() {
        let Some(folder) = std::env::var_os("FRUKI_MOTOR_PRELOAD_PICTURES").map(PathBuf::from) else { return };
        std::fs::create_dir_all(&folder).unwrap();
        let all: Vec<&str> = fruki_core::i18n::languages().map(|(tag, _)| tag).collect();
        for (name, look, view) in states(Instant::now()) {
            let everywhere = matches!(name, "half" | "still" | "making");
            for tag in all.iter().filter(|tag| everywhere || ["en", "es", "de", "ru", "zh-CN"].contains(tag)) {
                let scales: &[i32] = match (name, *tag) {
                    ("half", "en") => &[96, 120, 144, 168, 192],
                    ("still", "de" | "ru" | "zh-CN") | ("making", "es") => &[96, 144],
                    _ => &[96],
                };
                for &dpi in scales {
                    set(look, tag, dpi);
                    let (w, h) = (window::WIDTH * dpi / 96, window::lay().height * dpi / 96);
                    let mut canvas = window::Canvas::new(w, h).unwrap();
                    window::paint(&mut canvas, &view);
                    png(&folder.join(format!("{name}-{tag}-{}.png", dpi * 100 / 96)), [w as u32, h as u32], &canvas.rgb());
                }
            }
        }
    }

    /// Nothing the window says is cut: in every language, for every work and at each of Windows' scales, a line that stays one line has
    /// room for the longest it gets, and the window, which grows with the texts that are broken into lines, stays a small one.
    #[test]
    #[ignore = "changes the language of the whole process: run alone"]
    fn nothing_is_cut_in_any_language() {
        use window::{BODY, GAP, LARGE, MARGIN, SWITCH, WIDTH, label_width};
        let wide = WIDTH - 2 * MARGIN;
        let mut cut = Vec::new();
        for (tag, _) in fruki_core::i18n::languages() {
            for dpi in [96, 120, 144, 168, 192] {
                for (name, look) in [("pipelines", &PREPARING), ("programs", &MAKING), ("programs, first", &MAKING_FIRST)] {
                    set(look, tag, dpi);
                    let mut fits = |what: &str, width: i32, room: i32| {
                        if width > room {
                            cut.push(format!("{tag} at {dpi} dpi, {name}: {what} is {width} wide in {room}"));
                        }
                    };
                    fits("the title", label_width(tr(look.title), LARGE, true, window::tight(tr(look.title))), wide);
                    // The longest a step's line gets: the second of two steps (there are no more), over an hour in it.
                    for label in LABELS {
                        let step = tr_format("preload.progress.step", &[&2, &2, &tr(label)]);
                        let step = tr_format("preload.progress.step_time", &[&step, &clock(3729)]);
                        fits(label, label_width(&step, BODY, false, 0), wide);
                    }
                    // More pipelines than the game has, all made, and beside them the longest time left.
                    let count = tr_format("preload.progress.count", &[&grouped(888_888), &grouped(888_888), &tr("preload.progress.pipelines"), &100]);
                    for left in [tr("preload.progress.minute_left").to_owned(), tr_format("preload.progress.minutes_left", &[&888])] {
                        fits("the count and the time left", label_width(&count, BODY, false, 0) + label_width(&left, BODY, false, 0) + 2 * GAP, wide);
                    }
                    for key in ["preload.progress.starting", "preload.progress.reading_cache", "preload.progress.counting", "preload.done"] {
                        fits(key, label_width(tr(key), BODY, false, 0), wide);
                    }
                    if look.check {
                        fits("the box's label", label_width(tr("preload.start_when_done"), BODY, false, 0), wide - SWITCH.0 - GAP);
                    }
                    // A path longer than the log's line loses its middle to "...", as a path may: the file's name is always there whole.
                    let log = tr_format("preload.log", &[&r"...\fruki-motor-preload-20261226-194500-1234567.log"]);
                    fits("the log", label_width(&log, 11, false, 0), wide);
                    // The two buttons do not meet.
                    let (play, quit) = window::buttons();
                    fits("the buttons", quit[2] + GAP, play.map_or(WIDTH, |play| play[0]));
                    fits("the window's height", window::lay().height, 420);
                }
            }
        }
        assert!(cut.is_empty(), "\n{}", cut.join("\n"));
    }

    // SAFETY: as Windows declares it (`winuser.h`): a window, a device context and flags.
    #[link(name = "user32")]
    unsafe extern "system" {
        fn PrintWindow(hwnd: windows_sys::Win32::Foundation::HWND, dc: windows_sys::Win32::Graphics::Gdi::HDC, flags: u32) -> i32;
    }

    /// `FRUKI_MOTOR_PRELOAD_DEMO=<seconds>`: the window with a count that moves, to look at it. `FRUKI_MOTOR_PRELOAD_DEMO_AT=<x>,<y>` has it there
    /// (a second screen) and not come to the front; `FRUKI_MOTOR_PRELOAD_DEMO_PICTURE=<file>` keeps a picture of it as Windows shows it, title
    /// bar and edge with it.
    #[test]
    #[ignore = "opens a window; run with FRUKI_MOTOR_PRELOAD_DEMO"]
    fn the_window_for_a_look() {
        use windows_sys::Win32::Foundation::RECT;
        use windows_sys::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_SYSTEM_AWARE, SetThreadDpiAwarenessContext};
        use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowW, GetWindowRect};
        let Some(secs) = std::env::var("FRUKI_MOTOR_PRELOAD_DEMO").ok().and_then(|v| v.parse::<u64>().ok()) else { return };
        if let Some(at) = std::env::var("FRUKI_MOTOR_PRELOAD_DEMO_AT").ok().and_then(|v| v.split_once(',').map(|(x, y)| (x.trim().parse(), y.trim().parse()))) {
            *lock(&window::ASIDE) = Some((at.0.unwrap(), at.1.unwrap()));
        }
        let picture = std::env::var_os("FRUKI_MOTOR_PRELOAD_DEMO_PICTURE").map(PathBuf::from);
        ENDED.store(false, Ordering::Relaxed);
        *lock(&LOG_PATH) = r"C:\Users\player\AppData\Local\Fruki\native\logs\fruki-motor-preload-20261226-194500-4242.log".into();
        *lock(&PROGRESS) = Progress {
            step: 1,
            named: Some(Named { steps: 1, label: "preload.step.build", pipelines: Some((21000, 83559)) }),
            done: 21000,
            total: 83559,
            pace: [Instant::now().checked_sub(Duration::from_secs(640)).map(|when| (when, 0)), None],
            step_since: Instant::now().checked_sub(Duration::from_secs(640)),
            activity: Activity::Building,
            ..Progress::NEW
        };
        std::thread::spawn(move || {
            for tick in 0..secs * 4 {
                std::thread::sleep(Duration::from_millis(250));
                lock(&PROGRESS).done += 40;
                if let (6, Some(picture)) = (tick, &picture) {
                    // SAFETY: the window `show` made, if it is there; a rectangle and a canvas of our own for what it is asked to fill.
                    unsafe {
                        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_SYSTEM_AWARE);
                        let class: Vec<u16> = window::CLASS.encode_utf16().chain(std::iter::once(0)).collect();
                        let hwnd = FindWindowW(class.as_ptr(), std::ptr::null());
                        let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
                        GetWindowRect(hwnd, &mut r);
                        let mut canvas = window::Canvas::new(r.right - r.left, r.bottom - r.top).unwrap();
                        // (2: as it is shown, the frame Windows draws with it.)
                        PrintWindow(hwnd, canvas.dc(), 2);
                        png(picture, [canvas.w as u32, canvas.h as u32], &canvas.rgb());
                    }
                }
            }
            ENDED.store(true, Ordering::Relaxed);
        });
        window::show();
    }
}
