//! A card that reads what the processor wrote into its memory hundreds of times too slowly (`docs/PC_RENDER.md`, "Crawling").
//!
//! On a few PCs a frame takes the card a second or two where it should take twenty milliseconds, and all of that is in programs that read buffers.
//! One of them had half a frame a second, and 54 once what the processor writes went to the card by copies ([`super::carry`]). Why such a PC is so
//! is not known, and nothing it says of itself tells it apart. So it is seen by what the card takes: the next starts on that PC go by copies, and if
//! that does not help, none after them does. Another driver or Windows is tried anew.
//!
//! Such a PC is so from the first picture of the world on. A card that went well for minutes and then crawls is a full one (one did after 36 minutes,
//! with 7,540 of 7,766 MiB in use): copies are no help there, so nothing is written down. And NVIDIA's cards under Wine never go by copies for a note's
//! sake: the frames' data is ordinary memory then, which they read wrong in places, and both starts of one PC that did so lost the card.
//!
//! One look says little: a card of 8 GB that is given pictures of 3840x2160 for a try has such frames too, among others (112 ms each over all of two and a
//! half minutes). So the looks follow each other until several in a row say the same ([`Run::look`]), and what they say is not for ever: after some
//! starts by copies one goes without them again. If the card does well then, the note goes. Else the next try is four times as far away ([`Note`]), and
//! that is written down as soon as the world is there: who sees half a frame a second ends the game before anything is certain.
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

/// A frame that takes the card so many milliseconds is no slow card's. (One such PC had 3.5 to 4 frames a second, whatever the picture's size, and 30
/// with the same version an hour later.)
const CRAWLS: f64 = 180.0;
/// Nor does a card come to this one by its work alone, or hardly.
const STANDS: f64 = 1000.0;

/// After so long in the world without a crawl it is not the kind of PC that reads badly. (Between looks at which it did well: one comes every 3600 frames.)
const WELL: Duration = Duration::from_secs(600);

/// Looks in a row weigh so much together before anything is written down ([`weight`]).
const ENOUGH: u32 = 12;

/// So many starts go by copies before the first one without.
const STARTS: u32 = 5;

static FILE: OnceLock<PathBuf> = OnceLock::new();
/// What the note counts for: the card (the last one looked at is the one taken), its driver and Windows.
static PC: Mutex<String> = Mutex::new(String::new());
static RUN: Mutex<Run> = Mutex::new(Run::NEW);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What the note says.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Note {
    /// The card crawled without copies. So many starts are still to go by them, of so many; with none left it is tried without.
    Copies { left: u32, of: u32 },
    /// They were no better.
    NoUse,
    /// The card does well without: there is no note any more.
    Gone,
}

impl Note {
    const FIRST: Note = Note::Copies { left: STARTS, of: STARTS };

    /// It went by copies for `of` starts, was tried without, and is as it was.
    fn again(of: u32) -> Note {
        let of = of.saturating_mul(4);
        Note::Copies { left: of, of }
    }

    fn text(self, pc: &str) -> String {
        match self {
            Note::Copies { left, of } => format!("copies {left} of {of}: {pc}\n"),
            Note::NoUse => format!("no use: {pc}\n"),
            Note::Gone => String::new(),
        }
    }

    /// The note in `text`, if it is one for this PC as it is now.
    fn of(text: &str, pc: &str) -> Option<Note> {
        let (word, of) = text.trim_end().split_once(": ")?;
        match word {
            _ if of != pc => None,
            "no use" => Some(Note::NoUse),
            // (As the first ones were written, for ever.)
            "copies" => Some(Note::FIRST),
            _ => {
                let (left, of) = word.strip_prefix("copies ")?.split_once(" of ")?;
                Some(Note::Copies { left: left.parse().ok()?, of: of.parse().ok()? })
            }
        }
    }

    fn by_copies(self) -> bool {
        matches!(self, Note::Copies { left: 1.., .. })
    }
}

