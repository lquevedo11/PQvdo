//! The pipelines of the engine's pipeline objects ([`super::pipelines`] has them by description).
//!
//! The engine draws with an object of its device's; what it described when it created the object was written down then
//! ([`super::device::described`]). An object's address is used again when it is gone, so the description decides: another one at the same address
//! is another pipeline.
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::{Duration, Instant};

use super::ahead::{Drawn, Wanted};
use super::created;
use super::desc::Pipeline;
use super::fast::Map;
use super::light;
use super::pipelines::{KEPT, Made, Pipelines};
use super::slow::{self, On};
use super::spread::Spread;

/// After so many turns what was drawn with in them is written down ([`Drawn::lately`]).
const LATELY: u32 = 120;

/// How many of the pipelines this PC drew with a start makes, where so many may stay ([`super::pipelines::kept_with`]): all of them. A PC that had drawn
/// with 6,661 left 517 of them out, and in play each came from disk while a frame waited for it, up to 17 of them behind each other.
/// `much_memory`: 32 GB or more. A PC with less that may keep more than [`KEPT`] only for the memory that was free makes three quarters of those, and never
/// fewer than [`KEPT`]: each takes 0.3 to 0.5 MB of it.
fn at_start(most: usize, much_memory: bool) -> usize {
    if much_memory { most } else { most.min((most * 3 / 4).max(KEPT)) }
}

/// What the engine's object stands for.
pub(crate) struct Program {
    of: Pipeline,
    /// The engine's words for it.
    words: Arc<[u8]>,
    /// As drawn as a rule, and the form that leaves out pixels of each four ([`super::engine::quad_pixels`]).
    whole: Arc<Made>,
    quad: OnceLock<Arc<Made>>,
    /// The raw form of a dispatch behind the reflections ([`super::rr::raw`]).
    raw: Option<Arc<Made>>,
    /// For the sun's shadows in rooms, which the engine asks for by halves: the program that works out every pixel ([`every_pixel`]).
    every_pixel: Option<Arc<Made>>,
    pub(crate) samples: u32,
    pub(crate) sample_mask: u32,
    /// Which of the passes a player can leave out it is of ([`light::part_of`]).
    light: u8,
    /// What of ours follows it while rays find nothing.
    pub(crate) role: Option<super::recorder::estimate::Role>,
    /// It adds to what the dispatch right before it has cleared ([`adds_up`]).
    pub(crate) adds_up: bool,
    /// It makes pieces of textures, and there is a wait before it and one behind it ([`MAKES_TEXTURES`]).
    pub(crate) makes_textures: bool,
}

/// Programs that make a piece of a texture for others to take up at once, in a place that is soon written over for the next piece: first the ground's painter,
/// which is a pixel program, then compute programs. The engine does not ask for every wait there should be between them, and a card that does more side by side
/// than the console's then reads a piece too early or too late: small squares of wrong colours in the grass and by the water, on RX 7000 cards. So we wait
/// before each and behind it ([`Program::makes_textures`]), on every card, for none has to keep an order nobody asked for.
/// (The numbers are from what others report, not from a capture of ours, and which of the waits it takes has not been shown.)
pub(super) const MAKES_TEXTURES: [u64; 9] = [
    0x7684_dd77_8f02_c82f, // paints the ground
    0x542c_f11d_9113_c8ad, // packs the ground (BC1)
    0x4e29_6b18_85c3_7b29, // BC1
    0x9598_8cc1_e16f_1d89, // BC3
    0xa2fb_d6dd_5d79_1513, // BC5
    0xba2e_a928_faff_d2b0, // BC7
    0x829c_b781_768e_05c0, // skin: its tattoos, and what clothes cover
    0x6c41_60ea_b4a5_73bb,
    0xdc33_a831_d92a_ddd1,
];

fn makes_textures(of: &Pipeline) -> bool {
    [of.pixel, of.compute].into_iter().flatten().any(|hash| MAKES_TEXTURES.contains(&hash))
}

