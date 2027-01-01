//! Pipelines the driver's compiler crashes on (`docs/PC_RENDER.md`, "Pipelines before play").
//!
//! Such a crash ends the process that compiles, not one pipeline. So that process says in the memory it shares with whoever started it what each of its
//! threads has in hand ([`InHand`]): that memory is still there when the process is not, and costs no write to a disk. Started again, it first makes what
//! was in hand then, one at a time. What it crashes on alone, too, goes on a list on disk ([`Broken`]) and is not compiled any more.
//!
//! In play it is the game that ends so. What it has in hand is in a file's memory ([`InPlay`]), and the next start has that made alone in such a process.
//!
//! The names on the list are those of [`super::compiled`]: another description or another code of a program is another pipeline. And the list is for one
//! card, driver and build of Direct3D, as what is kept is; with another one it begins anew.
use std::collections::HashMap;
use std::fmt::Display;
use std::fs::{File, OpenOptions};
use std::ops::Deref;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering::{Acquire, Relaxed, Release};
use std::sync::atomic::{AtomicU8, AtomicU32, AtomicU64};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::Memory::{
    CreateFileMappingW, FILE_MAP_READ, FILE_MAP_WRITE, MEMORY_MAPPED_VIEW_ADDRESS, MapViewOfFile, PAGE_READWRITE, UnmapViewOfFile,
};

use super::compiled::{HEAD, Name, SHARE_READ};
use crate::system::Patience;

/// The list, in the folder of what is kept. (`apps/fruki`'s `native/prepare.rs` reads it, too.)
pub(super) const FILE: &str = "broken.txt";
const TITLE: &str = "pipelines this driver's compiler crashes on, for ";
/// So many of the list the log names one by one.
const TOLD: usize = 40;

// ---- The list ----------------------------------------------------------------------------------------------------------------------------

/// See the module.
pub(crate) struct Broken {
    path: PathBuf,
    /// The first line: for which card and driver the list is.
    title: String,
    /// By name, with the programs, for people.
    all: Mutex<HashMap<Name, String>>,
    /// What the driver compiles now, the one it began with first in front.
    now: Mutex<Vec<(Name, String, Instant)>>,
    /// The same for the next start ([`Self::in_play`]).
    play: Option<InPlay>,
}

/// The driver compiles a pipeline for as long as this is there. (Last its place in [`InPlay`].)
pub(super) struct Compiling<'a>(&'a Broken, Name, Option<usize>);

impl Drop for Compiling<'_> {
    fn drop(&mut self) {
        if let Some((play, at)) = self.0.play.as_ref().zip(self.2) {
            play.hand.ends(at);
        }
        let mut now = self.0.now();
        if let Some(at) = now.iter().position(|one| one.0 == self.1) {
            now.remove(at);
        }
    }
}

impl Broken {
    /// The list of a folder, for the card and driver `head` names ([`super::compiled::card`]). One that is for another is deleted.
    pub(super) fn open(folder: &Path, head: &[u8; HEAD]) -> Broken {
        let title = format!("{TITLE}{}", head.iter().map(|byte| format!("{byte:02x}")).collect::<String>());
        let path = folder.join(FILE);
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        let mut lines = text.lines();
        let all = if lines.next() == Some(&title) {
            lines.filter_map(|line| line.split_once(' ')).filter_map(|(name, of)| Some((Name::from_str_radix(name, 16).ok()?, of.to_owned()))).collect()
        } else {
            let _ = std::fs::remove_file(&path);
            HashMap::new()
        };
        Broken { path, title, all: Mutex::new(all), now: Mutex::default(), play: None }
    }

    /// For play: the next start knows what the driver compiled when the game ended, if that was not in good order ([`left_in_play`]). Where the file cannot
    /// be had, it does not, and all else is the same.
    pub(super) fn in_play(mut self) -> Broken {
        match InPlay::open(&self.path.with_file_name(IN_PLAY)) {
            Ok(play) => {
                play.left();
                play.over.store(0, Release);
                self.play = Some(play);
            }
            Err(why) => tracing::warn!(why, "PC renderer: should the driver's compiler crash in play, the next start will not know on what"),
        }
        self
    }

