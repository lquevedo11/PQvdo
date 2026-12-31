//! What Windows has moved out of the card's memory (`docs/PC_RENDER.md`, "What Windows moved out comes back").
//!
//! For a moment the programs of a PC want more of the card than it has: Windows puts some of it into ordinary memory, where the card reads it over the
//! bus, and leaves it there when there is room again. Its answer to a program that asks how much it has (DXGI's) counts that as if it still lay on the card.
//! The counters Task Manager reads know better: the PC's memory that this process has in use for the card grows by it.
use std::sync::Once;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Duration;

use windows::Win32::Foundation::LUID;
use windows_sys::Win32::System::Performance::*;

use super::card;

/// How often the counters are read.
const EVERY: Duration = Duration::from_secs(3);

/// Less than this is not spoken of: the two answers it is the difference of are not from the same moment.
pub(crate) const WORTH_A_WORD: u64 = 64 << 20;

static BYTES: AtomicU64 = AtomicU64::new(0);

/// How much more than usual is left free for what lies outside ([`Room`]).
static LEFT: AtomicU64 = AtomicU64::new(0);

/// Bytes of ours that count as the card's and lie outside, when that was looked at last.
pub(crate) fn bytes() -> u64 {
    BYTES.load(Relaxed)
}

/// Bytes of the card's memory that textures nobody shows are to leave free on top of the usual, so that Windows brings back what it moved out.
pub(super) fn room_for_it() -> u64 {
    LEFT.load(Relaxed)
}

/// Looks at it from now on, on a thread of its own: Windows takes its time with its counters. (Wine has none of them.)
pub(super) fn begin(card: LUID) {
    static BEGUN: Once = Once::new();
    BEGUN.call_once(|| {
        if !crate::panels::on_wine() {
            let _ = std::thread::Builder::new().name("pc-strayed".into()).spawn(move || watch(card));
        }
    });
}

fn watch(luid: LUID) {
    let (mut counter, mut usual) = (None, None);
    let mut room = makes_room(std::env::var("FRUKI_MOTOR_MAKE_ROOM").ok().as_deref()).then(Room::default);
    loop {
        std::thread::sleep(EVERY);
        // (There is no counter until the card has given this process something.)
        if counter.is_none() {
            counter = Counter::of(luid);
        }
        let Some((shared, [used, most, beside])) = counter.as_ref().and_then(Counter::read).zip(card::memory()) else { continue };
        let out = outside(shared, beside, &mut usual);
        BYTES.store(out, Relaxed);
        let Some(room) = &mut room else { continue };
        let left = room.next(out, used, most);
        if LEFT.swap(left, Relaxed) != left {
            tracing::info!("PC renderer: Windows has {} MiB of the card's memory outside: textures nobody shows leave {} MiB more free", out >> 20, left >> 20);
        }
    }
}

/// How much more is left free while something lies outside.
///
/// A card is kept full with textures nobody shows just now, in case they are wanted again. In a player's session (12 GB card) they had 2.2 GB of it while
/// 64 to 380 MiB lay outside for a quarter of an hour, and what is drawn took twice as long. Each time less of the card was in use, Windows brought it all
/// back by itself. So those textures give way, a step at a time until nothing is outside, and take the room again after a long while without any.
#[derive(Default)]
struct Room {
    left: u64,
    out: u32,
    calm: u32,
}

impl Room {
    const STEP: u64 = 256 << 20;
    const MOST: u64 = 1 << 30;
    /// So many looks with something outside until the next step, and so many without until one is taken back (12 seconds, 10 minutes).
    const WAITS: u32 = 4;
    const RESTS: u32 = 200;

    /// (With much of the card free it is not for want of room that something counts as outside: see `fetch_back`.)
    fn next(&mut self, outside: u64, used: u64, room: u64) -> u64 {
        if outside < WORTH_A_WORD {
            (self.out, self.calm) = (0, self.calm + 1);
            if self.calm >= Self::RESTS {
                (self.calm, self.left) = (0, self.left.saturating_sub(Self::STEP));
            }
        } else {
            self.calm = 0;
            self.out = if used >= room / 4 * 3 { self.out + 1 } else { 0 };
            if self.out >= Self::WAITS {
                (self.out, self.left) = (0, (self.left + Self::STEP).min(Self::MOST.min(room / 8)));
            }
        }
        self.left
    }
}

/// Whether room is made for it: not with `FRUKI_MOTOR_MAKE_ROOM=0`.
fn makes_room(said: Option<&str>) -> bool {
    said.is_none_or(|v| v.trim() != "0")
}

/// The counter has `shared`, DXGI `beside`. A little more is always there, for what is none of ours to place: the least there ever was.
fn outside(shared: u64, beside: u64, usual: &mut Option<u64>) -> u64 {
    let more = shared.saturating_sub(beside);
    let least = usual.map_or(more, |u| u.min(more));
    *usual = Some(least);
    more - least
}

