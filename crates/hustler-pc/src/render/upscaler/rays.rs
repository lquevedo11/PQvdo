//! DLSS Ray Reconstruction (`LARP_RR`, or the settings' `ray_reconstruction`): NVIDIA's denoiser in the place of the engine's own for the
//! ray-traced reflections, which makes the larger picture as well.
//!
//! It wants to know more of a frame than DLSS does, and has it from what the engine's passes used, noted as they are recorded and looked for
//! at the upscaler's dispatch:
//!
//! - what the surfaces are: the pass that fills the G-buffer ([`drawn_into`]). Its set of targets is told by their formats, and by its motion
//!   and depth being those the upscaler is given (a mirror's is another);
//! - how far the reflected rays went: a texture the reflections' resolve reads ([`RESOLVE`], or [`ULTRA_RESOLVE`] in its place at the highest
//!   quality, which has the depth of the mirror image instead);
//! - the water and the glass, which are drawn after the G-buffer: what their ray passes read of them;
//! - the camera, as frame generation has it.
//!
//! `shaders/guides.hlsl` makes of these what NVIDIA's library takes. And the engine's own smoothing of the reflections is left out meanwhile:
//! some of its programs have a word of ours to go by ([`word`], `larp-shader`'s `by_hash/raw_reflections.rs`). In a frame that lacks something
//! (a menu, a cut) DLSS makes the picture as it does without.
//!
//! Not here yet of what LarpSandwich has: the motion of reflected things by themselves, the skin's guide, and the sun's and the lamps' shadows
//! unsmoothed. (From LarpSandwich's `larp-gpu/src/{gbuffer,rrdecode,rrhit,rr_layers,rr_raw}.rs`: larp, VODKA, rickestrickster/larp, Fidelity
//! and Foxhound's beer, GPL-3.0-or-later.)
use std::mem::ManuallyDrop;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering::*};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, Weak};
use std::time::Instant;

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

use super::super::generate::{At, texture, turn};
use super::super::textures::Tex;
use crate::d3d::err;

const GUIDES: &[u8] = include_bytes!("../../../shaders/guides.dxil");

static WANTED: AtomicBool = AtomicBool::new(false);
static READY: AtomicBool = AtomicBool::new(false);
static FAILED: AtomicBool = AtomicBool::new(false);
static WHY_NOT: OnceLock<String> = OnceLock::new();
/// The last picture was made by it.
static TAKES: AtomicBool = AtomicBool::new(false);
/// Each pixel's reflection is a ray's of its own: the reflections are traced at the size that is drawn.
static OWN_RAYS: AtomicBool = AtomicBool::new(false);
/// The width that is drawn, for that.
static DRAWN: AtomicU32 = AtomicU32::new(0);

/// The player's choice.
pub(crate) fn ask(on: Option<f64>) {
    WANTED.store(on == Some(1.0), Relaxed);
}

/// Why it cannot be chosen; `None`: it can.
pub(crate) fn why_not() -> Option<String> {
    if let Some(why) = WHY_NOT.get() {
        return Some(why.clone());
    }
    if FAILED.load(Relaxed) {
        return Some("it failed in this run; the log says how".into());
    }
    if !super::asked_for() {
        return Some("it needs the upscaler to be DLSS".into());
    }
    (!READY.load(Relaxed)).then(|| "it is not ready".into())
}

/// The library said whether it has it.
pub(super) fn said(there: Result<String, String>) {
    match there {
        Ok(said) => {
            READY.store(true, Relaxed);
            tracing::info!("ray reconstruction: DLSS has it: {said}");
        }
        Err(why) => {
            tracing::info!("ray reconstruction: not here: {why}");
            let _ = WHY_NOT.set(why);
        }
    }
}

/// The player wants it, and it is there.
pub(super) fn wanted() -> bool {
    WANTED.load(Relaxed) && READY.load(Relaxed) && !FAILED.load(Relaxed)
}

/// What the engine's passes use is to be noted.
#[inline]
pub(in crate::render) fn watching() -> bool {
    wanted() && super::answers()
}

pub(super) fn takes() -> bool {
    TAKES.load(Relaxed)
}

pub(super) fn took(it: bool) {
    TAKES.store(it, Relaxed);
}

/// It is over for this run.
pub(super) fn fails(why: &str) {
    TAKES.store(false, Relaxed);
    if !FAILED.swap(true, Relaxed) {
        tracing::error!("ray reconstruction: {why}; DLSS goes on without it");
    }
}

// ---- The programs ---------------------------------------------------------------------------------------------------------------------------