/// What this run is, and what was seen of it.
struct Run {
    /// It goes by copies for the note's sake.
    copies: bool,
    /// It goes without them for once, after so many starts by them.
    tries: Option<u32>,
    /// It writes the card's memory in place.
    in_place: bool,
    /// Nothing is written down: copies are not for this card, or the player decides himself.
    leaves: bool,
    /// It is counted as one of the starts by copies.
    counted: bool,
    /// For how long the card did well in the world, and when the last look was, if it did then.
    well: Duration,
    well_at: Option<Instant>,
    /// Of the looks in a row up to now at which it crawled.
    weight: u32,
}

impl Run {
    const NEW: Run = Run { copies: false, tries: None, in_place: false, leaves: false, counted: false, well: Duration::ZERO, well_at: None, weight: 0 };

    fn begins(note: Option<Note>, leaves: bool) -> Run {
        let tries = note.and_then(|note| if let Note::Copies { left: 0, of } = note { Some(of) } else { None });
        Run { copies: note.is_some_and(Note::by_copies), tries, leaves, ..Run::NEW }
    }

    fn chosen(&mut self, in_place: bool) {
        self.in_place = in_place;
        // (Else all goes by copies as it is.)
        self.tries = self.tries.filter(|_| in_place);
    }

    /// The world is there. What is to be written down for a run that ends before a look says more.
    fn plays(&self) -> Option<Note> {
        self.tries.map(Note::again)
    }

    /// The card took so many milliseconds for each of the frames that were looked at, and has so much of its memory in use, of so much; `at`: when, if the
    /// game is played; `note`: as it is now. What is to be written down, and whether the next look is to come soon.
    fn look(&mut self, ms: f64, memory: Option<[u64; 2]>, at: Option<Instant>, note: Option<Note>) -> (Option<Note>, bool) {
        if self.leaves {
            return (None, false);
        }
        let crawls = ms >= CRAWLS;
        let well = at.filter(|_| !crawls);
        if let (Some(before), Some(now)) = (std::mem::replace(&mut self.well_at, well), well) {
            self.well += now.saturating_duration_since(before);
        }
        // (A menu is drawn in no time on any card.)
        if crawls || at.is_some() {
            // By copies, a card that is slow because it is full says nothing against them.
            let counts = if self.copies { has_room(memory) } else { !memory.is_some_and(is_over) };
            self.weight = if crawls && counts { self.weight.saturating_add(weight(ms, memory)) } else { 0 };
        }
        // (A start that ends before its first look was none.)
        let first = self.copies && !std::mem::replace(&mut self.counted, true);
        let less = note.filter(|_| first).and_then(|note| match note {
            Note::Copies { left, of } => Some(Note::Copies { left: left.saturating_sub(1), of }),
            _ => None,
        });
        match self.crawled(note) {
            Some(note) if self.weight >= ENOUGH => {
                self.tries = None;
                (Some(note), false)
            }
            then => (less.or_else(|| self.tried(well.is_some()).filter(|then| Some(*then) != note)), then.is_some() && self.weight > 0),
        }
    }

    /// What is to be written down once it is certain that the card crawls.
    fn crawled(&self, note: Option<Note>) -> Option<Note> {
        match (self.tries, note) {
            _ if self.well >= WELL => None,
            (Some(of), _) => Some(Note::again(of)),
            (_, Some(Note::NoUse)) => None,
            _ if self.copies => Some(Note::NoUse),
            (_, None) if self.in_place => Some(Note::FIRST),
            _ => None,
        }
    }

    /// What a run without copies for once is to leave behind if it ends now. `well`: the card did well at this look.
    fn tried(&mut self, well: bool) -> Option<Note> {
        let of = self.tries?;
        match () {
            _ if self.well >= WELL => {
                self.tries = None;
                Some(Note::Gone)
            }
            // It is tried again at the next start.
            _ if well => Some(Note::Copies { left: 0, of }),
            _ if self.weight > 0 => Some(Note::again(of)),
            _ => None,
        }
    }
}

