//! A benchmark as the only module of a run: `FRUKI_MOTOR_BENCH_MODULE` (its full path) and `FRUKI_MOTOR_BENCH_SHA256` (what the
//! file has to be). No folder of mods, no `winmm.dll` beside `fruki-motor.exe`, no MFG Unlocker and no plugin is read
//! then ([`crate::mods`]). The module is VIrage or one with its port interface (`sdk/virage.h`,
//! GPL-3.0-or-later): it is told of the title once the title's image is finished and before any of it runs.
//!
//! What came of it goes to `bench-state.json` in `BENCHMARK_RUN_DIR`, and what the picture is really made with to the
//! file `BENCHMARK_PORT_MANIFEST` names, again whenever that changes. Neither has a path in it. If the file is another
//! one, does not load, does not take the title, or something else is in the process, the title does not start.
//! Without the variable nothing here does anything, and with it the title runs as it does without.

use std::ffi::c_void;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

const PORT: &str = "fruki-motor";

fn version() -> &'static str {
    option_env!("FRUKI_MOTOR_BUILD_ID").unwrap_or("dev").trim()
}

fn variable(name: &str) -> Option<PathBuf> {
    std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from)
}

/// The module this run is for.
pub(crate) fn asked() -> Option<PathBuf> {
    variable("FRUKI_MOTOR_BENCH_MODULE")
}

/// Loads the module and hands it the title, whose image of `size` bytes lies at `base`.
///
/// # Safety
/// The title is mapped there, all of ours is written into it, and nothing of it has run.
#[cfg(windows)]
pub(crate) unsafe fn load(module: &Path, base: usize, size: usize) -> Result<(), String> {
    let wanted = std::env::var("FRUKI_MOTOR_BENCH_SHA256").unwrap_or_default().trim().to_ascii_lowercase();
    // SAFETY: by contract.
    let came = unsafe { windows::load(module, &wanted, base, size) };
    if let Some(dir) = variable("BENCHMARK_RUN_DIR") {
        write(&dir.join("bench-state.json"), &state(&wanted, came.as_ref().err().map(String::as_str)));
    }
    came?;
    tracing::info!("bench: the module {wanted} is loaded and has the title");
    if let Some(file) = variable("BENCHMARK_PORT_MANIFEST") {
        let console = if crate::system::model() == "Xbox Series S" { "series-s" } else { "series-x" };
        let tell = move || {
            let (mut seen, mut told) = (Seen::default(), None);
            loop {
                seen = seen.then(Seen::now());
                if told != Some(seen) {
                    write(&file, &manifest(console, &seen));
                    told = Some(seen);
                }
                std::thread::sleep(Duration::from_secs(1));
            }
        };
        std::thread::Builder::new().name("bench manifest".into()).spawn(tell).map_err(|e| format!("manifest:{}", e.kind()))?;
    }
    Ok(())
}

#[cfg(not(windows))]
pub(crate) unsafe fn load(_module: &Path, _base: usize, _size: usize) -> Result<(), String> {
    Err("load:0".into())
}

/// Whoever reads the file finds the one before or this one, whole.
fn write(file: &Path, text: &str) {
    let beside = file.with_extension("tmp");
    if let Err(e) = std::fs::write(&beside, text).and_then(|()| std::fs::rename(&beside, file)) {
        tracing::warn!(name = ?file.file_name(), "bench: a file is not written: {e}");
    }
}

/// `error` is one of the words of [`windows::load`]; the hash is of the environment and may be anything.
fn state(wanted: &str, error: Option<&str>) -> String {
    let hash: String = wanted.chars().filter(char::is_ascii_hexdigit).collect();
    let error = error.map_or("null".into(), |why| format!("\"{why}\""));
    format!(
        "{{\"schema\":1,\"engine\":\"native\",\"version\":\"{}\",\"module_sha256\":\"{hash}\",\"loaded\":{},\"error\":{error}}}\n",
        version(),
        error == "null",
    )
}

/// What the picture was last seen to be made with; `None`: not seen yet.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Seen {
    render: Option<[u32; 2]>,
    /// What the upscaler made of it, the buffers the window shows, and that window's inside.
    upscaled: Option<[u32; 2]>,
    buffers: Option<[u32; 2]>,
    window: Option<[u32; 2]>,
    upscaler: Option<&'static str>,
    rays: Option<bool>,
    reconstruction: Option<bool>,
    generation: Option<bool>,
    motion_blur: Option<bool>,
}

