//! The start's question for more room for the game's shaders in NVIDIA's driver ([`super::driver_profile`]).
//!
//! The driver reads its size when the game's process begins, and only an administrator may change it. So a start that finds too little has this program
//! do it as administrator (`nv-profile --mb`), for which Windows asks the player, and the game begins again with it. If nothing came of it, the file
//! [`DECLINED`] stays in the base's folder, and later starts only say what to do. A question nobody answered is asked again by the next start.
//! Only with `FRUKI_MOTOR_NV_HEAP_OFFER=1`: no start of ours asks for an administrator by itself. A smaller size chosen in F1 ([`CHOSEN`]) is left as it is, and nothing is asked or said of it.
use std::path::Path;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{CloseHandle, ERROR_CANCELLED, GetLastError};
use windows_sys::Win32::System::Threading::{GetExitCodeProcess, INFINITE, WaitForSingleObject};
use windows_sys::Win32::UI::Shell::{SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW};
use windows_sys::Win32::UI::WindowsAndMessaging::SW_HIDE;

const DECLINED: &str = "nv-heap-declined";

/// The size the player chose in F1, in MiB: a start leaves a smaller one than usual alone then.
const CHOSEN: &str = "nv-heap-chosen";

fn keep_choice(home: &Path, mib: u32) -> std::io::Result<()> {
    std::fs::create_dir_all(home)?;
    std::fs::write(home.join(CHOSEN), format!("{mib}\r\n"))
}

fn choice(home: &Path) -> Option<u32> {
    std::fs::read_to_string(home.join(CHOSEN)).ok()?.trim().parse().ok().filter(|mib| crate::panels::HEAP_SIZES.contains(mib))
}

/// F1's row has this size set.
pub(crate) fn chosen(mib: u32) {
    let Some(home) = crate::panels::fruki_folder() else { return };
    if let Err(e) = keep_choice(&home, mib) {
        tracing::warn!("PC renderer: the size chosen for the driver's shader heap could not be kept ({e}); the next start may ask to raise it");
    }
}

/// The least a start is content with, in bytes: `usual`, or less if the player chose less.
pub(super) fn least(usual: u32) -> u32 {
    crate::panels::fruki_folder().and_then(|home| choice(&home)).map_or(usual, |mib| usual.min(mib << 20))
}

/// Why there is no more than before.
#[derive(Debug, PartialEq)]
enum Nothing {
    /// Nobody was there to answer.
    Unanswered,
    Because(String),
}

/// Windows closes its question by itself after two minutes, with the error a no has. One that stood for so long was not answered.
const LEFT_ALONE: Duration = Duration::from_secs(100);

/// Why Windows did not begin the program, with its question on the screen for so long.
fn not_begun(error: u32, open: Duration) -> Nothing {
    if error == ERROR_CANCELLED && open >= LEFT_ALONE {
        return Nothing::Unanswered;
    }
    Nothing::Because(std::io::Error::from_raw_os_error(error as i32).to_string())
}

/// MiB for a card with so much memory: less if it has only 8 GB (`docs/troubleshooting-and-crashes.md`).
fn enough_for(memory: u64) -> u32 {
    if memory < 10 << 30 { 1024 } else { 2048 }
}

/// Whether there is more now, for which the game has to begin again: `ask` has it changed, `there` looks whether it is.
fn raised(home: &Path, setting: Option<&str>, ask: impl FnOnce() -> Result<(), Nothing>, there: impl FnOnce() -> bool) -> bool {
    let declined = home.join(DECLINED);
    if setting.is_none_or(|text| text.trim() != "1") || declined.exists() {
        return false;
    }
    let why = match ask() {
        Ok(()) if there() => return true,
        Ok(()) => "the driver has no more than before".to_owned(),
        Err(Nothing::Because(why)) => why,
        Err(Nothing::Unanswered) => {
            tracing::warn!("PC renderer: no more room for this program's programs: nobody answered Windows' question; the next start asks again");
            return false;
        }
    };
    // (Or every start would ask.)
    let left = std::fs::create_dir_all(home).and_then(|()| std::fs::write(&declined, "asked once; F1 > Memory > NVIDIA shader heap sets it\r\n"));
    let next = left.map_or_else(|e| format!("could not be kept: {e}"), |()| "keeps later starts from asking".to_owned());
    tracing::warn!("PC renderer: no more room for this program's programs: {why}; {} {next}", declined.display());
    false
}

/// Has Windows ask the player for more room on the card with so much memory. True: it is `there`, and the game has to begin again for it.
pub(super) fn asked_for(memory: u64, there: impl FnOnce() -> bool) -> bool {
    // (A process that only compiles works for a game that has asked.)
    let Some(home) = crate::panels::fruki_folder().filter(|_| super::only_compiles().is_none()) else { return false };
    let mib = enough_for(memory);
    let ask = || {
        tracing::info!("PC renderer: the driver keeps too little room for this program's programs; Windows asks for an administrator's yes to {mib} MiB");
        as_administrator(mib)
    };
    raised(&home, std::env::var("FRUKI_MOTOR_NV_HEAP_OFFER").ok().as_deref(), ask, there)
}

