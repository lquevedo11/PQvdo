use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

use crate::{Console, Unimplemented};

#[path = "gi_ultra.rs"]
mod gi_ultra;

/// What a start is asked for (the command line's `run`).
pub struct Options {
    pub unimplemented: Unimplemented,
    pub strict: bool,
    pub execute: bool,
    pub console: Console,
    pub stream_budget: Option<u64>,
    pub card_budget: Option<u64>,
    pub title_args: Vec<String>,
}

/// The game's program in this process, before anything of it has run.
struct Program {
    cfg: larp_core::Config,
    /// The file it was dumped to.
    exe: PathBuf,
    image: larp_loader::LoadedImage,
    /// The original file's.
    hash: blake3::Hash,
}

/// Ready to begin: what it needs is bound and every hook placed.
struct Ready {
    image: larp_loader::LoadedImage,
    dlls: Vec<(String, larp_loader::LoadedImage)>,
    /// What our set-up asked of the system for as long as the game runs.
    held: (SleepInhibitGuard, PadReleaseGuard),
}

// Issue #121 / #96: prevent Windows display sleep and screensavers while playing
// (especially on gamepad / cutscenes where no mouse/keyboard events arrive).
struct SleepInhibitGuard;
impl Drop for SleepInhibitGuard {
    fn drop(&mut self) {
        unsafe extern "system" {
            fn SetThreadExecutionState(es_flags: u32) -> u32;
        }
        const ES_CONTINUOUS: u32 = 0x8000_0000;
        // SAFETY: resets this thread's execution-state request on exit.
        unsafe {
            SetThreadExecutionState(ES_CONTINUOUS);
        }
    }
}

struct PadReleaseGuard;
impl Drop for PadReleaseGuard {
    fn drop(&mut self) {
        larp_hle::modules::gameinput::shutdown();
    }
}

/// The game run by our own program: a copy of its exe is mapped like a library and begun on a thread of its own.
pub fn run(exe: &Path, options: &Options) -> Result<()> {
    // A title that relaunched itself: the old process must be gone first.
    larp_hle::modules::lifecycle::wait_for_previous();
    let cfg = larp_core::Config::load()?;
    let original = std::fs::read(exe).with_context(|| format!("reading {}", exe.display()))?;
    let mut prepared = larp_loader::prepare(&original)?;
    let hash = prepared.original_hash;
    repair_gi(&hash.to_hex(), &prepared.info, &mut prepared.bytes);
    let image = larp_loader::load(&prepared, &cfg.cache_subdir("images")?)?;
    // The program is mapped from the copy `load` wrote: the file's bytes
    // and their patched copy are not read again, and were held for the
    // whole run (two blocks of 114.7 MB each for the title, in
    // physical memory: one run's memory map).
    drop(prepared);
    drop(original);
    let Some(ready) = set_up(Program { cfg, exe: exe.to_owned(), image, hash }, options)? else { return Ok(()) };
    let Ready { image, dlls, held } = ready;
    // SAFETY: imports are bound; from here on we run title code.
    let main = unsafe { std::sync::Arc::new(image).spawn_main(dlls, larp_hle::modules::placement::title_thread)? };
    let code = main
        .join()
        .map_err(|_| anyhow::anyhow!("title main thread panicked"))??;
    // A direct entry-point return bypasses the CRT exit hook. Drain before
    // the loader's atexit handler ends the other threads.
    larp_hle::modules::lifecycle::drain_saves();
    println!("title exited with {code}");
    drop(held);
    Ok(())
}

/// The start of the game's own PC program (`hustler_pc::system::program`), on the thread Windows began it with: returns where it goes on, at
/// the game's own beginning.
pub fn begin() -> Result<usize> {
    larp_hle::modules::lifecycle::wait_for_previous();
    hustler_pc::system::after_the_one_before();
    let own = hustler_pc::system::program::own().context("this program is not one `hustler pc-program` made")?;
    let cfg = larp_core::Config::load()?;
    // The game's folder: the one named, else the program's own.
    let beside = || std::env::current_exe().ok().and_then(|exe| exe.parent().map(Path::to_path_buf));
    let folder = cfg.game_dir.clone().or_else(beside).context("no game folder")?;
    let exe = folder.join("game_scarlett_master.exe");
    crate::mods::start_ultrawide(Some(&folder));
    crate::mods::load_mods();
    let image = larp_loader::own_program(own.info, exe.clone())?;
    // The command line is the game's own. (A game that starts itself anew puts its arguments behind `--`.)
    let all: Vec<String> = std::env::args().skip(1).collect();
    let title_args = all.rsplit(|a| a == "--").next().unwrap_or_default().to_vec();
    let options = Options {
        unimplemented: Unimplemented::Trap,
        strict: false,
        execute: true,
        console: Console::SeriesX,
        stream_budget: None,
        card_budget: None,
        title_args,
    };
    let program = Program { cfg, exe, image, hash: blake3::Hash::from_bytes(own.hash) };
    let ready = set_up(program, &options)?.context("nothing to run")?;
    // (They last as long as the process: the game ends it.)
    std::mem::forget(ready.held);
    // SAFETY: everything is bound; this is the thread the game's own beginning runs on.
    unsafe { ready.image.enter(&ready.dlls, larp_hle::modules::placement::title_thread) }
}

