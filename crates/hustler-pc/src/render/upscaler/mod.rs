//! NVIDIA DLSS in the place of the engine's own upscaler (`LARP_UPSCALER`, or the settings' `upscaler` and `upscaler_mode`).
//!
//! The engine has a way through AMD's FidelityFX, which it takes on the smaller console only: four functions of a library, a context, a dispatch with
//! everything an upscaler wants to know. That way is taken in its place (`engine/small.rs` asks [`answers`]) and the four functions are ours: a context is a thing of ours, and a
//! dispatch is DLSS, in a list by itself between two of the recorder's ([`super::recorder::Recorder::foreign`]).
//!
//! What the player asks for is taken where the engine makes its pictures anew: at its start and at its *frame reset* ([`resetting`]). A change
//! while the game runs asks for one, the way the engine's own settings do, on its render thread as that begins a frame ([`frame_begins`]): there
//! the thread that builds the next frame waits until it is done. (Found out in LarpSandwich, whose `larp-gpu/src/dlss.rs` this is made after.)
pub(super) mod ngx;
pub mod rays;
pub(crate) mod sharpen;

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering::*};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::Instant;

use ngx::{Feature, Frame, Wish};
use windows::Win32::Graphics::Direct3D12::ID3D12GraphicsCommandList7;
use windows::core::Interface;

use super::recorder::Recorder;
use super::textures::Tex;
use crate::system::Ours;
use crate::title::get;

/// Another's library, by its name.
pub(crate) const LIBRARY: &str = "amd_fidelityfx_loader_xbox.dll";

/// What is asked for or was taken: the part of the output that is drawn (an `f32`'s bits), and above them whether DLSS makes the rest of it.
const DLSS: u64 = 1 << 32;
/// And whether the reflections have rays of their own for every pixel, which ray reconstruction wants (`engine/reflections.rs`).
const OWN_RAYS: u64 = 1 << 33;
const NOT_TAKEN: u64 = u64::MAX;

/// The player's: DLSS (unless he wants the engine's own), and how much of the output is drawn.
static WANTED: AtomicBool = AtomicBool::new(true);
static SCALE: AtomicU32 = AtomicU32::new(0x3F00_0000);
static TAKEN: AtomicU64 = AtomicU64::new(NOT_TAKEN);
/// The four functions are ours.
static PLACED: AtomicBool = AtomicBool::new(false);
/// It failed: the engine goes back to its own.
static FAILED: AtomicBool = AtomicBool::new(false);
/// Where the engine's request for a frame reset is.
static REQUEST: AtomicUsize = AtomicUsize::new(0);
/// Why there is no DLSS.
static WHY_NOT: OnceLock<String> = OnceLock::new();
/// The sizes of the last frame it made: drawn, and shown.
static SIZES: AtomicU64 = AtomicU64::new(0);

/// The player's choice of an upscaler, as the settings number it; `None`: ours.
pub(crate) fn ask(which: Option<f64>) {
    WANTED.store(which.is_none_or(|v| v == 1.0), Relaxed);
}

/// And of how much of the output is drawn.
pub(crate) fn ask_scale(scale: Option<f64>) {
    SCALE.store((scale.unwrap_or(0.5) as f32).clamp(0.2, 1.0).to_bits(), Relaxed);
}

/// Why DLSS cannot be chosen; `None`: it can.
pub(crate) fn why_not() -> Option<&'static str> {
    match WHY_NOT.get() {
        Some(why) => Some(why),
        None if FAILED.load(Relaxed) => Some("it failed in this run; the log says how"),
        None if !PLACED.load(Relaxed) => Some("it is switched off for this run"),
        None => None,
    }
}

/// For people: what makes the picture.
pub(crate) fn line() -> Option<String> {
    let sizes = SIZES.load(Relaxed);
    let by = if rays::takes() { " RR" } else { "" };
    let [w, h, ow, oh] = [48, 32, 16, 0].map(|shift| sizes >> shift & 0xffff);
    (sizes != 0 && answers()).then(|| if (w, h) == (ow, oh) { format!("DLAA{by}") } else { format!("DLSS{by}") })
}