/// Adds up how much of the picture is how bright, for the exposure. The engine clears its two buffers with one dispatch and adds to them with the next, and
/// says no barrier between the two. The console runs them one behind the other all the same; Direct3D promises that on no card. Where the sums are
/// cleared late the exposure is measured from too little or from noughts, and the picture turns white or jumps, mostly after a cut of the camera.
const ADDS_UP: u64 = 0x214c_ae4f_6e1e_f745;
/// Measures the exposure from those sums: it waits as well on Intel's cards, where this was seen.
const MEASURES: u64 = 0xe622_b718_b6d9_b057;

/// Whether a program has to wait for what was written before it, though the engine does not say so.
fn adds_up(of: &Pipeline) -> bool {
    let intels = || super::figures::card_ids().is_some_and(|(vendor, ..)| vendor == 0x8086);
    of.compute == Some(ADDS_UP) || of.compute == Some(MEASURES) && intels()
}

/// The words the engine described an object with.
pub(crate) type Describe = Box<dyn Fn(usize) -> Option<Arc<[u8]>> + Send + Sync>;

/// The pipeline of a dispatch's raw form ([`super::pack::Pack::with_raw`]).
fn raw_form(of: &Pipeline) -> Pipeline {
    Pipeline { compute: of.compute.map(super::pack::raw_of), ..of.clone() }
}

/// The sun's shadows over the picture for one pixel in two, a checkerboard, each given to the pixel beside it too. The engine runs it in rooms. Their soft
/// edges are a few samples a pixel, turned by a noise; in pairs they come through DLSS as a weave and a grain.
/// (That the next runs well in its place, and why: after Kosko4578 (yotikz), GPL-3.0-or-later.)
const SUN_BY_HALVES: u64 = 0xbe6c_e5d8_49d5_1127;
/// The same for every pixel, over the same lists of tiles. The engine runs it in the streets.
const SUN_WHOLE: u64 = 0x191e_caed_66ee_a3b1;

/// The pipeline of [`SUN_WHOLE`] in the place of [`SUN_BY_HALVES`].
fn every_pixel(of: &Pipeline) -> Pipeline {
    Pipeline { compute: Some(SUN_WHOLE), ..of.clone() }
}

/// Whether `pack` has both, and the whole one reads nothing that the engine does not set for the other.
fn sun_may_be_whole(pack: &super::pack::Pack) -> Result<(), String> {
    let [halves, whole] = [SUN_BY_HALVES, SUN_WHOLE].map(|hash| pack.program(hash, super::desc::Stage::Compute));
    if whole?.bindings.finds_all_with(&halves?.bindings) { Ok(()) } else { Err("the program for every pixel reads more than the engine's own".into()) }
}

type Known = (Arc<[u8]>, Option<Arc<Program>>);

pub(crate) struct Programs {
    pub(crate) pipelines: Pipelines,
    /// Whether a compute program has a raw form.
    has_raw: Box<dyn Fn(u64) -> bool + Send + Sync>,
    /// Whether [`SUN_WHOLE`] runs in the place of [`SUN_BY_HALVES`].
    whole_sun: bool,
    describe: Describe,
    by_object: RwLock<Map<usize, Known>>,
    /// Draws wait this long for a pipeline that is not made yet; then they are left out.
    wait: Duration,
    /// The list of what is drawn with, for the next start.
    drawn: Option<Drawn>,
    pub(crate) counts: Counts,
    failed: Mutex<Vec<String>>,
}

#[derive(Default)]
pub(crate) struct Counts {
    objects: AtomicU64,
    /// Objects nobody described, or whose description says something new.
    unknown: AtomicU64,
    /// Draws and dispatches left out because their pipeline was not there yet, and because there never will be one.
    pub(crate) late: AtomicU64,
    pub(crate) without: AtomicU64,
    waited_us: AtomicU64,
    /// The same, how it is spread.
    waits: Spread,
    /// Made because a draw waited for one that earlier runs met beside them.
    beside: AtomicU64,
    /// Threads whose draw waits now.
    standing: AtomicU64,
}