/// Writes the game's PC program (`hustler_pc::system::program`), unless it is there already.
pub fn make_program(exe: &Path, out: &Path) -> Result<()> {
    larp_core::ensure_outside_repo(out)?;
    let mut bytes = std::fs::read(exe).with_context(|| format!("reading {}", exe.display()))?;
    let hash = blake3::hash(&bytes);
    repair_gi(&hash.to_hex(), &larp_pe::ImageInfo::parse(&bytes)?, &mut bytes);
    use hustler_pc::system::program;
    let made = program::make(&bytes, *hash.as_bytes(), &program::windows_has).map_err(anyhow::Error::msg)?;
    println!("asks Windows for {} functions, us for {}", made.from_windows, made.from_us);
    if std::fs::read(out).is_ok_and(|there| there == made.bytes) {
        println!("{} is up to date", out.display());
        return Ok(());
    }
    let new = out.with_extension("new");
    std::fs::write(&new, &made.bytes).with_context(|| format!("writing {}", new.display()))?;
    std::fs::rename(&new, out).with_context(|| format!("renaming to {}", out.display()))?;
    println!("wrote {} ({} bytes)", out.display(), made.bytes.len());
    Ok(())
}

/// Patch only a private copy of the file. The original hash selects the
/// supported image, and both ends of the table must be file-backed.
fn repair_gi(hash: &str, info: &larp_pe::ImageInfo, bytes: &mut [u8]) {
    if hash != gi_ultra::BUILD {
        return;
    }
    let start = info.rva_to_file_offset(gi_ultra::TABLE);
    let end = info.rva_to_file_offset(gi_ultra::TABLE + gi_ultra::SIZE as u32 - 1);
    let table = start.zip(end).and_then(|(lo, hi)| bytes.get_mut(lo as usize..=hi as usize));
    if table.is_some_and(gi_ultra::repair) {
        tracing::info!("reflections: restored finite Ultra GI ranges in the prepared image");
    } else {
        tracing::warn!("reflections: unrecognized GI table, leaving ranges unchanged");
    }
}

