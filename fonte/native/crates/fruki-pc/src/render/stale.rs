//! Textures of ours that nobody writes any more (`docs/PC_RENDER.md`, "Textures nobody writes").
//!
//! A texture the game draws into has memory from the first time something is done with it until the engine gives it up, and it gives up few: what the map,
//! a photograph, a scope or a lamp in some room once needed stays. A player's card had 1268 MiB of them after five minutes and 1794 after an hour and a
//! half. The log says how many are old, of which sizes, and how much of that is surely no part of the picture any more ([`over_with`]).
//!
//! In some starts the engine makes the pictures of a frame twice while it loads, draws one frame into the first set and keeps it: 250 MiB at 2560x1440,
//! 500 at 3840x2160. (Found by Baphomet's agent.)
//!
//! When there is not enough of the card's memory for everybody, Windows puts away what counts least, and what was ever drawn into counts more than all the
//! rest by itself: so the textures of the files went, which the picture is made of, and the forgotten ones stayed. What is surely over with counts least
//! instead. Nothing of it is lost, and it counts as before from the moment something is done with it again.
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};

use windows::Win32::Graphics::Direct3D12::*;
use windows::core::Interface;

/// Nobody wrote it for so many frames: two minutes at thirty a second. (Frames and not a clock: while the game stands still, nothing grows old.)
pub(super) const OLD: u32 = 3600;
/// A picture of the frame's size that is none of the frame's is over with sooner: the frame's own are written in every one.
pub(super) const OLD_PICTURE: u32 = 1200;
/// After so many frames they are looked for again.
const EVERY: u32 = 600;
/// Written lately: within so many.
const LATELY: u32 = 600;
/// A size so many were written in lately is one of the frame's pictures, from this width on; what is square is as a rule a map of shadows or of the world.
const PICTURES: usize = 8;
const WIDE: u64 = 640;

/// Whether the card is full is looked at after so many frames, and it is when less than so much is left of what Windows gives us: what is made then
/// lies outside, and Windows leaves it there.
const LOOK: u32 = 30;
const LEFT: u64 = 256 << 20;
/// So many bytes go beside the card at a time, and so many textures.
const AT_A_TIME: u64 = 32 << 20;
const FEW: usize = 16;
/// Whether what is over with goes there sooner ([`soon`]) on cards of less than 12 GB where the variable says nothing: on trial, not measured.
const SOON: bool = false;
/// Whether it goes there on what the page files may grow by ([`by_growth`]) where that variable says nothing: on trial, not measured.
const BY_GROWTH: bool = false;

/// Frames since the start.
static NOW: AtomicU32 = AtomicU32::new(0);

/// A frame ended. Its number, when it is time to look for old ones.
pub(super) fn frame() -> Option<u32> {
    let now = NOW.fetch_add(1, Relaxed) + 1;
    now.is_multiple_of(EVERY).then_some(now)
}

/// The frame's number, when it is time to look whether the card is full, and it is.
pub(super) fn full() -> Option<u32> {
    let now = NOW.load(Relaxed);
    let later = || soon().then(|| super::handles::files().map_or(0, |files| files.kept_for_later()));
    (now.is_multiple_of(LOOK) && is_full(super::card::memory_to_fill(), super::card::is_inside(), later())).then_some(now)
}

/// (Never so `inside` a processor: beside the card is the same memory there, so going there frees nothing.) With [`soon`] it is so as well from where the
/// budget for the engine's textures gives way ([`super::card_memory_left`]), so that there is room before Windows has to choose what goes. `later`: what
/// textures have then that only stay for later; they make room by themselves.
fn is_full(memory: Option<[u64; 2]>, inside: bool, later: Option<u64>) -> bool {
    let near = |used: u64, room: u64| later.is_some_and(|later| super::limit::left([used.saturating_sub(later), room]) < 0);
    !inside && memory.is_some_and(|[used, room]| used + LEFT > room || near(used, room))
}

/// Whether what is over with goes beside the card before that is full ([`full`]): with `FRUKI_MOTOR_OLD_PICTURES_SOON=1`, or as [`SOON`] has it.
pub(super) fn soon() -> bool {
    static ASKED: OnceLock<bool> = OnceLock::new();
    *ASKED.get_or_init(|| goes(std::env::var("FRUKI_MOTOR_OLD_PICTURES_SOON").ok().as_deref(), SOON && super::card::is_small()))
}