/// `CS_TemporalResolve2_Opaque_FrameStatistics`, and `CS_TemporalResolveOpaque_FrameStatistics` which runs in its place at the highest quality.
const RESOLVE: u64 = 0x71883e40620a567a;
const ULTRA_RESOLVE: u64 = 0x4031c6c05fa7ec48;
/// The water's ray passes, and `CS_TemporalResolveWater` and `CS_TemporalResolveAlpha` (glass) at the highest quality.
const WATER_RAYS: [u64; 2] = [0x049459e0c78e0d50, 0x11276d0c8bbe180a];
const WATER_RESOLVE: u64 = 0x441c0b3940ddfa2d;
const GLASS_RESOLVE: u64 = 0x1069ceb574bc92ca;

/// The programs that read a word of ours: the number of it among the words the engine hands them, and whether it counts where a reflection stands
/// for several pixels too. There the resolves go on mixing earlier frames in, which has the ripples of puddles in it.
pub const PROGRAMS: [(u64, u32, bool); 10] = [
    // CS_RayBudgeting_Cull_RayBinning, the rays each pixel is given.
    (0x03e3e26783a5799b, 7, false),
    (GLASS_RESOLVE, 7, false),
    (ULTRA_RESOLVE, 7, false),
    (WATER_RESOLVE, 7, false),
    // CS_SpatialFilter_Std.
    (0x63381c3250b287fa, 6, true),
    // CS_RayPrePass_Opaque_SSR.
    (0x7168dd781ca7efb9, 7, false),
    (RESOLVE, 6, false),
    // BilateralBlur.
    (0xdce085c07b9414b6, 6, true),
    // The rays' first pass without steps on the screen.
    (0xfd8393c7f4e0e3da, 7, false),
    // CS_SpatialFilter.
    (0xff6fdf23ce0b9048, 6, true),
];

/// By 31 a count or a weight that is shifted right by it is none.
const RAW: u32 = 31;

/// The word a program reads and its number, if it is one of [`PROGRAMS`]. (Always one for those: what the engine left there is not meant for them.)
#[inline]
pub(in crate::render) fn word(program: u64) -> Option<(u32, u32)> {
    let (_, number, always) = PROGRAMS[PROGRAMS.binary_search_by_key(&program, |p| p.0).ok()?];
    let raw = TAKES.load(Relaxed) && watching() && (always || OWN_RAYS.load(Relaxed));
    Some((number, if raw { RAW } else { 0 }))
}

/// What is noted of a program: views of its tables, by the root parameter and the 32-byte record in it.
#[inline]
pub(in crate::render) fn notes(program: u64) -> bool {
    matches!(program, RESOLVE | ULTRA_RESOLVE | WATER_RESOLVE | GLASS_RESOLVE) || WATER_RAYS.contains(&program)
}

/// How [`noted`] looks at what a program is given.
pub(in crate::render) trait Given {
    fn texture(&mut self, table: u8, record: u32) -> Option<Arc<Tex>>;
    /// Words of the constants there, from a byte on.
    fn constants(&mut self, table: u8, record: u32, from: u32) -> Option<[f32; 2]>;
}

/// The frame's constants, in every program's first table: the size of the reflections first, and the water's roughness besides its own.
const FRAME: (u8, u32) = (0, 129);
const WATER_BIAS: u32 = 0x264;

#[derive(Clone)]
struct Noted<T> {
    frame: u64,
    of: T,
}

struct Pass {
    /// Albedo, normals with smoothness, specular.
    all: [Weak<Tex>; 3],
    srgb: bool,
    size: [u32; 2],
    /// The numbers of its motion and depth.
    pair: [u32; 2],
}

#[derive(Clone)]
struct Hit {
    tex: Weak<Tex>,
    size: [u32; 2],
    /// It has the depth of the mirror image, not the distance.
    mirror: bool,
}

#[derive(Clone)]
struct Water {
    surface: Weak<Tex>,
    depth: Weak<Tex>,
    distance: Weak<Tex>,
    bias: f32,
}

#[derive(Clone)]
struct Glass {
    layer: Weak<Tex>,
    distance: Weak<Tex>,
    rays: Option<Weak<Tex>>,
}

struct Notes {
    passes: Vec<Noted<Pass>>,
    hit: Option<Noted<Hit>>,
    water: Option<Noted<Water>>,
    water_rays: Option<Noted<Weak<Tex>>>,
    glass: Option<Noted<Glass>>,
}

const NOTHING: Notes = Notes { passes: Vec::new(), hit: None, water: None, water_rays: None, glass: None };
static NOTES: Mutex<Notes> = Mutex::new(NOTHING);
/// Passes kept of a frame's (mirrors have some of the same kind).
const PASSES: usize = 16;
/// Passes and dispatches are recorded by several threads, and the frames' number goes on beside them.
const FRESH: u64 = 2;