/// Everything between the game's program being in this process and its beginning; `None` when it is not to be run.
fn set_up(program: Program, options: &Options) -> Result<Option<Ready>> {
    use larp_hle::{HleResolver, HostPolicy};
    use larp_loader::{BindReport, UnimplementedPolicy, WithTitleDlls};

    let Program { cfg, exe, image, hash: original_hash } = program;
    let exe = exe.as_path();
    let Options { stream_budget, card_budget, .. } = *options;
    let hash = original_hash.to_hex();
    match larp_game::identify(&hash) {
        Some(build) => println!("build          {} ({hash})", build.label),
        None => println!("build          unknown ({hash})"),
    }
    let images = cfg.cache_subdir("images")?;
    larp_hle::modules::d3d12x::use_shader_cache(cfg.cache_subdir("shaders")?);
    // Our replacement shaders, before the title starts.
    larp_hle::modules::d3d12x::shader_replace::open().map_err(anyhow::Error::msg)?;
    // With `LARP_PC_SYSTEM=1` (docs/PC_SYSTEM.md) the game's memory and its files are not this layer's.
    let own_system = hustler_pc::system::wanted();
    // The textures kept as they are once unpacked, beside the translations.
    let unpacked = cfg.cache_subdir("dstorage")?;
    if !own_system {
        larp_hle::modules::dstorage::use_cache(unpacked.clone());
    }
    // The title's watchdog is fed while a draw or dispatch waits for its
    // pipeline (`larp_gpu::pipeline`, "wait for every pipeline").
    if let Some(heartbeat) = larp_loader::watchdog_heartbeat(image.base(), &original_hash) {
        larp_hle::modules::d3d12x::feed_watchdog_at(heartbeat);
    }
    larp_hle::runtime::set_main_image(image.base());
    larp_hle::runtime::set_image_path(image.base(), exe);
    larp_hle::modules::kernel::set_title_args(exe, &options.title_args);
    println!(
        "mapped at      {:#x} (preferred {:#x})",
        image.base(),
        image.info().image_base
    );
    let resolver = HleResolver::new(if options.strict {
        HostPolicy::none()
    } else {
        HostPolicy::default()
    });
    let wanted = |dll: &str| title_dll(&resolver.host, dll);
    let title_dir = exe.parent().unwrap_or(Path::new("."));
    // A missing manifest leaves id 0 and no storage quota.
    let manifest =
        std::fs::read_to_string(title_dir.join("MicrosoftGame.config")).unwrap_or_default();
    let title = larp_hle::runtime::Title::from_manifest(&manifest);
    let storage = cfg.data_subdir(&format!("{:08X}/storage", title.id))?;
    println!(
        "title          {:08X}, storage {} ({} MB)",
        title.id,
        storage.display(),
        title.storage_bytes >> 20
    );
    // The console's fixed drives: the package as `G:`, temporary files `T:`.
    larp_hle::modules::files::mount_at('G', title_dir);
    let temp = cfg.data_subdir(&format!("{:08X}/temp", title.id))?;
    larp_hle::modules::files::mount_at('T', &temp);
    larp_hle::runtime::set_title(larp_hle::runtime::Title { storage, ..title });
    larp_hle::console::set(match options.console {
        Console::SeriesX => larp_hle::console::Console::SeriesX,
        Console::SeriesS => larp_hle::console::Console::SeriesS,
    });
    println!("console        {}", larp_hle::console::current().name());
    larp_hle::cardmem::ask(card_budget.map(|mb| mb << 20));
    let dlls = larp_loader::load_title_dlls(image.info(), title_dir, &images, &wanted)?;
    for (name, dll) in &dlls {
        println!("title dll      {name} at {:#x}", dll.base());
        larp_hle::runtime::set_image_path(dll.base(), &title_dir.join(name));
    }

    let policy = match options.unimplemented {
        Unimplemented::Trap => UnimplementedPolicy::Trap,
        Unimplemented::Zero => UnimplementedPolicy::ReturnZero,
    };
    let with_dlls = WithTitleDlls {
        inner: &resolver,
        dlls: &dlls,
    };
    let show = |name: &str, report: BindReport| {
        println!(
            "bound          {name}: {} hle, {} host, {} title, {} missing",
            report.hle,
            report.host,
            report.title,
            report.missing.len()
        );
        for m in &report.missing {
            println!("  missing      {}!{}", m.dll, m.symbol);
        }
    };
    for (name, dll) in &dlls {
        show(name, dll.bind_imports(&with_dlls, policy)?);
    }
    let exe_name = exe.file_name().unwrap_or_default().to_string_lossy();
    show(&exe_name, image.bind_imports(&with_dlls, policy)?);
    if !options.execute {
        println!("not executing (pass --execute to start the title)");
        return Ok(None);
    }
    if !own_system {
        // Host device creation (including upscaler setup) can map driver caches
        // before the title has a chance to reserve its 32-bit graphics heap.
        larp_hle::modules::xmem::reserve_low4g_cushion();
    }
    let sleep_guard = {
        unsafe extern "system" {
            fn SetThreadExecutionState(es_flags: u32) -> u32;
        }
        const ES_CONTINUOUS: u32 = 0x8000_0000;
        const ES_SYSTEM_REQUIRED: u32 = 0x0000_0001;
        const ES_DISPLAY_REQUIRED: u32 = 0x0000_0002;
        // SAFETY: Win32 kernel32 call with valid documented flags.
        unsafe {
            SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED);
        }
        SleepInhibitGuard
    };
    // On-screen button prompts (PC keyboard key caps, PlayStation, or stock Xbox):
    //   LARP_PROMPTS env var overrides; otherwise `Prompts` in `bindings.ini`
    //   (`auto` selects PC keyboard key caps whenever `bindings.ini` is active).
    // (With the system ours they are `hustler_input`'s, and so are the pads, the keyboard and the mouse below.)
    if !own_system {
        use larp_game::prompts::Style;
        use larp_hle::modules::gameinput::mnk::{self, PromptMode};
        let env_style = std::env::var("LARP_PROMPTS")
            .ok()
            .map(|s| s.trim().to_ascii_lowercase());
        enum SelectedPrompts {
            Auto,
            Fixed(Style),
            Off,
        }
        let selected = match env_style.as_deref() {
            Some("0" | "off" | "xbox" | "none") => SelectedPrompts::Off,
            Some("playstation" | "ps" | "dualsense") => SelectedPrompts::Fixed(Style::PlayStation),
            Some("keys" | "keycaps" | "keyboard" | "kb") => SelectedPrompts::Fixed(Style::KeyCaps),
            Some("auto") => SelectedPrompts::Auto,
            _ => match mnk::prompt_mode() {
                PromptMode::Auto => SelectedPrompts::Auto,
                PromptMode::Keys => SelectedPrompts::Fixed(Style::KeyCaps),
                PromptMode::PlayStation => SelectedPrompts::Fixed(Style::PlayStation),
                PromptMode::Xbox => SelectedPrompts::Off,
            },
        };
        if mnk::enabled() {
            larp_game::prompts::use_bound_keys(mnk::bound_keys());
        }
        if let Some(b) = larp_game::identify(&hash) {
            match selected {
                SelectedPrompts::Auto => {
                    let at_start = if larp_hle::modules::gameinput::playstation::connected() {
                        Some(Style::PlayStation)
                    } else if larp_hle::modules::gameinput::xinput_connected() {
                        None
                    } else if mnk::enabled() {
                        Some(Style::KeyCaps)
                    } else {
                        None
                    };
                    let pick: larp_game::prompts::hook::Pick = Box::new(move || {
                        use larp_hle::modules::gameinput::LastInput;
                        match larp_hle::modules::gameinput::last_input() {
                            None => at_start,
                            Some(LastInput::KeyboardMouse) => Some(Style::KeyCaps),
                            Some(LastInput::PlayStationPad) => Some(Style::PlayStation),
                            Some(LastInput::Pad) => None,
                        }
                    });
                    // SAFETY: image is mapped and no title threads run yet.
                    match unsafe {
                        larp_game::prompts::hook::install(
                            &image,
                            b.key_prompts,
                            vec![Style::KeyCaps, Style::PlayStation],
                            pick,
                        )
                    } {
                        Ok(()) => println!("prompts        live auto (KBM / PlayStation / Xbox): hook placed"),
                        Err(refused) => println!("prompts        live auto: {refused}"),
                    }
                }
                SelectedPrompts::Fixed(style) => {
                    let label = match style {
                        Style::PlayStation => "PlayStation symbols",
                        Style::KeyCaps => "Keyboard key caps",
                    };
                    let pick: larp_game::prompts::hook::Pick = Box::new(move || Some(style));
                    // SAFETY: image is mapped and no title threads run yet.
                    match unsafe {
                        larp_game::prompts::hook::install(&image, b.key_prompts, vec![style], pick)
                    } {
                        Ok(()) => println!("prompts        {label}: hook placed"),
                        Err(refused) => println!("prompts        {label}: {refused}"),
                    }
                }
                SelectedPrompts::Off => {}
            }
        }
    }
    // M-A stage (b1): the PC renderer's queue provider, before anything makes the host device. Nothing without
    // LARP_PC_QUEUES=1 (`docs/PC_QUEUES.md`).
    hustler_pc::install_queues();
    // DualSense adaptive triggers, R2 notch, PS5 rumble curve, light bar and
    // USB haptics (ported from larpcity/larp #1525/#1380/#1672): hooks into
    // the title before it runs, and their release when `run` returns.
    if !own_system {
        larp_hle::modules::gameinput::install_dualsense_triggers();
    }
    let pad_release = PadReleaseGuard;
    // Which processors title threads run on, before anything starts one.
    larp_hle::modules::placement::start();
    // The settings file before the hooks that read it.
    larp_hle::settings::load(larp_hle::runtime::title().settings_file());
    larp_loader::report_crashes();
    if std::env::var_os("LARP_PARACHUTE_GUARD").is_some_and(|value| value == "1") {
        if larp_loader::enable_parachute_guard(&hash, image.base()) {
            tracing::info!("parachute mission guard enabled");
        } else {
            tracing::warn!("parachute mission guard unavailable for this title image");
        }
    }
    larp_loader::log_crashes_to(temp.with_file_name("crashes.log"));
    larp_hle::modules::kernel::report_host_aborts();
    larp_hle::modules::kernel::save_pipelines_on_console_close();
    larp_hle::runtime::use_console_timers();
    // Every thread's stack when the title stops for good (the stall observer).
    larp_hle::modules::d3d12x::stacks_at_stall(larp_loader::dump_stacks);
    #[cfg(feature = "diagnostics")]
    diagnostics();
    // Before any hook: it aims the title's instructions at moved arrays, and a detour's copy of some would not follow.
    crate::subrender::recording_threads(&hash, image.base());
    // Under `LARP_PC_RENDER=1` (`docs/PC_RENDER.md`) the engine's graphics functions are the PC renderer's: what would aim its buffers, copies,
    // lists and structures for rays at this layer's own books stays out.
    let pc_render = hustler_pc::render::wanted();
    if pc_render {
        // The card and its device, before anything asks for one.
        hustler_pc::render::card().map_err(anyhow::Error::msg)?;
    } else {
        bvh_builder(&image, &hash)?;
    }
    // 12-22. How much of the output the title draws itself. Nothing without LARP_PC_SCALE.
    if larp_game::hooks::hooks(&hash).is_some_and(|h| h.upscaler_mode.is_some()) {
        // SAFETY: this is the mapped image for this hash, before the title runs.
        unsafe { hustler_pc::scale::install(image.base()) }.map_err(anyhow::Error::msg)?;
    }
    if !pc_render {
        crate::hooks::constant_uploads(&hash, image.base(), image.info().size_of_image as usize);
    }
    crate::hooks::fence_wait(&hash, image.base());
    if own_system {
        // The sound's waves, streams and reverb are ours, and so are the two changes the other sound needs.
        // SAFETY: the image matches the original hash and the title has not started.
        unsafe { hustler_sound::install(image.base(), hustler_sound::Host::from_env()) }.map_err(anyhow::Error::msg)?;
        crate::hooks::back_buffers(&hash, image.base());
    } else {
        crate::hooks::spatial_audio_init(&hash, image.base());
        // SAFETY: as above.
        unsafe { crate::hooks::audio_mix_unlock(&hash, image.base()) };
        crate::hooks::capacities(&hash, image.base());
    }
    // SAFETY: this is the mapped image for this hash, before the title runs.
    unsafe { crate::hooks::range_allocator(&hash, image.base()) };
    if pc_render {
        // (The engine's own lists stay empty then: no threads of the old layer's to translate them.)
        // SAFETY: Windows orders the reads and writes of a process's environment itself.
        unsafe { std::env::set_var("LARP_DEFER_LISTS", "0") };
    } else {
        crate::pieces::install(&hash, image.base()).map_err(anyhow::Error::msg)?;
    }
    if !own_system {
        crate::hooks::stream_pager(&hash, image.base(), stream_budget.map(|mb| mb << 20)).map_err(anyhow::Error::msg)?;
    }
    crate::mips::install(&hash, image.base()).map_err(anyhow::Error::msg)?;
    if !own_system {
        crate::hooks::streamed_final(&hash, image.base());
    }
    if !own_system {
        larp_hle::mouselook::install_for(&hash, image.base());
        larp_hle::vehicle::install_for(&hash, image.base());
        larp_hle::native_actions::install_for(&hash, image.base());
    }
    crate::hooks::render_phases(&hash, image.base());
    if !pc_render {
        crate::hooks::render_phases_create(&hash, image.base());
    }
    crate::hooks::reflex(&hash, image.base());
    crate::hooks::global_tables(&hash, image.base());
    if !pc_render {
        crate::hooks::descriptor_tables(&hash, image.base());
    }
    if !pc_render {
        crate::hooks::wcheap_final(&hash, image.base());
    }
    let rr_at_start = dlss(&hash, &image)?;
    // The upscaler is optional. The GPU is required for CPU-addressed
    // textures, including the first water readback. Stop before spawn_main
    // with the original initialization error instead of aborting there.
    larp_gpu::require_gameplay_device().map_err(anyhow::Error::msg)?;
    apply_denoiser_patches(&hash, image.base(), rr_at_start);
    if !pc_render {
        // (Ours gives the places back by its own frames: `render/given_back.rs`.)
        crate::hooks::view_pool_free(&hash, image.base());
    }
    crate::hooks::stream_band_choice(&hash, image.base());
    crate::hooks::settings(&hash, image.base());
    crate::hooks::first_person(&hash, image.base());
    crate::hooks::turn_limit(&hash, image.base());
    crate::hooks::population(&hash, image.base());
    crate::hooks::aim_vignette(&hash, image.base());
    crate::hooks::rain_height_range(&hash, image.base());
    crate::weather::install(&hash, image.base());
    crate::rain::install(&hash, image.base(), image.info().size_of_image as usize, crate::weather::installed());
    if pc_render {
        // The whole frame (it brings the passes below along).
        hustler_pc::render::install(&hash, image.base()).map_err(anyhow::Error::msg)?;
    } else {
        crate::copyback::install(&hash, image.base()).map_err(anyhow::Error::msg)?;
        // M-B: the water query step on the native PC module. Nothing without
        // LARP_PC_WATER=1 or LARP_PC_WATER_CHECK=1 (`docs/PC_WATER.md`).
        hustler_pc::install(&hash, image.base());
        // M-B2: the sky transmittance LUT pass (LARP_PC_SKYLUT, LARP_PC_SKYLUT_CHECK).
        hustler_pc::install_skylut(&hash, image.base());
    }
    crate::hooks::mip_counts(&hash, image.base());
    // 12-20. The test harness's scenes (`LARP_SCENE=<file>`): nothing is done without it.
    crate::scene::install(&hash, image.base(), image.info(), &temp);
    #[cfg(feature = "diagnostics")]
    crate::hooks::speech(&hash, image.base());
    if !pc_render {
        crate::hooks::video_planes(&hash, image.base());
        crate::heap_events::heap_events(&hash, image.base());
    }
    if own_system {
        system(&hash, image.base(), stream_budget, [title_dir, &temp, &unpacked, &images])?;
        let host = hustler_input::Host {
            image: image.clone(),
            frame: larp_gpu::frame::current,
            world_drawn: larp_gpu::frame::world_drawn,
            held_out: larp_hle::modules::gameinput::hands_are_off,
        };
        // SAFETY: the image matches the original hash and the title has not started.
        unsafe { hustler_input::install(image.base(), host) }.map_err(anyhow::Error::msg)?;
    }
    // What the game asks of the system is counted: nothing without LARP_PC_CENSUS=<file>.
    let programs: Vec<_> = std::iter::once((&*exe_name, &image)).chain(dlls.iter().map(|(name, dll)| (&**name, dll))).collect();
    hustler_pc::system::census::install(&programs).map_err(anyhow::Error::msg)?;
    let late = LateDlls {
        host: resolver.host.clone(),
        title_dir: title_dir.to_owned(),
        cache_dir: images,
        policy,
        mapped: std::sync::Mutex::new(dlls.clone()),
        lock: LoaderLock::default(),
    };
    larp_hle::runtime::set_title_dll_loader(Box::new(move |file| {
        late.load(file, show).map_err(|e| format!("{e:#}"))
    }));
    Ok(Some(Ready { image, dlls, held: (sleep_guard, pad_release) }))
}

