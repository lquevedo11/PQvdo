//! What our program is made of: the command line (`main.rs`) and the library the game's PC program begins in (`apps/game`,
//! docs/PC_SYSTEM.md) are both put together from it.

mod agility;
pub mod census;
mod copyback;
mod first_person_fov;
mod heap_events;
mod hooks;
pub mod inspect;
mod mips;
pub mod mods;
mod pieces;
mod rain;
pub mod run;
mod scene;
pub mod shader;
mod subrender;
pub mod translate;
mod weather;

use std::path::PathBuf;

use anyhow::Result;
use clap::ValueEnum;

/// The process's allocator: mimalloc v3 (3.3.2), whose per-thread heaps
/// keep the translation workers and the recording threads from queueing on
/// the system heap's locks. Only Rust's global allocator goes through
/// mimalloc; the title's CRT `malloc`, `XMemVirtualAlloc`, D3D12 and the
/// driver keep the system's heaps and `VirtualAlloc`.
#[cfg(not(feature = "diagnostics"))]
#[global_allocator]
static HEAP: mimalloc::MiMalloc = mimalloc::MiMalloc;

#[cfg(feature = "diagnostics")]
#[global_allocator]
static HEAP: larp_gpu::Counting<mimalloc::MiMalloc> = larp_gpu::Counting(mimalloc::MiMalloc);

/// mimalloc commit tuning, from DarlingLucia `03ad2d8` (on the MiniXS
/// v2.1 base): purge freed pages after 200 ms instead of v3's 1000 ms and
/// commit page memory on demand, part of the lower commit charge of
/// DarlingLucia's v2.1.1 low-spec preset. Enum ids of `mi_option_e` in the mimalloc v3 the
/// `mimalloc` 0.1.52 / `libmimalloc-sys` 0.1.49 crates build (their default;
/// no `v2` feature here), checked against `c_src/mimalloc/v3/include/mimalloc.h`:
/// `mi_option_purge_delay` = 15, `mi_option_page_commit_on_demand` = 40.
/// Recheck both when bumping `libmimalloc-sys` (v2 has no
/// `page_commit_on_demand`; its option list ends at 38).
#[cfg(windows)]
const MI_OPTION_PURGE_DELAY: i32 = 15;
#[cfg(windows)]
const MI_OPTION_PAGE_COMMIT_ON_DEMAND: i32 = 40;

#[cfg(windows)]
unsafe extern "C" {
    // Exported by the mimalloc library the `mimalloc` crate links (without
    // its `extended` feature the binding is not re-exported).
    fn mi_option_set_default(option: i32, value: std::ffi::c_long);
}

/// Sets mimalloc's defaults (DarlingLucia / MiniXS tuning above). Defaults
/// only: a `MIMALLOC_PURGE_DELAY` / `MIMALLOC_PAGE_COMMIT_ON_DEMAND`
/// environment variable marks its option initialised and still wins.
#[cfg(windows)]
pub fn tune_allocator() {
    // SAFETY: writes mimalloc's option table for valid v3 option ids only.
    unsafe {
        mi_option_set_default(MI_OPTION_PURGE_DELAY, 200);
        mi_option_set_default(MI_OPTION_PAGE_COMMIT_ON_DEMAND, 1);
    }
}

/// The build's identity (`build.rs` `build_id`), kept in the executable as
/// `HUSTLER-BUILD-ID:<id>;` for the release script to check and logged at start.
#[used]
pub static BUILD_ID: &str = concat!("HUSTLER-BUILD-ID:", env!("HUSTLER_BUILD_ID"), ";");

#[derive(Clone, Copy, ValueEnum)]
pub enum Unimplemented {
    Trap,
    Zero,
}

#[derive(Clone, Copy, ValueEnum)]
pub enum Console {
    SeriesX,
    SeriesS,
}

/// Paths given on the command line, or the game directory (`LARP_GAME_DIR`).
pub(crate) fn default_paths(paths: Vec<PathBuf>) -> Result<Vec<PathBuf>> {
    if !paths.is_empty() {
        return Ok(paths);
    }
    let game = larp_core::Config::load()?.game_dir;
    anyhow::ensure!(game.is_some(), "no paths given and LARP_GAME_DIR is not set");
    Ok(game.into_iter().collect())
}

/// The beginning of the game's PC program: everything of ours is set up on its first thread; returns where the program goes on, at the
/// game's own beginning. Ends the process, and says why, when it cannot.
pub fn begin() -> usize {
    #[cfg(windows)]
    tune_allocator();
    larp_core::logging::init();
    tracing::info!(build = std::hint::black_box(BUILD_ID), "hustler build, in the game's own program");
    larp_tracy::thread_name("larp-main");
    let why = match std::panic::catch_unwind(run::begin) {
        Ok(Ok(at)) => return at,
        Ok(Err(e)) => format!("{e:#}"),
        // (What it was stands in the panic's own message.)
        Err(_) => "something of ours failed while starting".to_owned(),
    };
    tracing::error!("the game cannot start: {why}");
    eprintln!("the game cannot start: {why}");
    std::process::exit(1)
}
