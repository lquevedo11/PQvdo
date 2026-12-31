//! What mods put beside `fruki-motor.exe` for the game does not reach the launcher.
#![cfg(all(windows, target_env = "msvc"))]

use std::path::Path;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn SetErrorMode(mode: u32) -> u32;
}

/// A `dxgi.dll` without what the launcher asks of Windows' own: Windows refused the start before the first line of ours ran.
#[test]
fn a_foreign_dxgi_beside_it_does_not_stop_the_start() {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("files-of-others");
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    let ours = folder.join("fruki-motor.exe");
    std::fs::hard_link(env!("CARGO_BIN_EXE_fruki-motor"), &ours).unwrap();
    let windows = std::env::var_os("SystemRoot").unwrap();
    for name in ["dxgi.dll", "xinput1_4.dll"] {
        std::fs::copy(Path::new(&windows).join("System32").join("version.dll"), folder.join(name)).unwrap();
    }
    // (SEM_FAILCRITICALERRORS, which the program started inherits: a refusal is its exit code, not a window somebody has to close.)
    unsafe { SetErrorMode(1) };
    let run = std::process::Command::new(&ours).arg("--version").current_dir(&folder).output().unwrap();
    assert!(run.status.success(), "{:?}", run.status);
    assert!(String::from_utf8_lossy(&run.stdout).contains("fruki"), "{run:?}");
    let _ = std::fs::remove_dir_all(&folder);
}