/// How many bytes of unpacked textures are kept (`LARP_DSTORAGE_CACHE_GB`, 20 of them unless it is set); 0: none.
fn unpacked_bytes() -> u64 {
    std::env::var("LARP_DSTORAGE_CACHE_GB").ok().and_then(|gb| gb.trim().parse::<u64>().ok()).unwrap_or(20).saturating_mul(1 << 30)
}

/// The game's side of the system (docs/PC_SYSTEM.md): its services (saves, the player, work in the background, what the game and the machine
/// are), its memory and its files.
fn system(hash: &str, base: usize, stream_budget: Option<u64>, folders: [&Path; 4]) -> Result<()> {
    use hustler_pc::system;
    let title = larp_hle::runtime::title();
    let owned = std::env::var("LARP_OWNED").or_else(|_| std::env::var("LARP_XSTORE_LOCAL_DURABLE_IDS")).unwrap_or_default();
    let game = system::Game {
        id: title.id,
        folder: folders[0].to_owned(),
        temporary: folders[1].to_owned(),
        unpacked: Some((folders[2].to_owned(), unpacked_bytes())).filter(|&(_, bytes)| bytes != 0),
        saves: title.saves(),
        storage: title.storage.clone(),
        storage_bytes: title.storage_bytes,
        model: larp_hle::console::current().name(),
        owned: owned.split(',').map(|id| id.trim().to_owned()).filter(|id| !id.is_empty()).collect(),
        copies: folders[3].to_owned(),
        answers: hustler_input::imports().into_iter().chain(hustler_sound::imports()).collect(),
        messages: |window, message, wparam, lparam| hustler_input::window_message(window as isize, message, wparam, lparam),
        stop: hustler_input::shut_down,
        says: hustler_sound::line,
        stream_budget: stream_budget.map(|mb| mb << 20),
    };
    // SAFETY: the program mapped there, by the hash of its file; nothing of it runs yet.
    unsafe { system::install(hash, base, game) }.map_err(anyhow::Error::msg)
}