impl Program {
    /// Its programs' hashes: compute, vertex, pixel.
    pub(super) fn hashes(&self) -> [Option<u64>; 3] {
        [self.of.compute, self.of.vertex, self.of.pixel]
    }

    pub(super) fn mesh(&self) -> Option<u64> {
        self.of.mesh
    }

    /// Its programs' hashes, for people.
    pub(crate) fn names(&self) -> String {
        let of = &self.of;
        let mut names: Vec<String> = Vec::new();
        for (stage, hash) in [("cs", of.compute), ("ms", of.mesh), ("vs", of.vertex), ("ps", of.pixel)] {
            names.extend(hash.map(|h| format!("{stage}={h:016x}")));
        }
        names.join(" ")
    }

    /// Whether `made` is that of [`every_pixel`] in the place of its own.
    pub(super) fn gave_way_to(&self, made: &Arc<Made>) -> bool {
        self.every_pixel.as_ref().is_some_and(|whole| Arc::ptr_eq(whole, made))
    }

    /// Its programs' hashes, for people, and the one that ran in their place if `made` is that.
    pub(super) fn names_as(&self, made: &Arc<Made>) -> String {
        if self.gave_way_to(made) { format!("{} as cs={SUN_WHOLE:016x}", self.names()) } else { self.names() }
    }
}

impl Programs {
    pub(crate) fn new(pipelines: Pipelines, describe: Describe, wait: Duration) -> Programs {
        Programs { pipelines, has_raw: Box::new(|_| false), whole_sun: false, describe, by_object: RwLock::default(), wait, drawn: None, counts: Counts::default(), failed: Mutex::default() }
    }

    /// With the raw forms of `pack`.
    pub(crate) fn with_raw_of(self, pack: Arc<super::pack::Pack>) -> Programs {
        Programs { has_raw: Box::new(move |hash| pack.has_raw(hash, super::desc::Stage::Compute)), ..self }
    }

    /// With the sun's shadows in rooms for every pixel, if the programs of `pack` allow it.
    pub(crate) fn with_whole_sun_of(self, pack: &super::pack::Pack) -> Programs {
        let may = sun_may_be_whole(pack);
        if let Err(why) = &may {
            tracing::info!("PC renderer: the sun's shadows in rooms stay as the engine has them, for one pixel in two: {why}");
        }
        Programs { whole_sun: may.is_ok(), ..self }
    }

    /// Writes down from now on what is drawn with.
    pub(crate) fn noted_in(self, drawn: Option<Drawn>) -> Programs {
        Programs { drawn, ..self }
    }

    /// Makes what was drawn with in earlier runs, the first of `before` first, as many as may stay. (Behind what a draw waits for.) What is new needs no
    /// room kept free: when there are too many, those that no draw of this run wanted go first ([`Pipelines::turn`]).
    /// (How many that are: [`at_start`]. `FRUKI_MOTOR_PC_RENDER_AHEAD=0`: three quarters of what may stay, as it was.)
    pub(crate) fn ahead(&self, before: &[Wanted]) {
        let most = self.pipelines.most();
        let three_quarters = std::env::var("FRUKI_MOTOR_PC_RENDER_AHEAD").is_ok_and(|v| v.trim() == "0");
        let makes = if three_quarters { most * 3 / 4 } else { at_start(most, super::pipelines::much_memory()) };
        before.iter().take(makes).for_each(|(of, quad)| drop(self.pipelines.prepare(of, *quad)));
    }