impl Seen {
    fn now() -> Seen {
        let picture = crate::render::figures::in_effect();
        // (What is not there counts from the first picture on: before, nothing had the chance to be.)
        let drawn = picture.sizes.is_some();
        Seen {
            render: picture.sizes.map(|[w, h, ..]| [w, h]),
            upscaled: picture.sizes.map(|[.., w, h]| [w, h]),
            buffers: crate::panels::lies_over(),
            window: crate::system::window::inside(),
            upscaler: picture.upscaler,
            rays: drawn.then_some(picture.rays),
            reconstruction: drawn.then_some(picture.reconstruction),
            generation: drawn.then_some(picture.generation),
            motion_blur: crate::settings::motion_blur(),
        }
    }

    /// The size the picture is seen in: the smallest it goes through, for where it is brought down it is no longer the
    /// upscaler's. Not known until each of them is.
    fn output(&self) -> Option<[u32; 2]> {
        [self.upscaled?, self.buffers?, self.window?].into_iter().min_by_key(|[w, h]| u64::from(*w) * u64::from(*h))
    }

    /// `now`, and of what it does not say what was known. (While a screen loads nothing is upscaled.)
    fn then(self, now: Seen) -> Seen {
        Seen {
            render: now.render.or(self.render),
            upscaled: now.upscaled.or(self.upscaled),
            buffers: now.buffers.or(self.buffers),
            window: now.window.or(self.window),
            upscaler: now.upscaler.or(self.upscaler),
            rays: now.rays.or(self.rays),
            reconstruction: now.reconstruction.or(self.reconstruction),
            generation: now.generation.or(self.generation),
            motion_blur: now.motion_blur.or(self.motion_blur),
        }
    }
}

/// The upscaler's mode as the settings file names it, else how much of the width is drawn.
fn mode(render: u32, output: u32) -> String {
    const MODES: [(f32, &str); 6] =
        [(1.0, "native"), (0.77, "ultra-quality"), (2.0 / 3.0, "quality"), (0.58, "balanced"), (0.5, "perf"), (1.0 / 3.0, "ultra-perf")];
    let part = render as f32 / output.max(1) as f32;
    MODES.iter().find(|(p, _)| (p - part).abs() < 0.012).map_or_else(|| format!("{:.0}%", part * 100.0), |(_, name)| (*name).into())
}

/// The file VIrage takes a port's settings from (its `docs/port-settings.md`).
fn manifest(console: &str, seen: &Seen) -> String {
    let text = |v: Option<&str>| v.map(|v| format!("\"{v}\""));
    let part = |size: Option<[u32; 2]>, i: usize| size.map(|size| size[i].to_string());
    let output = seen.output();
    let mode = seen.render.zip(seen.upscaled).map(|(render, upscaled)| mode(render[0], upscaled[0]));
    let is = |v: Option<bool>| v.map(|v| v.to_string());
    let all = [
        ("console", text(Some(console))),
        ("render_width", part(seen.render, 0)),
        ("render_height", part(seen.render, 1)),
        ("output_width", part(output, 0)),
        ("output_height", part(output, 1)),
        ("upscaler", text(seen.upscaler)),
        ("upscaler_mode", text(mode.as_deref())),
        ("ray_tracing", is(seen.rays)),
        ("ray_reconstruction", is(seen.reconstruction)),
        ("frame_generation", is(seen.generation)),
        ("motion_blur", is(seen.motion_blur)),
    ];
    let list = |some: &[(&str, Option<String>)]| some.iter().filter_map(|(k, v)| Some(format!("\"{k}\":{}", v.as_ref()?))).collect::<Vec<_>>().join(",");
    let unverified = all.iter().filter(|(_, v)| v.is_none()).map(|(k, _)| *k).collect::<Vec<_>>().join(",");
    let info = [
        ("upscaled_width", part(seen.upscaled, 0)),
        ("upscaled_height", part(seen.upscaled, 1)),
        ("buffers_width", part(seen.buffers, 0)),
        ("buffers_height", part(seen.buffers, 1)),
        ("window_width", part(seen.window, 0)),
        ("window_height", part(seen.window, 1)),
        ("unverified", Some(unverified).filter(|names| !names.is_empty()).map(|names| format!("\"{names}\""))),
    ];
    format!(
        "{{\"schema_version\":1,\"port\":\"{PORT}\",\"version\":\"{}\",\"commit\":\"{}\",\"settings\":{{{}}},\"info\":{{{}}}}}\n",
        version(),
        option_env!("FRUKI_MOTOR_COMMIT").unwrap_or("unknown"),
        list(&all),
        list(&info),
    )
}