/// Whether what Windows can promise them may be what its page files may grow by, too ([`super::limit::ordinary_has_for_idle`]): with
/// `FRUKI_MOTOR_OLD_PICTURES_GROWTH=1`, or as [`BY_GROWTH`] has it.
pub(super) fn by_growth() -> bool {
    static ASKED: OnceLock<bool> = OnceLock::new();
    *ASKED.get_or_init(|| goes(std::env::var("FRUKI_MOTOR_OLD_PICTURES_GROWTH").ok().as_deref(), BY_GROWTH))
}

/// As a variable has it (`0` or `1`), else as is `usual`.
fn goes(said: Option<&str>, usual: bool) -> bool {
    match said.map(str::trim) {
        Some("0") => false,
        Some("1") => true,
        _ => usual,
    }
}

/// Whether the card has room for so many bytes more and is not full with them.
pub(super) fn has_room(bytes: u64) -> bool {
    #[cfg(test)]
    if let Some(said) = TEST_ROOM.get() {
        return said;
    }
    super::card::memory_to_fill().is_some_and(|[used, room]| used + LEFT + bytes <= room)
}

#[cfg(test)]
thread_local! {
    /// Whether the card has room, for a test.
    pub(super) static TEST_ROOM: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

/// A size as the one it is counted with: the second set of pictures is rounded up to 32, 3840x2176 beside a frame of 3840x2160.
fn rounded(size: [u64; 2]) -> [u64; 2] {
    size.map(|n| n.next_multiple_of(32))
}

/// When something was last done with a texture.
pub(super) struct Used {
    last: AtomicU32,
    /// It counts least.
    least: AtomicBool,
}

impl Used {
    pub(super) fn now() -> Used {
        Used { last: AtomicU32::new(NOW.load(Relaxed)), least: AtomicBool::new(false) }
    }

    /// The same for one that takes its place, beside the card or on it again. (Beside it, it counts least until something is done with it.)
    pub(super) fn of_another(last: u32, beside: bool) -> Used {
        Used { last: AtomicU32::new(last), least: AtomicBool::new(beside) }
    }

    /// Something is written into it, or copied out of it. `true`: it counted least until now.
    #[inline]
    pub(super) fn again(&self) -> bool {
        let now = NOW.load(Relaxed);
        if self.last.load(Relaxed) != now {
            self.last.store(now, Relaxed);
        }
        self.least.load(Relaxed) && self.least.swap(false, Relaxed)
    }

    pub(super) fn last(&self) -> u32 {
        self.last.load(Relaxed)
    }

    pub(super) fn is_least(&self) -> bool {
        self.least.load(Relaxed)
    }

    /// It counts least from here on. `false`: it does so already.
    pub(super) fn goes_first(&self) -> bool {
        !self.least.swap(true, Relaxed)
    }

    #[cfg(test)]
    pub(super) fn was(&self, frame: u32) {
        self.last.store(frame, Relaxed);
    }
}

pub(super) fn is_old(last: u32, now: u32) -> bool {
    now.saturating_sub(last) >= OLD
}

/// A texture: where the engine has it in its memory (0: nobody knows), how much it takes there, its size, and when it was last written.
#[derive(Clone, Copy, Debug)]
pub(super) struct Lies {
    pub(super) at: u64,
    pub(super) bytes: u64,
    pub(super) size: [u64; 2],
    pub(super) last: u32,
}

/// Which of these are no part of the picture any more:
///
/// * nobody wrote it for [`OLD`], and another was written since in the same memory of the engine's, so on the console nothing of it is left;
/// * nobody wrote it for [`OLD_PICTURE`], it is as large as the pictures a frame is made of ([`rounded`]), and is none of them. (One that is still shown, behind a
///   menu, is read once a frame.)
/// * nobody wrote it for [`OLD`], and it is larger than the largest of those: the map, the phone's camera or a photograph was drawn into it at a size
///   of its own, and it stayed for the rest of the session (190 MiB of 3840x2160 beside a frame of 1920x1080 on a card with 6 GB).
///
/// All others may be read without being written: maps of shadows and of the world are.
pub(super) fn over_with(all: &[Lies], now: u32) -> Vec<bool> {
    let mut sizes: Vec<([u64; 2], usize)> = Vec::new();
    for l in all.iter().filter(|l| l.size[0] >= WIDE && l.size[0] != l.size[1] && now.saturating_sub(l.last) < LATELY) {
        match sizes.iter_mut().find(|(size, _)| *size == rounded(l.size)) {
            Some((_, n)) => *n += 1,
            None => sizes.push((rounded(l.size), 1)),
        }
    }
    let picture = |l: &Lies| l.size[0] != l.size[1] && sizes.iter().any(|&(size, n)| size == rounded(l.size) && n >= PICTURES);
    let largest = sizes.iter().filter(|(_, n)| *n >= PICTURES).map(|(size, _)| *size).max_by_key(|[w, h]| w * h);
    let beyond = |l: &Lies| l.size[0] != l.size[1] && largest.is_some_and(|[w, h]| l.size[0] > w && l.size[1] > h);
    let over = |l: &Lies| l.at != 0 && all.iter().any(|o| o.last > l.last && o.at != 0 && o.at < l.at.saturating_add(l.bytes) && l.at < o.at.saturating_add(o.bytes));
    all.iter().map(|l| (now.saturating_sub(l.last) >= OLD_PICTURE && picture(l)) || (is_old(l.last, now) && (over(l) || beyond(l)))).collect()
}

/// Of those that are over with, which ones lie under others that were written since with all their bytes: nothing at all of them is left on the
/// console, so their memory can go ([`super::textures::Textures::frame`]).
pub(super) fn written_over(all: &[Lies], now: u32) -> Vec<bool> {
    let whole = |l: &Lies| {
        let end = l.at.saturating_add(l.bytes);
        let mut over: Vec<[u64; 2]> = all.iter().filter(|o| o.last > l.last && o.at != 0 && o.at < end).map(|o| [o.at, o.at.saturating_add(o.bytes)]).collect();
        over.sort_unstable();
        let to = over.iter().fold(l.at, |to, o| if o[0] <= to { to.max(o[1]) } else { to });
        l.at != 0 && l.bytes != 0 && to >= end
    };
    all.iter().map(|l| is_old(l.last, now) && whole(l)).collect()
}

/// What comes before all the rest when the card has not enough (`FRUKI_MOTOR_KEEP_ON_CARD`).
#[derive(Clone, Copy, Debug, PartialEq)]
enum Keeps {
    Nothing,
    /// Pictures of up to 16 MiB that the card writes.
    Small,
    /// Those of up to 64 MiB, and the memory of the engine's buffers: what is drawn lies there.
    More,
}

/// What a `small` card does ([`super::card::is_small`]) where the variable says nothing: on trial, not measured.
const USUAL: Keeps = Keeps::Nothing;

/// As the variable has it (`0`, `1` or `2`), on any card, else as [`USUAL`] on small ones.
fn keeps(said: Option<&str>, small: bool) -> Keeps {
    match said.map(str::trim) {
        Some("0") => Keeps::Nothing,
        Some("1") => Keeps::Small,
        Some("2") => Keeps::More,
        _ if small => USUAL,
        _ => Keeps::Nothing,
    }
}

fn asked() -> Keeps {
    static ASKED: OnceLock<Keeps> = OnceLock::new();
    *ASKED.get_or_init(|| keeps(std::env::var("FRUKI_MOTOR_KEEP_ON_CARD").ok().as_deref(), super::card::is_small()))
}

/// Whether the twins of depth that shaders never wrote ([`super::textures`]) are among the first to go: on small cards, which have no room for what nobody
/// uses, but not with `FRUKI_MOTOR_TWINS_FIRST_OUT=0`. (117 to 127 of them were never written in two sessions on a card with 6 GB that was 600 MiB over what
/// Windows gives. One that Windows put away before its first write stays away after it.)
pub(super) fn unwritten_go_first() -> bool {
    static ASKED: OnceLock<bool> = OnceLock::new();
    #[cfg(test)]
    return TEST_UNWRITTEN.get();
    #[cfg(not(test))]
    *ASKED.get_or_init(|| twins_first(std::env::var("FRUKI_MOTOR_TWINS_FIRST_OUT").ok().as_deref(), super::card::is_small()))
}

fn twins_first(said: Option<&str>, small: bool) -> bool {
    small && said.is_none_or(|said| said.trim() != "0")
}

/// The log hears once, when the renderer starts, what goes first and last on a full card in this run.
pub(super) fn tell() {
    tracing::info!(
        "PC renderer: when the card is full ({}): kept before all the rest: {:?} (FRUKI_MOTOR_KEEP_ON_CARD); put away before the rest: the files' textures: \
         {} (FRUKI_MOTOR_FILES_FIRST_OUT), the depth ones for shaders to write that none wrote: {} (FRUKI_MOTOR_TWINS_FIRST_OUT); pictures that are over \
         with go to the PC's memory before the card is full: {} (FRUKI_MOTOR_OLD_PICTURES_SOON), and on what the page files may grow by: {} \
         (FRUKI_MOTOR_OLD_PICTURES_GROWTH)",
        if super::card::is_small() { "it has less than 12 GB" } else { "it has 12 GB or more, or the PC's memory" },
        asked(),
        super::files_card::go_first(),
        unwritten_go_first(),
        soon(),
        by_growth()
    );
}

/// Whether a texture of so many bytes with these flags comes before all the rest: the card writes it, and it is not large. Windows ranks what is drawn
/// into by its size, so the small ones are the first of them to go, and reading them over the bus costs as much.
pub(super) fn goes_last(bytes: u64, flags: u32) -> bool {
    comes_first(asked(), bytes, flags)
}

/// Whether the memory of the engine's buffers comes before all the rest, too.
pub(super) fn buffers_go_last() -> bool {
    asked() == Keeps::More
}

fn comes_first(keeps: Keeps, bytes: u64, flags: u32) -> bool {
    const WRITTEN: i32 = D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET.0 | D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL.0 | D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS.0;
    let most = match keeps {
        Keeps::Nothing => return false,
        Keeps::Small => 16 << 20,
        Keeps::More => 64 << 20,
    };
    flags & WRITTEN as u32 != 0 && bytes <= most
}

/// These count most.
pub(super) fn count_most(these: &[&ID3D12Resource]) {
    rank(these, D3D12_RESIDENCY_PRIORITY_MAXIMUM);
}

/// One of those that may go beside the card: its bytes, when it was last written, and how often it came back from there.
#[derive(Clone, Copy, Debug)]
pub(super) struct Idle {
    pub(super) bytes: u64,
    pub(super) last: u32,
    pub(super) back: u32,
}

/// Which of these go beside the card now: those nobody wrote for [`OLD`], the largest first. One that came back stays twice as long each time.
pub(super) fn go_beside(all: &[Idle], now: u32) -> Vec<usize> {
    let mut old: Vec<usize> = (0..all.len()).filter(|&i| now.saturating_sub(all[i].last) >= OLD << all[i].back.min(8)).collect();
    old.sort_by_key(|&i| std::cmp::Reverse(all[i].bytes));
    let mut bytes = 0;
    old.retain(|&i| {
        let goes = bytes == 0 || bytes + all[i].bytes <= AT_A_TIME;
        bytes += if goes { all[i].bytes } else { 0 };
        goes
    });
    old.truncate(FEW);
    old
}

/// These count least when the card has not enough for everybody, or as much as others that are drawn into.
pub(super) fn count(these: &[&ID3D12Resource], least: bool) {
    rank(these, if least { D3D12_RESIDENCY_PRIORITY_MINIMUM } else { D3D12_RESIDENCY_PRIORITY_HIGH });
}

/// These count as Windows has it by itself for what is drawn into and takes so many `bytes`: the larger, the more (one for every 10 MB).
pub(super) fn count_by_size(these: &[&ID3D12Resource], bytes: u64) {
    rank(these, D3D12_RESIDENCY_PRIORITY(D3D12_RESIDENCY_PRIORITY_HIGH.0 + (bytes / 10_000_000).min(0xffff) as i32));
}

#[cfg(test)]
thread_local! {
    /// Twins nobody wrote go first, for a test.
    pub(super) static TEST_UNWRITTEN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// What was ranked on this thread, by its address, and how.
    pub(super) static TEST_RANKED: std::cell::RefCell<Vec<(usize, i32)>> = const { std::cell::RefCell::new(Vec::new()) };
}

fn rank(these: &[&ID3D12Resource], how: D3D12_RESIDENCY_PRIORITY) {
    #[cfg(test)]
    TEST_RANKED.with_borrow_mut(|all| all.extend(these.iter().map(|r| (r.as_raw() as usize, how.0))));
    let Some(one) = these.first() else { return };
    let how = vec![how; these.len()];
    let all: Vec<Option<ID3D12Pageable>> = these.iter().map(|r| r.cast().ok()).collect();
    let mut device: Option<ID3D12Device1> = None;
    // SAFETY: live textures with memory of their own; both lists live for the call. (If it fails they count as they did.)
    unsafe {
        if one.GetDevice(&mut device).is_ok()
            && let Some(device) = device
        {
            let _ = device.SetResidencyPriority(all.len() as u32, all.as_ptr(), how.as_ptr());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW_IS: u32 = 10 * OLD;

    fn lies(at: u64, size: [u64; 2], ago: u32) -> Lies {
        Lies { at, bytes: size[0] * size[1] * 4, size, last: NOW_IS - ago }
    }

    #[test]
    fn pictures_the_card_writes_come_first_on_trial() {
        for (small, usual) in [(true, USUAL), (false, Keeps::Nothing)] {
            let of = [None, Some("0"), Some(" 1 "), Some("2"), Some("3")].map(|said| keeps(said, small));
            assert_eq!(of, [usual, Keeps::Nothing, Keeps::Small, Keeps::More, usual]);
        }
        const MIB: u64 = 1 << 20;
        let [target, depth, unordered] = [1, 2, 4];
        for flags in [target, depth, unordered, target | unordered] {
            let first = |keeps| [MIB / 16, 16 * MIB, 17 * MIB, 64 * MIB, 65 * MIB].map(|bytes| comes_first(keeps, bytes, flags));
            assert_eq!(first(Keeps::Nothing), [false; 5]);
            assert_eq!(first(Keeps::Small), [true, true, false, false, false]);
            assert_eq!(first(Keeps::More), [true, true, true, true, false]);
        }
        // What is only read (8: no shader reads it).
        assert!(!comes_first(Keeps::More, MIB, 0) && !comes_first(Keeps::More, MIB, 8));
    }

    #[test]
    fn twins_nobody_wrote_go_first_on_small_cards() {
        let said = [None, Some(""), Some("0"), Some(" 1 ")];
        assert_eq!(said.map(|said| twins_first(said, true)), [true, true, false, true]);
        assert_eq!(said.map(|said| twins_first(said, false)), [false; 4]);
    }

    #[test]
    fn a_card_is_full_with_little_left_and_never_inside_a_processor() {
        let of = |inside| [None, Some([0, LEFT]), Some([1, LEFT]), Some([9 * LEFT, LEFT])].map(|memory| is_full(memory, inside, None));
        assert_eq!((of(false), of(true)), ([false, false, true, true], [false; 4]));
    }

    /// With the switch it is full from a tenth on, or half a gigabyte, where the engine's textures give way; those that only stay for later do not count.
    #[test]
    fn over_with_goes_sooner_only_when_asked() {
        for usual in [false, true] {
            assert_eq!([None, Some(""), Some("0"), Some(" 1 "), Some("2")].map(|said| goes(said, usual)), [usual, usual, false, true, usual]);
        }
        const MIB: u64 = 1 << 20;
        for (room, line) in [(10_000 * MIB, 9_000 * MIB), (4096 * MIB, 3584 * MIB)] {
            let of = |inside, later| [line, line + 1, room - LEFT, room - LEFT + 1].map(|used| is_full(Some([used, room]), inside, later));
            assert_eq!([of(false, None), of(false, Some(0)), of(true, Some(0))], [[false, false, false, true], [false, true, true, true], [false; 4]]);
            // (And never later than without the switch, however much of it is kept.)
            assert_eq!([of(false, Some(1)), of(false, Some(room))], [[false, false, true, true], [false, false, false, true]]);
        }
        assert!(!is_full(None, false, Some(0)));
    }

    #[test]
    fn what_another_was_written_over_is_over_with() {
        let map = [1024, 1024];
        let all = [
            lies(0x1000_0000, map, OLD),
            // Written later, into the end of it.
            lies(0x1000_0000 + (4 << 20) - 0x1000, map, 5),
            // Behind both: nobody wrote there since.
            lies(0x1100_0000, map, 5 * OLD),
            // Written over by one that is old by now as well: that one is the last there and may be read.
            lies(0x1200_0000, map, 3 * OLD),
            lies(0x1200_0000, map, 2 * OLD),
            // Not old enough, and one whose place nobody knows.
            lies(0x1000_0000, map, OLD - 1),
            lies(0, map, 5 * OLD),
        ];
        assert_eq!(over_with(&all, NOW_IS), [true, false, false, true, false, false, false]);
    }

    #[test]
    fn only_what_lies_wholly_under_others_may_go() {
        let (map, half) = ([1024, 1024], [1024, 512]);
        let two = 2 << 20;
        let all = [
            lies(0x1000_0000, map, OLD),
            // Two halves written later cover it.
            lies(0x1000_0000, half, 5),
            lies(0x1000_0000 + two, half, 7),
            // Only its end is written over.
            lies(0x1100_0000, map, OLD),
            lies(0x1100_0000 + two, half, 5),
            // The later one is larger; the last one there stays; not old enough; nobody knows where.
            lies(0x1200_0000, half, 3 * OLD),
            lies(0x1200_0000 - two, [1024, 2048], 2 * OLD),
            lies(0x1000_0000, half, OLD - 1),
            lies(0, map, 5 * OLD),
        ];
        assert_eq!(written_over(&all, NOW_IS), [true, false, false, false, false, true, false, false, false]);
    }

    #[test]
    fn an_old_picture_as_large_as_the_frames_is_over_with() {
        let (frame, other, map) = ([2560, 1440], [1920, 1080], [2048, 2048]);
        let mut all: Vec<Lies> = (0..PICTURES as u64).flat_map(|i| [lies(0, frame, 1), lies(0, map, 1), lies(0x10_0000 * i, [64, 32], 1)]).collect();
        // (Of the other size too few are written for it to be one of the frame's.)
        all.extend((1..PICTURES).map(|_| lies(0, other, 1)));
        let n = all.len();
        all.extend([lies(0, frame, OLD_PICTURE), lies(0, frame, OLD_PICTURE - 1), lies(0, map, 9 * OLD), lies(0, other, 9 * OLD), lies(0, [64, 32], 9 * OLD)]);
        let found = over_with(&all, NOW_IS);
        assert!(!found[..n].contains(&true));
        assert_eq!(found[n..], [true, false, false, false, false]);
    }

    #[test]
    fn an_old_picture_larger_than_the_frames_is_over_with() {
        let (frame, large) = ([1920, 1080], [3840, 2160]);
        let mut all = vec![lies(0, frame, 1); PICTURES];
        // (The last: as wide, but not as high: a strip may be read without being written.)
        all.extend([lies(0, large, OLD), lies(0, large, OLD - 1), lies(0, [4224, 4224], 9 * OLD), lies(0, [4096, 256], 9 * OLD)]);
        assert_eq!(over_with(&all, NOW_IS)[PICTURES..], [true, false, false, false]);
        // While no frame is drawn (a menu, a loading screen), nobody knows how large its pictures are.
        assert_eq!(over_with(&all[PICTURES..], NOW_IS), [false; 4]);
    }

    #[test]
    fn the_second_set_is_a_little_larger_than_the_frame() {
        for (frame, set, other) in [([3840, 2160], [3840, 2176], [3840, 2208]), ([1920, 1080], [1920, 1088], [1920, 1024]), ([2560, 1440], [2560, 1440], [2560, 1472])] {
            let mut all = vec![lies(0, frame, 1); PICTURES];
            all.extend([lies(0, set, OLD_PICTURE), lies(0, set, 1), lies(0, other, OLD_PICTURE)]);
            assert_eq!(over_with(&all, NOW_IS)[PICTURES..], [true, false, false], "{frame:?}");
        }
    }

    /// The card is full: the largest nobody wrote for long go beside it, no more at a time than a frame has room for, and one that came back stays longer.
    #[test]
    fn the_largest_old_ones_go_beside_the_card_a_few_at_a_time() {
        const MIB: u64 = 1 << 20;
        let idle = |mib: u64, ago: u32, back: u32| Idle { bytes: mib * MIB, last: NOW_IS - ago, back };
        let all = [idle(8, OLD, 0), idle(60, OLD - 1, 0), idle(16, 2 * OLD, 0), idle(12, OLD, 0), idle(20, OLD, 1), idle(1, 9 * OLD, 0)];
        assert_eq!(go_beside(&all, NOW_IS), [2, 3, 5], "32 MiB at a time, and what is written or came back lately stays");
        assert_eq!(go_beside(&[idle(20, 2 * OLD, 1), idle(20, 2 * OLD, 2), idle(20, 4 * OLD, 2)], NOW_IS), [0]);
        assert_eq!(go_beside(&[idle(127, OLD, 0), idle(1, OLD, 0)], NOW_IS), [0], "one goes however large it is");
        assert_eq!(go_beside(&[idle(1, OLD, 0); 40], NOW_IS).len(), 16);
        assert!(go_beside(&all[1..2], NOW_IS).is_empty());
    }

    #[test]
    fn it_counts_as_before_once_something_is_done_with_it() {
        let used = Used::now();
        assert!(!used.again() && !used.is_least());
        assert!(used.goes_first() && !used.goes_first() && used.is_least());
        assert!(used.again() && !used.again() && !used.is_least());
    }
}
