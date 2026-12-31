//! How many groups the dispatches ask for that may ask for more than Direct3D promises of one (65,535 an axis): only with `FRUKI_MOTOR_PC_RENDER_GROUPS=1`
//! (`docs/PC_RENDER.md`, "Too many groups"). The numbers of every such dispatch are read back, and nothing is changed by it: no program and no wait of ours
//! is added. One that asks for too many is a line in the log of its own, also when the card was lost with it.
//!
//! Which program to look at, and from which number on, is after Mandy (`git.gtahub.st/Mandy/Mandy`, commit `afa6250e3` by OreoFR, GPL-3.0-or-later);
//! written anew for this renderer.
use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{LazyLock, Mutex, MutexGuard};

use windows::Win32::Graphics::Direct3D12::*;

use super::crash;

/// What prepares the particles of a view, and the rays of reflections that are sorted before they are traced, which can come to more than a group for
/// every 32 pixels.
const NAMED: [u64; 8] = [
    0x186d_e577_8eb5_55c8, 0x0873_f80d_d84a_3c5c, 0x08e5_0a38_1bf0_a55d, 0x41d9_4341_5588_0e8a, 0x51ad_a146_938b_49a2, 0x697f_2629_f7dc_5be0,
    0x6d7f_e774_5ab9_c6d8, 0x8e5d_070d_8d47_93ea,
];
/// What Direct3D promises, an axis, and a number of all three together that the title hardly means.
const PART: u32 = 65_535;
const MOST: u64 = 1 << 20;
/// The card is through with a list so many frames later.
const LATER: u64 = 12;
/// So many dispatches have a line of their own. (The rest is counted.)
const LINES: u64 = 64;

static ON: LazyLock<AtomicBool> = LazyLock::new(|| AtomicBool::new(std::env::var("FRUKI_MOTOR_PC_RENDER_GROUPS").is_ok_and(|v| v.trim() == "1")));

/// Whether the dispatches of `program` are counted.
#[inline]
pub(super) fn counts(program: u64) -> bool {
    ON.load(Relaxed) && NAMED.contains(&program)
}

/// As if it had been asked for, or not.
#[cfg(test)]
pub(super) fn count(on: bool) {
    ON.store(on, Relaxed);
}

fn too_many(groups: [u32; 3]) -> bool {
    // (Three numbers of 32 bits can come to more than 64.)
    groups.iter().any(|&n| n > PART) || groups.iter().map(|&n| u128::from(n)).product::<u128>() > u128::from(MOST)
}

struct Asked {
    frame: u64,
    program: u64,
    place: u32,
}

/// Of one program, since the start.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Of {
    dispatches: u64,
    empty: u64,
    /// [`too_many`].
    over: u64,
    /// The one with the most groups on an axis, and its frame.
    most: [u32; 3],
    frame: u64,
    unread: u64,
}

impl Of {
    /// Whether it was too many.
    fn add(&mut self, frame: u64, groups: Option<[u32; 3]>) -> bool {
        self.dispatches += 1;
        let Some(groups) = groups else {
            self.unread += 1;
            return false;
        };
        self.empty += u64::from(groups.contains(&0));
        if groups.iter().max() > self.most.iter().max() {
            (self.most, self.frame) = (groups, frame);
        }
        let over = too_many(groups);
        self.over += u64::from(over);
        over
    }
}

static ASKED: Mutex<VecDeque<Asked>> = Mutex::new(VecDeque::new());
static ALL: Mutex<BTreeMap<u64, Of>> = Mutex::new(BTreeMap::new());

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn add(all: &mut BTreeMap<u64, Of>, frame: u64, program: u64, groups: Option<[u32; 3]>, whose: &str) {
    let of = all.entry(program).or_default();
    if of.add(frame, groups) && of.over <= LINES {
        tracing::warn!("PC renderer: {}", one(frame, program, groups.unwrap_or_default(), whose));
    }
}

fn one(frame: u64, program: u64, [x, y, z]: [u32; 3], whose: &str) -> String {
    format!("too many groups: {program:016x} asked for {x} x {y} x {z} in frame {frame}, by the {whose}'s numbers")
}