    /// Makes what runs usually draw with ([`super::usual`]), up to three quarters of what may stay, behind the `before` of this PC's own runs.
    /// How many that are.
    pub(crate) fn usual(&self, lists: &[std::path::PathBuf], before: &[Wanted]) -> usize {
        let room = (self.pipelines.most() * 3 / 4).saturating_sub(before.len());
        let mut all = super::usual::wanted(lists, before);
        // (One that is not on disk would be compiled beside the game. That is for the step before play.)
        all.retain(|(of, quad)| self.pipelines.missing(of, *quad).is_ok_and(|(what, _)| what == super::pipelines::Missing::Nothing));
        all.truncate(room);
        all.iter().for_each(|(of, quad)| drop(self.pipelines.prepare(of, *quad)));
        all.len()
    }

    /// Has the driver compile what is in this PC's own list ([`super::met`]) and not kept yet: some pipelines more after each run. How many that were.
    pub(crate) fn keep(&self, list: &Path) -> usize {
        let all = created::pipelines(list).unwrap_or_default();
        all.iter().filter(|of| self.pipelines.keep(of, false) == Ok(true)).count()
    }

    /// A turn of the pipelines is over ([`Pipelines::turn`]). Now and then it is written down what was drawn with lately.
    ///
    /// # Safety
    /// As there.
    pub(crate) unsafe fn turn(&self, through: &dyn Fn(Instant) -> bool) {
        // SAFETY: the caller's.
        let now = unsafe { self.pipelines.turn(through) };
        if now.is_multiple_of(LATELY)
            && let Some(d) = &self.drawn
        {
            d.lately(&self.pipelines.wanted_since(now - LATELY));
        }
    }

    fn note(&self, of: &Pipeline, quad: bool, words: &[u8]) {
        if let Some(d) = &self.drawn {
            d.note(of, quad, words);
        }
    }

    /// What an API object of the engine's draws with. `None`: nobody knows it.
    pub(crate) fn of(&self, object: usize) -> Option<Arc<Program>> {
        let words = (self.describe)(object)?;
        if let Some((w, p)) = self.by_object.read().unwrap_or_else(|e| e.into_inner()).get(&object)
            && Arc::ptr_eq(w, &words)
        {
            return p.clone();
        }
        let program = match created::pipeline(&words) {
            Ok(of) => {
                let whole = self.pipelines.get(&of, false);
                self.note(&of, false, &words);
                // (Not noted: the list is of what the engine described.)
                let raw = of.compute.filter(|&hash| (self.has_raw)(hash)).map(|_| self.pipelines.get(&raw_form(&of), false));
                let every_pixel = (self.whole_sun && of.compute == Some(SUN_BY_HALVES)).then(|| self.pipelines.get(&every_pixel(&of), false));
                let (samples, sample_mask) = of.graphics.as_ref().map_or((1, 1), |g| (g.samples.Count.max(1), g.sample_mask));
                self.counts.objects.fetch_add(1, Relaxed);
                let light = light::part_of(&of);
                Some(Arc::new(Program { light, role: super::recorder::estimate::role_of(&of), adds_up: adds_up(&of), makes_textures: makes_textures(&of), of, words: words.clone(), whole, quad: OnceLock::new(), raw, every_pixel, samples, sample_mask }))
            }
            Err(why) => {
                self.counts.unknown.fetch_add(1, Relaxed);
                self.say(&format!("a pipeline's description: {why}"));
                None
            }
        };
        self.by_object.write().unwrap_or_else(|e| e.into_inner()).insert(object, (words, program.clone()));
        program
    }