/// The title's calls into the console's ray-tracing structure builder
/// (`XboxBvhBuilder.dll`) go to `larp_gpu::bvh`, which answers the prebuild with the host's
/// sizes and the build, rehydrate and copy calls with host structures alone (the prebuild with
/// the DLL's own when the host has no ray tracing), and the title's structure memory is the
/// layer's buffers (`crate::hooks::bvh_memory`). Only if all four imports are there and both
/// memory functions are detoured; else no import is touched (a detour placed runs the function
/// as it was), and nothing builds the title's structures.
fn bvh_builder(image: &larp_loader::LoadedImage, hash: &str) -> Result<()> {
    use larp_hle::bvh;
    const DLL: &str = "xboxbvhbuilder";
    const PREBUILD: &str = "?GetRaytracingAccelerationStructurePrebuildInfo@XboxBvhBuilder@@";
    let imports = [
        (PREBUILD, bvh::prebuild as *const () as usize),
        ("?BuildRaytracingAccelerationStructureBatched2X@XboxBvhBuilder@@", bvh::build as *const () as usize),
        ("?RehydrateRaytracingAccelerationStructureBatched2X@XboxBvhBuilder@@", bvh::rehydrate as *const () as usize),
        ("?CopyRaytracingAccelerationStructure@XboxBvhBuilder@@", bvh::copy as *const () as usize),
    ];
    // All four first: one missing, or bound to nothing (the prebuild's is called without host
    // ray tracing), leaves every slot as it was.
    let bound = |symbol: &str| image.bound_import(DLL, symbol).is_some_and(|(_, at)| at != 0);
    if let Some((missing, _)) = imports.iter().find(|(symbol, _)| !bound(symbol)) {
        tracing::warn!("hook: none for the ray-tracing structure builder: no bound import {missing}");
        return Ok(());
    }
    if !crate::hooks::bvh_memory(hash, image.base()) {
        tracing::warn!("hook: none for the ray-tracing structure builder: its structure memory's functions are not detoured");
        return Ok(());
    }
    let mut console_prebuild = 0;
    for (symbol, entry) in imports {
        let original = image.hook_import(DLL, symbol, entry)?;
        if symbol == PREBUILD {
            console_prebuild = original.unwrap_or(0);
        }
        tracing::debug!("hook: {symbol} (host ray tracing)");
    }
    bvh::now_hooked(console_prebuild);
    Ok(())
}

