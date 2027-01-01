//! How much of a buffer the engine wrote, where its lock does not say it (`docs/PC_RENDER.md`, "Memory").
//!
//! The engine says of no lock which part of the buffer it filled, so all of it goes to the card at each unlock. Of one buffer it knows it elsewhere: the list with
//! the numbers of the lights in the cells of their grid has room for 552,960 of them, 2.11 MiB, and the grid, which `rsi` holds where the engine unlocks that
//! list, says how many there are. With `FRUKI_MOTOR_PC_LIGHT_LIST_PART=1` only those go. What lies behind them is old on the console too, where the processor
//! writes in place. With `=count` all goes as before, and the log says how many there are, whether the engine writes behind them after all (the card would miss
//! that), and which buffers go whole and how much that is, by the place in the engine's code: the next ones to look at.
use std::collections::BTreeMap;
use std::sync::MutexGuard;

use super::super::files;
use super::*;

/// Where the engine unlocks the list: a call of the function [`super::unlocked`] stands in front of.
const CALLED: usize = 0xA0_5D80;
const CALL: [u8; 5] = [0xE8, 0x5B, 0x4E, 0x48, 0x04];
/// Where the grid has how many numbers there are (a word), the bytes of each, and how many there is room for.
const COUNT: usize = 0x24;
const NUMBER: u64 = 4;
const ROOM: u64 = 552_960;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::render) enum How {
    /// All goes as before, and is counted.
    Count,
    /// Only what was written goes.
    Part,
}

fn asked(v: Option<&str>) -> Option<How> {
    match v.map(str::trim) {
        Some("1") => Some(How::Part),
        Some("count") => Some(How::Count),
        _ => None,
    }
}

/// What was asked for, once [`list_unlocked`] is in place. Nothing: all is as it was.
static HOW: OnceLock<How> = OnceLock::new();

/// Since the last line in the log.
struct Tally {
    /// How often the list was unlocked, and how often its count could not be read or was more than there is room for (all of it went then).
    times: u64,
    whole: u64,
    /// The numbers in it in all, and the most at once; the bytes that went to the card.
    numbers: u64,
    most: u64,
    bytes: u64,
    /// With `=count`: how often there was something new behind the numbers; and of all buffers how often each place in the engine's code had so many bytes go.
    behind: u64,
    all: BTreeMap<(usize, u64), u64>,
}

impl Tally {
    const NONE: Tally = Tally { times: 0, whole: 0, numbers: 0, most: 0, bytes: 0, behind: 0, all: BTreeMap::new() };
}

fn tally() -> MutexGuard<'static, Tally> {
    static TALLY: Mutex<Tally> = Mutex::new(Tally::NONE);
    TALLY.lock().unwrap_or_else(|e| e.into_inner())
}

/// In place of the engine's call: its lock, and behind that the grid. (The engine's function takes one argument, so `rdx` is free.)
#[unsafe(naked)]
unsafe extern "system" fn list_unlocked() {
    core::arch::naked_asm!("mov rdx, rsi", "jmp {f}", f = sym list_written)
}

extern "system" fn list_written(lock: usize, grid: usize) -> u64 {
    listening("the lights' list", |s| {
        let (count, part) = (count_of(grid), HOW.get() == Some(&How::Part));
        // SAFETY: the engine's lock, still open.
        let went = unsafe { s.buffers.unlocked(lock, count.filter(|_| part).map(|n| n * NUMBER)) };
        note(s.base, went);
        // (Of more than there is room for all went that there is, which is less.)
        let count = count.filter(|n| *n * NUMBER <= went);
        // SAFETY: as above: all of it went, from where the lock has it.
        let behind = !part && went != 0 && count.is_some_and(|n| unsafe { wrote_behind(get::<usize>(lock), went as usize, (n * NUMBER) as usize) });
        let mut t = tally();
        t.times += 1;
        t.whole += u64::from(count.is_none());
        t.numbers += count.unwrap_or(0);
        t.most = t.most.max(count.unwrap_or(0));
        t.bytes += went;
        t.behind += u64::from(behind);
    });
    original!(O_UNLOCK, fn(usize) -> u64, lock)
}

/// How many numbers a grid says there are, if there is such a grid.
fn count_of(grid: usize) -> Option<u64> {
    let mut count = [0u8; 4];
    files::copied(grid.wrapping_add(COUNT) as u64, &mut count).then(|| u64::from(u32::from_le_bytes(count)))
}

/// Whether anything of the `bytes` at `at` behind the first `n` is another than when this was asked last of the same place.
///
/// # Safety
/// They can be read, and there are `n`.
unsafe fn wrote_behind(at: usize, bytes: usize, n: usize) -> bool {
    /// What was there, by address. (The engine has two such lists by turns.)
    static LAST: Mutex<BTreeMap<usize, Vec<u8>>> = Mutex::new(BTreeMap::new());
    const MOST: usize = 8;
    // SAFETY: the caller's.
    let now = unsafe { std::slice::from_raw_parts(at as *const u8, bytes) };
    let mut all = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if all.len() >= MOST && !all.contains_key(&at) {
        all.clear();
    }
    let last = all.entry(at).or_default();
    let is = last.len() == bytes && last[n..] != now[n..];
    last.clear();
    last.extend_from_slice(now);
    is
}

