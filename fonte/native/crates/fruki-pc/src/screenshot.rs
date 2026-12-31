//! The key for a screenshot, and the game's own camera for photos: the window's picture as a PNG file, where the base puts its own. (Folder, names and key are the base's: `fruki-hle`
//! `modules/display.rs`, GPL-3.0-or-later.)
//!
//! `FRUKI_MOTOR_SCREENSHOT_DIR`: `fruki` (its folder `screenshots`), `pictures`, `captures`, or a folder; without it the setting `screenshot_folder` says it.
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use windows::Win32::Foundation::{E_FAIL, S_OK};
use windows::core::HRESULT;
use windows_sys::Win32::System::SystemInformation::{GetLocalTime, GetSystemTime};

use crate::panels;
use crate::render::pictures;

/// One is under way: until it is written there is no other.
static UNDER_WAY: AtomicBool = AtomicBool::new(false);
const WAITS: Duration = Duration::from_secs(10);

fn folder() -> Option<PathBuf> {
    let of = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    let home = of("FRUKI_MOTOR_HOME").or_else(|| Some(of("LOCALAPPDATA")?.join("fruki-motor")));
    let set = std::env::var("FRUKI_MOTOR_SCREENSHOT_DIR").ok().filter(|set| !set.trim().is_empty());
    folder_for(Some(set.as_deref().unwrap_or(crate::settings::screenshot_folder())), of("USERPROFILE"), home)
}

fn folder_for(set: Option<&str>, profile: Option<PathBuf>, home: Option<PathBuf>) -> Option<PathBuf> {
    match set.map(str::trim).unwrap_or_default() {
        "" | "fruki" => home.map(|home| home.join("screenshots")),
        "pictures" => profile.map(|own| own.join("Pictures").join("Fruki")),
        "captures" => profile.map(|own| own.join("Videos").join("Captures")),
        path => Some(PathBuf::from(path)),
    }
}

/// A name nothing in `folder` has yet, for a picture taken at `time`.
fn name(folder: &Path, time: &str) -> Option<PathBuf> {
    let of = |n| folder.join(if n == 0 { format!("Fruki_{time}.png") } else { format!("Fruki_{time}_{n}.png") });
    (0..1000).map(of).find(|path| !path.exists())
}