/// Unless `LARP_UPSCALER=off`: the title's FidelityFX upscaler is answered
/// by DLSS or FSR (`larp_gpu::dlss`, `larp_gpu::fsr`): the four
/// FidelityFX imports go to the layer and the title's upscaler pick is
/// detoured to the FidelityFX path. Everything is checked first (the build's
/// hooks, the imports, NGX and AMD's runtime on the host device); each of
/// the two missing is said, and with neither the title is left as it is.
fn dlss(hash: &str, image: &larp_loader::LoadedImage) -> Result<bool> {
    use larp_hle::dlss;
    let mode = larp_game::hooks::hooks(hash).and_then(|h| h.upscaler_mode);
    if !dlss::wanted() {
        if let Some(mode) = mode {
            crate::hooks::upscaler_fallback(image.base(), &mode);
        }
        return Ok(false);
    }
    let not_used = |why: &str| {
        println!("dlss           not used: {why}");
        dlss::not_used(why);
    };
    const DLL: &str = "amd_fidelityfx_loader_xbox";
    let Some(mode) = mode else {
        not_used("no hooks for this build (the upscaler's pick)");
        return Ok(false);
    };
    let imports = [
        ("ffxCreateContext", dlss::create_context as *const () as usize),
        ("ffxDestroyContext", dlss::destroy_context as *const () as usize),
        ("ffxDispatch", dlss::dispatch as *const () as usize),
        ("ffxQuery", dlss::query as *const () as usize),
    ];
    if let Some((missing, _)) = imports.iter().find(|(symbol, _)| image.bound_import(DLL, symbol).is_none()) {
        not_used(&format!("no import {missing}"));
        return Ok(false);
    }
    // Each upscaler readied by itself: one missing leaves the other.
    let mut ready = false;
    for (upscaler, name, prepared) in [
        (dlss::DLSS, "DLSS", dlss::prepare()),
        (dlss::FSR, "FSR", larp_hle::fsr::prepare()),
        (dlss::XESS, "XeSS", larp_hle::xess::prepare()),
    ] {
        match prepared {
            Ok(line) => {
                println!("dlss           {name}: {line}");
                ready = true;
            }
            Err(why) => {
                println!("dlss           {name} not there: {why}");
                dlss::missing(upscaler, &why);
            }
        }
    }
    if !ready {
        crate::hooks::upscaler_fallback(image.base(), &mode);
        not_used("none of DLSS, FSR and XeSS is there");
        return Ok(false);
    }
    // The imports first: only the FidelityFX path calls them, and it is not
    // taken until the pick is detoured. The console's FidelityFX code is
    // never called.
    for (symbol, entry) in imports {
        image.hook_import(DLL, symbol, entry)?;
        tracing::debug!("hook: {symbol} (LARP_UPSCALER)");
    }
    let hooked = crate::hooks::upscaler_mode(image.base(), &mode);
    if hooked {
        // Frame generation goes by the upscaler dispatch's inputs.
        crate::hooks::camera_source(hash, image.base());
        // Each generator's answer: DLSS's where Streamline is set up,
        // AMD's where its runtime loads (`larp_hle::ffx::prepare`).
        for line in larp_hle::dlssfg::prepare() {
            println!("dlss           {line}");
        }
    }
    Ok(hooked && dlss::rr_at_start() && larp_hle::rr::asked())
}