fn asked() -> u64 {
    let on = PLACED.load(Relaxed) && !FAILED.load(Relaxed) && WANTED.load(Relaxed);
    let own_rays = if rays::wanted() { OWN_RAYS } else { 0 };
    if on { DLSS | own_rays | u64::from(SCALE.load(Relaxed)) } else { 0 }
}

/// The reflections are to be traced at the size that is drawn, as far as the player's choices go.
pub(crate) fn own_rays() -> bool {
    asked() & OWN_RAYS != 0
}

/// What the engine is answered with: what was asked for at its first question, and after that what its last frame reset took.
fn taken() -> u64 {
    let asked = asked();
    match TAKEN.compare_exchange(NOT_TAKEN, asked, Relaxed, Relaxed) {
        Ok(_) => asked,
        Err(taken) => taken,
    }
}

/// DLSS makes the picture: the engine is to go the way that leads here.
pub(crate) fn answers() -> bool {
    taken() & DLSS != 0
}

/// The player has not chosen the engine's own, and there is DLSS.
pub(crate) fn asked_for() -> bool {
    asked() & DLSS != 0
}

const MOST_ACROSS: f32 = 4096.0;

/// What is drawn for an output: whole squares of 16 pixels, as the engine's filters want it; all of it for DLAA.
fn drawn(width: i32, height: i32, scale: f32) -> (i32, i32) {
    const SQUARE: i32 = 16;
    // (The engine's list of lit squares has 256 of them across: what lies beyond would be dark.)
    let scale = scale.min(MOST_ACROSS / width.max(1) as f32);
    if scale == 1.0 {
        return (width, height);
    }
    let side = |output: i32| ((f64::from(output) * f64::from(scale) / f64::from(SQUARE)).round() as i32).min(output / SQUARE).max(1) * SQUARE;
    (side(width), side(height))
}

// ---- The engine's functions ----------------------------------------------------------------------------------------------------------------

static RENDER_SIZE: AtomicUsize = AtomicUsize::new(0);
static RESET_SIZES: AtomicUsize = AtomicUsize::new(0);
static FRAME_TOKEN: AtomicUsize = AtomicUsize::new(0);

/// How much is drawn on that way: the console's number, or ours.
extern "system" fn render_size(of: usize, width: *mut i32, height: *mut i32, out_width: i32, out_height: i32) -> u64 {
    type Own = extern "system" fn(usize, *mut i32, *mut i32, i32, i32) -> u64;
    // SAFETY: as above, with its own arguments.
    let result = unsafe { std::mem::transmute::<usize, Own>(RENDER_SIZE.load(Acquire)) }(of, width, height, out_width, out_height);
    let taken = taken();
    if taken & DLSS == 0 {
        return result;
    }
    let (w, h) = drawn(out_width, out_height, f32::from_bits(taken as u32));
    // SAFETY: the two places the engine's function has just written.
    unsafe {
        width.write(w);
        height.write(h);
    }
    h as u64
}

/// The engine's frame reset sets its sizes, before it makes anything anew.
extern "system" fn resetting() {
    SIZES.store(0, Relaxed);
    rays::forget();
    let asked = asked();
    if TAKEN.swap(asked, Relaxed) != asked {
        tracing::info!("upscaler: {} from here on", if asked & DLSS == 0 { "the engine's own".into() } else { format!("DLSS, of {} of each side", f32::from_bits(asked as u32)) });
    }
    crate::engine::reflections::size(asked & OWN_RAYS != 0);
    // SAFETY: as above.
    let own = unsafe { std::mem::transmute::<usize, extern "system" fn()>(RESET_SIZES.load(Acquire)) };
    own();
}

/// The engine's render thread begins a frame.
extern "system" fn frame_begins(token: u64) -> u64 {
    super::reflex::frame_posted(token);
    let (request, taken) = (REQUEST.load(Relaxed), TAKEN.load(Relaxed));
    if request != 0 && taken != NOT_TAKEN && taken != asked() {
        // SAFETY: the engine's byte, which its own settings set to 1 the same way.
        unsafe { (request as *mut u8).write_volatile(1) };
    }
    // SAFETY: as above, with its own argument.
    let own = unsafe { std::mem::transmute::<usize, extern "system" fn(u64) -> u64>(FRAME_TOKEN.load(Acquire)) };
    own(token)
}