fn time() -> String {
    // SAFETY: plain numbers, filled in by a plain question.
    let t = unsafe {
        let mut t = std::mem::zeroed();
        GetLocalTime(&mut t);
        t
    };
    format!("{:04}-{:02}-{:02}_{:02}-{:02}-{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond)
}

/// How many seconds the clock on the wall is ahead of the world's.
fn ahead() -> i64 {
    // SAFETY: plain numbers, filled in by plain questions.
    let [here, world] = unsafe {
        let mut both = [std::mem::zeroed(); 2];
        GetLocalTime(&mut both[0]);
        GetSystemTime(&mut both[1]);
        both
    };
    let within = |t: &windows_sys::Win32::Foundation::SYSTEMTIME| i64::from(t.wHour) * 60 + i64::from(t.wMinute);
    // (To the quarter of an hour, which is as fine as they are, and at most a day apart.)
    let days = i64::from(here.wDayOfWeek) - i64::from(world.wDayOfWeek);
    let days = if days.abs() > 1 { -days.signum() } else { days };
    ((within(&here) - within(&world) + days * 1440) as f64 / 15.0).round() as i64 * 900
}

/// Writes the photos taken with the game's phone into a folder beside the screenshots: which one, and what came of it.
pub(crate) fn phone_photos() -> std::io::Result<(PathBuf, crate::player::photos::Written)> {
    let no = |why| std::io::Error::other(why);
    let from = crate::system::storage().ok_or_else(|| no("the game's folder is not known"))?;
    let to = folder().ok_or_else(|| no("no folder for screenshots"))?.join("phone");
    let done = crate::player::photos::write_out(from, &to, ahead())?;
    Ok((to, done))
}

/// Whether this key is the one for it.
pub(crate) fn is_key(vk: usize) -> bool {
    fruki_input::screenshot_keys().iter().any(|&key| usize::from(key) == vk)
}

/// Takes one of what is shown now, and says so when it is there. Nobody waits for it.
pub(crate) fn take() {
    begin();
}

/// The same; the path it will have, or none if there is one under way or it cannot be.
fn begin() -> Option<PathBuf> {
    if UNDER_WAY.swap(true, Relaxed) {
        return None;
    }
    let failed = |why: String| {
        tracing::warn!("screenshot: {why}");
        panels::notice("Screenshot", format!("not taken: {why}"));
        UNDER_WAY.store(false, Relaxed);
    };
    let path = place().map_err(failed).ok()?;
    // (Now, not when the thread has begun: frames go by meanwhile.)
    pictures::want_next(&path);
    let work = {
        let path = path.clone();
        move || match taken(&path) {
            Ok(()) => {
                panels::notice("Screenshot", path.file_name().unwrap_or_default().to_string_lossy());
                UNDER_WAY.store(false, Relaxed);
            }
            Err(why) => failed(why),
        }
    };
    std::thread::Builder::new().name("pc-screenshot".into()).spawn(work).map_err(|e| failed(e.to_string())).ok()?;
    Some(path)
}

/// What the game's camera for photos gets back: a name for the picture, and in which formats there is one (1: as a plain screen shows it).
#[repr(C)]
pub(crate) struct Shot {
    name: [u8; 250],
    formats: u16,
}

impl Shot {
    fn of(path: &Path) -> Shot {
        let mut shot = Shot { name: [0; 250], formats: 1 };
        // (The last byte stays nought: the name ends there.)
        shot.name[..249].iter_mut().zip(path.file_name().unwrap_or_default().to_string_lossy().bytes()).for_each(|(to, from)| *to = from);
        shot
    }
}

/// The game takes a photo: the picture goes where the key's go. (`XAppCaptureTakeScreenshot`, as the base's `modules/display.rs` answers it.)
pub(crate) extern "system" fn of_the_game(_user: usize, shot: *mut Shot) -> HRESULT {
    let Some(path) = begin() else { return E_FAIL };
    if !shot.is_null() {
        // SAFETY: the game's room for it, by the function's contract.
        unsafe { shot.write_unaligned(Shot::of(&path)) };
    }
    S_OK
}

fn place() -> Result<PathBuf, String> {
    let folder = folder().ok_or("there is no folder for it")?;
    std::fs::create_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    name(&folder, &time()).ok_or_else(|| "every name for it is taken".into())
}

fn taken(path: &Path) -> Result<(), String> {
    let every = Duration::from_millis(20);
    for _ in 0..WAITS.as_millis() / every.as_millis() {
        if let Some(done) = pictures::there(path) {
            done?;
            tracing::info!("screenshot: {}", path.display());
            return Ok(());
        }
        std::thread::sleep(every);
    }
    Err("no picture came".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_goes_where_frukis_go() {
        let of = |set| folder_for(set, Some("U".into()), Some("H".into())).unwrap();
        assert_eq!([of(None), of(Some(" ")), of(Some("fruki"))], [(); 3].map(|()| Path::new("H").join("screenshots")));
        assert_eq!(of(Some("pictures")), Path::new("U").join("Pictures").join("Fruki"));
        assert_eq!(of(Some("captures")), Path::new("U").join("Videos").join("Captures"));
        assert_eq!(of(Some(r"D:\Shots")), Path::new(r"D:\Shots"));
        assert_eq!(folder_for(None, Some("U".into()), None), None);
    }

    #[test]
    fn the_game_gets_a_name_that_ends() {
        assert_eq!((size_of::<Shot>(), std::mem::offset_of!(Shot, formats)), (252, 250));
        let shot = Shot::of(&Path::new("H").join("Fruki_1.png"));
        assert_eq!((&shot.name[..12], shot.formats), (&b"Fruki_1.png\0"[..], 1));
        let long = Shot::of(Path::new(&"x".repeat(400)));
        assert_eq!((long.name[248], long.name[249]), (b'x', 0));
    }

    #[test]
    fn a_second_one_has_a_name_of_its_own() {
        let folder = std::env::temp_dir().join(format!("hustler-shots-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let first = name(&folder, "2026-12-17_16-35-12").unwrap();
        assert_eq!(first.file_name().unwrap(), "Fruki_2026-12-17_16-35-12.png");
        std::fs::write(&first, b"").unwrap();
        assert_eq!(name(&folder, "2026-12-17_16-35-12").unwrap().file_name().unwrap(), "Fruki_2026-12-17_16-35-12_1.png");
        std::fs::remove_dir_all(&folder).unwrap();
        assert_eq!(time().len(), 19);
    }
}