/// Microsoft's C++ runtime, which `fruki-motor.exe` puts beside the program where Windows lacks it (its `native/parts.rs`).
const CPP: [&str; 3] = ["vcruntime140.dll", "vcruntime140_1.dll", "msvcp140.dll"];

/// Whether a file in the process is somebody's change of the game: a plugin, one out of a folder for such, or one
/// beside a program of ours (`beside`) under the name of one of Windows' own. What the folders above ours and the
/// player's (`home`) are called says nothing.
fn foreign(file: &Path, beside: &[PathBuf], home: Option<&Path>, windows_has: impl Fn(&str) -> bool) -> bool {
    let lower = |path: &Path| PathBuf::from(path.to_string_lossy().to_ascii_lowercase());
    let Some(name) = file.file_name().map(|n| n.to_string_lossy().to_ascii_lowercase()) else { return false };
    let folder = file.parent().map(lower).unwrap_or_default();
    let ours = beside.iter().map(PathBuf::as_path).chain(home).filter_map(|dir| folder.strip_prefix(lower(dir)).ok());
    let below = ours.min_by_key(|rest| rest.components().count()).unwrap_or(&folder);
    let of_mods = below.components().any(|part| ["mods", "plugins", "mfg", "mfg-unlocker"].iter().any(|name| part.as_os_str() == *name));
    let same = |dir: &PathBuf| lower(dir) == folder;
    let proxy = name.ends_with(".dll") && !CPP.contains(&name.as_str()) && beside.iter().any(same) && windows_has(&name);
    name.ends_with(".asi") || of_mods || proxy
}

/// SHA-256 as text (empty if Windows does not say).
#[cfg(windows)]
fn sum(bytes: &[u8]) -> String {
    crate::session::sum(bytes).iter().flatten().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(windows)]
mod windows {
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use std::os::windows::fs::OpenOptionsExt;

    use windows_sys::Win32::Foundation::{GetLastError, HMODULE};
    use windows_sys::Win32::System::LibraryLoader::{GetModuleFileNameW, GetProcAddress, LoadLibraryW};
    use windows_sys::Win32::System::ProcessStatus::K32EnumProcessModules;
    use windows_sys::Win32::System::Threading::GetCurrentProcess;

    use super::*;

    /// `VirageTitleInfo`.
    #[repr(C)]
    struct TitleInfo {
        struct_size: u32,
        version: u32,
        image_base: usize,
        image_size: u64,
        exe_path: *const u16,
    }

    /// The files in this process.
    fn loaded() -> Vec<PathBuf> {
        let mut all: Vec<HMODULE> = vec![std::ptr::null_mut(); 1024];
        let mut needed = 0;
        // SAFETY: a list of ours with its size in bytes.
        let ok = unsafe { K32EnumProcessModules(GetCurrentProcess(), all.as_mut_ptr(), size_of_val(&*all) as u32, &mut needed) };
        all.truncate(if ok == 0 { 0 } else { needed as usize / size_of::<HMODULE>() });
        let name = |module: HMODULE| {
            let mut path = vec![0u16; 1024];
            // SAFETY: a buffer of ours and its length.
            let n = unsafe { GetModuleFileNameW(module, path.as_mut_ptr(), path.len() as u32) } as usize;
            PathBuf::from(std::ffi::OsString::from_wide(&path[..n]))
        };
        all.into_iter().map(name).collect()
    }