fn notes_of() -> MutexGuard<'static, Notes> {
    NOTES.lock().unwrap_or_else(PoisonError::into_inner)
}

fn fresh<T>(note: &Noted<T>, now: u64) -> bool {
    note.frame.abs_diff(now) <= FRESH
}

/// The engine makes its pictures anew.
pub(super) fn forget() {
    *notes_of() = NOTHING;
    TAKES.store(false, Relaxed);
}

/// The set of targets the G-buffer's pass has: five of four bytes and the motion, with depth. (Decals have six of four bytes.)
pub(in crate::render) fn is_gbuffer(formats: [u32; 6]) -> bool {
    formats.iter().enumerate().all(|(i, f)| if i == 4 { matches!(f, 33 | 34) } else { (27..=29).contains(f) })
}

/// A pass draws into such a set. `srgb`: its first target is written as sRGB.
pub(in crate::render) fn drawn_into(colours: &[Arc<Tex>; 6], depth: &Arc<Tex>, srgb: bool, frame: u64) {
    let pair = [colours[4].id, depth.id];
    let mut notes = notes_of();
    if let Some(known) = notes.passes.iter_mut().find(|p| p.of.pair == pair && p.of.all[0].as_ptr() == Arc::as_ptr(&colours[0])) {
        known.frame = frame;
        return;
    }
    notes.passes.retain(|p| p.of.pair != pair && p.frame.abs_diff(frame) <= FRESH);
    if notes.passes.len() >= PASSES {
        notes.passes.remove(0);
    }
    let of = Pass { all: [0, 1, 2].map(|i| Arc::downgrade(&colours[i])), srgb, size: size(&colours[0]), pair };
    notes.passes.push(Noted { frame, of });
}

fn size(t: &Tex) -> [u32; 2] {
    [t.title.width as u32, t.title.height]
}

/// One of the programs of [`notes`] is about to run.
pub(in crate::render) fn noted(program: u64, given: &mut dyn Given, frame: u64) {
    let weak = |t: Arc<Tex>| Arc::downgrade(&t);
    match program {
        RESOLVE => {
            let Some(tex) = given.texture(1, 2) else { return };
            let whole = size(&tex);
            let said = given.constants(FRAME.0, FRAME.1, 0).unwrap_or_default().map(|v| if v.is_finite() { v.round() as u32 } else { 0 });
            if said.contains(&0) || said[0] > whole[0] || said[1] > whole[1] {
                return;
            }
            OWN_RAYS.store(4 * said[0] >= 3 * DRAWN.load(Relaxed).max(1), Relaxed);
            notes_of().hit = Some(Noted { frame, of: Hit { tex: weak(tex), size: said, mirror: false } });
        }
        ULTRA_RESOLVE => {
            OWN_RAYS.store(true, Relaxed);
            let Some(tex) = given.texture(1, 5) else { return };
            let of = Hit { size: size(&tex), tex: weak(tex), mirror: true };
            notes_of().hit = Some(Noted { frame, of });
        }
        WATER_RESOLVE => {
            let rays = given.texture(1, 5).map(|t| Noted { frame, of: weak(t) });
            notes_of().water_rays = rays;
        }
        GLASS_RESOLVE => {
            let (Some(layer), Some(distance)) = (given.texture(0, 117), given.texture(1, 2)) else { return };
            let of = Glass { layer: weak(layer), distance: weak(distance), rays: given.texture(1, 5).map(weak) };
            notes_of().glass = Some(Noted { frame, of });
        }
        _ => {
            let (Some(surface), Some(depth), Some(distance)) = (given.texture(1, 9), given.texture(1, 3), given.texture(1, 15)) else { return };
            let bias = given.constants(FRAME.0, FRAME.1, WATER_BIAS).map_or(0.0, |v| v[0]);
            let bias = if bias.is_finite() && bias.abs() <= 1.0 { bias } else { 0.0 };
            notes_of().water = Some(Noted { frame, of: Water { surface: weak(surface), depth: weak(depth), distance: weak(distance), bias } });
        }
    }
}

// ---- One frame's ----------------------------------------------------------------------------------------------------------------------------

/// How a texture is read: the format of the view, if there is one for what is expected in it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Reads {
    Bytes { srgb: bool },
    Depth,
    Floats,
    Pair,
    Word,
    Words,
}