/// This program as administrator, to tell the driver (`start.rs`), until it is done.
fn as_administrator(mib: u32) -> Result<(), Nothing> {
    let wide = |text: &std::ffi::OsStr| std::os::windows::ffi::OsStrExt::encode_wide(text).chain([0]).collect::<Vec<u16>>();
    let exe = std::env::current_exe().map_err(|e| Nothing::Because(e.to_string()))?;
    let (verb, file, arguments) = (wide("runas".as_ref()), wide(exe.as_os_str()), wide(format!("nv-profile --mb {mib}").as_ref()));
    let mut asked = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
        lpVerb: verb.as_ptr(),
        lpFile: file.as_ptr(),
        lpParameters: arguments.as_ptr(),
        nShow: SW_HIDE,
        ..Default::default()
    };
    let began = Instant::now();
    // SAFETY: texts with an end that live through the call; the process it gives is ours to close.
    unsafe {
        if ShellExecuteExW(&mut asked) == 0 {
            return Err(not_begun(GetLastError(), began.elapsed()));
        }
        if asked.hProcess.is_null() {
            return Err(Nothing::Because("Windows began no process".into()));
        }
        let mut code = 1;
        WaitForSingleObject(asked.hProcess, INFINITE);
        GetExitCodeProcess(asked.hProcess, &mut code);
        CloseHandle(asked.hProcess);
        if code == 0 { Ok(()) } else { Err(Nothing::Because(format!("nv-profile ended with {code}"))) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use windows_sys::Win32::Foundation::ERROR_FILE_NOT_FOUND;

    /// An empty folder of the test's own, not made yet.
    fn folder(name: &str) -> std::path::PathBuf {
        let at = std::env::temp_dir().join(format!("fruki-room-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&at);
        at
    }

    #[test]
    fn the_game_begins_again_once_there_is_room() {
        let home = folder("yes");
        let asked = Cell::new(0);
        let ask = || {
            asked.set(asked.get() + 1);
            Ok(())
        };
        assert!(raised(&home, Some("1"), ask, || true));
        assert_eq!(asked.get(), 1);
        assert!(!home.join(DECLINED).exists());
        // (Any other value than 0 asks too.)
        assert!(raised(&home, Some("1"), || Ok(()), || true));
    }

    #[test]
    fn after_a_no_later_starts_do_not_ask_until_the_file_is_gone() {
        let home = folder("no");
        assert!(!raised(&home, Some("1"), || Err(Nothing::Because("the player said no".into())), || unreachable!("nothing was changed")));
        assert!(home.join(DECLINED).is_file());
        assert!(!raised(&home, Some("1"), || unreachable!("asked again"), || true));
        std::fs::remove_file(home.join(DECLINED)).unwrap();
        assert!(raised(&home, Some("1"), || Ok(()), || true));
        std::fs::remove_dir_all(&home).unwrap();
    }

    /// Windows closes its question after two minutes, and says of that what it says of a no.
    #[test]
    fn a_question_nobody_answered_is_asked_again() {
        let home = folder("away");
        assert!(!raised(&home, Some("1"), || Err(Nothing::Unanswered), || unreachable!("nothing was changed")));
        assert!(!home.join(DECLINED).exists());
        assert!(raised(&home, Some("1"), || Ok(()), || true));
    }

    #[test]
    fn only_a_question_that_stood_until_windows_closed_it_was_not_answered() {
        let after = |seconds| not_begun(ERROR_CANCELLED, Duration::from_secs(seconds));
        assert_eq!([after(120), after(100)], [Nothing::Unanswered, Nothing::Unanswered]);
        assert!(matches!(after(99), Nothing::Because(_)));
        // (What failed for another reason was not a question left alone, however long it took.)
        assert!(matches!(not_begun(ERROR_FILE_NOT_FOUND, Duration::from_secs(120)), Nothing::Because(_)));
    }

    /// Else every start would ask, begin again, and ask.
    #[test]
    fn a_yes_that_changed_nothing_does_not_begin_again() {
        let home = folder("nothing");
        assert!(!raised(&home, Some("1"), || Ok(()), || false));
        assert!(!raised(&home, Some("1"), || unreachable!("asked again"), || true));
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn who_turned_it_off_is_not_asked() {
        let home = folder("off");
        assert!(!raised(&home, Some(" 0"), || unreachable!("asked"), || true));
        // (No start asks by itself.)
        assert!(!raised(&home, None, || unreachable!("asked"), || true));
        assert!(!home.exists());
    }

    #[test]
    fn the_size_chosen_in_the_menu_is_kept() {
        let home = folder("chosen");
        assert_eq!(choice(&home), None);
        for mib in crate::panels::HEAP_SIZES {
            keep_choice(&home, mib).unwrap();
            assert_eq!(choice(&home), Some(mib));
        }
        // (No size of the row's: as if nobody had chosen.)
        for text in ["", "0", "64", "much"] {
            std::fs::write(home.join(CHOSEN), text).unwrap();
            assert_eq!(choice(&home), None, "{text:?}");
        }
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn a_card_of_8_gb_gives_less() {
        // (As Windows tells of an RTX 3060 Ti and of an RTX 5070.)
        assert_eq!((enough_for(8018 << 20), enough_for(11_867 << 20)), (1024, 2048));
    }
}
