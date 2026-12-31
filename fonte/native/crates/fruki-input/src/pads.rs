//! Where the pads that are not Sony's come from: SDL if its library is there ([`sdl`]), else Windows' Xbox pads ([`xinput`]) and, in the places
//! these leave empty, those read by ourselves ([`generic`], [`stadia`]).
//!
//! `FRUKI_MOTOR_GENERIC_PADS=0`: no other controllers; `FRUKI_MOTOR_HID_PADS=0`: no Stadia controller; `FRUKI_MOTOR_PAD_BUTTONS`: the numbers of a pad's buttons. A
//! menu changes the first two while the game runs, and sets the player's own map of the buttons.

use std::sync::LazyLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};

use crate::feedback::Motors;
use crate::pad::{PADS, PadState};
use crate::{generic, impulse, sdl, stadia, xinput};

fn asked(name: &str) -> AtomicBool {
    AtomicBool::new(std::env::var(name).map_or(true, |value| value.trim() != "0"))
}

static GENERIC: LazyLock<AtomicBool> = LazyLock::new(|| asked("FRUKI_MOTOR_GENERIC_PADS"));
static STADIA: LazyLock<AtomicBool> = LazyLock::new(|| asked("FRUKI_MOTOR_HID_PADS"));
/// Counts the changes of the two: who left a pad out looks at it again.
static CHANGES: AtomicU64 = AtomicU64::new(0);
/// SDL is not there: we look for the other pads ourselves.
static OURSELVES: AtomicBool = AtomicBool::new(false);

/// Whether controllers of other makers are read.
pub fn generic() -> bool {
    GENERIC.load(Relaxed)
}

/// Whether a Stadia controller is read.
pub fn stadia() -> bool {
    STADIA.load(Relaxed)
}

pub fn set_generic(on: bool) {
    if GENERIC.swap(on, Relaxed) != on {
        CHANGES.fetch_add(1, Relaxed);
    }
}

pub fn set_stadia(on: bool) {
    if STADIA.swap(on, Relaxed) != on {
        CHANGES.fetch_add(1, Relaxed);
    }
}

pub(crate) fn generation() -> u64 {
    CHANGES.load(Relaxed)
}

/// The player's own map of a pad's buttons as it is written in `controls.ini` (`pad_buttons`): their numbers for A, B, X, Y, LB, RB, LT, RT, View,
/// Menu, LS, RS, then up, down, left, right, then the paddles R1, L1, R2, L2; 0 for none. `None`: the layout of the pad's maker.
pub fn button_map() -> Option<String> {
    generic::mapped_text()
}

/// Counts from the pads' next reading. Whoever sets it writes it down.
pub fn set_button_map(map: Option<&str>) {
    generic::set_mapped(map);
}

/// Such a map of the numbers a player pressed one after the other.
pub fn button_map_of(numbers: &[u16; 20]) -> String {
    generic::text_of(numbers)
}

/// The numbers of the buttons that are down on the pads such a map is for; `None` without such a pad (SDL needs no map).
pub fn numbers_down() -> Option<Vec<u16>> {
    (generic::count() > 0).then(generic::held)
}

/// Whether one of them has its d-pad as a hat switch, which needs no numbers.
pub fn has_hat() -> bool {
    generic::any_hat()
}

/// Begins to look for pads; `map` is the player's own of their buttons. SDL takes its time to start; until then there are the Xbox pads.
pub(crate) fn start(map: Option<&str>) {
    xinput::start();
    generic::set_mapped(map);
    let looking = std::thread::Builder::new().name("input: SDL".into()).spawn(|| {
        let why = sdl::run();
        tracing::info!("pads: read by Windows and ourselves: {why}");
        OURSELVES.store(true, Relaxed);
    });
    if let Err(why) = looking {
        tracing::warn!(%why, "pads: only Xbox and PlayStation pads");
    }
}

/// Whether there is a pad that is not Sony's (or one of Sony's that SDL reads).
pub(crate) fn connected() -> bool {
    xinput::connected() || sdl::active() && sdl::pads().iter().any(Option::is_some) || OURSELVES.load(Relaxed) && !others().is_empty()
}

/// Whether the only pad is in the first place, and may be an Xbox pad. Windows.Gaming.Input shows Nintendo's as gamepads too, says yes to levels
/// for their motors, and they stay still: only SDL turns those.
pub(crate) fn only_an_xbox_pad() -> bool {
    if !sdl::active() {
        return an_xbox_pad_alone(xinput::there(), [false; PADS]);
    }
    let (pads, nintendo) = sdl::read();
    an_xbox_pad_alone(pads.map(|pad| pad.is_some()), nintendo)
}

fn an_xbox_pad_alone(there: [bool; PADS], nintendo: [bool; PADS]) -> bool {
    there == [true, false, false, false] && !nintendo[0]
}