/// With `=count`: an unlock of the engine's had so many bytes go to the card.
pub(super) fn note(base: usize, bytes: u64) {
    if bytes != 0 && HOW.get() == Some(&How::Count) {
        let from = engine::called_from(base);
        *tally().all.entry((from, bytes)).or_default() += 1;
    }
}

/// For the log. `frames`: the engine's so far.
pub(super) fn lines(frames: u64) -> Vec<String> {
    /// So many buffers are named.
    const TOLD: usize = 30;
    static LAST: AtomicU64 = AtomicU64::new(0);
    let Some(how) = HOW.get() else { return Vec::new() };
    let t = std::mem::replace(&mut *tally(), Tally::NONE);
    let frames = frames.saturating_sub(LAST.swap(frames, Relaxed));
    let mean = t.numbers / (t.times - t.whole).max(1);
    let first = format!(
        "the list of the lights' grid: unlocked {} times in {frames} frames since the last line, with {mean} numbers on average ({} % of its room) and {} at the most; {} times the count was of no use; {} KiB went to the card",
        t.times,
        mean * 100 / ROOM,
        t.most,
        t.whole,
        t.bytes >> 10
    );
    if *how == How::Part {
        return vec![format!("{first}, only what was written (FRUKI_MOTOR_PC_LIGHT_LIST_PART=1)")];
    }
    let mut all: Vec<(u64, usize, u64, u64)> = t.all.into_iter().map(|((from, bytes), n)| (n * bytes, from, bytes, n)).collect();
    all.sort_unstable_by_key(|one| std::cmp::Reverse(one.0));
    let sum: u64 = all.iter().map(|one| one.0).sum();
    let most: Vec<String> = all.iter().take(TOLD).map(|(_, from, bytes, n)| format!("+{from:#x} {n}x {bytes}")).collect();
    vec![
        format!("{first}, all of it each time; {} times there was something new behind the numbers (FRUKI_MOTOR_PC_LIGHT_LIST_PART=count)", t.behind),
        format!("unlocks had {} KiB go to the card since the last line; the most, by the place in the engine's code, how often and the bytes of each: {}", sum >> 10, most.join(", ")),
    ]
}

/// Puts [`list_unlocked`] in place.
///
/// # Safety
/// As [`super::install`], which has put the functions of its table in place already.
pub(in crate::render) unsafe fn put_in(base: usize, how: How) -> Result<(), String> {
    // SAFETY: the caller's: a call in the image's code, and what does all that the function called there did.
    unsafe { fruki_loader::call_site(base + CALLED, &CALL, list_unlocked as *const () as usize) }.map_err(|e| e.to_string())?;
    HOW.set(how).map_err(|_| "it is in place already".to_owned())
}

/// Does what `FRUKI_MOTOR_PC_LIGHT_LIST_PART` asks for. Where that cannot be, all goes as before.
///
/// # Safety
/// As [`put_in`].
pub(super) unsafe fn install(base: usize) {
    let how = asked(std::env::var("FRUKI_MOTOR_PC_LIGHT_LIST_PART").ok().as_deref());
    if let Some(how) = how
        // SAFETY: the caller's.
        && let Err(why) = unsafe { put_in(base, how) }
    {
        tracing::warn!("PC renderer: the list of the lights' grid goes to the card whole: {why} (FRUKI_MOTOR_PC_LIGHT_LIST_PART)");
        return;
    }
    let is = match how {
        None => "whole",
        Some(How::Count) => "whole, and is counted",
        Some(How::Part) => "as far as it is written",
    };
    tracing::info!("PC renderer: the list of the lights' grid goes to the card {is} (FRUKI_MOTOR_PC_LIGHT_LIST_PART)");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_goes_as_before_unless_somebody_asks() {
        assert_eq!([None, Some(""), Some("0"), Some(" 1 "), Some("count")].map(asked), [None, None, None, Some(How::Part), Some(How::Count)]);
    }

    #[test]
    fn a_grid_says_how_many_numbers_there_are_and_where_none_is_nothing_does() {
        let mut grid = [0u32; 10];
        grid[COUNT / 4] = 77;
        assert_eq!([grid.as_ptr() as usize, 0x10].map(count_of), [Some(77), None]);
    }

    #[test]
    fn what_is_written_behind_the_numbers_is_noticed() {
        let mut list = [0u8; 16];
        let mut wrote = |place: usize, value: u8, n: usize| {
            list[place] = value;
            // SAFETY: the list of the test's.
            unsafe { wrote_behind(list.as_ptr() as usize, list.len(), n) }
        };
        // Nothing is known of it the first time; in front of the end; behind it; no longer new; right behind it; and there is nothing behind.
        assert_eq!([wrote(9, 1, 8), wrote(7, 1, 8), wrote(9, 2, 8), wrote(9, 2, 8), wrote(8, 1, 8), wrote(15, 1, 16)], [false, false, true, false, true, false]);
    }
}