    /// The game ends because somebody wants it to: what is in hand now is not to blame.
    pub(super) fn ended_in_good_order(&self) {
        if let Some(play) = &self.play {
            play.over.store(1, Release);
        }
    }

    fn all(&self) -> MutexGuard<'_, HashMap<Name, String>> {
        self.all.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn now(&self) -> MutexGuard<'_, Vec<(Name, String, Instant)>> {
        self.now.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// `again`: something is kept of it already, but the driver did not take that, or it is damaged.
    pub(super) fn compiling(&self, name: Name, of: &dyn Display, again: bool) -> Compiling<'_> {
        self.now().push((name, of.to_string(), Instant::now()));
        let at = self.play.as_ref().and_then(|play| {
            let at = play.hand.begins(name, of)?;
            if again {
                play.hand.0[at].state.store(AGAIN, Release);
            }
            Some(at)
        });
        Compiling(self, name, at)
    }

    /// What the driver has been at for the longest time, and how long.
    pub(super) fn longest(&self) -> Option<(Name, String, Duration)> {
        self.now().first().map(|(name, of, since)| (*name, of.clone(), since.elapsed()))
    }

    pub(super) fn has(&self, name: Name) -> bool {
        self.all().contains_key(&name)
    }

    /// The pipeline is on the list from now on. (Written whole, beside the old one: there are few.) Whether the next start knows that, too.
    pub(super) fn add(&self, name: Name, of: &str) -> bool {
        let mut all = self.all();
        all.insert(name, of.to_owned());
        self.write(&all)
    }

    /// Takes those off the list again: nothing says any more that it was them.
    pub(super) fn forget(&self, names: &[Name]) {
        let mut all = self.all();
        all.retain(|name, _| !names.contains(name));
        self.write(&all);
    }

    fn write(&self, all: &HashMap<Name, String>) -> bool {
        let text = sorted(all).into_iter().fold(format!("{}\n", self.title), |text, line| text + &line + "\n");
        let beside = self.path.with_extension("new");
        let written = std::fs::write(&beside, text).and_then(|()| std::fs::rename(&beside, &self.path));
        if let Err(why) = &written {
            tracing::warn!("PC renderer: {}: {why}; the next start tries that pipeline again", self.path.display());
        }
        written.is_ok()
    }

    /// Names them in the log, if there are any.
    pub(super) fn say(&self) {
        let lines = sorted(&self.all());
        if lines.is_empty() {
            return;
        }
        tracing::warn!("PC renderer: {} pipelines this driver's compiler does not get through with are not compiled ({}); where the program has another form, that runs, and the others are left out:", lines.len(), self.path.display());
        lines.iter().take(TOLD).for_each(|line| tracing::warn!("PC renderer: not compiled: {line}"));
    }
}

fn sorted(all: &HashMap<Name, String>) -> Vec<String> {
    let mut lines: Vec<String> = all.iter().map(|(name, of)| format!("{name:032x} {of}")).collect();
    lines.sort_unstable();
    lines
}

// ---- What is in hand ---------------------------------------------------------------------------------------------------------------------

const SLOTS: usize = 128;
const NOTHING: u32 = 0;
/// A thread compiles it, beside others.
const AMONG: u32 = 1;
/// It was in hand when the process crashed: it has to be made alone.
const FRUKI: u32 = 2;
/// It is made now, and nothing else.
const ALONE: u32 = 3;
/// As [`AMONG`], in play: that something is kept of it does not say that the driver got through with it ([`Broken::compiling`]).
const AGAIN: u32 = 4;

#[repr(C)]
struct Slot {
    state: AtomicU32,
    len: AtomicU32,
    name: [AtomicU64; 2],
    text: [AtomicU8; 96],
}

