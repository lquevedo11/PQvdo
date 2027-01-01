//! What is changed in the engine itself, apart from the functions that reached for the console (those are [`crate::render`]'s, [`crate::system`]'s
//! and the sound's): mistakes of its own that a PC brings out, sizes it has for one screen only, and what the player's settings ask of it.
//!
//! All of it is of one build of the game. Every change compares the bytes it replaces first; one that does not fit stops the start, for then the
//! program is not the one these tables are of.
use std::sync::atomic::AtomicUsize;

use fruki_game::hooks::{Function, Hooks};

mod addon_records;
pub mod budget;
pub mod car_detail;
pub(crate) mod corner_room;
pub mod crowds;
mod cull_area;
pub mod cutscene_bars;
pub(crate) mod cutscene_question;
mod entity_components;
mod event_pool;
pub mod finer;
pub mod effects;
mod event_room;
mod fast_sim;
pub mod first_person;
mod first_speed;
mod gone_child;
mod hair_shadow;
mod instance_list;
mod interior_bounds;
pub(crate) mod jobs;
mod kind_lookup;
mod loading_art;
pub mod map_cursor;
mod model_check;
pub(crate) mod object_room;
pub(crate) mod order;
mod page_transitions;
mod phone_exposure;
mod pool_full;
pub mod rain;
mod rain_range;
mod ranges;
mod record_guard;
mod record_room;
mod reflection_tiles;
mod requests;
mod script_rate;
pub mod shapes;
mod shared_shader;
mod small;
mod tables;
mod textures;
pub mod threads;
mod title_code;
mod uploads;
mod vehicle_lod_distances;
pub mod view_angle;
mod water_glass;
pub(crate) mod water_order;
mod weather;
mod weathers;
pub mod wide_interface;

pub(crate) use reflection_tiles::fit as fit_reflections;
pub use small::leave_out_levels;

/// Where the engine has its functions and data.
pub fn places() -> Result<&'static Hooks, String> {
    fruki_game::hooks::hooks(crate::title::BUILD).ok_or_else(|| "the engine: no table for this build of the game".into())
}

/// What a table must have for this build.
fn known<T>(entry: Option<T>, what: &str) -> Result<T, String> {
    entry.ok_or_else(|| format!("the engine: {what} is not in the table for this build"))
}

/// Puts `ours` before a function of the engine's, which can be called through `original` from then on.
///
/// # Safety
/// `f` is of the program mapped at `base`, of which nothing runs yet, and `ours` has the function's signature.
unsafe fn before(base: usize, f: &Function, ours: usize, original: &AtomicUsize, what: &str) -> Result<(), String> {
    // SAFETY: by contract; the bytes are compared.
    unsafe { fruki_loader::detour(base + f.rva, f.entry, f.rip_relative, ours, original) }.map_err(|e| format!("the engine: {what} at +{:#x}: {e}", f.rva))
}

/// Changes some bytes of the engine's code.
///
/// # Safety
/// `rva` is in the program mapped at `base`, and nobody runs that code now.
unsafe fn change(base: usize, rva: usize, old: &[u8], new: &[u8], what: &str) -> Result<(), String> {
    // SAFETY: by contract; the bytes are compared.
    unsafe { fruki_loader::patch(base + rva, old, new) }.map_err(|e| format!("the engine: {what} at +{rva:#x}: {e}"))
}

/// The same for what only keeps the engine from an error of its own, and on which nothing else of ours rests. Where a mod has changed the place already
/// (some mend the same errors), its change stays, and the game starts.
///
/// # Safety
/// As [`change`].
unsafe fn mend(base: usize, rva: usize, old: &[u8], new: &[u8], what: &str) -> Result<(), String> {
    // SAFETY: by contract; the bytes are compared.
    match unsafe { fruki_loader::patch(base + rva, old, new) } {
        Err(fruki_loader::DetourError::OtherCode(_)) => {
            tracing::warn!("the engine: {what}: something, a mod perhaps, has changed the place at +{rva:#x} before us; that stays, ours is left out");
            Ok(())
        }
        done => done.map_err(|e| format!("the engine: {what} at +{rva:#x}: {e}")),
    }
}

