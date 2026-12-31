//! Which symbols the game's button prompts show: the caps of the keys, a PlayStation pad's, a Nintendo pad's, or the game's own.
//!
//! `FRUKI_MOTOR_PROMPTS` says it (`auto`, `nomouse`, `keys`, `playstation`, `nintendo`, `xbox`), else `Prompts` in `bindings.ini`. With `auto` they follow
//! the device the player used last, from one load of the pictures to the next; with `nomouse` too, but the mouse does not count.

use fruki_game::prompts::Style;
use fruki_game::prompts::hook::{self, Pick};
use fruki_loader::LoadedImage;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{MAPVK_VK_TO_CHAR, MapVirtualKeyW};

use crate::mnk::{self, PromptMode};
use crate::pad::{LastInput, last_input, last_input_but_mouse};
use crate::{BUILD, pads, playstation};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Choice {
    /// By the device used last.
    Auto,
    /// The same, but the mouse does not count.
    NoMouse,
    Always(Style),
    /// The game's own pictures.
    Own,
}

/// What the switch `asked` for, or the setting without one it knows.
fn choice(asked: Option<&str>, setting: impl FnOnce() -> PromptMode) -> Choice {
    match asked.map(|asked| asked.trim().to_ascii_lowercase()).as_deref() {
        Some("0" | "off" | "xbox" | "none") => Choice::Own,
        Some("playstation" | "ps" | "dualsense") => Choice::Always(Style::PlayStation),
        Some("nintendo" | "switch" | "switch-pro") => Choice::Always(Style::Nintendo),
        Some("keys" | "keycaps" | "keyboard" | "kb") => Choice::Always(Style::KeyCaps),
        Some("auto") => Choice::Auto,
        Some("nomouse") => Choice::NoMouse,
        _ => match setting() {
            PromptMode::Auto => Choice::Auto,
            PromptMode::NoMouse => Choice::NoMouse,
            PromptMode::Keys => Choice::Always(Style::KeyCaps),
            PromptMode::PlayStation => Choice::Always(Style::PlayStation),
            PromptMode::Nintendo => Choice::Always(Style::Nintendo),
            PromptMode::Xbox => Choice::Own,
        },
    }
}

/// The controller style `FRUKI_MOTOR_PROMPTS` forces for TrueKeys' own icon library
/// (`0` auto, `1` Xbox, `2` PlayStation, `3` Nintendo).
pub(crate) fn forced_truekeys_style(asked: Option<&str>) -> u8 {
    match asked.map(|asked| asked.trim().to_ascii_lowercase()).as_deref() {
        Some("xbox" | "0" | "off" | "none") => 1,
        Some("playstation" | "ps" | "dualsense") => 2,
        Some("nintendo" | "switch" | "switch-pro") => 3,
        _ => 0,
    }
}

/// The style for the device used last; before any was, for what is there.
fn style(
    last: Option<LastInput>,
    playstation_pad: bool,
    nintendo_pad: bool,
    other_pad: bool,
    bindings: bool,
) -> Option<Style> {
    match last {
        Some(LastInput::KeyboardMouse) => Some(Style::KeyCaps),
        Some(LastInput::PlayStationPad) => Some(Style::PlayStation),
        Some(LastInput::NintendoPad) => Some(Style::Nintendo),
        Some(LastInput::Pad) => None,
        None if playstation_pad => Some(Style::PlayStation),
        None if nintendo_pad => Some(Style::Nintendo),
        None if other_pad || !bindings => None,
        None => Some(Style::KeyCaps),
    }
}