impl Slot {
    fn name(&self) -> Name {
        let [low, high] = [0, 1].map(|i| Name::from(self.name[i].load(Relaxed)));
        high << 64 | low
    }

    fn text(&self) -> String {
        let bytes: Vec<u8> = self.text.iter().take(self.len.load(Relaxed) as usize).map(|b| b.load(Relaxed)).collect();
        String::from_utf8_lossy(&bytes).into_owned()
    }
}

/// The pipelines in hand, in shared memory. (Noughts at first: none.)
#[repr(C)]
pub(super) struct InHand([Slot; SLOTS]);

impl InHand {
    /// A thread begins with a pipeline, called `of`. Its place, for [`Self::ends`]; none is left where more threads are at it than there are places.
    pub(super) fn begins(&self, name: Name, of: &dyn Display) -> Option<usize> {
        // (Whoever crashes while it is only half written has not begun with it.)
        const WRITTEN: u32 = u32::MAX;
        let at = self.0.iter().position(|slot| slot.state.compare_exchange(NOTHING, WRITTEN, Acquire, Relaxed).is_ok())?;
        let slot = &self.0[at];
        [name as u64, (name >> 64) as u64].into_iter().zip(&slot.name).for_each(|(half, to)| to.store(half, Relaxed));
        let text = of.to_string();
        let len = text.bytes().zip(&slot.text).map(|(byte, to)| to.store(byte, Relaxed)).count();
        slot.len.store(len as u32, Relaxed);
        slot.state.store(AMONG, Release);
        Some(at)
    }

    /// A fruki is made now, alone.
    pub(super) fn alone(&self, at: usize) {
        self.0[at].state.store(ALONE, Release);
    }

    pub(super) fn ends(&self, at: usize) {
        self.0[at].state.store(NOTHING, Release);
    }

    /// For a process that begins: what the one before it had in hand when it crashed. First what it crashed on alone (`found` gets that before it is
    /// forgotten here), then the suspects, with their places.
    pub(super) fn left(&self, found: &mut dyn FnMut(Name, &str)) -> HashMap<Name, usize> {
        let mut suspects = HashMap::new();
        for (at, slot) in self.0.iter().enumerate() {
            match slot.state.load(Acquire) {
                NOTHING => {}
                ALONE => {
                    found(slot.name(), &slot.text());
                    self.ends(at);
                }
                AMONG | FRUKI | AGAIN => {
                    slot.state.store(FRUKI, Release);
                    if let Some(twice) = suspects.insert(slot.name(), at) {
                        self.ends(twice);
                    }
                }
                _ => self.ends(at),
            }
        }
        suspects
    }

    pub(super) fn called(&self, at: usize) -> String {
        self.0[at].text()
    }

    /// Whether anything is in hand, or still to be made alone.
    pub(super) fn any(&self) -> bool {
        self.0.iter().any(|slot| slot.state.load(Acquire) != NOTHING)
    }
}

// ---- What the game has in hand -----------------------------------------------------------------------------------------------------------

/// The file with it, in the folder of what is kept.
const IN_PLAY: &str = "in-hand.bin";

/// (Noughts at first.)
#[repr(C)]
struct Play {
    /// The game ended in good order.
    over: AtomicU32,
    hand: InHand,
}

/// The file as memory: what stands there outlives a process that the driver ends, and nobody waits for a disk.
struct InPlay {
    at: *const Play,
    /// (Another program at the same folder cannot have it meanwhile.)
    _file: File,
}
// SAFETY: a view of memory that is all atomics.
unsafe impl Send for InPlay {}
// SAFETY: as above.
unsafe impl Sync for InPlay {}

