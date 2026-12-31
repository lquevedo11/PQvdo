//! The second list of tiles for the reflections keeps buffers of its own.
//!
//! The engine makes its reflections' pictures and buffers anew whenever a quality changes, each from the object its slot holds (+0x1eea9e0). Light
//! gathered at the screen's size (the finest quality) needs only one of the two lists of tiles, and the second one's slots get the first one's
//! buffers and views (+0x1eece61). At the next lower quality the engine made the second list from what its slots held, which was the first one's: both
//! lists in one buffer, or the first one's given up under it, and reflections broke into squares until the next start. So before the engine makes
//! them, the second list gets back what it had of its own.
//!
//! Ported from VODKA 0.9.0 (`apps/larp/src/hooks.rs`, `reflection_tiles`), found and made there by man4red; GPL-3.0-or-later.
//!
//! Two more things the finest quality needs, from Fruki Classic (`fruki-hle/src/rtultra.rs`), found by LMB for larp's RT Ultra; GPL-3.0-or-later:
//! its own end gives back what every slot holds, so shared objects would go back twice ([`gone`]; a precaution, for our ways out end the process
//! before that); and its spatial filter for smaller reflections runs over ones of the screen's size too, which is said to leave a grid of dots on
//! cars and metal ([`fit`], only with `FRUKI_MOTOR_REFLECTIONS_FIT=1`).
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU8, AtomicUsize, Ordering::*};

use fruki_game::hooks::{Hooks, ReflectionTiles};

type Slots = [AtomicUsize; ReflectionTiles::KINDS];

/// The engine's function that makes them.
static SETUP: AtomicUsize = AtomicUsize::new(0);
/// The one that gives them back.
static DESTROY: AtomicUsize = AtomicUsize::new(0);
/// Where the engine keeps whether reflections are scaled up (nothing: that stays the engine's), and what it had there before they were of the screen's
/// size.
static SCALED_UP: OnceLock<usize> = OnceLock::new();
static HELD: AtomicU8 = AtomicU8::new(0);
/// Where the slots are: of the first list and of the second, buffers and then views.
static AT: OnceLock<[(usize, usize); 2]> = OnceLock::new();
/// What the second list has of its own while its slots hold what is the first one's.
static OWN: [Slots; 2] = [const { [const { AtomicUsize::new(0) }; ReflectionTiles::KINDS] }; 2];

fn shares(a: &AtomicUsize, b: &AtomicUsize) -> bool {
    let object = b.load(Relaxed);
    object != 0 && object == a.load(Relaxed)
}

/// Runs `setup` with every slot of `second` that holds the object of the same slot of `first` given back what it held before that, or nothing. What
/// `setup` takes out of `second` for the first one's goes to `own`. How many were shared.
fn with_own(lists: &[(&Slots, &Slots, &Slots)], setup: impl FnOnce()) -> usize {
    let each = || lists.iter().flat_map(|&(first, second, own)| first.iter().zip(second).zip(own));
    let mut shared = 0;
    for ((a, b), own) in each() {
        if shares(a, b) {
            b.store(own.swap(0, Relaxed), Relaxed);
            shared += 1;
        }
    }
    let before: Vec<usize> = each().map(|((_, b), _)| b.load(Relaxed)).collect();
    setup();
    for (((a, b), own), before) in each().zip(before) {
        if before != 0 && shares(a, b) {
            own.store(before, Relaxed);
        }
    }
    shared
}

