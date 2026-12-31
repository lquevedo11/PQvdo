//! A game that was closed and has not ended: Windows keeps the file of its program from being written, so what a new version of the base brings cannot be
//! put there, and every start would go on with the old one without a word.
use std::path::Path;
use std::time::Duration;

use fruki_core::i18n::text as tr;
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS};
use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE, QueryFullProcessImageNameW, TerminateProcess};

/// How long one that was ended may take to be gone.
const ENDING: Duration = Duration::from_secs(10);

/// What a start does about it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Then {
    /// It is gone: everything is put there as in any start.
    Renew,
    /// With what is there.
    Old,
    /// The player wants no start.
    Nothing,
}

/// The program still runs, or something else holds its file. The player is asked only where a new version would be left out.
pub(super) fn ask(program: &Path, outdated: bool) -> Then {
    println!("native         {} is still held, by a game that has not ended or by another program: nothing is put there in this start", program.display());
    if !outdated {
        return Then::Old;
    }
    let who = running(program);
    println!("native         what is there is of another version than this fruki-motor.exe; processes of it: {who:?}");
    let then = decide(!who.is_empty(), || crate::sdk_offer::answer_in_box(tr("native.still.ask")), || {
        who.iter().for_each(|&id| end(id));
        super::gone(program, ENDING)
    });
    match then {
        Then::Renew => println!("native         the earlier game was ended"),
        Then::Nothing => println!("native         the player left the earlier game running; nothing is started"),
        Then::Old => {
            println!("native         it is held on: this start uses the old version");
            crate::sdk_offer::say_in_box(tr("native.still.stays"));
        }
    }
    then
}

fn decide(known: bool, asked: impl FnOnce() -> Option<bool>, end: impl FnOnce() -> bool) -> Then {
    match known.then(asked).flatten() {
        // (Nobody was asked: nothing is ended.)
        None => Then::Old,
        Some(false) => Then::Nothing,
        Some(true) if end() => Then::Renew,
        Some(true) => Then::Old,
    }
}

/// The processes of that very file, and of no other of its name.
fn running(program: &Path) -> Vec<u32> {
    let Ok(program) = program.canonicalize() else { return Vec::new() };
    // SAFETY: a list of its own, closed below; the entry says its size as asked for.
    unsafe {
        let all = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if all == INVALID_HANDLE_VALUE {
            return Vec::new();
        }
        let mut one = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..std::mem::zeroed() };
        let mut found = Vec::new();
        let mut more = Process32FirstW(all, &mut one) != 0;
        while more {
            let id = one.th32ProcessID;
            if id != std::process::id() && file_of(id).and_then(|file| Path::new(&file).canonicalize().ok()).is_some_and(|file| file == program) {
                found.push(id);
            }
            more = Process32NextW(all, &mut one) != 0;
        }
        CloseHandle(all);
        found
    }
}

fn file_of(id: u32) -> Option<std::ffi::OsString> {
    let mut name = [0u16; 1024];
    let mut long = name.len() as u32;
    with(id, PROCESS_QUERY_LIMITED_INFORMATION, |process| {
        // SAFETY: an open process and room for as much as is said.
        unsafe { QueryFullProcessImageNameW(process, 0, name.as_mut_ptr(), &mut long) != 0 }
    })
    .filter(|&said| said)?;
    Some(std::os::windows::ffi::OsStringExt::from_wide(&name[..long as usize]))
}

fn end(id: u32) {
    // SAFETY: a process opened for it, which the player wants ended.
    if with(id, PROCESS_TERMINATE, |process| unsafe { TerminateProcess(process, 0) != 0 }) != Some(true) {
        println!("native         process {id} cannot be ended: {}", std::io::Error::last_os_error());
    }
}

fn with<R>(id: u32, may: u32, does: impl FnOnce(HANDLE) -> R) -> Option<R> {
    // SAFETY: opened and closed here.
    unsafe {
        let process = OpenProcess(may, 0, id);
        (!process.is_null()).then(|| {
            let came = does(process);
            CloseHandle(process);
            came
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_game_is_ended_only_on_the_players_word() {
        let never = || -> bool { panic!("nobody said so") };
        assert_eq!(decide(false, || panic!("there is nothing to ask"), never), Then::Old, "no process of it: another program has the file");
        assert_eq!(decide(true, || None, never), Then::Old, "no box could be shown");
        assert_eq!(decide(true, || Some(false), never), Then::Nothing);
        assert_eq!(decide(true, || Some(true), || true), Then::Renew);
        assert_eq!(decide(true, || Some(true), || false), Then::Old);
    }

    #[test]
    fn a_program_that_runs_is_found_by_its_file_and_ended() {
        let folder = std::env::temp_dir().join(format!("fruki-still-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let (ours, other) = (folder.join("fruki-motor.exe"), folder.join("other.exe"));
        let system = std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32/ping.exe");
        [&ours, &other].into_iter().for_each(|to| drop(std::fs::copy(&system, to).unwrap()));
        let run = |file: &Path| std::process::Command::new(file).args(["-n", "60", "127.0.0.1"]).stdout(std::process::Stdio::null()).spawn().unwrap();
        let (mut one, mut two) = (run(&ours), run(&other));
        let found = running(&ours);
        let held = super::super::runs(&ours);
        found.iter().for_each(|&id| end(id));
        let gone = super::super::gone(&ours, ENDING);
        let other_runs = two.try_wait().unwrap().is_none();
        two.kill().unwrap();
        let _ = (one.wait(), two.wait());
        let left = running(&ours);
        std::fs::remove_dir_all(&folder).unwrap();
        assert_eq!(found, [one.id()]);
        assert!(held && gone && other_runs && left.is_empty());
    }
}