/// How much one look at a card that crawls says, of [`ENOUGH`]. A full one is slow for that too. (Looks are some 14 seconds apart then: a full card has to
/// crawl for nearly three minutes without one good look, one with room for half of that, and one that stands still twice or three times.)
fn weight(ms: f64, memory: Option<[u64; 2]>) -> u32 {
    match (ms >= STANDS, has_room(memory)) {
        (true, true) => 6,
        (true, false) => 4,
        (false, true) => 2,
        (false, false) => 1,
    }
}

/// A tenth of the card's memory is free.
fn has_room(memory: Option<[u64; 2]>) -> bool {
    memory.is_some_and(|[used, room]| used <= room - room / 10)
}

fn read(pc: &str) -> Option<Note> {
    Note::of(&std::fs::read_to_string(FILE.get()?).ok()?, pc)
}

/// Writes it down. Whether the next start knows.
fn write(file: &Path, note: Note, pc: &str) -> bool {
    let done = if note == Note::Gone { std::fs::remove_file(file) } else { std::fs::write(file, note.text(pc)) };
    done.inspect_err(|e| tracing::warn!("PC renderer: the next start does not know how this card does with what the processor writes: {e}")).is_ok()
}

/// The note lies beside the settings. Before the card is chosen.
pub(crate) fn beside(settings: &Path) {
    let _ = FILE.set(settings.with_file_name("card-by-copies.txt"));
}

/// Whether what the processor writes goes to this card by copies because it crawled without. (Who sets the variable decides himself.)
pub(super) fn before(card: &str, driver: &str, nvidia: bool) {
    let leaves = never(nvidia, crate::panels::on_wine()) || std::env::var_os("FRUKI_MOTOR_PC_RENDER_GPU_UPLOAD").is_some();
    let pc = format!("{card}, driver {driver}, Windows {}", crate::panels::windows_build().unwrap_or(0));
    let note = read(&pc).filter(|_| !leaves);
    *lock(&RUN) = Run::begins(note, leaves);
    *lock(&PC) = pc;
    let file = || FILE.get().map_or(String::new(), |f| f.display().to_string());
    match note {
        Some(Note::Copies { left: left @ 1.., .. }) => tracing::info!(
            "PC renderer: this card took far too long to read what the processor wrote into its memory, so that goes there by copies for {left} starts, this one with them, before it is tried without again ({}; FRUKI_MOTOR_PC_RENDER_GPU_UPLOAD=1: not)",
            file()
        ),
        Some(Note::Copies { .. }) => tracing::info!("PC renderer: this card took far too long to read what the processor wrote into its memory once: it is tried without copies again ({})", file()),
        _ => {}
    }
}

/// Whether copies would lose the card (see the module).
fn never(nvidia: bool, wine: bool) -> bool {
    nvidia && wine
}

pub(super) fn by_copies() -> bool {
    lock(&RUN).copies
}

pub(super) fn chosen(in_place: bool) {
    lock(&RUN).chosen(in_place);
}

/// The world is there for the first time.
pub(super) fn world_came() {
    let note = lock(&RUN).plays();
    if let (Some(note), Some(file)) = (note, FILE.get()) {
        write(file, note, &lock(&PC));
    }
}

/// Whether far more is on the card than it has room for: that makes for such frames too (14 of 10 GiB, at 3840x2160: one a second), and copies are no
/// help there.
fn is_over([used, room]: [u64; 2]) -> bool {
    used > room + room / 10
}