impl InPlay {
    fn open(path: &Path) -> Result<InPlay, String> {
        let said = |e: std::io::Error| format!("{}: {e}", path.display());
        let open = || OpenOptions::new().read(true).write(true).create(true).truncate(false).share_mode(SHARE_READ).open(path);
        let file = Patience::of(Duration::from_secs(1)).with(open).map_err(said)?;
        file.set_len(size_of::<Play>() as u64).map_err(said)?;
        // SAFETY: a mapping of the whole open file, which is as long as what is looked at. The view keeps the mapping by itself.
        let at = unsafe {
            let mapping = CreateFileMappingW(HANDLE(file.as_raw_handle()), None, PAGE_READWRITE, 0, 0, None).map_err(|e| format!("{}: {e}", path.display()))?;
            let view = MapViewOfFile(mapping, FILE_MAP_READ | FILE_MAP_WRITE, 0, 0, size_of::<Play>()).Value;
            let why = windows::core::Error::from_thread();
            let _ = CloseHandle(mapping);
            if view.is_null() {
                return Err(format!("{}: {why}", path.display()));
            }
            view
        };
        Ok(InPlay { at: at.cast(), _file: file })
    }

    /// What was in hand when the game ended, unless that was in good order, and whether something was kept of it already. It is said once: nothing stands
    /// there behind this.
    fn left(&self) -> Vec<(Name, String, bool)> {
        let again = self.hand.0.each_ref().map(|slot| slot.state.load(Acquire) == AGAIN);
        let places = self.hand.left(&mut |_, _| {});
        let to_blame = self.over.load(Acquire) == 0;
        let left = places.iter().filter(|_| to_blame).map(|(name, &at)| (*name, self.hand.called(at), again[at])).collect();
        places.values().for_each(|&at| self.hand.ends(at));
        left
    }
}

impl Deref for InPlay {
    type Target = Play;

    fn deref(&self) -> &Play {
        // SAFETY: a view as large as that, there as long as this; whatever its bytes are, they are one.
        unsafe { &*self.at }
    }
}

impl Drop for InPlay {
    fn drop(&mut self) {
        // SAFETY: the view made in `open`, once.
        let _ = unsafe { UnmapViewOfFile(MEMORY_MAPPED_VIEW_ADDRESS { Value: self.at.cast_mut().cast() }) };
    }
}

/// What the driver compiled when the game before this one crashed or was ended from outside, with the programs, for people, and whether something was kept of
/// it already ([`Broken::compiling`]). The next to ask hears of none: whatever comes of them, no start after this one waits for them again.
pub(super) fn left_in_play(folder: &Path) -> Vec<(Name, String, bool)> {
    let path = folder.join(IN_PLAY);
    if !path.is_file() {
        return Vec::new();
    }
    InPlay::open(&path).map(|play| play.left()).unwrap_or_else(|why| {
        tracing::warn!(why, "PC renderer: what the driver compiled when the game ended is not known");
        Vec::new()
    })
}

#[cfg(test)]
pub(super) mod tests {
    use windows::Win32::Graphics::Direct3D12::{ID3D12Device2, ID3D12Device5};
    use windows::core::Interface as _;

    use super::*;
    use crate::render::compiled::tests::folder;

    /// Programs' hashes with a comma between them: a process with this crashes when it makes a pipeline of one. Behind one with `?` it does so only as
    /// long as the file [`ONCE`] names is not there, which it makes. Of one with `!` it takes memory instead, until somebody ends it.
    pub(in crate::render) const CRASHES: &str = "FRUKI_TEST_CRASHES";
    pub(in crate::render) const ONCE: &str = "FRUKI_TEST_CRASHED";
    /// So many bytes it takes at a time, ten times a second for four seconds.
    pub(in crate::render) const TAKEN: usize = 256 << 20;