fn apply_denoiser_patches(hash: &str, base: usize, _rr_active: bool) {
    let Some(build) = larp_game::identify(hash) else {
        return;
    };
    let setting = std::env::var("LARP_TITLE_DENOISERS").unwrap_or_default();
    let setting = setting.trim();
    // Keep the title's reflection & shadow denoisers intact by default even
    // when Ray Reconstruction is active: disabling the reflection spatial
    // filters causes car-window red/salmon reflection artifacts and up to
    // 16-34% reflective-scene GPU regressions (PR #930 A/B). Explicit opt-in
    // remains available via `LARP_TITLE_DENOISERS=0` or `=reflections`.
    let (why, lists): (&str, &[&[larp_game::CodePatch]]) = if setting == "0" {
        ("LARP_TITLE_DENOISERS=0", &[build.denoiser_filters, build.denoiser_histories])
    } else if setting.eq_ignore_ascii_case("reflections") {
        ("LARP_TITLE_DENOISERS=reflections", &[build.denoiser_filters])
    } else {
        ("", &[])
    };
    let mut patched = 0usize;
    for list in lists {
        for p in *list {
            // SAFETY: checked `expect` bytes inside the mapped title image before title threads start.
            match unsafe { larp_loader::patch(base + p.rva, p.expect, p.write) } {
                Ok(()) => patched += 1,
                Err(e) => tracing::warn!(patch = p.name, rva = format_args!("{:#x}", p.rva), "{why}: denoiser patch skipped: {e}"),
            }
        }
    }
    if patched > 0 {
        println!("dlss           {why}: patched {patched} title denoiser site(s)");
    }
}