/// Has the game's pictures of the buttons drawn anew where the player's choice wants others.
///
/// # Safety
/// `image` is the game's program, mapped and bound, and nothing of it runs yet.
pub(crate) unsafe fn install(image: &LoadedImage) {
    if mnk::enabled() {
        fruki_game::prompts::use_bound_keys(mnk::bound_keys());
        // SAFETY: a plain question about the keyboard's layout.
        fruki_game::prompts::use_printed_signs(|key| unsafe { MapVirtualKeyW(key.into(), MAPVK_VK_TO_CHAR) });
    }
    let asked = std::env::var("FRUKI_MOTOR_PROMPTS").ok();
    let chosen = choice(asked.as_deref(), mnk::prompt_mode);
    let last = if chosen == Choice::NoMouse { last_input_but_mouse } else { last_input };
    let (styles, pick): (_, Pick) = match chosen {
        Choice::Own => return,
        Choice::Always(style) => (vec![style], Box::new(move || Some(style))),
        Choice::Auto | Choice::NoMouse => (
            vec![Style::KeyCaps, Style::PlayStation, Style::Nintendo],
            Box::new(move || {
                style(
                    last(),
                    playstation::present(),
                    pads::nintendo_present(),
                    pads::connected(),
                    mnk::enabled(),
                )
            }),
        ),
    };
    let Some(build) = fruki_game::identify(BUILD) else {
        tracing::warn!("prompts: this build's pictures are not known; the game shows its own");
        return;
    };
    // SAFETY: the caller's promise.
    match unsafe { hook::install(image, build.key_prompts, styles.clone(), pick) } {
        Ok(()) => tracing::info!(?styles, "prompts: ours beside the game's own"),
        Err(why) => tracing::warn!(%why, "prompts: the game shows its own"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_switch_comes_before_the_setting() {
        let choice = |asked, setting| choice(asked, || setting);
        for (asked, wanted) in [
            (" Auto ", Choice::Auto),
            ("NoMouse", Choice::NoMouse),
            ("keys", Choice::Always(Style::KeyCaps)),
            ("PS", Choice::Always(Style::PlayStation)),
            ("Nintendo", Choice::Always(Style::Nintendo)),
            ("switch-pro", Choice::Always(Style::Nintendo)),
            ("xbox", Choice::Own),
            ("0", Choice::Own),
        ] {
            assert_eq!(choice(Some(asked), PromptMode::PlayStation), wanted);
        }
        for asked in [None, Some(""), Some("unknown")] {
            assert_eq!(choice(asked, PromptMode::Auto), Choice::Auto);
            assert_eq!(choice(asked, PromptMode::NoMouse), Choice::NoMouse);
            assert_eq!(choice(asked, PromptMode::Keys), Choice::Always(Style::KeyCaps));
            assert_eq!(choice(asked, PromptMode::PlayStation), Choice::Always(Style::PlayStation));
            assert_eq!(choice(asked, PromptMode::Nintendo), Choice::Always(Style::Nintendo));
            assert_eq!(choice(asked, PromptMode::Xbox), Choice::Own);
        }
    }

    #[test]
    fn truekeys_forced_prompt_style_reads_the_same_words() {
        for (asked, wanted) in [
            (None, 0),
            (Some("auto"), 0),
            (Some("nomouse"), 0),
            (Some("keys"), 0),
            (Some("xbox"), 1),
            (Some("playstation"), 2),
            (Some(" Nintendo "), 3),
            (Some("switch-pro"), 3),
        ] {
            assert_eq!(forced_truekeys_style(asked), wanted, "{asked:?}");
        }
    }

    #[test]
    fn prompts_follow_the_device_used_last() {
        let every = [(false, false, false), (false, false, true), (false, true, false), (false, true, true), (true, false, false), (true, true, true)];
        for (playstation, nintendo, other) in every {
            for bindings in [false, true] {
                let style = |last| style(last, playstation, nintendo, other, bindings);
                assert_eq!(style(Some(LastInput::KeyboardMouse)), Some(Style::KeyCaps));
                assert_eq!(style(Some(LastInput::PlayStationPad)), Some(Style::PlayStation));
                assert_eq!(style(Some(LastInput::NintendoPad)), Some(Style::Nintendo));
                assert_eq!(style(Some(LastInput::Pad)), None);
            }
        }
        // Nothing was used yet: what is there decides, a PlayStation pad first, then a Nintendo pad.
        let before = |playstation, nintendo, other, bindings| style(None, playstation, nintendo, other, bindings);
        assert_eq!(before(true, true, true, true), Some(Style::PlayStation));
        assert_eq!(before(false, true, true, true), Some(Style::Nintendo));
        assert_eq!(before(false, false, true, true), None);
        assert_eq!(before(false, false, false, true), Some(Style::KeyCaps));
        assert_eq!(before(false, false, false, false), None);
    }
}