/// The engine's lists and what the second one has of its own.
fn lists(at: &[(usize, usize); 2]) -> [(&'static Slots, &'static Slots, &'static Slots); 2] {
    // SAFETY: pointers of the engine's own data, `KINDS` side by side, which only the two functions below write, on the thread that is there.
    let slots = |address: usize| unsafe { &*(address as *const Slots) };
    [0, 1].map(|i| (slots(at[i].0), slots(at[i].1), &OWN[i]))
}

extern "system" fn made(reset: usize) {
    // SAFETY: the function whose place this took, with its own argument.
    let engines: extern "system" fn(usize) = unsafe { std::mem::transmute(SETUP.load(Acquire)) };
    let Some(at) = AT.get() else { return engines(reset) };
    let shared = with_own(&lists(at), || engines(reset));
    if shared != 0 {
        tracing::info!("the engine: {shared} slots of the reflections' second list of tiles got their own objects back");
    }
    fit();
}

/// The engine gives all of them back: each object once.
extern "system" fn gone() {
    // SAFETY: the function whose place this took, which takes nothing.
    let engines: extern "system" fn() = unsafe { std::mem::transmute(DESTROY.load(Acquire)) };
    let Some(at) = AT.get() else { return engines() };
    let shared = with_own(&lists(at), || engines());
    tracing::info!("the engine: its reflections are given back; {shared} slots of the second list of tiles held the first one's");
}

/// Reflections of the screen's size are not scaled up, others are if the engine wants it. After every frame, for it writes that anew when it reads its
/// numbers, and so does [`crate::render`] when Ray Reconstruction stops.
pub(crate) fn fit() {
    let (Some(at), Some(&scaled_up)) = (AT.get(), SCALED_UP.get()) else { return };
    let whole = lists(at).iter().any(|(first, second, _)| first.iter().zip(*second).any(|(a, b)| shares(a, b)));
    // SAFETY: a byte of the engine's own data, which its threads read as one.
    if fitted(unsafe { &*(scaled_up as *const AtomicU8) }, &HELD, whole) {
        tracing::info!("the engine: reflections are {}", if whole { "of the screen's size now and not scaled up" } else { "scaled up again" });
    }
}

/// Whether that changed `scaled_up`. What it was stays in `held` meanwhile.
fn fitted(scaled_up: &AtomicU8, held: &AtomicU8, whole: bool) -> bool {
    let (from, to) = if whole { (scaled_up, held) } else { (held, scaled_up) };
    let was = from.swap(0, Relaxed);
    if was != 0 {
        to.store(was, Relaxed);
    }
    was != 0
}

/// # Safety
/// See [`super::install`].
pub(super) unsafe fn install(base: usize, hooks: &'static Hooks) -> Result<(), String> {
    const WHAT: &str = "the reflections' lists of tiles";
    let tiles = super::known(hooks.reflection_tiles.as_ref(), WHAT)?;
    AT.set(tiles.slots.map(|(first, second)| (base + first, base + second))).map_err(|_| format!("the engine: {WHAT} are changed already"))?;
    if fruki_core::switch::on("FRUKI_MOTOR_REFLECTIONS_FIT") {
        _ = SCALED_UP.set(base + tiles.scaled_up);
    }
    // SAFETY: by contract; the first takes one pointer, the second nothing, and neither answers.
    unsafe {
        super::before(base, &tiles.setup, made as *const () as usize, &SETUP, WHAT)?;
        super::before(base, &tiles.destroy, gone as *const () as usize, &DESTROY, WHAT)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slots() -> Slots {
        [const { AtomicUsize::new(0) }; ReflectionTiles::KINDS]
    }

    fn values(of: &Slots) -> [usize; ReflectionTiles::KINDS] {
        of.each_ref().map(|v| v.load(Relaxed))
    }

    /// The engine's: each list from the object in its slot or a new one; at the screen's size the second slots get what the first ones have.
    fn engine(first: &Slots, second: &Slots, full: bool, next: &AtomicUsize) {
        for (a, b) in first.iter().zip(second) {
            for slot in [a, b] {
                if slot.load(Relaxed) == 0 && !(full && std::ptr::eq(slot, b)) {
                    slot.store(next.fetch_add(0x10, Relaxed), Relaxed);
                }
            }
            if full {
                b.store(a.load(Relaxed), Relaxed);
            }
        }
    }

    #[test]
    fn the_second_list_keeps_its_own_over_a_quality_that_needs_one() {
        let (first, second, own, next) = (slots(), slots(), slots(), AtomicUsize::new(0x100));
        let run = |full| with_own(&[(&first, &second, &own)], || engine(&first, &second, full, &next));
        assert_eq!(run(false), 0);
        let (a, b) = (values(&first), values(&second));
        assert!(a.iter().all(|v| !b.contains(v)));
        for _ in 0..3 {
            assert_eq!(run(true), 0);
            assert_eq!((values(&second), values(&own)), (a, b));
            // Once more at the same quality.
            assert_eq!(run(true), 3);
            assert_eq!((values(&second), values(&own)), (a, b));
            assert_eq!(run(false), 3);
            assert_eq!((values(&first), values(&second), values(&own)), (a, b, [0; 3]));
        }
        // None was made or lost on the way.
        assert_eq!(next.load(Relaxed), 0x100 + 6 * 0x10);
    }

    #[test]
    fn a_start_at_the_finest_quality_gets_a_second_list_after_it() {
        let (first, second, own, next) = (slots(), slots(), slots(), AtomicUsize::new(0x100));
        let run = |full| with_own(&[(&first, &second, &own)], || engine(&first, &second, full, &next));
        assert_eq!(run(true), 0);
        assert_eq!(run(false), 3);
        assert!(values(&first).iter().zip(values(&second)).all(|(a, b)| *a != b));
    }

    #[test]
    fn every_object_is_given_back_once() {
        let (first, second, own, next) = (slots(), slots(), slots(), AtomicUsize::new(0x100));
        let lists = [(&first, &second, &own)];
        with_own(&lists, || engine(&first, &second, false, &next));
        with_own(&lists, || engine(&first, &second, true, &next));
        assert_eq!(values(&first), values(&second));
        let mut back = Vec::new();
        // The engine's: what each slot holds goes back, and the slot is empty.
        with_own(&lists, || back.extend(first.iter().chain(&second).map(|slot| slot.swap(0, Relaxed)).filter(|o| *o != 0)));
        back.sort_unstable();
        assert_eq!(back, [0x100, 0x110, 0x120, 0x130, 0x140, 0x150]);
        assert_eq!((values(&first), values(&second), values(&own)), ([0; 3], [0; 3], [0; 3]));
    }

    #[test]
    fn reflections_of_the_screens_size_are_not_scaled_up() {
        let (flag, held) = (AtomicU8::new(1), AtomicU8::new(0));
        let run = |whole| (fitted(&flag, &held, whole), flag.load(Relaxed));
        assert_eq!(run(false), (false, 1));
        assert_eq!([run(true), run(true)], [(true, 0), (false, 0)]);
        // The engine wrote it anew.
        flag.store(1, Relaxed);
        assert_eq!(run(true), (true, 0));
        assert_eq!([run(false), run(false)], [(true, 1), (false, 1)]);
        // Off for another reason: it stays off.
        flag.store(0, Relaxed);
        assert_eq!([run(true), run(false)], [(false, 0); 2]);
    }

    #[test]
    fn the_slots_lie_apart() {
        let tiles = super::super::places().unwrap().reflection_tiles.as_ref().expect("this build's");
        let mut all = tiles.slots.map(|(a, b)| [a, b]).concat();
        all.sort_unstable();
        assert!(all.iter().all(|at| at % 8 == 0));
        assert!(all.windows(2).all(|w| w[1] - w[0] >= ReflectionTiles::KINDS * 8));
    }
}