fn view_format(format: u32, reads: Reads) -> Option<u32> {
    Some(match (reads, format) {
        (Reads::Bytes { srgb: true }, 27 | 29) => 29,
        (Reads::Bytes { .. }, 27..=29) => 28,
        (Reads::Depth, 19 | 20) => 21,
        (Reads::Depth, 39..=41) => 41,
        (Reads::Depth, 44 | 45) => 46,
        (Reads::Depth, 53 | 55 | 56) => 56,
        (Reads::Floats, 1 | 2) => 2,
        (Reads::Floats, 9 | 10) => 10,
        (Reads::Floats, 26) => 26,
        (Reads::Floats | Reads::Pair, 15 | 16) => 16,
        (Reads::Floats | Reads::Pair, 33 | 34) => 34,
        (Reads::Floats, 39 | 41) => 41,
        (Reads::Floats, 53 | 54) => 54,
        (Reads::Word, 39 | 42) => 42,
        (Reads::Words, 15 | 17) => 17,
        _ => return None,
    })
}

/// A texture, and the format it is read in.
struct Read {
    tex: Arc<Tex>,
    format: u32,
}

impl Read {
    fn of(tex: &Weak<Tex>, reads: Reads) -> Option<Read> {
        let tex = tex.upgrade()?;
        let format = view_format(tex.format, reads)?;
        Some(Read { tex, format })
    }
    fn covers(&self, render: [u32; 2]) -> bool {
        let s = size(&self.tex);
        s[0] >= render[0] && s[1] >= render[1]
    }
    fn within(&self, render: [u32; 2]) -> bool {
        let s = size(&self.tex);
        s[0] <= render[0] && s[1] <= render[1]
    }
}

/// What a frame's passes left, by the places `guides.hlsl` reads them at.
pub(super) struct Found {
    reads: [Option<Read>; PLACES],
    hit_size: [u32; 2],
    mirror: bool,
    bias: f32,
}

mod place {
    pub(super) const HIT: usize = 3;
    pub(super) const DEPTH: usize = 4;
    pub(super) const MOTION: usize = 5;
    pub(super) const WATER: usize = 6;
    pub(super) const WATER_RAYS: usize = 9;
    pub(super) const GLASS: usize = 10;
    pub(super) const GLASS_RAYS: usize = 12;
    pub(super) const COLOUR: usize = 13;
}
const PLACES: usize = 14;
const WRITTEN: usize = 8;

impl Found {
    /// The textures to be made readable, besides the upscaler's own.
    pub(super) fn textures(&self) -> Vec<Arc<Tex>> {
        self.reads.iter().flatten().map(|r| r.tex.clone()).collect()
    }
}

/// What there is for a picture of `render` with this colour, depth and motion. The error says what lacks.
pub(super) fn find(colour: &Arc<Tex>, depth: &Arc<Tex>, motion: &Arc<Tex>, render: [u32; 2], now: u64) -> Result<Found, String> {
    DRAWN.store(render[0], Relaxed);
    let own = |tex: &Arc<Tex>, reads, what: &str| Read::of(&Arc::downgrade(tex), reads).ok_or_else(|| format!("the {what} has format {}", tex.format));
    let (colour, depth, motion) = (own(colour, Reads::Floats, "picture")?, own(depth, Reads::Depth, "depth")?, own(motion, Reads::Floats, "motion")?);
    let notes = notes_of();
    let pair = [motion.tex.id, depth.tex.id];
    let pass = notes.passes.iter().filter(|p| fresh(p, now)).find(|p| p.of.pair == pair).ok_or("no pass of this frame drew the surfaces")?;
    if pass.of.size[0] < render[0] || pass.of.size[1] < render[1] {
        return Err(format!("the surfaces are {:?} for a picture of {render:?}", pass.of.size));
    }
    let mut reads: [Option<Read>; PLACES] = std::array::from_fn(|i| {
        let srgb = i == 0 && pass.of.srgb;
        pass.of.all.get(i).and_then(|t| Read::of(t, Reads::Bytes { srgb }))
    });
    if reads[..3].iter().any(Option::is_none) {
        return Err("the surfaces' textures are gone".into());
    }
    let (mut hit_size, mut mirror, mut bias) = ([0; 2], false, 0.0);
    if let Some(hit) = notes.hit.as_ref().filter(|h| fresh(h, now)) {
        reads[place::HIT] = Read::of(&hit.of.tex, Reads::Floats).filter(|_| hit.of.size.iter().zip(render).all(|(&s, r)| s > 0 && s <= r + 16));
        (hit_size, mirror) = (hit.of.size, hit.of.mirror);
        if mirror {
            hit_size = [hit_size[0].min(render[0]), hit_size[1].min(render[1])];
        }
    }
    // (A layer is given whole or not at all.)
    if let Some(water) = notes.water.as_ref().filter(|w| fresh(w, now)) {
        let all = (Read::of(&water.of.surface, Reads::Bytes { srgb: false }), Read::of(&water.of.depth, Reads::Depth), Read::of(&water.of.distance, Reads::Pair));
        if let (Some(surface), Some(depth), Some(distance)) = all
            && surface.covers(render) && depth.covers(render) && distance.within(render)
        {
            let of = size(&distance.tex);
            let rays = notes.water_rays.as_ref().filter(|r| fresh(r, now)).and_then(|r| Read::of(&r.of, Reads::Word));
            reads[place::WATER_RAYS] = rays.filter(|r| size(&r.tex) == of);
            bias = water.of.bias;
            [reads[place::WATER], reads[place::WATER + 1], reads[place::WATER + 2]] = [Some(surface), Some(depth), Some(distance)];
        }
    }
    if let Some(glass) = notes.glass.as_ref().filter(|g| fresh(g, now))
        && let (Some(layer), Some(distance)) = (Read::of(&glass.of.layer, Reads::Words), Read::of(&glass.of.distance, Reads::Pair))
        && layer.covers(render) && distance.within(render)
    {
        let of = size(&distance.tex);
        reads[place::GLASS_RAYS] = glass.of.rays.as_ref().and_then(|r| Read::of(r, Reads::Word)).filter(|r| size(&r.tex) == of);
        [reads[place::GLASS], reads[place::GLASS + 1]] = [Some(layer), Some(distance)];
    }
    if motion.covers(render) {
        reads[place::MOTION] = Some(motion);
    }
    (reads[place::DEPTH], reads[place::COLOUR]) = (Some(depth), Some(colour));
    Ok(Found { reads, hit_size, mirror, bias })
}

