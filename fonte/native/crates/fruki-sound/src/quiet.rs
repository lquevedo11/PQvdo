//! The game is quiet while another window is in front, if the player wants it so.
//!
//! It is Windows' own switch that is used, the one in its volume mixer: it holds for everything the game plays, whatever it is made of. Windows keeps
//! that switch for a program from one start to the next, on each output. A game that ends while it is quiet would stay silent for good, so the outputs
//! that were made quiet here stand in a small file until they are heard again, and the next start sees to those that are left. What the player has
//! switched off in the mixer himself is not touched.
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering::*};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use windows::Win32::Media::Audio::{
    DEVICE_STATE_ACTIVE, IAudioSessionControl2, IAudioSessionManager2, IMMDeviceEnumerator, ISimpleAudioVolume, MMDeviceEnumerator, eRender,
};
use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx};
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::core::Interface;

use crate::{endpoint, guard, lock};

static WANTED: AtomicBool = AtomicBool::new(false);
static BEGUN: Mutex<bool> = Mutex::new(false);
static WATCHER: OnceLock<std::thread::Thread> = OnceLock::new();

/// So often it is looked which window is in front.
const LOOKS: Duration = Duration::from_millis(250);
/// The outputs are looked at again after so many of these, for another one may have come.
const AGAIN: u32 = 8;

/// Whether the game is quiet behind other windows; it changes at once. `in_front` says whether its window is in front, `note` is the file for what is
/// quiet. Nothing runs for it until it is wanted, or a start before this one has left something quiet.
pub fn quiet_behind(on: bool, in_front: fn() -> bool, note: Option<PathBuf>) {
    WANTED.store(on, Release);
    let mut begun = lock(&BEGUN);
    if !*begun && (on || note.as_deref().is_some_and(std::path::Path::exists)) {
        *begun = std::thread::Builder::new().name("sound: quiet".into()).spawn(move || guard((), || watch(in_front, note))).is_ok();
    }
    drop(begun);
    if let Some(watcher) = WATCHER.get() {
        watcher.unpark();
    }
}

fn watch(in_front: fn() -> bool, note: Option<PathBuf>) {
    let _ = WATCHER.set(std::thread::current());
    // SAFETY: this thread has not used COM yet.
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let mut quiet = note.as_ref().and_then(|note| std::fs::read_to_string(note).ok()).map(|text| read(&text)).unwrap_or_default();
    let (mut was, mut since) = (None, 0);
    loop {
        let wanted = WANTED.load(Acquire);
        if !wanted && quiet.is_empty() {
            was = None;
            std::thread::park();
            continue;
        }
        let hush = wanted && !in_front();
        since += 1;
        // (In front with nothing left quiet there is nothing to look for.)
        if was != Some(hush) || since >= AGAIN && (hush || !quiet.is_empty()) {
            (was, since) = (Some(hush), 0);
            step(hush, &mut quiet, note.as_ref());
        }
        std::thread::sleep(LOOKS);
    }
}

fn step(hush: bool, quiet: &mut BTreeSet<String>, note: Option<&PathBuf>) {
    let ours = match ours() {
        Ok(ours) => ours,
        Err(e) => return once!(warn, "sound: Windows does not tell what this program plays on, so it cannot be made quiet: {e}"),
    };
    let there: Vec<(&str, bool)> = ours.iter().map(|one| (one.output.as_str(), one.silent)).collect();
    let (change, after) = decide(hush, &there, quiet);
    if after == *quiet {
        return;
    }
    // (What is to be made quiet is written down before it is, and what is heard again only afterwards.)
    if hush && !write(&after, note) {
        return once!(warn, "sound: not made quiet in the background, for that could not be written down");
    }
    for at in change {
        // SAFETY: Windows' interface.
        if let Err(e) = unsafe { ours[at].volume.SetMute(hush, std::ptr::null()) } {
            once!(warn, "sound: Windows did not change the volume: {e}");
            if !hush {
                return;
            }
        }
    }
    if !hush {
        write(&after, note);
    }
    *quiet = after;
    once!(info, "sound: quiet while another window is in front, by Windows' volume mixer");
}

/// Which of the sessions `there` (output, whether it is silent) change, and which outputs are quiet through us then.
fn decide(hush: bool, there: &[(&str, bool)], quiet: &BTreeSet<String>) -> (Vec<usize>, BTreeSet<String>) {
    let mut after = quiet.clone();
    let mut change = Vec::new();
    for (at, &(output, silent)) in there.iter().enumerate() {
        let through_us = quiet.contains(output);
        if hush && !silent && !through_us {
            change.push(at);
            after.insert(output.to_owned());
        } else if !hush && through_us {
            after.remove(output);
            if silent {
                change.push(at);
            }
        }
    }
    (change, after)
}

fn read(text: &str) -> BTreeSet<String> {
    text.lines().map(str::trim).filter(|line| !line.is_empty()).map(str::to_owned).collect()
}

