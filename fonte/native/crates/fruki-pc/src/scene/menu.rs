//! The scene's `menu SECONDS`: the title's own pause menu is opened as a player does it, by a press of Menu, stays that long, and is closed by another
//! press. Whether it is open is read from the title ([`fruki_input::paused`]), never supposed after a wait.
//!
//! It goes by the frames of input ([`first_look`]) and not by the scene's ticks, since the title may run no scripts while it is paused. So the
//! menu is closed again whatever becomes of the scene meanwhile.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use fruki_input::Look;

/// A press is this long.
const PRESS: Duration = Duration::from_millis(120);
/// After so long without an answer Menu is pressed again, so many times in all.
const AGAIN: Duration = Duration::from_secs(4);
const TRIES: u32 = 3;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Phase {
    /// To open it, or to close it: when the first press of it and the last one began (none: not yet), and how many there were.
    Presses { opens: bool, first: Instant, last: Instant, tries: u32 },
    /// It is open until then.
    Shown { until: Instant },
}

#[derive(Debug)]
struct Menu {
    phase: Phase,
    long: Duration,
    opened_ms: u128,
}

impl Menu {
    fn new(long: Duration, now: Instant) -> Self {
        Self { phase: Phase::Presses { opens: true, first: now, last: now, tries: 1 }, long, opened_ms: 0 }
    }

    fn close(&mut self, now: Instant) {
        self.phase = Phase::Presses { opens: false, first: now, last: now, tries: 1 };
    }

    /// The scene has ended: a menu that is open, or may still come, is closed.
    fn ends(&mut self, now: Instant) {
        match self.phase {
            Phase::Shown { .. } => self.close(now),
            Phase::Presses { opens: true, .. } => self.long = Duration::ZERO,
            Phase::Presses { .. } => {}
        }
    }

    /// One frame of input. Whether Menu is pressed in it; and once, how it went. `theirs`: the player has the controls, and the menu.
    fn frame(&mut self, paused: bool, theirs: bool, now: Instant) -> (bool, Option<Result<String, String>>) {
        if theirs {
            return (false, Some(Ok("left to the player, who has the controls".into())));
        }
        match self.phase {
            Phase::Presses { opens, first, last, tries } => {
                let since = now.saturating_duration_since(last);
                // (A press is ended before the next thing, whatever the title made of it: it is one press.)
                if since < PRESS {
                    return (true, None);
                }
                if paused == opens {
                    let ms = now.saturating_duration_since(first).as_millis();
                    if !opens {
                        return (false, Some(Ok(format!("open {} ms after the press, closed {ms} ms after the other", self.opened_ms))));
                    }
                    self.opened_ms = ms;
                    self.phase = Phase::Shown { until: now + self.long };
                } else if since >= AGAIN {
                    if tries == TRIES {
                        return (false, Some(Err(format!("the title's pause menu did not {} after {TRIES} presses", if opens { "open" } else { "close" }))));
                    }
                    self.phase = Phase::Presses { opens, first, last: now, tries: tries + 1 };
                    return (true, None);
                }
            }
            // (Closed by the title itself.)
            Phase::Shown { .. } if !paused => return (false, Some(Err("the title closed its pause menu by itself".into()))),
            Phase::Shown { until } if now >= until => {
                self.close(now);
                return (true, None);
            }
            Phase::Shown { .. } => {}
        }
        (false, None)
    }
}

static ACTIVE: AtomicBool = AtomicBool::new(false);
static MENU: Mutex<Option<Menu>> = Mutex::new(None);
static WENT: Mutex<Option<Result<String, String>>> = Mutex::new(None);

/// Opens it for so long. An error: the title is paused already, or shows its map.
pub(super) fn open(long: Duration) -> Result<(), String> {
    if fruki_input::paused() {
        return Err("the title is paused already".into());
    }
    *WENT.lock().unwrap_or_else(PoisonError::into_inner) = None;
    *MENU.lock().unwrap_or_else(PoisonError::into_inner) = Some(Menu::new(long, Instant::now()));
    ACTIVE.store(true, Ordering::Release);
    Ok(())
}