/// A dispatch of so many groups, by the processor's word.
pub(super) fn told(frame: u64, program: u64, groups: [u32; 3]) {
    add(&mut lock(&ALL), frame, program, Some(groups), "processor");
}

/// One is about to be recorded whose numbers the card reads at `offset` of `from`. (The copy stands in front of it, so that the numbers are known if
/// the card does not come out of it. What makes them readable for the dispatch does so for the copy: [`super::layouts`] waits for all, for any use.)
///
/// # Safety
/// `list` is being recorded, and `from` lives until it has run.
pub(super) unsafe fn asks(list: &ID3D12GraphicsCommandList7, frame: u64, program: u64, from: &ID3D12Resource, offset: u64) {
    // SAFETY: the caller's.
    if let Some(place) = unsafe { crash::note_groups(list, from, offset) } {
        lock(&ASKED).push_back(Asked { frame, program, place });
    }
}

/// A frame is over: what the card wrote for one long enough ago is read.
pub(super) fn frame(now: u64) {
    let due: Vec<Asked> = {
        let mut asked = lock(&ASKED);
        let n = asked.iter().take_while(|a| a.frame.saturating_add(LATER) <= now).count();
        asked.drain(..n).collect()
    };
    if due.is_empty() {
        return;
    }
    let mut all = lock(&ALL);
    for a in due {
        add(&mut all, a.frame, a.program, crash::noted_groups(a.place), "card");
    }
}

/// The card is gone: whatever it wrote until then is read now, and said.
pub(super) fn lost() {
    frame(u64::MAX);
    if let Some(line) = line() {
        tracing::warn!("PC renderer: {line}");
    }
}

fn says(all: &BTreeMap<u64, Of>) -> String {
    let of = |(program, o): (&u64, &Of)| {
        let [x, y, z] = o.most;
        let unread = if o.unread == 0 { String::new() } else { format!(", {} not read", o.unread) };
        format!("{program:016x} {} dispatches ({} of nothing), {} of too many, the most {x} x {y} x {z} in frame {}{unread}", o.dispatches, o.empty, o.over, o.frame)
    };
    format!("groups asked for since the start: {}", all.iter().map(of).collect::<Vec<_>>().join("; "))
}

pub(super) fn line() -> Option<String> {
    let all = lock(&ALL);
    (!all.is_empty()).then(|| says(&all))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn too_many_is_more_than_an_axis_has_or_than_a_title_means() {
        for few in [[0; 3], [PART, 1, 1], [1024, 1024, 1], [PART, 16, 1], [0, PART, PART]] {
            assert!(!too_many(few), "{few:?}");
        }
        for many in [[PART + 1, 1, 1], [0, 1, PART + 1], [1024, 1025, 1], [PART, 17, 1], [u32::MAX; 3]] {
            assert!(too_many(many), "{many:?}");
        }
    }

    #[test]
    fn the_most_on_an_axis_is_kept_and_what_is_too_many_is_counted() {
        let mut o = Of::default();
        let asked = [Some([100, 1, 1]), Some([0, 1, 1]), Some([PART, 1, 1]), Some([1, PART + 1, 1]), Some([1024, 1024, 2]), None];
        let over: Vec<bool> = asked.into_iter().zip(1..).map(|(groups, frame)| o.add(frame, groups)).collect();
        assert_eq!(over, [false, false, false, true, true, false]);
        assert_eq!(o, Of { dispatches: 6, empty: 1, over: 2, most: [1, PART + 1, 1], frame: 4, unread: 1 });
        assert_eq!(
            says(&BTreeMap::from([(NAMED[0], o)])),
            "groups asked for since the start: 186de5778eb555c8 6 dispatches (1 of nothing), 2 of too many, the most 1 x 65536 x 1 in frame 4, 1 not read"
        );
        assert_eq!(one(4, NAMED[0], [1, 65536, 1], "card"), "too many groups: 186de5778eb555c8 asked for 1 x 65536 x 1 in frame 4, by the card's numbers");
    }
}