/// The card took so many milliseconds for each of the frames that were looked at. Whether the next look is to come soon.
pub(super) fn took(ms: f64) -> bool {
    let Some(file) = FILE.get() else { return false };
    let pc = lock(&PC).clone();
    let played = super::frames::world_drawn() && !crate::panels::open() && !fruki_input::paused();
    let (note, certain, soon) = {
        let mut run = lock(&RUN);
        let (note, soon) = run.look(ms, super::card::memory_used(), played.then(Instant::now), read(&pc));
        (note, run.weight >= ENOUGH, soon)
    };
    let Some(note) = note else { return soon };
    if !write(file, note, &pc) {
        return soon;
    }
    match note {
        Note::NoUse => tracing::warn!("PC renderer: the card crawls ({ms:.0} ms a frame) by copies too: the next start is without them again"),
        Note::Gone => tracing::info!("PC renderer: the card does well without copies by now, so the note that it needs them is gone"),
        // (One start by copies less is left, or how a try goes.)
        Note::Copies { .. } if !certain => {}
        Note::Copies { left, .. } => {
            tracing::warn!("PC renderer: the card crawls ({ms:.0} ms a frame): what the processor writes goes to it by copies in the next {left} starts");
            crate::panels::lasting_notice("Very slow graphics card", "It reads Fruki's data far too slowly. Restart the game: Fruki then works another way.");
        }
    }
    soon
}

#[cfg(test)]
mod tests {
    use super::*;

    const PC: &str = "A card: 16, driver 32.0.16.2147, Windows 29728";

    fn mib(used: u64, room: u64) -> Option<[u64; 2]> {
        Some([used << 20, room << 20])
    }

    fn in_place() -> Run {
        Run { in_place: true, ..Run::NEW }
    }

    /// Looks while the game is played, one a minute.
    fn minutes() -> impl Iterator<Item = Option<Instant>> {
        let from = Instant::now();
        (0..).map(move |n| Some(from + Duration::from_secs(60 * n)))
    }

    /// After so many looks alike something is written down, if ever; the looks before it ask for the next one.
    fn seen_after(run: &mut Run, ms: f64, memory: Option<[u64; 2]>, note: Option<Note>) -> Option<(usize, Note)> {
        (1..=40).zip(minutes()).find_map(|(n, at)| match run.look(ms, memory, at, note) {
            (Some(note), soon) => {
                assert!(!soon);
                Some((n, note))
            }
            (None, soon) => {
                assert_eq!(soon, run.weight > 0);
                None
            }
        })
    }

    /// One start with what the one before wrote, which comes to the world and ends after these looks, `ms` without copies and by them: whether it went by
    /// copies.
    fn start(text: &mut String, looks: usize, ms: [f64; 2], memory: Option<[u64; 2]>) -> bool {
        let mut run = Run::begins(Note::of(text, PC), false);
        let copies = run.copies;
        run.chosen(!copies);
        let write = |note: Option<Note>, text: &mut String| note.into_iter().for_each(|note| *text = note.text(PC));
        write(run.plays(), text);
        for at in minutes().take(looks) {
            let (note, _) = run.look(ms[usize::from(copies)], memory, at, Note::of(text, PC));
            write(note, text);
        }
        copies
    }

    /// So many of them, long ones. `crawls`: whether the card does, without copies and by them.
    fn starts(count: usize, text: &mut String, crawls: [bool; 2]) -> Vec<bool> {
        (0..count).map(|_| start(text, 20, crawls.map(|c| if c { 1906.0 } else { 18.5 }), mib(6293, 7065))).collect()
    }
    #[test]
    fn a_card_with_too_much_to_do_for_a_try_is_not_noted() {
        // 8 GB and pictures of 3840x2160 for two and a half minutes: 112 ms a frame over all, some looks far beyond, the memory at its budget.
        let looks = [210.0, 95.0, 240.0, 230.0, 190.0, 88.0, 205.0, 1100.0, 260.0, 104.0, 60.0];
        for memory in [mib(6900, 7065), mib(7200, 7065), mib(7760, 7065), None] {
            let mut run = in_place();
            assert!(looks.iter().zip(minutes()).all(|(&ms, at)| run.look(ms, memory, at, None).0.is_none()), "{memory:?}");
        }
        // Not for a look at any time either, however slow, nor for a minute and a half at the budget.
        let at = Some(Instant::now());
        assert_eq!(in_place().look(1906.0, mib(6293, 7065), at, None), (None, true));
        let mut run = in_place();
        assert!((0..11).all(|_| run.look(200.0, mib(7200, 7065), at, None) == (None, true)));
        assert_eq!(run.look(150.0, mib(7200, 7065), at, None), (None, false));
        assert_eq!(run.look(200.0, mib(7200, 7065), at, None), (None, true));
        // And far beyond its memory it is slow for that, for as long as that is so.
        assert_eq!(seen_after(&mut in_place(), 1000.0, mib(14091, 10312), None), None);
    }