/// The calling thread's block of the program's thread-local data (nought: it has none).
pub(crate) fn thread_block() -> usize {
    let array: usize;
    // SAFETY: the thread's own pointer to its array of blocks.
    unsafe { std::arch::asm!("mov {}, gs:[0x58]", out(reg) array, options(nostack, readonly, preserves_flags)) };
    match fruki_loader::title_tls_index() {
        // SAFETY: the array has a place for every module with such data.
        Some(slot) if array != 0 => unsafe { ((array + slot as usize * 8) as *const usize).read() },
        _ => 0,
    }
}

/// Puts all of them in place.
///
/// # Safety
/// The program of this build ([`crate::title::BUILD`]) is mapped at `base` and nothing of it runs yet; the settings are loaded.
pub unsafe fn install(base: usize) -> Result<(), String> {
    let hooks = places()?;
    // SAFETY: by contract.
    unsafe {
        ranges::install(base, hooks)?;
        tables::install(base, hooks)?;
        textures::install(base)?;
        small::install(base, hooks)?;
        jobs::install(base)?;
        order::install(base, hooks)?;
        effects::install(base)?;
        first_person::install(base, hooks)?;
        view_angle::install(base)?;
        crowds::install(base, hooks)?;
        car_detail::install(base, hooks)?;
        rain_range::install(base, hooks)?;
        reflection_tiles::install(base, hooks)?;
        weathers::install(base)?;
        requests::install(base)?;
        uploads::install(base)?;
        object_room::install(base)?;
        shared_shader::install(base)?;
        water_order::install(base)?;
        hair_shadow::install(base)?;
    }
    cutscene_bars::install(base);
    // SAFETY: by contract.
    unsafe { cutscene_question::install(base) };
    // SAFETY: by contract.
    unsafe { finer::install(base) };
    // (Ends of the game players met, kept from happening.)
    record_guard::install(crate::title::BUILD, base);
    record_room::install(crate::title::BUILD, base);
    instance_list::install(crate::title::BUILD, base);
    // SAFETY: all engine sites are still idle. Abort startup on a partial installation.
    // (Before the guards behind it: it compares whole functions, and one of them changes such a function.)
    unsafe { fast_sim::install(base)? };
    // (And those Fruki Classic keeps from happening: each compares its places first and is left out where one differs.)
    event_pool::install(base);
    // (Behind it, for that one compares the whole function: this is what counts where that one is left out.)
    // SAFETY: by contract.
    unsafe { event_room::install(base)? };
    vehicle_lod_distances::install(base);
    interior_bounds::install(base);
    entity_components::install(base);
    page_transitions::install(base);
    model_check::install(base);
    gone_child::install(base);
    kind_lookup::install(base);
    pool_full::install(base);
    addon_records::install(base);
    // (Its code stays: the handler of exceptions goes past the stop.)
    title_code::guard(title_code::GUARDS, "going on past the watchdog's stop over slow frames", "three in a row may end the game", || {
        if fruki_loader::step_over_slow_frames(crate::title::BUILD, base) { Ok(()) } else { Err("+0x2279daa is not the code this was written for".into()) }
    });
    script_rate::install(base);
    first_speed::install(base);
    cull_area::install(base);
    water_glass::install(base);
    phone_exposure::install(base);
    loading_art::install(base);
    corner_room::install(base);
    // (These two only if they are asked for: `FRUKI_MOTOR_WEATHER_FIX=1`, `FRUKI_MOTOR_RAIN_FIX=1` or the setting.)
    weather::install(base);
    rain::install(base, weather::installed());
    tracing::info!("the engine: every change is in place");
    Ok(())
}