// ---- The guides -----------------------------------------------------------------------------------------------------------------------------

/// From the world into the view (a row of numbers stands to the left; right, up, forward), and from there into the picture.
pub(super) type Camera = [[[f32; 4]; 4]; 2];

/// The near and the far plane, if they are two.
fn planes(said: [f32; 2]) -> Option<[f32; 2]> {
    let [near, far] = [said[0].min(said[1]), said[0].max(said[1])];
    (!said.iter().any(|v| v.is_nan()) && near > 0.0 && near < far).then_some([near, far])
}

fn camera_words([to_view, to_clip]: &Camera) -> [f32; 12] {
    let axis = |j: usize, last: f32| [to_view[0][j], to_view[1][j], to_view[2][j], last];
    let all = [axis(0, to_clip[0][0]), axis(1, to_clip[1][1]), axis(2, 0.0)];
    std::array::from_fn(|i| all[i / 4][i % 4])
}

/// Where the eye is in the world.
fn eye(m: &[[f32; 4]; 4]) -> [f64; 3] {
    [0, 1, 2].map(|k| -(0..3).map(|j| f64::from(m[3][j]) * f64::from(m[k][j])).sum::<f64>())
}

/// The camera before: its three axes, each with how far along it this one's eye is from its own; and how it makes a picture.
fn camera_before(now: &Camera, before: &Camera) -> Option<[f32; 14]> {
    let (here, there) = (eye(&now[0]), eye(&before[0]));
    let mut words = [0.0f32; 14];
    for j in 0..3 {
        let axis = [0, 1, 2].map(|i| before[0][i][j]);
        words[4 * j..4 * j + 3].copy_from_slice(&axis);
        words[4 * j + 3] = (0..3).map(|k| f64::from(axis[k]) * (here[k] - there[k])).sum::<f64>() as f32;
    }
    (words[12], words[13]) = (before[1][0][0], before[1][1][1]);
    (words.iter().all(|v| v.is_finite()) && words[12] > 0.0 && words[13] > 0.0).then_some(words)
}

struct Program {
    signature: ID3D12RootSignature,
    state: ID3D12PipelineState,
}

fn program(device: &ID3D12Device) -> Result<&'static Program, String> {
    static MADE: OnceLock<Result<Program, String>> = OnceLock::new();
    let make = || {
        // SAFETY: a program of ours, with its root signature in it; plain creations.
        unsafe {
            let signature: ID3D12RootSignature = device.CreateRootSignature(0, GUIDES).map_err(err("the guides' root signature"))?;
            let mut desc = D3D12_COMPUTE_PIPELINE_STATE_DESC {
                pRootSignature: ManuallyDrop::new(Some(signature.clone())),
                CS: D3D12_SHADER_BYTECODE { pShaderBytecode: GUIDES.as_ptr().cast(), BytecodeLength: GUIDES.len() },
                ..Default::default()
            };
            let made = device.CreateComputePipelineState(&desc);
            ManuallyDrop::drop(&mut desc.pRootSignature);
            Ok(Program { signature, state: made.map_err(err("the guides' program"))? })
        }
    };
    MADE.get_or_init(make).as_ref().map_err(Clone::clone)
}

