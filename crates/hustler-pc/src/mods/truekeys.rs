//! TrueKeys (github.com/FiveNine/truekeys): the player's own keys, as the game's own actions, with keycaps in the prompts.
//!
//! Its installer puts it into the game's folder in the place of the game's FidelityFX loader, which it passes calls on to. This version of the game
//! needs that loader for nothing, so it is loaded here, if it is TrueKeys' and not the game's own. It begins when it is loaded, which has to be when
//! everything the program asks others for is filled in and nothing of the engine runs yet.
//!
//! It takes the program for the build it knows by the time stamp and the size in the header. The code and data of the PC version of the file are that
//! build's, byte for byte, but behind them are parts of ours, so its size is another one. While TrueKeys looks, the header says the build's own.
use std::path::Path;

use windows_sys::Win32::System::LibraryLoader::{LOAD_WITH_ALTERED_SEARCH_PATH, LoadLibraryExW};

const LIBRARY: &str = "amd_fidelityfx_loader_xbox.dll";
/// The game's own, kept by the installer.
const KEPT: &str = "amd_fidelityfx_loader_xbox_original.dll";
/// The size of the build's image, as its own header has it.
const SIZE: u32 = 0x0B06_D000;

/// Whether `library`, a file's bytes, is TrueKeys'. (It exports its beginning by name.)
fn is_its(library: &[u8]) -> bool {
    const NAME: &[u8] = b"truekeys";
    library.windows(NAME.len()).any(|w| w == NAME)
}

fn is_installed(folder: &Path) -> bool {
    folder.join("truekeys.ini").is_file() && folder.join(KEPT).is_file() && std::fs::read(folder.join(LIBRARY)).is_ok_and(|library| is_its(&library))
}

/// Loads it from the game's `folder`, if it is there. True: the keyboard and the mouse are its own.
///
/// # Safety
/// The program at `base` is mapped, all it asks for is filled in, and nothing of the engine runs yet.
pub(crate) unsafe fn load(base: usize, folder: &Path) -> bool {
    use std::os::windows::ffi::OsStrExt;
    if super::off() || std::env::var("LARP_TRUEKEYS").is_ok_and(|v| v.trim() == "0") || !is_installed(folder) {
        return false;
    }
    let path = folder.join(LIBRARY);
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: the header of the mapped program; the word is given back as it was before anything else looks at it.
    unsafe {
        let headers = base + (base as *const u8).add(0x3C).cast::<u32>().read_unaligned() as usize;
        let at = headers + 0x18 + 56;
        let own = (at as *const u32).read_unaligned().to_le_bytes();
        if let Err(why) = larp_loader::patch(at, &own, &SIZE.to_le_bytes()) {
            tracing::warn!("mods: TrueKeys was not loaded: {why}");
            return false;
        }
        let module = LoadLibraryExW(wide.as_ptr(), std::ptr::null_mut(), LOAD_WITH_ALTERED_SEARCH_PATH);
        let why = std::io::Error::last_os_error();
        if let Err(why) = larp_loader::patch(at, &SIZE.to_le_bytes(), &own) {
            tracing::warn!("mods: the program's header keeps another size: {why}");
        }
        if module.is_null() {
            tracing::warn!(path = %path.display(), "mods: TrueKeys was not loaded: {why}");
            return false;
        }
    }
    tracing::info!(path = %path.display(), "mods: TrueKeys has the keyboard and the mouse (truekeys.ini in the game's folder)");
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_its_own_library_is_loaded() {
        let folder = std::env::temp_dir().join(format!("hustler-truekeys-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let write = |name: &str, bytes: &[u8]| std::fs::write(folder.join(name), bytes).unwrap();
        write(LIBRARY, b"MZ the game's own ffxQuery");
        assert!(!is_installed(&folder));
        // What an installer that was taken out again may leave.
        write("truekeys.ini", b"");
        write(KEPT, b"MZ");
        assert!(!is_installed(&folder));
        write(LIBRARY, b"MZ ... truekeys_dll_main ...");
        assert!(is_installed(&folder));
        std::fs::remove_file(folder.join(KEPT)).unwrap();
        assert!(!is_installed(&folder), "it could not be loaded");
        std::fs::remove_dir_all(folder).unwrap();
    }
}
