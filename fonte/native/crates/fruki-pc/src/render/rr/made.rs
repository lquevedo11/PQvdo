//! The raw forms of the programs behind the reflections, for a start that finds them missing.
//!
//! `fruki-motor.exe` makes them before play for players who want raw reflections. A game that starts itself again, because a row of the menu asks for it,
//! doesn't come by there: whoever had just turned them on had to close the game and start it anew. So `fruki-motor.exe` leaves word how it is asked.
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// `fruki-motor.exe`, the game's program and what the forms are made for, with `|` between them.
const BY: &str = "FRUKI_MOTOR_NATIVE_RAW_BY";
/// It takes some seconds. The game does not wait for ever for something it can do without.
const PATIENCE: Duration = Duration::from_secs(90);

/// Has `pack` made if the player wants raw reflections and it isn't there.
pub(in crate::render) fn if_wanted(pack: &Path) {
    if !super::raw_wanted() || pack.is_file() {
        return;
    }
    let Some(by) = std::env::var(BY).ok().filter(|by| !by.is_empty()) else { return };
    let since = Instant::now();
    match ask(&by, pack, PATIENCE) {
        Ok(()) => tracing::info!("Ray Reconstruction: the raw forms of the programs behind the reflections were made now, in {:.1} s", since.elapsed().as_secs_f32()),
        Err(why) => tracing::warn!("Ray Reconstruction: no raw forms of the programs behind the reflections: {why}"),
    }
}

fn ask(by: &str, pack: &Path, patience: Duration) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let mut by = by.splitn(3, '|');
    let (Some(maker), Some(game), Some(build)) = (by.next(), by.next(), by.next()) else { return Err("it is not known who makes them".into()) };
    let folder = pack.parent().ok_or("they have no folder")?;
    let mut other = Command::new(maker);
    other.arg("native-raw").arg(game).arg(folder).arg(build).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).creation_flags(CREATE_NO_WINDOW);
    let mut other = other.spawn().map_err(|e| format!("starting {maker}: {e}"))?;
    let since = Instant::now();
    let ended = loop {
        match other.try_wait().map_err(|e| e.to_string())? {
            Some(ended) => break ended,
            None if since.elapsed() >= patience => {
                let _ = other.kill();
                let _ = other.wait();
                return Err(format!("they were not made within {} s", patience.as_secs()));
            }
            None => std::thread::sleep(Duration::from_millis(50)),
        }
    };
    if ended.success() && pack.is_file() { Ok(()) } else { Err(format!("they were not made ({ended})")) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whoever_is_named_makes_them() {
        let at = std::env::temp_dir().join(format!("fruki raw made {}", std::process::id()));
        let _ = std::fs::remove_dir_all(&at);
        std::fs::create_dir_all(&at).unwrap();
        let pack = at.join("render.raw.pack");
        let maker = |name: &str, text: &str| {
            let file = at.join(name);
            std::fs::write(&file, text).unwrap();
            format!("{}|D:\\the game\\game.exe|0f nvidia-32", file.display())
        };
        let long = Duration::from_secs(60);
        assert!(ask("nobody", &pack, long).is_err() && ask(r"C:\there is no such program.exe|a|b", &pack, long).is_err());
        assert!(ask(&maker("fails.cmd", "@exit /b 1\r\n"), &pack, long).unwrap_err().contains("not made"));
        assert!(ask(&maker("lies.cmd", "@exit /b 0\r\n"), &pack, long).is_err(), "nothing is there");
        assert!(ask(&maker("slow.cmd", "@ping -n 20 127.0.0.1 >nul\r\n"), &pack, Duration::from_millis(300)).unwrap_err().contains("within"));
        // (It writes down what it was given, in the folder it was given.)
        ask(&maker("makes.cmd", "@echo %1 %2 %4> \"%~3\\render.raw.pack\"\r\n@exit /b 0\r\n"), &pack, long).unwrap();
        let said = std::fs::read_to_string(&pack).unwrap();
        assert!(said.contains("native-raw") && said.contains(r"D:\the game\game.exe") && said.contains("0f nvidia-32"), "{said}");
        let _ = std::fs::remove_dir_all(&at);
    }
}