/// The formats of what the program writes: albedo, normals with roughness, specular albedo, the rays' distance, the reflections' motion, (two
/// buffers it only reads), and the picture.
const FORMATS: [Option<DXGI_FORMAT>; WRITTEN] = [
    Some(DXGI_FORMAT_R16G16B16A16_FLOAT),
    Some(DXGI_FORMAT_R16G16B16A16_FLOAT),
    Some(DXGI_FORMAT_R16G16B16A16_FLOAT),
    Some(DXGI_FORMAT_R16_FLOAT),
    Some(DXGI_FORMAT_R16G16_FLOAT),
    None,
    None,
    Some(DXGI_FORMAT_R16G16B16A16_FLOAT),
];

/// The textures the guides are in, for one size, and heaps to name everything in, one after the other: frames on their way read the others.
pub(super) struct Room {
    size: [u32; 2],
    all: Vec<ID3D12Resource>,
    heaps: Vec<ID3D12DescriptorHeap>,
    next: AtomicUsize,
}
// SAFETY: D3D12's objects are free-threaded.
unsafe impl Send for Room {}
// SAFETY: as above.
unsafe impl Sync for Room {}

const HEAPS: usize = 8;

impl Room {
    fn new(device: &ID3D12Device, size: [u32; 2]) -> Result<Room, String> {
        let all = FORMATS.iter().flatten().map(|&f| texture(size, f, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS)).collect::<Result<_, _>>()?;
        let desc = D3D12_DESCRIPTOR_HEAP_DESC {
            Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
            NumDescriptors: (PLACES + WRITTEN) as u32,
            Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
            NodeMask: 0,
        };
        // SAFETY: plain creations.
        let heaps = (0..HEAPS).map(|_| unsafe { device.CreateDescriptorHeap(&desc) }.map_err(err("the guides' views"))).collect::<Result<_, _>>()?;
        Ok(Room { size, all, heaps, next: AtomicUsize::new(0) })
    }
}

/// What the library is given besides DLSS's.
pub(super) struct Guides {
    pub(super) colour: ID3D12Resource,
    pub(super) albedo: ID3D12Resource,
    pub(super) specular: ID3D12Resource,
    pub(super) normals: ID3D12Resource,
    pub(super) distance: Option<ID3D12Resource>,
    pub(super) motion: Option<ID3D12Resource>,
    /// (The library reads it during the call.)
    pub(super) camera: Box<Camera>,
}

/// What stays from frame to frame.
#[derive(Default)]
pub(super) struct Kept {
    room: Option<Room>,
    old: Vec<(Instant, Room)>,
    before: Option<Camera>,
    /// Frames in a row whose camera was not there.
    without: u32,
}

/// One frame, as the upscaler is told of it.
pub(super) struct Told {
    pub(super) render: [u32; 2],
    pub(super) motion_scale: [f32; 2],
    pub(super) planes: [f32; 2],
    pub(super) inverted: bool,
    /// The motion is at the size that is drawn.
    pub(super) motion_drawn: bool,
    /// There is none before it.
    pub(super) reset: bool,
}

impl Kept {
    /// What is old goes when the card is through with it.
    pub(super) fn clean(&mut self, through: impl Fn(Instant) -> bool) {
        self.old.retain(|(since, _)| !through(*since));
    }

    pub(super) fn let_go(&mut self) {
        self.old.extend(self.room.take().map(|r| (Instant::now(), r)));
        self.before = None;
    }

    pub(super) fn is_empty(&self) -> bool {
        self.room.is_none() && self.old.is_empty()
    }

    /// This frame's camera; for one frame without, the one before.
    pub(super) fn camera(&mut self, there: Option<Camera>) -> Option<Camera> {
        self.without = if there.is_some() { 0 } else { self.without + 1 };
        there.or(self.before.filter(|_| self.without == 1))
    }