/// How it went, once it is closed.
pub(super) fn went() -> Option<Result<String, String>> {
    WENT.lock().unwrap_or_else(PoisonError::into_inner).take()
}

/// The scene is over: nothing of it stays open.
pub(super) fn ends() {
    if let Some(menu) = MENU.lock().unwrap_or_else(PoisonError::into_inner).as_mut() {
        menu.ends(Instant::now());
    }
}

/// A frame's input before the game has it ([`fruki_input::Host::first_look`]): Menu is pressed for the scene, or it is the pause menu's entries' look.
pub(crate) fn first_look(confirms: bool, held: bool) -> Look {
    if ACTIVE.load(Ordering::Acquire) {
        let mut menu = MENU.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(open) = menu.as_mut() {
            let theirs = fruki_input::untouched_for().is_some_and(|ago| ago < super::THEIRS);
            let (presses, went) = open.frame(fruki_input::paused(), theirs, Instant::now());
            if let Some(went) = went {
                *WENT.lock().unwrap_or_else(PoisonError::into_inner) = Some(went);
                *menu = None;
                ACTIVE.store(false, Ordering::Release);
            }
            if presses {
                return Look::Menu;
            }
        }
    }
    crate::achievements::pause::first_look(confirms, held)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A title that opens and closes its menu by presses, each heard after `slow`; and what came of it: when Menu went down, and how it went.
    fn title(long: u64, slow: u64, deaf: u32, ends_at: Option<u64>) -> (Vec<u64>, Result<String, String>, bool) {
        let start = Instant::now();
        let mut menu = Menu::new(Duration::from_millis(long), start);
        let (mut open, mut change, mut was, mut downs, mut left) = (false, None, false, Vec::new(), deaf);
        for ms in (0..60_000).step_by(10) {
            if change.is_some_and(|at| ms >= at) {
                (open, change) = (!open, None);
            }
            if ends_at == Some(ms) {
                menu.ends(start + Duration::from_millis(ms));
            }
            let (down, went) = menu.frame(open, false, start + Duration::from_millis(ms));
            if down && !was {
                downs.push(ms);
                if left > 0 { left -= 1 } else { change = Some(ms + slow) }
            }
            was = down;
            if let Some(went) = went {
                return (downs, went, open);
            }
        }
        panic!("it never ended");
    }

    #[test]
    fn it_is_open_as_long_as_asked_from_when_the_title_says_so() {
        let (downs, went, open) = title(2_000, 700, 0, None);
        assert_eq!(downs, [0, 2_700], "closed two seconds after the title was paused, not after the press");
        assert_eq!(went, Ok("open 700 ms after the press, closed 700 ms after the other".into()));
        assert!(!open);
        // At once: the press is still one press.
        assert_eq!(title(1_000, 10, 0, None).0, [0, 1_120]);
    }

    #[test]
    fn a_press_that_was_not_heard_is_made_again_and_not_for_ever() {
        assert_eq!(title(1_000, 200, 1, None).0, [0, 4_000, 5_200]);
        let (downs, went, _) = title(1_000, 200, 9, None);
        assert_eq!((downs.len(), went.is_err()), (3, true));
    }

    #[test]
    fn a_scene_that_ends_leaves_no_menu_open() {
        // While it is open, and while it is about to open.
        for (at, downs) in [(3_000, [0, 3_000]), (300, [0, 710])] {
            let (did, went, open) = title(20_000, 700, 0, Some(at));
            assert_eq!((did, went.is_ok(), open), (downs.to_vec(), true, false), "{at}");
        }
    }

    #[test]
    fn a_player_who_takes_the_controls_has_the_menu() {
        let start = Instant::now();
        let mut menu = Menu::new(Duration::from_secs(5), start);
        assert_eq!(menu.frame(false, false, start), (true, None));
        let (down, went) = menu.frame(true, true, start + Duration::from_secs(1));
        assert!(!down && went.is_some_and(|went| went.is_ok()));
    }
}