/// `\GPU Process Memory(..)\Shared Usage` of this process. Its query is closed with it.
struct Counter {
    query: PDH_HQUERY,
    counter: PDH_HCOUNTER,
}

impl Counter {
    fn of(card: LUID) -> Option<Counter> {
        let path = format!(
            "\\GPU Process Memory(pid_{}_luid_0x{:08X}_0x{:08X}_phys_0)\\Shared Usage\0",
            std::process::id(),
            card.HighPart,
            card.LowPart
        );
        let path: Vec<u16> = path.encode_utf16().collect();
        let mut it = Counter { query: std::ptr::null_mut(), counter: std::ptr::null_mut() };
        // SAFETY: room for both handles, and a text with an end.
        unsafe {
            if PdhOpenQueryW(std::ptr::null(), 0, &mut it.query) != 0 {
                return None;
            }
            (PdhAddEnglishCounterW(it.query, path.as_ptr(), 0, &mut it.counter) == 0).then_some(())?;
        }
        it.read().map(|_| it)
    }

    fn read(&self) -> Option<u64> {
        let mut value = PDH_FMT_COUNTERVALUE::default();
        // SAFETY: the query's own counter, and room for the value, asked for as a large integer.
        unsafe {
            let good = PdhCollectQueryData(self.query) == 0
                && PdhGetFormattedCounterValue(self.counter, PDH_FMT_LARGE, std::ptr::null_mut(), &mut value) == 0
                && value.CStatus <= 1;
            good.then(|| value.Anonymous.largeValue.max(0) as u64)
        }
    }
}

impl Drop for Counter {
    fn drop(&mut self) {
        if !self.query.is_null() {
            // SAFETY: opened above, and nobody has it any more.
            unsafe { PdhCloseQuery(self.query) };
        }
    }
}

/// Whether the files' textures move into new memory for what Windows took ([`super::files_card`], `fetch_back`): with `FRUKI_MOTOR_FETCH_BACK=1`. Off by
/// itself: in the logs of 12 players the frames were no shorter after it, one player's took twice as long while it went on, and two of the four lost
/// NVIDIA cards there hung in the middle of it.
pub(super) fn comes_back() -> bool {
    static WANTED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *WANTED.get_or_init(|| wanted(std::env::var("FRUKI_MOTOR_FETCH_BACK").ok().as_deref()))
}

fn wanted(said: Option<&str>) -> bool {
    said.is_some_and(|v| v.trim() == "1")
}

#[cfg(test)]
mod tests {
    #[test]
    fn nothing_moves_back_unless_it_is_asked_for() {
        assert!(!super::wanted(None) && !super::wanted(Some("0")) && !super::wanted(Some("")) && super::wanted(Some(" 1 ")));
    }

    use super::super::testgpu::Gpu;
    use super::*;

    #[test]
    fn room_is_made_step_by_step_and_taken_back_late() {
        const MIB: u64 = 1 << 20;
        let (used, room) = (10_300 * MIB, 11_175 * MIB);
        let mut r = Room::default();
        let mut looks = |n: u32, outside: u64, used: u64| (0..n).map(|_| r.next(outside * MIB, used, room)).last().unwrap() / MIB;
        assert_eq!(looks(50, 63, used), 0, "too little to speak of");
        assert_eq!(looks(50, 600, room / 4), 0, "most of the card is free");
        assert_eq!(looks(3, 64, used), 0, "a moment is not enough");
        assert_eq!(looks(1, 64, used), 256);
        assert_eq!(looks(4, 320, used), 512);
        assert_eq!(looks(100, 320, used), 1024, "and no more than that");
        assert_eq!(looks(199, 0, used), 1024);
        assert_eq!(looks(1, 0, used), 768);
        assert_eq!(looks(600, 0, used), 0);
        assert_eq!(looks(400, 0, used), 0);
    }

    #[test]
    fn a_small_card_gives_an_eighth_at_most() {
        let mut r = Room::default();
        assert_eq!((0..100).map(|_| r.next(1 << 30, 3 << 30, 4 << 30)).last(), Some(512 << 20));
    }

    #[test]
    fn room_is_made_unless_it_is_switched_off() {
        assert!(makes_room(None) && makes_room(Some("1")) && !makes_room(Some(" 0 ")));
    }

    #[test]
    fn what_is_always_there_does_not_count() {
        let mut usual = None;
        let seen = [(1748, 1720), (1717, 1689), (2607, 1745), (1773, 1745)].map(|(shared, beside)| outside(shared, beside, &mut usual));
        assert_eq!(seen, [0, 0, 834, 0]);
    }

    #[test]
    fn windows_knows_what_this_process_has() {
        let Some(gpu) = Gpu::get() else { return };
        // SAFETY: a plain question.
        let luid = unsafe { gpu.device.GetAdapterLuid() };
        let counter = Counter::of(luid).expect("the counter of this process");
        println!("{} MiB of the PC's memory for the card", counter.read().expect("its value") >> 20);
    }
}