    /// Records what makes the guides; they can be read by dispatches afterwards, until [`Kept::home`].
    ///
    /// # Safety
    /// An open list whose state is anybody's afterwards. All of `found` can be read by dispatches in it.
    pub(super) unsafe fn make(&mut self, device: &ID3D12Device, list: &ID3D12GraphicsCommandList7, found: &Found, camera: Camera, told: &Told) -> Result<Guides, String> {
        let program = program(device)?;
        if self.room.as_ref().is_none_or(|r| r.size != told.render) {
            let before = self.before;
            self.let_go();
            self.before = before;
            self.room = Some(Room::new(device, told.render)?);
        }
        let room = self.room.as_ref().ok_or("no room")?;
        let depth_of = planes(told.planes);
        let before = self.before.replace(camera).filter(|_| !told.reset).and_then(|b| camera_before(&camera, &b));
        let scale = told.motion_scale.map(|s| if s == 0.0 { 1.0 } else { s });
        let has = |i: usize| found.reads[i].is_some();
        let moves = depth_of.is_some() && told.motion_drawn && has(place::MOTION) && before.is_some() && scale.iter().all(|s| s.is_finite());
        let hit = has(place::HIT);
        let bits = |all: &[(bool, u32)]| all.iter().filter(|(on, _)| *on).fold(0, |all, (_, bit)| all | bit);
        let flags = bits(&[(hit, 1), (told.inverted, 2), (depth_of.is_some(), 4), (hit && found.mirror, 8), (moves, 16)]);
        let depth = depth_of.is_some();
        let layers = bits(&[(depth && has(place::WATER), 1), (depth && has(place::WATER_RAYS), 2), (depth && has(place::GLASS), 4), (depth && has(place::GLASS_RAYS), 8)]);
        let [near, far] = depth_of.unwrap_or([1.0; 2]);
        let mut words = [0u32; 40];
        words[..7].copy_from_slice(&[told.render[0], told.render[1], flags, near.to_bits(), far.to_bits(), found.hit_size[0], found.hit_size[1]]);
        words[8..20].copy_from_slice(&camera_words(&camera).map(f32::to_bits));
        if let Some(before) = before.filter(|_| moves) {
            words[20..34].copy_from_slice(&before.map(f32::to_bits));
            words[34..36].copy_from_slice(&scale.map(f32::to_bits));
        }
        (words[36], words[37]) = (layers, found.bias.to_bits());

        let heap = &room.heaps[room.next.fetch_add(1, Relaxed) % HEAPS];
        // SAFETY: an open list, live textures, a heap no frame on its way reads, and descriptions that live for the calls.
        unsafe {
            let step = device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV) as usize;
            let start = heap.GetCPUDescriptorHandleForHeapStart().ptr;
            let at = |i: usize| D3D12_CPU_DESCRIPTOR_HANDLE { ptr: start + i * step };
            // (What is not there reads as nought, in a format of the kind the program declares.)
            const NONE: [u32; PLACES] = [28, 28, 28, 10, 41, 34, 28, 41, 34, 42, 17, 34, 42, 10];
            for (i, read) in found.reads.iter().enumerate() {
                let desc = D3D12_SHADER_RESOURCE_VIEW_DESC {
                    Format: DXGI_FORMAT(read.as_ref().map_or(NONE[i], |r| r.format) as i32),
                    ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
                    Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
                    Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 { Texture2D: D3D12_TEX2D_SRV { MipLevels: 1, ..Default::default() } },
                };
                device.CreateShaderResourceView(read.as_ref().map(|r| &r.tex.resource), Some(&desc), at(i));
            }
            let mut ours = room.all.iter();
            for (i, format) in FORMATS.iter().enumerate() {
                let (tex, desc) = match format {
                    Some(format) => (ours.next(), D3D12_UNORDERED_ACCESS_VIEW_DESC { Format: *format, ViewDimension: D3D12_UAV_DIMENSION_TEXTURE2D, ..Default::default() }),
                    None => {
                        let buffer = D3D12_BUFFER_UAV { NumElements: 1, StructureByteStride: 4, ..Default::default() };
                        (None, D3D12_UNORDERED_ACCESS_VIEW_DESC { ViewDimension: D3D12_UAV_DIMENSION_BUFFER, Anonymous: D3D12_UNORDERED_ACCESS_VIEW_DESC_0 { Buffer: buffer }, ..Default::default() })
                    }
                };
                device.CreateUnorderedAccessView(tex, None::<&ID3D12Resource>, Some(&desc), at(PLACES + i));
            }
            let all = |from: At, to: At| room.all.iter().map(|t| (t, from, to)).collect::<Vec<_>>();
            turn(list, &all(At::Home, At::Written));
            list.SetDescriptorHeaps(&[Some(heap.clone())]);
            list.SetComputeRootSignature(&program.signature);
            list.SetPipelineState(&program.state);
            list.SetComputeRoot32BitConstants(0, words.len() as u32, words.as_ptr().cast(), 0);
            list.SetComputeRootDescriptorTable(1, heap.GetGPUDescriptorHandleForHeapStart());
            list.Dispatch(told.render[0].div_ceil(8), told.render[1].div_ceil(8), 1);
            turn(list, &all(At::Written, At::Read));
        }
        static SAID: AtomicU32 = AtomicU32::new(u32::MAX);
        let what = flags | layers << 8;
        if SAID.swap(what, Relaxed) != what {
            tracing::info!("ray reconstruction: distances {hit} ({:?}, mirror {}), motion of reflections {moves}, water {}, glass {}", found.hit_size, found.mirror, layers & 1 != 0, layers & 4 != 0);
        }
        let [albedo, normals, specular, distance, motion, colour] = [0, 1, 2, 3, 4, 5].map(|i| room.all[i].clone());
        Ok(Guides { colour, albedo, specular, normals, distance: hit.then_some(distance), motion: moves.then_some(motion), camera: Box::new(camera) })
    }

    /// The library has read the guides.
    ///
    /// # Safety
    /// The list [`Kept::make`] was recorded in.
    pub(super) unsafe fn home(&self, list: &ID3D12GraphicsCommandList7) {
        if let Some(room) = &self.room {
            let all: Vec<_> = room.all.iter().map(|t| (t, At::Read, At::Home)).collect();
            // SAFETY: the caller's.
            unsafe { turn(list, &all) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_g_buffer_is_told_by_its_formats() {
        assert!(is_gbuffer([29, 28, 28, 28, 34, 28]) && is_gbuffer([27, 27, 28, 28, 33, 28]));
        assert!(!is_gbuffer([29, 28, 28, 28, 28, 28]) && !is_gbuffer([10, 28, 28, 28, 34, 28]));
    }

    #[test]
    fn only_the_programs_with_a_rule_have_a_word() {
        assert!(PROGRAMS.windows(2).all(|p| p[0].0 < p[1].0));
        assert_eq!(word(RESOLVE), Some((6, 0)));
        assert_eq!(word(ULTRA_RESOLVE), Some((7, 0)));
        assert_eq!(word(1), None);
        assert!(notes(RESOLVE) && notes(WATER_RAYS[1]) && !notes(0x63381c3250b287fa));
        // The first word each rule reads is the one that is given.
        let rules = include_str!("../../../../larp-shader/src/emit/by_hash/raw_reflections.rs");
        for number in [6, 7] {
            let read = format!("0xBEE1_03{number:02X}, //");
            assert_eq!(rules.matches(&read).count(), PROGRAMS.iter().filter(|p| p.1 == number).count(), "{number}");
        }
    }

    #[test]
    fn a_camera_that_goes_on_is_told_from_the_one_before() {
        // Looking along y; right is x, up is z.
        let at = |p: [f32; 3]| [[1.0, 0.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 1.0, 0.0, 0.0], [-p[0], -p[2], -p[1], 1.0]];
        let mut clip = [[0.0; 4]; 4];
        (clip[0][0], clip[1][1]) = (1.25, 2.5);
        let (before, now): (Camera, Camera) = ([at([10.0, 20.0, 3.0]), clip], [at([11.0, 22.0, 3.5]), clip]);
        assert_eq!(eye(&now[0]), [11.0, 22.0, 3.5]);
        assert_eq!(camera_before(&now, &before), Some([1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.5, 0.0, 1.0, 0.0, 2.0, 1.25, 2.5]));
        assert_eq!(camera_words(&now), [1.0, 0.0, 0.0, 1.25, 0.0, 0.0, 1.0, 2.5, 0.0, 1.0, 0.0, 0.0]);
        let mut kept = Kept { before: Some(before), ..Kept::default() };
        assert_eq!((kept.camera(None), kept.camera(None), kept.camera(Some(now))), (Some(before), None, Some(now)));
    }

    #[test]
    fn the_planes_come_either_way_round() {
        assert_eq!([planes([0.1, 500.0]), planes([500.0, 0.1]), planes([1.0, 1.0]), planes([f32::NAN, 1.0]), planes([0.0, 1.0])], [Some([0.1, 500.0]), Some([0.1, 500.0]), None, None, None]);
    }

    #[test]
    #[ignore = "needs a pack (`HUSTLER_TEST_PACK`)"]
    fn every_program_of_the_pack_has_its_word() {
        use crate::render::{pack::{Pack, tests::real}, desc::Stage, plan::Source};
        let pack = Pack::open(&real()).unwrap();
        let lacks: Vec<_> = PROGRAMS
            .iter()
            .filter(|(hash, number, _)| !pack.find(*hash, Stage::Compute).unwrap().bindings.words.iter().any(|(at, from)| at == number && matches!(from, Source::Constant { .. })))
            .map(|(hash, number, _)| (format!("{hash:016x}"), number, pack.find(*hash, Stage::Compute).unwrap().bindings.words.clone()))
            .collect();
        assert!(lacks.is_empty(), "{lacks:?}");
    }

    /// The program on the card: a wall in front of the camera, its colours as the engine writes them.
    #[test]
    #[ignore = "needs a card"]
    fn the_card_makes_the_guides() {
        use crate::render::testgpu::Gpu;
        let Some(gpu) = Gpu::get() else { return };
        let made = program(&gpu.device).map(|_| ());
        assert!(made.is_ok(), "{made:?}; {:?}", gpu.complaints());
        println!("{:?}", gpu.complaints());
    }
}