fn others() -> Vec<(PadState, bool)> {
    let mut pads = if generic() { generic::pads() } else { Vec::new() };
    pads.extend(stadia::latest().map(|pad| (pad, false)));
    pads
}

/// Each into the next place that is empty; more than there are places are left out.
fn fill(places: &mut [Option<PadState>; PADS], nintendo: &mut [bool; PADS], others: Vec<(PadState, bool)>) {
    for ((place, flag), (pad, is_nintendo)) in places
        .iter_mut()
        .zip(nintendo.iter_mut())
        .filter(|(place, _)| place.is_none())
        .zip(others)
    {
        *place = Some(pad);
        *flag = is_nintendo;
    }
}

/// Whether a Nintendo Switch Pro Controller (or SDL's paired Joy-Con) is connected.
pub(crate) fn nintendo_present() -> bool {
    if sdl::active() {
        sdl::read().1.iter().any(|&nintendo| nintendo)
    } else {
        OURSELVES.load(Relaxed) && others().iter().any(|&(_, nintendo)| nintendo)
    }
}

/// Whether the player wants the keyboard and the mouse only (`FRUKI_MOTOR_NO_PADS=1`, the menu's Controls): no pad has a say then.
pub(crate) fn left_out() -> bool {
    static OUT: std::sync::LazyLock<bool> = std::sync::LazyLock::new(|| std::env::var("FRUKI_MOTOR_NO_PADS").is_ok_and(|on| on.trim() == "1"));
    *OUT
}

/// What the pads read now, by their places; `xbox` is what the Xbox pads read before, and `nintendo` names the
/// places that are Nintendo's Switch Pro or paired Joy-Con. For the game's thread: nothing here waits for a pad.
pub(crate) fn read(xbox: &mut [Option<PadState>; PADS], nintendo: &mut [bool; PADS]) -> [Option<PadState>; PADS] {
    if sdl::active() {
        let (places, flags) = sdl::read();
        *nintendo = flags;
        return places;
    }
    xinput::read(xbox);
    let mut places = *xbox;
    nintendo.fill(false);
    if OURSELVES.load(Relaxed) {
        fill(&mut places, nintendo, others());
    }
    places
}

/// Lays the pads of a tool outside over those of the PC, in every frame.
#[cfg(feature = "bench-remote")]
pub type FromOutside = fn(&mut [Option<PadState>; PADS]);
#[cfg(feature = "bench-remote")]
static FROM_OUTSIDE: std::sync::OnceLock<FromOutside> = std::sync::OnceLock::new();

/// The bench kit has the input from now on: its pads count, and the keyboard and the mouse do not.
#[cfg(feature = "bench-remote")]
pub fn from_outside(over: FromOutside) {
    let _ = FROM_OUTSIDE.set(over);
}

#[cfg(feature = "bench-remote")]
pub(crate) fn outside() -> Option<FromOutside> {
    FROM_OUTSIDE.get().copied()
}

/// Turns the motors of the pad in a place. This can take a while.
pub(crate) fn rumble(place: usize, motors: Motors) {
    if impulse::grip(place, motors) {
        // (It turns all four motors of this pad.)
        return;
    }
    if sdl::active() {
        sdl::rumble(place, motors);
    } else {
        // (The others have none that we know how to turn, and are not in Windows' places.)
        xinput::rumble(place, motors);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pad::{A, B, X, Y};

    #[test]
    fn other_pads_go_where_no_xbox_pad_is_and_keep_their_family() {
        let pad = |buttons| PadState { buttons, ..PadState::REST };
        let mut places = [None, Some(pad(A)), None, None];
        let mut nintendo = [false; PADS];
        fill(&mut places, &mut nintendo, vec![(pad(B), true), (pad(X), false)]);
        assert_eq!(places, [Some(pad(B)), Some(pad(A)), Some(pad(X)), None]);
        assert_eq!(nintendo, [true, false, false, false]);
        fill(&mut places, &mut nintendo, vec![(pad(Y), false), (pad(Y), true)]);
        assert_eq!(places[3], Some(pad(Y)));
        assert_eq!(nintendo, [true, false, false, false]);
    }

    #[test]
    fn a_nintendo_pad_is_not_taken_for_an_xbox_pad() {
        let first = [true, false, false, false];
        assert!(an_xbox_pad_alone(first, [false; PADS]));
        assert!(!an_xbox_pad_alone(first, first), "its rumble would go where it cannot be felt");
        assert!(!an_xbox_pad_alone([true, true, false, false], [false; PADS]));
        assert!(!an_xbox_pad_alone([false; PADS], [false; PADS]));
    }

    #[test]
    fn a_change_is_counted_once() {
        let before = generation();
        let was = generic();
        set_generic(!was);
        set_generic(!was);
        assert_eq!((generic(), generation()), (!was, before + 1));
        set_generic(was);
    }
}