    /// The pipeline to draw with now. `None`: not yet, or never (counted), or the player wants none of it.
    pub(crate) fn ready<'a>(&self, p: &'a Program, quad: bool) -> Option<&'a Arc<Made>> {
        if light::left_out(p.light) {
            return None;
        }
        // (Until it is made, and if it never is, the usual one goes on.)
        if let Some(raw) = p.raw.as_ref().filter(|_| super::rr::raw()) {
            if self.pipelines.want(raw) {
                static SAID: std::sync::Once = std::sync::Once::new();
                SAID.call_once(|| tracing::info!("Ray Reconstruction: the programs behind the reflections run in their raw forms"));
                return Some(raw);
            }
            if raw.failed().is_none() {
                // (Its state may have gone while nobody wanted it.)
                let _ = self.pipelines.get(&raw_form(&p.of), false);
            }
        }
        // (The same way.)
        if let Some(whole) = &p.every_pixel {
            if self.pipelines.want(whole) {
                static SAID: std::sync::Once = std::sync::Once::new();
                SAID.call_once(|| tracing::info!("PC renderer: the sun's shadows in rooms are for every pixel ({SUN_WHOLE:016x} in the place of {SUN_BY_HALVES:016x})"));
                return Some(whole);
            }
            if whole.failed().is_none() {
                let _ = self.pipelines.get(&every_pixel(&p.of), false);
            }
        }
        let with_mask = || {
            self.note(&p.of, true, &p.words);
            self.pipelines.get(&p.of, true)
        };
        let made = if quad { p.quad.get_or_init(with_mask) } else { &p.whole };
        if self.pipelines.want(made) {
            return Some(made);
        }
        if let Some(why) = made.failed() {
            self.counts.without.fetch_add(1, Relaxed);
            self.say(why);
            return None;
        }
        // (It may only have been asked for ahead of its time, or its state went because nobody wanted it for long: now it is wanted.)
        let _ = self.pipelines.get(&p.of, quad);
        if let Some(of) = made.stuck() {
            self.counts.late.fetch_add(1, Relaxed);
            self.say(&format!("{of}: the driver has been compiling it for more than half a minute; what it draws is left out until it is there"));
            return None;
        }
        let began = Instant::now();
        self.counts.standing.fetch_add(1, Relaxed);
        self.beside(&p.of, quad);
        let there = !self.wait.is_zero() && super::driver_aside::while_a_draw_waits(|| made.wait(self.wait).is_some());
        self.counts.standing.fetch_sub(1, Relaxed);
        self.counts.waited_us.fetch_add(began.elapsed().as_micros() as u64, Relaxed);
        slow::spent(On::Programs, began.elapsed());
        if !self.wait.is_zero() {
            self.counts.waits.add(began.elapsed());
        }
        if !there {
            // (Whoever asks only once would else never hear why.)
            made.failed().inspect(|why| self.say(why));
            self.counts.late.fetch_add(1, Relaxed);
        }
        there.then_some(made)
    }

    /// A draw waits for a pipeline: has those made that earlier runs met beside it. Only what is kept on disk: whoever has no more than the one to
    /// compile gets the processor for that. And only as many as [`Pipelines::room`] says: perhaps no draw ever wants them.
    fn beside(&self, of: &Pipeline, quad: bool) {
        let kept = |of: &Pipeline, quad: bool| self.pipelines.missing(of, quad).is_ok_and(|(what, _)| what == super::pipelines::Missing::Nothing);
        let Some(drawn) = self.drawn.as_ref().filter(|_| !self.wait.is_zero()) else { return };
        let turn = self.pipelines.turn_now();
        let mut others = drawn.beside(of, quad, turn, super::pipelines::STAYS).peekable();
        if others.peek().is_none() || !kept(of, quad) {
            return;
        }
        let (mut room, mut left) = (self.pipelines.room(), false);
        for (of, quad) in others {
            if self.pipelines.stays(of, *quad) {
                continue;
            }
            if room == 0 {
                left = true;
            } else if kept(of, *quad) {
                room -= 1;
                self.counts.beside.fetch_add(1, Relaxed);
                drop(self.pipelines.prepare(of, *quad));
                self.pipelines.stays(of, *quad);
            }
        }
        if left {
            // (There may be room when the turn is over.)
            drawn.again(of, quad, turn);
        }
    }

    fn say(&self, why: &str) {
        let mut f = self.failed.lock().unwrap_or_else(|e| e.into_inner());
        if f.len() < 40 && !f.iter().any(|w| w == why) {
            tracing::warn!(why, "PC renderer: a pipeline that will not draw");
            f.push(why.to_owned());
        }
    }

    pub(crate) fn waiting(&self) -> u64 {
        self.pipelines.stats().waiting
    }

    /// How draws wait, for the player ([`crate::panels::building`]).
    pub(super) fn waits(&self) -> crate::panels::building::Counts {
        let s = self.pipelines.stats();
        let [standing, waited] = [&self.counts.standing, &self.counts.waited_us].map(|n| n.load(Relaxed));
        crate::panels::building::Counts { standing, waited, compiled: s.made.saturating_sub(s.from_disk), loaded: s.from_disk }
    }

    /// Draws left out until their pipeline was there, and pipelines made.
    pub(super) fn late(&self) -> u64 {
        self.counts.late.load(Relaxed)
    }

    pub(super) fn made(&self) -> u64 {
        self.pipelines.stats().made
    }

    /// Where the states of this session came from, and what was waited for: whether a second start has what the first one made.
    pub(crate) fn session(&self) -> String {
        format!("{}; draws that waited: {}", self.pipelines.session(), self.counts.waits)
    }

    pub(crate) fn line(&self) -> String {
        let (c, s) = (&self.counts, self.pipelines.stats());
        let n = |v: &AtomicU64| v.load(Relaxed);
        format!(
            "pipelines: {} objects of the engine's ({} not understood), {} made in {:.0} ms of threads (longest {:.0} ms), {} of them from disk in {:.0} ms, {} gone again ({} \
             may stay), {} waiting, {} failed; \
             {} draws left out until theirs is there, {} for good; waited {} ms; {} root signatures; {}; {} drawn with so far, in all runs; {} asked for beside one a draw waited for",
            n(&c.objects),
            n(&c.unknown),
            s.made,
            s.milliseconds,
            s.longest_milliseconds,
            s.from_disk,
            s.from_disk_milliseconds,
            s.gone,
            self.pipelines.most(),
            s.waiting,
            s.failed,
            n(&c.late),
            n(&c.without),
            n(&c.waited_us) / 1000,
            s.signatures,
            self.pipelines.kept(),
            self.drawn.as_ref().map_or(0, Drawn::len),
            n(&c.beside)
        )
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use super::super::bindings::tests::{COMPUTE, Data};
    use super::super::desc::Pipeline;
    use super::super::pack::{Pack, tests::pack};
    use super::super::pipelines::{Pipelines, tests::compiled};
    use super::{Programs, SUN_BY_HALVES, SUN_WHOLE, at_start, sun_may_be_whole};
    use crate::d3d::tests::device;
    use crate::render::pipelines::kept_with;

    const ANOTHER: u64 = 0x1234;

    /// What the two read of the title's tables: the one by registers, the other by the tables' lists.
    fn by_halves() -> Data {
        Data { cbvs: vec![[128, 1, 9]], roots: [vec![128], vec![], vec![]], srvs: vec![[0, 0, 3, 2], [1, 1, 5, 2]], uavs: vec![[0, 0, 62, 2]], ..Data::of(COMPUTE) }
    }

    fn whole() -> Data {
        Data { slot_views: vec![[0, 3], [0, 62]], constant_reads: vec![[1, 72, 560, 0]], roots: [vec![], vec![252], vec![]], words: vec![[4, 0, super::super::bindings::tests::TABLE, 0]], ..Data::of(COMPUTE) }
    }

    fn suns(by_halves: &Data, whole: &Data, code: [&[u8]; 2]) -> Pack {
        let one = |hash, data: &Data, code: &[u8]| (hash, 3, 0, data.written(), code.to_vec());
        pack("sun", &[one(SUN_BY_HALVES, by_halves, code[0]), one(SUN_WHOLE, whole, code[1]), one(ANOTHER, by_halves, code[0])])
    }

    /// Draws with the engine's objects until `enough`, which is told of a program whether that of [`SUN_WHOLE`] ran in its place.
    fn drawn(pack: Pack, whole: bool, enough: impl Fn(&dyn Fn(u64) -> bool) -> bool) {
        let Some(device) = device() else { return };
        let pack = Arc::new(pack);
        let words = |object: usize| -> Option<Arc<[u8]>> {
            let hash = [SUN_BY_HALVES, ANOTHER][object - 1];
            // (One program, of the stage of compute programs, and nothing else.)
            Some([&[1, 5][..], &hash.to_le_bytes(), &[0]].concat().into())
        };
        let programs = Programs::new(Pipelines::new(&device, pack.clone(), 1).unwrap(), Box::new(words), Duration::from_secs(20));
        let programs = if whole { programs.with_whole_sun_of(&pack) } else { programs };
        let is_whole = |hash: u64| {
            let program = programs.of(if hash == ANOTHER { 2 } else { 1 }).unwrap();
            let own = programs.pipelines.get(&Pipeline { compute: Some(hash), mesh: None, vertex: None, pixel: None, graphics: None }, false);
            let every = programs.pipelines.get(&Pipeline { compute: Some(SUN_WHOLE), mesh: None, vertex: None, pixel: None, graphics: None }, false);
            let made = programs.ready(&program, false).expect("nothing is left out");
            assert!(Arc::ptr_eq(made, &own) || Arc::ptr_eq(made, &every));
            // (The record of a lost card says which.)
            assert_eq!(program.names_as(made), if Arc::ptr_eq(made, &every) { format!("cs={hash:016x} as cs={SUN_WHOLE:016x}") } else { program.names() });
            Arc::ptr_eq(made, &every)
        };
        let began = Instant::now();
        while !enough(&is_whole) {
            assert!(began.elapsed() < Duration::from_secs(20), "it is not drawn so");
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(!is_whole(ANOTHER), "no other program gives way");
    }

    #[test]
    fn the_suns_shadows_in_rooms_are_for_every_pixel_once_that_is_made() {
        let Some(code) = compiled("cs_6_0", "[numthreads(1, 1, 1)] void main() {}") else { return };
        let both = || suns(&by_halves(), &whole(), [&code, &code]);
        drawn(both(), true, |is_whole| is_whole(SUN_BY_HALVES));
        // Not if the player does not want it; and one the card refuses costs nobody the engine's own.
        let never = |is_whole: &dyn Fn(u64) -> bool| (0..20).all(|_| !is_whole(SUN_BY_HALVES));
        drawn(both(), false, never);
        drawn(suns(&by_halves(), &whole(), [&code, b"no program"]), true, never);
    }

    #[test]
    fn a_whole_one_that_reads_more_than_the_engine_sets_stays_out() {
        let may = |whole: Data| sun_may_be_whole(&suns(&by_halves(), &whole, [b"a", b"b"])).is_ok();
        assert!(may(whole()) && may(by_halves()));
        assert!(!may(Data { slot_views: vec![[0, 3], [0, 61]], ..whole() }), "another entry");
        assert!(!may(Data { constant_reads: vec![[1, 72, 560, 0], [1, 64, 416, 0]], ..whole() }), "another block of constants, by the table's list");
        assert!(!may(Data { words: vec![[4, 2, super::super::bindings::tests::TABLE, 0]], ..whole() }), "another table");
        assert!(!may(Data { words: vec![[0, 0, 0, 0]], ..whole() }), "a constant of the engine's");
        assert!(!may(Data { roots: [vec![], vec![252], vec![3]], ..whole() }), "a root view");
        assert!(sun_may_be_whole(&pack("no-sun", &[])).is_err());
    }

    #[test]
    fn a_start_makes_all_that_may_stay_if_the_memory_is_there() {
        assert_eq!([32, 64].map(|gb: u64| at_start(kept_with(gb << 30, 0), true)), [8_192, 16_384]);
        // 16 GB, most of it free: as many stay as with 32, and three quarters of them come at the start.
        assert_eq!([4, 12].map(|free: u64| at_start(kept_with(16 << 30, free << 30), false)), [4_096, 6_144]);
        assert_eq!(at_start(1000, false), 1000, "the player's own number");
    }
}