// ---- FidelityFX's four functions (`ffx_api.h`, `ffx_upscale.h`) ------------------------------------------------------------------------------

const OK: u32 = 0;
const ERROR: u32 = 1;
const UNKNOWN: u32 = 2;
const WRONG: u32 = 6;

mod kind {
    pub(super) const CREATE: u64 = 0x1_0000;
    pub(super) const DISPATCH: u64 = 0x1_0001;
    pub(super) const PHASES: u64 = 0x1_0004;
    pub(super) const JITTER: u64 = 0x1_0005;
    pub(super) const MEMORY: u64 = 0x1_0008;
}

struct Context {
    flags: u32,
    most: [u32; 2],
    slot: Mutex<Slot>,
}

#[derive(Default)]
struct Slot {
    feature: Option<(Wish, Feature)>,
    /// Ray reconstruction's, while the player wants it.
    denoiser: Option<(Wish, Feature)>,
    rays: rays::Kept,
    /// The last frame was that one's.
    by_rays: bool,
    /// The next frame has none before it.
    anew: bool,
}

/// Features nobody uses any more, since when. The card may still be at them.
static OLD: Mutex<Vec<(Instant, Feature)>> = Mutex::new(Vec::new());

/// The same of the guides' textures.
static ROOMS: Mutex<Vec<rays::Kept>> = Mutex::new(Vec::new());

fn retire(feature: Option<(Wish, Feature)>) {
    if let Some((_, feature)) = feature {
        OLD.lock().unwrap_or_else(PoisonError::into_inner).push((Instant::now(), feature));
    }
}

fn read<T: Copy>(from: usize, at: usize) -> T {
    // SAFETY: a field of what the engine describes, by the layout of FidelityFX's headers.
    unsafe { get(from + at) }
}

extern "system" fn create(context: *mut *mut Context, desc: usize, _: usize) -> u32 {
    if context.is_null() || desc == 0 {
        return WRONG;
    }
    if read::<u64>(desc, 0) != kind::CREATE {
        return UNKNOWN;
    }
    let made = Context { flags: read(desc, 0x10), most: read(desc, 0x14), slot: Mutex::default() };
    tracing::info!("upscaler: the engine makes its way to one: at most {:?} drawn for {:?}, flags {:#x}", made.most, read::<[u32; 2]>(desc, 0x1C), made.flags);
    // SAFETY: the engine's place for it.
    unsafe { context.write(Box::into_raw(Box::new(made))) };
    OK
}

extern "system" fn destroy(context: *mut *mut Context, _: usize) -> u32 {
    // SAFETY: the engine's place, with what [`create`] put there, or nothing.
    let of = if context.is_null() { std::ptr::null_mut() } else { unsafe { context.replace(std::ptr::null_mut()) } };
    if of.is_null() {
        return WRONG;
    }
    // SAFETY: made there; the engine gives it back once.
    let of = unsafe { Box::from_raw(of) };
    let mut slot = of.slot.into_inner().unwrap_or_else(PoisonError::into_inner);
    retire(slot.feature);
    retire(slot.denoiser);
    slot.rays.let_go();
    ROOMS.lock().unwrap_or_else(PoisonError::into_inner).push(slot.rays);
    OK
}

/// FSR's row of points within a pixel.
fn halton(mut index: i32, base: i32) -> f32 {
    let (mut f, mut result) = (1.0f32, 0.0f32);
    while index > 0 {
        f /= base as f32;
        result += f * (index % base) as f32;
        index /= base;
    }
    result
}