    #[test]
    fn a_card_that_crawls_is_noted_in_its_first_run() {
        let after = |ms, memory| seen_after(&mut in_place(), ms, memory, None);
        assert_eq!(after(1906.0, mib(6293, 7065)), Some((2, Note::FIRST)));
        assert_eq!(after(1906.0, mib(7200, 7065)), Some((3, Note::FIRST)));
        assert_eq!(after(270.0, mib(6293, 7065)), Some((6, Note::FIRST)));
        assert_eq!(after(270.0, mib(7200, 7065)), Some((12, Note::FIRST)));
        // The menu's looks do not hide it (7 of 67 on one), however long it is open, before or in between.
        let mut run = in_place();
        assert!((0..70).all(|_| run.look(9.0, mib(3000, 7065), None, None) == (None, false)));
        assert_eq!(run.look(190.0, mib(6293, 7065), None, None), (None, true));
        assert_eq!(run.look(9.0, mib(6293, 7065), None, None), (None, true));
        assert_eq!(seen_after(&mut run, 190.0, mib(6293, 7065), None), Some((5, Note::FIRST)));
        // A slow card is none that crawls, and without Resizable BAR all goes by copies as it is.
        assert_eq!(after(120.0, mib(6293, 7065)), None);
        assert_eq!(Run { ..Run::NEW }.look(1906.0, mib(6293, 7065), None, None), (None, false));
    }

    #[test]
    fn a_card_that_went_well_for_minutes_is_not_one_that_reads_badly() {
        // Eighteen looks in 36 minutes, at 30 frames a second. (What counts is the time: ten minutes.)
        for (looks, seconds, well) in [(18, 120, true), (11, 60, true), (10, 60, false), (2, 300, false)] {
            let (mut run, from) = (in_place(), Instant::now());
            (0..looks).for_each(|n| assert_eq!(run.look(18.5, mib(7000, 7766), Some(from + Duration::from_secs(n * seconds)), None), (None, false)));
            let noted = (0..3).filter(|_| run.look(1906.0, mib(7540, 7766), None, None).0.is_some()).count();
            assert_eq!(noted, usize::from(!well), "{looks} looks");
        }
    }

    #[test]
    fn an_old_note_heals_where_the_card_does_well() {
        // (As it was written for good.)
        let mut text = format!("copies: {PC}\r\n");
        let by_copies = starts(60, &mut text, [false, false]);
        assert!(by_copies[..5].iter().all(|&c| c) && by_copies[5..].iter().all(|&c| !c), "{by_copies:?}");
        assert!(text.is_empty(), "the note goes: {text}");
        // Short starts heal too, though they do not say enough for that.
        let mut text = Note::FIRST.text(PC);
        let by_copies: Vec<bool> = (0..60).map(|_| start(&mut text, 1, [18.5; 2], mib(6293, 7065))).collect();
        assert!(by_copies[..5].iter().all(|&c| c) && by_copies[5..].iter().all(|&c| !c), "{by_copies:?}");
        assert_eq!(Note::of(&text, PC), Some(Note::Copies { left: 0, of: 5 }));
    }