/// The debugging aids (README): scheduled stack dumps.
#[cfg(feature = "diagnostics")]
fn diagnostics() {
    larp_loader::dump_stacks_on_schedule();
    larp_hle::modules::audio::timing_probe();
}

/// DLLs the host or our runtime provide are never taken from the title.
fn title_dll(host: &larp_hle::HostPolicy, dll: &str) -> bool {
    !host.allows(dll) && !larp_hle::registry().iter().any(|m| m.serves(dll))
}

/// Title DLLs the title loads itself (`LoadLibrary`) that nothing imports,
/// e.g. The title's upscaler behind its FidelityFX loader.
struct LateDlls {
    host: larp_hle::HostPolicy,
    title_dir: std::path::PathBuf,
    cache_dir: std::path::PathBuf,
    policy: larp_loader::UnimplementedPolicy,
    /// Every title DLL mapped so far, to bind new ones against.
    mapped: std::sync::Mutex<Vec<(String, larp_loader::LoadedImage)>>,
    lock: LoaderLock,
}

impl LateDlls {
    /// Every `LoadLibrary` of the title comes here first. Returns a title
    /// image called `file`, mapping it and the title DLLs it needs first,
    /// binding them and running their `DllMain` on the calling thread, as
    /// the Windows loader would; `None` if `file` is no title image.
    fn load(
        &self,
        file: &str,
        show: impl Fn(&str, larp_loader::BindReport),
    ) -> Result<Option<usize>> {
        use larp_hle::runtime::{forget_image, image_named, set_image_path};
        // Waits while another thread initialises a DLL; a `DllMain` that
        // loads another DLL re-enters.
        self.lock.hold(|| {
            if let Some(base) = image_named(file) {
                return Ok(Some(base));
            }
            let new = {
                let mut mapped = self.mapped.lock().unwrap_or_else(|e| e.into_inner());
                let wanted = |dll: &str| title_dll(&self.host, dll) && image_named(dll).is_none();
                let new = larp_loader::load_title_dll(
                    file,
                    &self.title_dir,
                    &self.cache_dir,
                    &wanted,
                )?;
                let hle = larp_hle::HleResolver::new(self.host.clone());
                let old = larp_loader::WithTitleDlls {
                    inner: &hle,
                    dlls: &mapped,
                };
                let resolver = larp_loader::WithTitleDlls {
                    inner: &old,
                    dlls: &new,
                };
                for (name, dll) in &new {
                    println!(
                        "title dll      {name} at {:#x} (loaded by the title)",
                        dll.base()
                    );
                    show(name, dll.bind_imports(&resolver, self.policy)?);
                    set_image_path(dll.base(), &self.title_dir.join(name));
                }
                // Visible before their `DllMain`s run, which may load more.
                mapped.extend(new.iter().cloned());
                new
            };
            let failed = new.iter().enumerate().find_map(|(i, (name, dll))| {
                // SAFETY: bound above, dependencies attached first.
                let attached = unsafe { dll.attach() };
                attached
                    .err()
                    .map(|e| (i, e.context(format!("attaching {name}"))))
            });
            let Some((i, error)) = failed else {
                return Ok(new.last().map(|(_, dll)| dll.base()));
            };
            // As `LoadLibrary` does when a `DllMain` fails: detach what this
            // load attached (the failed one too) and unmap all of it.
            let bases: Vec<_> = new.iter().map(|(_, d)| d.base()).collect();
            self.mapped
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .retain(|(_, d)| !bases.contains(&d.base()));
            for (_, done) in new[..=i].iter().rev() {
                // SAFETY: attached (or failing to) on this thread just now.
                unsafe { done.detach() };
            }
            for (_, dll) in new {
                forget_image(dll.base());
                // SAFETY: detached, and no title code holds it yet.
                unsafe { dll.unload() };
            }
            Err(error)
        })
    }
}

/// The Windows loader lock's shape: one thread at a time, re-entered by
/// the thread that holds it.
#[derive(Default)]
struct LoaderLock {
    owner: std::sync::Mutex<(Option<std::thread::ThreadId>, usize)>,
    free: std::sync::Condvar,
}

impl LoaderLock {
    fn hold<T>(&self, f: impl FnOnce() -> T) -> T {
        let me = std::thread::current().id();
        let lock = || self.owner.lock().unwrap_or_else(|e| e.into_inner());
        {
            let mut owner = lock();
            while owner.0.is_some_and(|o| o != me) {
                owner = self.free.wait(owner).unwrap_or_else(|e| e.into_inner());
            }
            *owner = (Some(me), owner.1 + 1);
        }
        let result = f();
        let mut owner = lock();
        owner.1 -= 1;
        if owner.1 == 0 {
            owner.0 = None;
            self.free.notify_one();
        }
        result
    }
}