extern "system" fn query(_: usize, desc: usize) -> u32 {
    if desc == 0 {
        return WRONG;
    }
    match read::<u64>(desc, 0) {
        kind::PHASES => {
            let ([drawn, shown], out): ([u32; 2], *mut i32) = (read(desc, 0x10), read(desc, 0x18));
            if drawn == 0 || out.is_null() {
                return WRONG;
            }
            // SAFETY: the engine's place for the answer.
            unsafe { out.write((8.0 * (shown as f32 / drawn as f32).powi(2)) as i32) };
            OK
        }
        kind::JITTER => {
            let ([index, count], [x, y]): ([i32; 2], [*mut f32; 2]) = (read(desc, 0x10), read(desc, 0x18));
            if count <= 0 || x.is_null() || y.is_null() {
                return WRONG;
            }
            let i = index.rem_euclid(count) + 1;
            // SAFETY: as above.
            unsafe {
                x.write(halton(i, 2) - 0.5);
                y.write(halton(i, 3) - 0.5);
            }
            OK
        }
        kind::MEMORY => {
            let out: *mut [u64; 2] = read(desc, 0x10);
            if out.is_null() {
                return WRONG;
            }
            // SAFETY: as above.
            unsafe { out.write_unaligned([0; 2]) };
            OK
        }
        _ => UNKNOWN,
    }
}

/// `NVSDK_NGX_PerfQuality_Value` for a part of the output's width. (Between Quality and all of it NGX has a name it does not take.)
fn quality(part: f32) -> i32 {
    match part {
        p if p >= 1.0 => 5,
        p if p >= 0.65 => 2,
        p if p >= 0.57 => 1,
        p if p >= 0.49 => 0,
        _ => 3,
    }
}

/// What the engine says of its pictures (`FFX_UPSCALE_ENABLE_*`), in DLSS's words. `exposure`: there is a picture with it.
fn flags(of: u32, exposure: bool) -> i32 {
    // High range; motion at the output's size (DLSS: not); motion with the jitter in it; depth from far to near.
    let same = [(1 << 0, 1 << 0), (1 << 2, 1 << 2), (1 << 3, 1 << 3)];
    let mut flags = same.iter().filter(|(theirs, _)| of & theirs != 0).fold(0, |all, (_, ours)| all | ours);
    if of & 1 << 1 == 0 {
        flags |= 1 << 1;
    }
    if of & 1 << 5 != 0 || !exposure {
        flags |= 1 << 6;
    }
    flags
}

fn wish(c: &Context, render: [u32; 2], output: [u32; 2], exposure: bool) -> Wish {
    let native = render == output;
    let quality = match quality(render[0] as f32 / output[0].max(1) as f32) {
        5 if !native => 2,
        q => q,
    };
    let render = if native { render } else { std::array::from_fn(|i| c.most[i].min(output[i]).max(render[i])) };
    Wish { render, output, quality, flags: flags(c.flags, exposure) }
}

extern "system" fn dispatch(context: *const *const Context, desc: usize) -> u32 {
    // SAFETY: the engine's place, with what [`create`] put there, or nothing.
    let Some(c) = (unsafe { context.as_ref().and_then(|c| c.as_ref()) }) else { return WRONG };
    if desc == 0 {
        return WRONG;
    }
    if read::<u64>(desc, 0) != kind::DISPATCH {
        return UNKNOWN;
    }
    let mut result = Err("no context of the engine's on this thread".to_owned());
    super::hooks::on_this_thread("the upscaler", |r| result = made(c, desc, r));
    match result {
        Ok(()) => OK,
        Err(why) => {
            if !FAILED.swap(true, Relaxed) {
                tracing::error!("upscaler: {why}; the engine goes back to its own");
            }
            ERROR
        }
    }
}