    /// What an error can be the launcher knows: `virage:module_missing`, `virage:hash`, `virage:other_module`, `load:<Windows'
    /// number>`, `no_interface`, `title:<what the module said>`.
    ///
    /// # Safety
    /// As for [`super::load`].
    pub(super) unsafe fn load(module: &Path, wanted: &str, base: usize, size: usize) -> Result<(), String> {
        // Held so until the module is loaded, nobody writes or replaces the file that was looked at.
        const SHARE_READ: u32 = 1;
        let mut file = std::fs::OpenOptions::new().read(true).share_mode(SHARE_READ).open(module).map_err(|_| "virage:module_missing")?;
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes).map_err(|_| "virage:module_missing")?;
        if sum(&bytes) != wanted {
            return Err("virage:hash".into());
        }
        let own: Vec<_> = std::env::current_exe().ok().and_then(|exe| Some(exe.parent()?.to_owned())).into_iter().chain(crate::mods::frukis_folder()).collect();
        let system = variable("SystemRoot").unwrap_or_else(|| r"C:\Windows".into()).join("System32");
        let home = variable("FRUKI_MOTOR_HOME");
        if let Some(other) = loaded().iter().find(|file| foreign(file, &own, home.as_deref(), |name| system.join(name).is_file())) {
            tracing::error!(name = ?other.file_name(), "bench: another module is in the process");
            return Err("virage:other_module".into());
        }
        let path: Vec<u16> = module.as_os_str().encode_wide().chain([0]).collect();
        // SAFETY: a path with its end; the module stays for as long as the process.
        let handle = unsafe { LoadLibraryW(path.as_ptr()) };
        if handle.is_null() {
            // SAFETY: a plain question.
            return Err(format!("load:{}", unsafe { GetLastError() }));
        }
        // SAFETY: a loaded module and names with their end.
        let of = |name: &std::ffi::CStr| unsafe { GetProcAddress(handle, name.as_ptr().cast()) };
        let mapped = of(c"virage_on_title_mapped").ok_or("no_interface")?;
        if let Some(before_exit) = of(c"virage_set_pre_exit_callback") {
            // SAFETY: the module's function, as its header has it; ours stays for as long as the process.
            unsafe {
                let set: extern "C" fn(extern "C" fn(u32, *mut c_void), *mut c_void) -> i32 = std::mem::transmute(before_exit);
                set(ends, std::ptr::null_mut());
            }
        }
        let info = TitleInfo { struct_size: size_of::<TitleInfo>() as u32, version: 1, image_base: base, image_size: size as u64, exe_path: std::ptr::null() };
        // SAFETY: the module's function, as its header has it, with the title of this contract.
        let said = unsafe {
            let mapped: extern "C" fn(*const TitleInfo) -> i32 = std::mem::transmute(mapped);
            mapped(&info)
        };
        if said == 0 { Ok(()) } else { Err(format!("title:{said}")) }
    }

    /// The module ends the process once this has returned: what the title's own end would have written is written here.
    extern "C" fn ends(_code: u32, _: *mut c_void) {
        crate::system::ending::put_away();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_manifest_says_what_was_seen_and_names_the_rest() {
        let seen = Seen { motion_blur: Some(false), ..Seen::default() };
        assert_eq!(
            manifest("series-s", &seen).split_once("\"settings\":").unwrap().1,
            "{\"console\":\"series-s\",\"motion_blur\":false},\"info\":{\"unverified\":\"render_width,render_height,output_width,output_height,upscaler,upscaler_mode,ray_tracing,ray_reconstruction,frame_generation\"}}\n"
        );
        let seen = seen.then(Seen {
            render: Some([1280, 720]),
            upscaled: Some([1920, 1080]),
            buffers: Some([1920, 1080]),
            window: Some([1920, 1080]),
            upscaler: Some("dlss"),
            rays: Some(true),
            reconstruction: Some(false),
            generation: Some(false),
            motion_blur: None,
        });
        assert_eq!(
            manifest("series-s", &seen).split_once("\"settings\":").unwrap().1,
            "{\"console\":\"series-s\",\"render_width\":1280,\"render_height\":720,\"output_width\":1920,\"output_height\":1080,\"upscaler\":\"dlss\",\"upscaler_mode\":\"quality\",\"ray_tracing\":true,\"ray_reconstruction\":false,\"frame_generation\":false,\"motion_blur\":false},\"info\":{\"upscaled_width\":1920,\"upscaled_height\":1080,\"buffers_width\":1920,\"buffers_height\":1080,\"window_width\":1920,\"window_height\":1080}}\n"
        );
        // Two thirds of 3840x2160 on a screen of 1920x1080: the mode is the upscaler's, the output what is seen.
        for buffers in [[3840, 2160], [1920, 1080]] {
            let brought_down = manifest("series-x", &Seen { render: Some([2560, 1440]), upscaled: Some([3840, 2160]), buffers: Some(buffers), ..seen });
            assert!(["\"output_width\":1920,", "\"output_height\":1080,", "\"upscaler_mode\":\"quality\"", "\"upscaled_width\":3840,"].iter().all(|part| brought_down.contains(part)), "{brought_down}");
        }
        assert_eq!(seen.then(Seen::default()), seen, "a loading screen forgets nothing");
        assert_eq!([mode(1920, 1920), mode(1344, 1920), mode(1920, 3840)], ["native", "70%", "perf"]);
    }

    #[test]
    fn only_what_changes_the_game_is_foreign() {
        let beside = [PathBuf::from(r"C:\Fruki\versions\v3")];
        let is = |file: &str| foreign(Path::new(file), &beside, None, |name| ["winmm.dll", "d3d12core.dll"].contains(&name));
        assert!(is(r"C:\fruki\versions\V3\WINMM.dll"), "a proxy beside the program");
        assert!(is(r"C:\Fruki\mods\Trainer.dll") && is(r"C:\Fruki\versions\v3\Other.asi") && is(r"D:\mfg\MFGUnlocker.dll"));
        assert!(!is(r"C:\Windows\System32\winmm.dll") && !is(r"C:\Fruki\versions\v3\SDL3.dll"));
        assert!(!is(r"C:\Fruki\versions\v3\D3D12\D3D12Core.dll"), "the program's own, in its folder");
        assert!(!is(r"C:\Program Files\NVIDIA\overlay.dll"));
    }

    #[test]
    fn what_the_folders_above_ours_are_called_makes_nothing_foreign() {
        let beside = [PathBuf::from(r"D:\Mods\Fruki\native\native"), PathBuf::from(r"D:\Mods\Fruki\native")];
        let home = Path::new(r"E:\plugins\mfg\data");
        let is = |file: &str| foreign(Path::new(file), &beside, Some(home), |name| ["winmm.dll", "msvcp140.dll", "vcruntime140.dll"].contains(&name));
        assert!(!is(r"D:\mods\Fruki\native\nvidia\dlss\nvngx_dlss.dll") && !is(r"d:\Mods\fruki\NATIVE\native\fruki_motor.dll"));
        assert!(!is(r"E:\Plugins\mfg\data\cache\one.dll"));
        assert!(!is(r"D:\Mods\Fruki\native\native\MSVCP140.dll") && !is(r"D:\Mods\Fruki\native\native\vcruntime140.dll"), "put there by fruki-motor.exe");
        // A player's own is, wherever it lies.
        assert!(is(r"D:\Mods\Fruki\native\mods\Trainer.dll") && is(r"E:\plugins\mfg\data\Mods\sub\Trainer.dll") && is(r"D:\Mods\Other\Trainer.dll"));
        assert!(is(r"D:\Mods\Fruki\native\native\Other.asi") && is(r"D:\Mods\Fruki\native\native\winmm.dll"));
        assert!(is(r"D:\Mods\Fruki\native\mfg\winmm.dll") && is(r"D:\Mods\Fruki\native\mods\msvcp140.dll"));
    }

    #[test]
    fn the_state_has_no_more_than_a_hash_and_a_word() {
        assert!(state("ab12", None).ends_with("\"module_sha256\":\"ab12\",\"loaded\":true,\"error\":null}\n"));
        assert!(state("\"C:\\x", Some("hash")).ends_with("\"module_sha256\":\"C\",\"loaded\":false,\"error\":\"hash\"}\n"));
    }

    #[cfg(windows)]
    #[test]
    fn a_file_that_is_another_is_not_loaded() {
        let file = std::env::temp_dir().join(format!("fruki-bench-{}.bin", std::process::id()));
        std::fs::write(&file, b"not a module").unwrap();
        let right = sum(b"not a module");
        // SAFETY: no title is needed: none of these gets as far as to hand one over.
        let came = |file: &Path, hash: &str| unsafe { windows::load(file, hash, 0, 0) };
        assert_eq!(came(&file, "00"), Err("virage:hash".into()));
        assert_eq!(came(&file, &right), Err("load:193".into()), "it is the one, but Windows takes it for no module");
        std::fs::remove_file(&file).unwrap();
        assert_eq!(came(&file, &right), Err("virage:module_missing".into()));
    }
}