/// Whether what is quiet stands in the file now; the file goes when nothing is.
fn write(quiet: &BTreeSet<String>, note: Option<&PathBuf>) -> bool {
    let Some(note) = note else { return false };
    if quiet.is_empty() {
        return std::fs::remove_file(note).is_ok();
    }
    std::fs::write(note, quiet.iter().map(|output| format!("{output}\n")).collect::<String>()).is_ok()
}

/// What this program plays on one output.
struct Session {
    output: String,
    volume: ISimpleAudioVolume,
    silent: bool,
}

fn ours() -> windows::core::Result<Vec<Session>> {
    let mut ours = Vec::new();
    // SAFETY: Windows' interfaces, on a thread that has begun COM.
    unsafe {
        let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let outputs = all.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
        for output in (0..outputs.GetCount()?).filter_map(|at| outputs.Item(at).ok()) {
            let Some(id) = endpoint::id_of(&output) else { continue };
            // (An output that is just going answers nothing: the others still count.)
            let Ok(sessions) = output.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None).and_then(|manager| manager.GetSessionEnumerator()) else { continue };
            for session in (0..sessions.GetCount().unwrap_or(0)).filter_map(|at| sessions.GetSession(at).ok()) {
                if session.cast::<IAudioSessionControl2>().and_then(|session| session.GetProcessId()).ok() != Some(GetCurrentProcessId()) {
                    continue;
                }
                let Ok(volume) = session.cast::<ISimpleAudioVolume>() else { continue };
                let silent = volume.GetMute().is_ok_and(|silent| silent.as_bool());
                ours.push(Session { output: id.clone(), volume, silent });
            }
        }
    }
    Ok(ours)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(outputs: &[&str]) -> BTreeSet<String> {
        outputs.iter().map(|&output| output.to_owned()).collect()
    }

    #[test]
    fn only_what_was_made_quiet_here_is_heard_again() {
        // The player has the second output switched off himself.
        let (change, quiet) = decide(true, &[("a", false), ("b", true)], &set(&[]));
        assert_eq!((change, &quiet), (vec![0], &set(&["a"])));
        // It stays as it is, also if he switches it on again while he is away.
        assert_eq!(decide(true, &[("a", true), ("b", true)], &quiet), (vec![], quiet.clone()));
        assert_eq!(decide(true, &[("a", false), ("b", true)], &quiet), (vec![], quiet.clone()));
        assert_eq!(decide(false, &[("a", true), ("b", true)], &quiet), (vec![0], set(&[])));
        assert_eq!(decide(false, &[("a", false), ("b", true)], &quiet), (vec![], set(&[])));
    }

    #[test]
    fn an_output_that_is_gone_is_remembered_until_it_is_back() {
        let quiet = set(&["a", "gone"]);
        let (change, after) = decide(false, &[("a", true)], &quiet);
        assert_eq!((change, &after), (vec![0], &set(&["gone"])));
        assert_eq!(decide(false, &[("gone", true)], &after), (vec![0], set(&[])));
    }

    #[test]
    fn what_is_quiet_stands_in_a_file_until_nothing_is() {
        let note = std::env::temp_dir().join(format!("fruki-quiet-{}.txt", std::process::id()));
        let quiet = set(&["{0.0.0.00000000}.{one}", "{0.0.0.00000000}.{two}"]);
        assert!(write(&quiet, Some(&note)));
        assert_eq!(read(&std::fs::read_to_string(&note).unwrap()), quiet);
        assert!(write(&set(&[]), Some(&note)) && !note.exists());
        assert!(!write(&quiet, None), "nothing is made quiet that could not be written down");
    }

    /// Windows' own answer: a stream of ours is found, made quiet and heard again. It plays nothing.
    #[test]
    #[ignore = "needs an output for sound"]
    fn windows_makes_a_stream_of_ours_quiet_and_loud() {
        use windows::Win32::Media::Audio::{AUDCLNT_SHAREMODE_SHARED, IAudioClient, eConsole};
        // SAFETY: Windows' interfaces; the format is Windows' own.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).unwrap();
            let output = all.GetDefaultAudioEndpoint(eRender, eConsole).unwrap();
            let client: IAudioClient = output.Activate(CLSCTX_ALL, None).unwrap();
            client.Initialize(AUDCLNT_SHAREMODE_SHARED, 0, 1_000_000, 0, client.GetMixFormat().unwrap(), None).unwrap();
            let note = std::env::temp_dir().join(format!("fruki-quiet-live-{}.txt", std::process::id()));
            let silent = || ours().unwrap().iter().map(|one| one.silent).collect::<Vec<_>>();
            assert_eq!(silent(), [false]);
            let mut quiet = BTreeSet::new();
            step(true, &mut quiet, Some(&note));
            assert!(silent() == [true] && quiet.len() == 1 && note.exists());
            step(false, &mut quiet, Some(&note));
            assert!(silent() == [false] && quiet.is_empty() && !note.exists());
        }
    }
}