    /// Does as a driver whose compiler crashes on a pipeline called `of`.
    pub(in crate::render) fn crash_on_purpose(of: &dyn Display) {
        use windows::Win32::System::Diagnostics::Debug::{SEM_NOGPFAULTERRORBOX, SetErrorMode};
        let Ok(all) = std::env::var(CRASHES) else { return };
        let of = of.to_string();
        if all.split(',').any(|hash| hash.strip_suffix('!').is_some_and(|hash| of.contains(hash))) {
            // (Asked for and not touched.)
            let mut taken = Vec::new();
            for _ in 0..40 {
                taken.push(std::hint::black_box(Vec::<u8>::with_capacity(TAKEN)));
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            return;
        }
        let first = || std::fs::File::create_new(std::env::var(ONCE).expect("a file")).is_ok();
        let crashes = all.split(',').any(|hash| of.contains(hash.trim_end_matches('?')) && (!hash.ends_with('?') || first()));
        if crashes {
            // (So that the others have begun with something, too.)
            std::thread::sleep(std::time::Duration::from_millis(100));
            // SAFETY: none: this is to crash as a driver does. (Without Windows' own report of it.)
            unsafe {
                SetErrorMode(SEM_NOGPFAULTERRORBOX);
                std::ptr::without_provenance_mut::<u32>(8).write_volatile(1);
            }
        }
    }

    /// The same of a process that loses its card when it makes one of these (`?`: only as long as the file [`LOST`] names is not there, which it makes).
    pub(in crate::render) const LOSES: &str = "FRUKI_TEST_LOSES";
    pub(in crate::render) const LOST: &str = "FRUKI_TEST_LOST";

    /// Loses the card, for this process alone, when a pipeline called `of` is made.
    pub(in crate::render) fn lose_the_card_on_purpose(device: &ID3D12Device2, of: &dyn Display) {
        let Ok(all) = std::env::var(LOSES) else { return };
        let of = of.to_string();
        let first = || std::fs::File::create_new(std::env::var(LOST).expect("a file")).is_ok();
        if all.split(',').any(|hash| !hash.is_empty() && of.contains(hash.trim_end_matches('?')) && (!hash.ends_with('?') || first())) {
            // (So that the others have begun with something, too.)
            std::thread::sleep(std::time::Duration::from_millis(100));
            // SAFETY: Direct3D's own way to try this: the device of this process is gone, and nobody else's.
            unsafe { device.cast::<ID3D12Device5>().expect("a newer device").RemoveDevice() };
        }
    }

    #[test]
    fn what_the_driver_is_at_for_longest_is_known() {
        let at = folder("compiling");
        let list = Broken::open(&at, &[1; HEAD]);
        assert!(list.longest().is_none());
        let first = list.compiling(5, &"compute 5", false);
        std::thread::sleep(Duration::from_millis(20));
        let second = list.compiling(6, &"compute 6", false);
        let (name, of, since) = list.longest().unwrap();
        assert!((name, &*of) == (5, "compute 5") && since >= Duration::from_millis(20));
        drop(first);
        assert!(list.longest().is_some_and(|(name, _, since)| name == 6 && since < Duration::from_secs(5)));
        drop(second);
        assert!(list.longest().is_none());
        // Where nothing can be written, the next start would not know.
        assert!(!list.add(5, "compute 5"));
        let _ = std::fs::remove_dir_all(&at);
    }

    #[test]
    fn the_list_is_for_one_card_and_driver() {
        let at = folder("broken");
        std::fs::create_dir_all(&at).unwrap();
        let open = |driver| Broken::open(&at, &[driver; HEAD]);
        let list = open(1);
        assert!(!list.has(5) && !at.join(FILE).exists());
        list.add(5, "compute 0000000000000007");
        list.add(Name::MAX, "mesh 0000000000000001 with pixel 0000000000000002");
        assert!(list.has(5) && list.has(Name::MAX) && !list.has(6));
        list.add(6, "compute 0000000000000009");
        list.forget(&[6, 7]);
        let list = open(1);
        assert_eq!(sorted(&list.all()), [
            "00000000000000000000000000000005 compute 0000000000000007",
            "ffffffffffffffffffffffffffffffff mesh 0000000000000001 with pixel 0000000000000002",
        ]);
        // Another driver: everything is tried again, and the old list does not come back.
        assert!(!open(2).has(5) && !open(1).has(5));
        std::fs::write(at.join(FILE), "something else\n00000000000000000000000000000005 x\n").unwrap();
        assert!(!open(1).has(5));
        let _ = std::fs::remove_dir_all(&at);
    }

    #[test]
    fn the_next_start_knows_what_was_in_hand_when_the_game_crashed() {
        let at = folder("in-play");
        let open = || Broken::open(&at, &[1; HEAD]).in_play();
        // What crashes takes nothing down.
        let crashes_with = |name: Name, again| std::mem::forget(open().compiling(name, &format!("compute {name}"), again));
        // Where there is no folder it goes on without.
        let list = open();
        drop(list.compiling(5, &"compute 5", false));
        assert!(list.play.is_none() && left_in_play(&at).is_empty());
        std::fs::create_dir_all(&at).unwrap();
        assert!(left_in_play(&at).is_empty() && !at.join(IN_PLAY).exists());
        let list = open();
        let through = list.compiling(5, &"compute 5", true);
        std::mem::forget(list.compiling(Name::MAX - 5, &"compute 6", false));
        drop(through);
        // Another program at the same files neither writes there nor takes anything away.
        let other = open();
        drop(other.compiling(7, &"compute 7", false));
        assert!(other.play.is_none() && left_in_play(&at).is_empty());
        drop(list);
        assert_eq!(left_in_play(&at), [(Name::MAX - 5, "compute 6".to_owned(), false)]);
        assert!(left_in_play(&at).is_empty(), "it is said once");
        // Ended by the player while the driver was at something: nothing is to blame.
        let list = open();
        std::mem::forget(list.compiling(8, &"compute 8", true));
        list.ended_in_good_order();
        drop(list);
        assert!(left_in_play(&at).is_empty());
        // And the one after that crashes again; what nobody asked about does not come back later. Something was kept of the last one, which was of no use.
        crashes_with(9, false);
        crashes_with(10, true);
        assert_eq!(left_in_play(&at), [(10, "compute 10".to_owned(), true)]);
        // The next one has its place, and nothing of that.
        crashes_with(11, false);
        assert_eq!(left_in_play(&at), [(11, "compute 11".to_owned(), false)]);
        // Something else in the file is of no harm.
        std::fs::write(at.join(IN_PLAY), [0xff; 100]).unwrap();
        assert!(left_in_play(&at).is_empty());
        let _ = std::fs::remove_dir_all(&at);
    }

    #[test]
    fn what_was_in_hand_is_made_alone_and_what_crashes_then_is_found() {
        // SAFETY: atomics, for which noughts will do.
        let hand: Box<InHand> = unsafe { Box::new(std::mem::zeroed()) };
        let left = |found: &mut Vec<(Name, String)>| hand.left(&mut |name, of| found.push((name, of.to_owned())));
        let mut found = Vec::new();
        assert!(left(&mut found).is_empty());
        let big = Name::MAX - 5;
        let places = [(1, "one"), (big, "two"), (3, "three")].map(|(name, of)| hand.begins(name, &of).unwrap());
        hand.ends(places[0]);
        // It crashed with two in hand.
        let suspects = left(&mut found);
        assert_eq!((suspects.len(), suspects[&big], suspects[&3], hand.called(places[1])), (2, places[1], places[2], "two".into()));
        // The first goes well, the other crashes again.
        hand.alone(places[1]);
        hand.ends(places[1]);
        hand.alone(places[2]);
        assert!(found.is_empty() && left(&mut found).is_empty());
        assert_eq!(found, [(3, "three".to_owned())]);
        assert!(left(&mut found).is_empty() && found.len() == 1);
        // It crashes before it comes to a fruki: that stays one.
        hand.begins(9, &"x".repeat(200)).unwrap();
        assert_eq!((left(&mut found).len(), left(&mut found).len(), hand.called(0)), (1, 1, "x".repeat(96)));
        // More threads than places.
        (1..SLOTS).for_each(|n| assert!(hand.begins(n as Name, &"").is_some()));
        assert!(hand.begins(500, &"").is_none());
    }
}