/// One frame.
fn made(c: &Context, desc: usize, r: &mut Recorder) -> Result<(), String> {
    let ngx = ngx::get().ok_or("there is no DLSS")?;
    {
        // What is old goes when the card is through with it.
        let mut old = OLD.lock().unwrap_or_else(PoisonError::into_inner);
        old.retain(|(since, _)| !r.through(*since));
        let mut rooms = ROOMS.lock().unwrap_or_else(PoisonError::into_inner);
        rooms.retain_mut(|room| {
            room.clean(|since| r.through(since));
            !room.is_empty()
        });
    }
    // The texture is the first word of each of these.
    let objects: [usize; 5] = [0x18, 0x48, 0x78, 0xA8, 0xD8].map(|at| read(desc, at));
    let out: usize = read(desc, 0x138);
    let (render, output): ([u32; 2], [u32; 2]) = (read(desc, 0x178), read(desc, 0x180));
    if render.contains(&0) || output.contains(&0) {
        return Err(format!("a picture of {render:?} for one of {output:?}"));
    }
    let mut slot = c.slot.lock().unwrap_or_else(PoisonError::into_inner);
    let slot = &mut *slot;
    slot.rays.clean(|since| r.through(since));
    let (planes, angle): ([f32; 2], f32) = (read(desc, 0x19C), read(desc, 0x1A4));
    let inverted = c.flags & 1 << 3 != 0;
    let wants = rays::watching();
    if !wants && slot.denoiser.is_some() {
        retire(slot.denoiser.take());
        slot.rays.let_go();
    }
    let now = r.frames();
    let camera = if wants { slot.rays.camera(super::generate::sight(planes, angle, inverted)) } else { None };
    let mut lacks = String::new();
    let look = |all: [&Arc<Tex>; 3]| {
        if !wants {
            return (Vec::new(), None);
        }
        let found = rays::find(all[0], all[1], all[2], render, now).and_then(|f| camera.map(|c| (f, c)).ok_or_else(|| "the camera is not known".into()));
        match found {
            Ok(found) => (found.0.textures(), Some(found)),
            Err(why) => {
                lacks = why;
                (Vec::new(), None)
            }
        }
    };
    let mut done = Err("nothing was recorded".to_owned());
    // SAFETY: the recorder of this thread's context; NGX gets a list of its own.
    let there = unsafe {
        r.foreign(&objects, out, look, |list, read_ones, out, found| {
            let wish = wish(c, render, output, !read_ones[3].is_null());
            let hdr = c.flags & 1 != 0;
            let pending_sharpen = sharpen::prepare(out, hdr);
            let dlss_out = pending_sharpen.as_ref().map_or(out, sharpen::Pending::target_raw);
            let mut frame = Frame {
                read: read_ones,
                out: dlss_out,
                jitter: read(desc, 0x168),
                motion_scale: read(desc, 0x170),
                render,
                frame_ms: read(desc, 0x190),
                pre_exposure: read(desc, 0x194),
                reset: read::<u8>(desc, 0x198) != 0 || slot.anew,
            };
            let told = super::generate::Told { render, output, motion_scale: frame.motion_scale, jitter: frame.jitter, flags: c.flags, reset: frame.reset, planes, angle };
            // Ray reconstruction, if there is all it wants to know of this frame.
            let rays = found.and_then(|(found, camera)| {
                let told = rays::Told { render, motion_scale: frame.motion_scale, planes, inverted, motion_drawn: c.flags & 1 << 1 == 0, reset: frame.reset };
                with_rays(ngx, list, slot, &wish, &mut frame, &found, camera, &told).map_err(|why| rays::fails(&why)).ok()
            });
            if rays.is_some() {
                if let Some(p) = pending_sharpen {
                    sharpen::apply(list, out, p);
                }
                done = Ok(true);
                return super::generate::keep(list, read_ones[1], read_ones[2], &told);
            }
            if slot.feature.as_ref().is_none_or(|(of, _)| *of != wish) {
                retire(slot.feature.take());
                match ngx.feature(list, &wish) {
                    Ok(f) => {
                        tracing::info!("upscaler: DLSS is made: {render:?} for {output:?}, {wish:?}; mask {}, exposure {}", !read_ones[4].is_null(), !read_ones[3].is_null());
                        slot.feature = Some((wish, f));
                        slot.anew = true;
                    }
                    Err(why) => return done = Err(why),
                }
            }
            let Some((_, feature)) = &slot.feature else { return };
            frame.read = read_ones;
            frame.reset = told.reset || slot.anew || slot.by_rays;
            done = ngx.evaluate(list, feature, &frame, None).map(|()| false);
            if done.is_ok() {
                if let Some(p) = pending_sharpen {
                    sharpen::apply(list, out, p);
                }
                super::generate::keep(list, read_ones[1], read_ones[2], &super::generate::Told { reset: frame.reset, ..told });
            }
        })
    };
    there?;
    slot.anew = done.is_err();
    let by_rays = done?;
    if wants && slot.by_rays != by_rays {
        tracing::info!("ray reconstruction: {}", if by_rays { "it makes the picture".into() } else { format!("DLSS alone makes the picture: {lacks}") });
    }
    slot.by_rays = by_rays;
    rays::took(by_rays);
    SIZES.store([render[0], render[1], output[0], output[1]].iter().fold(0, |all, &side| all << 16 | u64::from(side & 0xffff)), Relaxed);
    Ok(())
}