    #[test]
    fn a_try_that_is_given_up_early_is_not_made_at_the_next_start_again() {
        // At half a frame a second, and a full card on top of that: the player ends the game before it is certain.
        for looks in [0, 1, 2] {
            let mut text = Note::Copies { left: 0, of: 5 }.text(PC);
            let by_copies: Vec<bool> = (0..22).map(|_| start(&mut text, looks, [1906.0, 18.5], mib(7200, 7065))).collect();
            assert!(!by_copies[0] && by_copies[1..21].iter().all(|&c| c), "{looks} looks: {by_copies:?}");
        }
        // Nor if one picture went well in between, and that one alone is not enough to try it no more.
        let mut run = Run::begins(Some(Note::Copies { left: 0, of: 5 }), false);
        run.chosen(true);
        let at = Some(Instant::now());
        let (back, open) = (Note::Copies { left: 20, of: 20 }, Note::Copies { left: 0, of: 5 });
        assert_eq!(run.plays(), Some(back));
        assert_eq!(run.look(9.0, mib(3000, 7065), None, Some(back)), (None, false));
        assert_eq!(run.look(18.5, mib(6293, 7065), at, Some(back)), (Some(open), false));
        assert_eq!(run.look(1906.0, mib(7200, 7065), at, Some(open)), (Some(back), true));
        // Where all goes by copies as it is, it is no try.
        let mut run = Run::begins(Some(open), false);
        run.chosen(false);
        assert_eq!((run.plays(), run.look(18.5, None, at, Some(open))), (None, (None, false)));
    }

    #[test]
    fn a_card_that_crawls_without_copies_goes_by_them_but_for_a_few_starts() {
        let mut text = String::new();
        let by_copies = starts(300, &mut text, [true, false]);
        let without: Vec<usize> = (0..300).filter(|&n| !by_copies[n]).collect();
        assert_eq!(without, [0, 6, 27, 108]);
    }

    #[test]
    fn copies_that_do_not_help_are_not_tried_again() {
        let mut text = String::new();
        let by_copies = starts(50, &mut text, [true, true]);
        assert_eq!((0..50).filter(|&n| by_copies[n]).collect::<Vec<_>>(), [1]);
        assert_eq!(Note::of(&text, PC), Some(Note::NoUse));
    }

    #[test]
    fn a_full_card_says_nothing_against_copies() {
        for memory in [mib(7200, 7065), mib(14091, 7065), None] {
            let mut text = Note::FIRST.text(PC);
            assert!(start(&mut text, 40, [1906.0; 2], memory));
            assert_eq!(Note::of(&text, PC), Some(Note::Copies { left: 4, of: 5 }), "{memory:?}");
        }
    }

    #[test]
    fn nvidias_cards_under_wine_never_go_by_copies_for_a_note() {
        assert!(never(true, true));
        assert!(!never(true, false) && !never(false, true) && !never(false, false));
        assert_eq!(seen_after(&mut Run { leaves: true, ..in_place() }, 1906.0, mib(6293, 7065), None), None);
    }

    #[test]
    fn a_card_that_is_over_full_is_slow_for_that() {
        let over = |used, room| mib(used, room).is_some_and(is_over);
        assert!(over(14091, 10312) && over(14485, 10342));
        assert!(!over(6293, 7065) && !over(7200, 7065) && !over(0, 0));
    }

    #[test]
    fn a_note_counts_for_the_pc_it_was_written_on_alone() {
        for note in [Note::FIRST, Note::Copies { left: 0, of: 20 }, Note::NoUse] {
            assert_eq!(Note::of(&note.text(PC).replace('\n', "\r\n"), PC), Some(note));
            assert_eq!(Note::of(&note.text(PC), "A card: 16, driver 32.0.16.2200, Windows 29728"), None);
        }
        for text in ["", "copies", "something: else", "copies: "] {
            assert_eq!(Note::of(text, PC), None, "{text}");
        }
        assert_eq!(Note::of(&format!("copies some of 5: {PC}"), PC), None);
    }
}
