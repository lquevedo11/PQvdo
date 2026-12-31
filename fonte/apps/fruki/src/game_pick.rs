//! Where the game is, asked once: for a `fruki-motor.exe` that lies in a folder of its own, not in the game's.
//!
//! Only a bare start asks, and only when the game is neither beside the program nor in `FRUKI_MOTOR_GAME_DIR`. The answer is kept in [`KEPT`] in the base's
//! folder. When the game is no longer there, the next start asks again.

use std::path::{Path, PathBuf};

use fruki_core::i18n::format as tr_format;

/// The file with the folder, one line.
const KEPT: &str = "game-folder.txt";

/// `game` in the folder that was chosen, if it still is there.
pub(crate) fn kept(game: &str) -> Option<PathBuf> {
    in_kept(&fruki_core::folders::home()?, game)
}

fn in_kept(home: &Path, game: &str) -> Option<PathBuf> {
    let text = std::fs::read_to_string(home.join(KEPT)).ok()?;
    let folder = text.trim_start_matches('\u{feff}').trim();
    (!folder.is_empty()).then(|| Path::new(folder).join(game)).filter(|file| file.is_file())
}

fn keep(home: &Path, folder: &Path) -> std::io::Result<()> {
    let text = folder.to_str().ok_or_else(|| std::io::Error::other("the folder's name cannot be written down"))?;
    std::fs::create_dir_all(home)?;
    std::fs::write(home.join(KEPT), format!("{text}\r\n"))
}

/// Has the player choose the folder with `game`, until it is there or they give up.
pub(crate) fn ask(game: &str) -> Option<PathBuf> {
    let title = tr_format("start.choose_game", &[&game]);
    let found = until(game, || pick(&title), |folder| again(&tr_format("start.not_there", &[&game, &folder.display()])))?;
    if let Some(home) = fruki_core::folders::home()
        && let Some(folder) = found.parent()
        && let Err(e) = keep(&home, folder)
    {
        println!("start          the game's folder is not kept, the next start asks again: {e}");
    }
    Some(found)
}

fn until(game: &str, mut pick: impl FnMut() -> Option<PathBuf>, again: impl Fn(&Path) -> bool) -> Option<PathBuf> {
    loop {
        let folder = pick()?;
        let file = folder.join(game);
        if file.is_file() {
            return Some(file);
        }
        if !again(&folder) {
            return None;
        }
    }
}

/// Windows' window that chooses a folder. None: it was closed, or cannot be shown.
#[cfg(windows)]
fn pick(title: &str) -> Option<PathBuf> {
    let title = title.to_owned();
    // (COM on a thread of its own: whatever this one is used for later is not touched.)
    match std::thread::spawn(move || shown(&title)).join() {
        Ok(Ok(folder)) => folder,
        Ok(Err(e)) => {
            println!("start          the window that chooses a folder did not open: {e}");
            None
        }
        Err(_) => None,
    }
}

#[cfg(windows)]
fn shown(title: &str) -> windows::core::Result<Option<PathBuf>> {
    use std::os::windows::ffi::OsStringExt;
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize};
    use windows::Win32::UI::Shell::{FOS_FORCEFILESYSTEM, FOS_NOCHANGEDIR, FOS_PATHMUSTEXIST, FOS_PICKFOLDERS, FileOpenDialog, IFileOpenDialog, SIGDN_FILESYSPATH};
    use windows::core::{HRESULT, HSTRING};

    const ERROR_CANCELLED: u32 = 1223;
    let choose = || -> windows::core::Result<Option<PathBuf>> {
        // SAFETY: COM is there on this thread; the name is copied before it is freed, once.
        unsafe {
            let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
            dialog.SetOptions(dialog.GetOptions()? | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST | FOS_NOCHANGEDIR)?;
            dialog.SetTitle(&HSTRING::from(title))?;
            match dialog.Show(None) {
                Err(e) if e.code() == HRESULT::from_win32(ERROR_CANCELLED) => return Ok(None),
                shown => shown?,
            }
            let name = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
            let folder = PathBuf::from(std::ffi::OsString::from_wide(name.as_wide()));
            CoTaskMemFree(Some(name.0 as *const core::ffi::c_void));
            Ok(Some(folder))
        }
    };
    // SAFETY: begun and ended here; every interface is let go before.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let chosen = choose();
        CoUninitialize();
        chosen
    }
}

#[cfg(not(windows))]
fn pick(_title: &str) -> Option<PathBuf> {
    None
}

/// Says that the game is not there. Whether another folder is to be chosen.
#[cfg(windows)]
fn again(text: &str) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{IDRETRY, MB_ICONWARNING, MB_RETRYCANCEL, MB_SETFOREGROUND, MessageBoxW};
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (text, title) = (wide(text), wide("Fruki"));
    // SAFETY: two texts that end with a zero and outlive the call.
    unsafe { MessageBoxW(std::ptr::null_mut(), text.as_ptr(), title.as_ptr(), MB_RETRYCANCEL | MB_ICONWARNING | MB_SETFOREGROUND) == IDRETRY }
}

#[cfg(not(windows))]
fn again(_text: &str) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    const GAME: &str = "the-game.exe";

    #[test]
    fn the_folder_is_kept_until_the_game_is_gone() {
        let root = std::env::temp_dir().join(format!("fruki-game-pick-{}", std::process::id()));
        let (home, game) = (root.join("home"), root.join("Spiel \u{e4}\u{6e38}"));
        std::fs::create_dir_all(&game).unwrap();
        assert_eq!(in_kept(&home, GAME), None);
        keep(&home, &game).unwrap();
        assert_eq!(in_kept(&home, GAME), None);
        std::fs::write(game.join(GAME), b"").unwrap();
        assert_eq!(in_kept(&home, GAME), Some(game.join(GAME)));
        std::fs::write(home.join(KEPT), "\r\n").unwrap();
        assert_eq!(in_kept(&home, GAME), None);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_wrong_folder_is_asked_for_again_until_the_player_gives_up() {
        let root = std::env::temp_dir().join(format!("fruki-game-pick-again-{}", std::process::id()));
        let (wrong, right) = (root.join("wrong"), root.join("right"));
        std::fs::create_dir_all(&wrong).unwrap();
        std::fs::create_dir_all(&right).unwrap();
        std::fs::write(right.join(GAME), b"").unwrap();
        let mut answers = vec![right.clone(), wrong.clone()];
        assert_eq!(until(GAME, || answers.pop(), |folder| folder == wrong), Some(right.join(GAME)));
        assert_eq!(until(GAME, || Some(wrong.clone()), |_| false), None);
        assert_eq!(until(GAME, || None, |_| unreachable!()), None);
        let _ = std::fs::remove_dir_all(&root);
    }
}