/// One frame by ray reconstruction. (`list` is anybody's afterwards, whether it went well or not.)
///
/// # Safety
/// As [`ngx::Ngx::evaluate`]; all of `found` can be read by dispatches in the list.
#[expect(clippy::too_many_arguments, reason = "one frame's")]
unsafe fn with_rays(ngx: &ngx::Ngx, list: *mut c_void, slot: &mut Slot, wish: &Wish, frame: &mut Frame, found: &rays::Found, camera: rays::Camera, told: &rays::Told) -> Result<(), String> {
    let device = &super::card::get().ok_or("there is no card")?.device;
    // (The library has no exposure of its own for this one.)
    let wish = Wish { flags: wish.flags & !(1 << 6), ..*wish };
    // SAFETY: the caller's open list, which is only lent.
    let ours = unsafe { ID3D12GraphicsCommandList7::from_raw_borrowed(&list) }.ok_or("no list")?;
    // SAFETY: the caller's.
    unsafe {
        if slot.denoiser.as_ref().is_none_or(|(of, _)| *of != wish) {
            retire(slot.denoiser.take());
            let made = ngx.denoiser(list, &wish)?;
            tracing::info!("ray reconstruction: it is made: {:?} for {:?}, {wish:?}", told.render, wish.output);
            slot.denoiser = Some((wish, made));
            slot.by_rays = false;
        }
        let guides = slot.rays.make(device, ours, found, camera, told)?;
        let (_, feature) = slot.denoiser.as_ref().ok_or("nothing was made")?;
        let engines = std::mem::replace(&mut frame.read[0], guides.colour.as_raw());
        let reset = std::mem::replace(&mut frame.reset, told.reset || !slot.by_rays);
        let done = ngx.evaluate(list, feature, frame, Some(&guides));
        slot.rays.home(ours);
        if done.is_err() {
            (frame.read[0], frame.reset) = (engines, reset);
        }
        done
    }
}

// ---- Putting it in place --------------------------------------------------------------------------------------------------------------------

/// Whether the engine's four calls come here.
pub(crate) fn placed() -> bool {
    PLACED.load(Relaxed)
}

pub(crate) fn imports() -> Vec<Ours> {
    if !placed() {
        return Vec::new();
    }
    vec![
        (LIBRARY, "ffxCreateContext", create as *const () as usize),
        (LIBRARY, "ffxDestroyContext", destroy as *const () as usize),
        (LIBRARY, "ffxDispatch", dispatch as *const () as usize),
        (LIBRARY, "ffxQuery", query as *const () as usize),
    ]
}

/// Makes DLSS ready and has the engine come this way. Without it (another card, no `nvngx_dlss.dll`, `LARP_UPSCALER=off`) the engine keeps its own.
///
/// # Safety
/// The program of this build is mapped at `base` and nothing of it runs yet. Behind [`super::card`], and before the program's slots are filled.
pub unsafe fn install(base: usize) {
    if std::env::var("LARP_UPSCALER").is_ok_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "off" | "0" | "no" | "false")) {
        tracing::info!("upscaler: the engine's own (LARP_UPSCALER)");
        return;
    }
    let ready = super::card::get().ok_or_else(|| "there is no card".to_owned()).and_then(|card| ngx::prepare(&card.device));
    // SAFETY: the caller's.
    match ready.and_then(|said| unsafe { place(base) }.map(|()| said)) {
        Ok(said) => {
            tracing::info!("upscaler: DLSS is ready: {said}");
            rays::said(ngx::denoises());
        }
        Err(why) => {
            tracing::warn!("upscaler: no DLSS, the engine keeps its own: {why}");
            let _ = WHY_NOT.set(why);
        }
    }
}

/// # Safety
/// As [`install`].
unsafe fn place(base: usize) -> Result<(), String> {
    let hooks = larp_game::hooks::hooks(crate::title::BUILD).ok_or("nothing is known of this build")?;
    let (mode, token) = hooks.upscaler_mode.as_ref().zip(hooks.post_frame_token.as_ref()).ok_or("the engine's functions are not in the table for this build")?;
    // (What sends the engine this way is in `engine/small.rs`. These do nothing as long as it does not.)
    let all = [
        (token, frame_begins as *const () as usize, &FRAME_TOKEN),
        (&mode.reset_sizes, resetting as *const () as usize, &RESET_SIZES),
        (&mode.render_size, render_size as *const () as usize, &RENDER_SIZE),
    ];
    for (f, ours, original) in all {
        // SAFETY: by contract; the bytes are compared.
        unsafe { larp_loader::detour(base + f.rva, f.entry, f.rip_relative, ours, original) }.map_err(|e| format!("the engine's function at +{:#x}: {e}", f.rva))?;
    }
    REQUEST.store(base + mode.reset_request, Relaxed);
    PLACED.store(true, Relaxed);
    Ok(())
}

/// The pictures an upscaler reads and the one it writes, as the list has to have them for it.
pub(super) type Read = [*mut c_void; 5];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_drawn_is_whole_squares_but_for_all_of_it() {
        assert_eq!(drawn(2560, 1440, 2.0 / 3.0), (1712, 960));
        assert_eq!(drawn(2560, 1440, 0.5), (1280, 720));
        assert_eq!(drawn(1920, 1080, 1.0), (1920, 1080));
        assert_eq!(drawn(3440, 1440, 0.58).0 % 16, 0);
        assert!(drawn(1920, 1080, 0.99).1 <= 1080);
    }

    #[test]
    fn the_engines_flags_become_dlss_s() {
        // High range, depth from far to near, motion at the size that is drawn, no exposure: found by DLSS.
        assert_eq!(flags(1 | 1 << 3, false), 1 | 1 << 1 | 1 << 3 | 1 << 6);
        assert_eq!(flags(1 << 1 | 1 << 2, true), 1 << 2);
        assert_eq!(flags(1 << 5, true), 1 << 1 | 1 << 6);
    }

    #[test]
    fn a_wish_goes_by_what_is_drawn() {
        let c = Context { flags: 9, most: [2560, 1440], slot: Mutex::default() };
        let of = |w, h| wish(&c, [w, h], [2560, 1440], true).quality;
        assert_eq!([of(2560, 1440), of(1968, 1104), of(1712, 960), of(1488, 832), of(1280, 720), of(848, 480)], [5, 2, 2, 1, 0, 3]);
    }

    #[test]
    fn the_points_within_a_pixel_are_fsrs() {
        assert_eq!([1, 2, 3].map(|i| halton(i, 2)), [0.5, 0.25, 0.75]);
        let (mut x, mut y) = (9.0f32, 9.0f32);
        let mut desc = [0u64; 5];
        desc[0] = kind::JITTER;
        desc[2] = 8 << 32;
        desc[3] = &raw mut x as u64;
        desc[4] = &raw mut y as u64;
        assert_eq!(query(0, desc.as_ptr() as usize), OK);
        assert!(x == 0.0 && (y + 1.0 / 6.0).abs() < 1e-6, "{x} {y}");
        let mut n = 0i32;
        let phases = [kind::PHASES, 0, 1280 | 2560 << 32, &raw mut n as u64];
        assert_eq!((query(0, phases.as_ptr() as usize), n), (OK, 32));
        assert_eq!(query(0, [77u64, 0].as_ptr() as usize), UNKNOWN);
    }

    #[test]
    fn without_it_the_engine_keeps_its_own() {
        assert!(imports().is_empty() && !answers() && line().is_none());
        assert!(why_not().is_some());
    }
}
