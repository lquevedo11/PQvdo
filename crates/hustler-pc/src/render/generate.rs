//! Frame generation: pictures between two of the engine's, made by NVIDIA's DLSS (`upscaler/ngx.rs`) out of what the engine drew.
//!
//! It wants three things of a frame: the depth and the motion the upscaler was given, which the engine writes over again before it presents, so they
//! are copied in the upscaler's list ([`keep`]); the camera, out of the engine's viewport record, read at the same place; and the finished picture
//! without the interface, which is what the engine presents first (`screen.rs` lays the interface over every picture afterwards).
//!
//! A frame is recorded by one thread and presented by another, a frame or so later. What belongs together is found by the frame's number, which
//! Reflex gives it (`reflex.rs`); frame generation wants Reflex anyway. `later.rs` shows the pictures at even steps.
//!
//! (What the generator is told, and the camera's matrices, are from LarpSandwich's `larp-gpu/src/dlssfg.rs`, which is larp's and VODKA's.)
use std::collections::VecDeque;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering::*};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::Interface;

use super::submit::lock;
use super::upscaler::ngx::{self, Between, Generator};
use super::xess;
use crate::d3d::err;
use crate::title::get;

/// How many pictures the player wants between two of the engine's, and how many there can be.
static WANTED: AtomicU32 = AtomicU32::new(0);
static MOST: AtomicU32 = AtomicU32::new(0);
static WHY_NOT: OnceLock<String> = OnceLock::new();
static FAILED: AtomicBool = AtomicBool::new(false);
/// Where the program is mapped.
static BASE: AtomicUsize = AtomicUsize::new(0);

/// Who the player wants to make them, as the settings number them (0: nobody is chosen).
static WHO: AtomicU32 = AtomicU32::new(0);
const NVIDIA: u32 = 1;
const INTEL: u32 = 3;

/// The player's choice of who makes them; `None`: NVIDIA where the card can, else Intel.
pub(crate) fn ask_who(who: Option<f64>) {
    WHO.store(who.unwrap_or(0.0) as u32, Relaxed);
}

/// Why `who` cannot make them here; `None`: it can.
pub(crate) fn why_not_who(who: f64) -> Option<String> {
    match who as u32 {
        NVIDIA => WHY_NOT.get().cloned(),
        INTEL => xess::why_not(),
        _ => Some("this version has DLSS and XeSS".into()),
    }
}

/// Intel's is to make them ([`xess`]), not NVIDIA's.
pub(super) fn by_intel() -> bool {
    match WHO.load(Relaxed) {
        NVIDIA => false,
        INTEL => true,
        _ => WHY_NOT.get().is_some(),
    }
}

/// The player's choice: so many between two; `None`: none.
pub(crate) fn ask(many: Option<f64>) {
    WANTED.store(many.unwrap_or(0.0) as u32, Relaxed);
}

/// Why there cannot be so many; `None`: there can.
pub(crate) fn why_not(many: u32) -> Option<String> {
    if !super::upscaler::asked_for() {
        return Some("it needs the upscaler to be DLSS".into());
    }
    if by_intel() {
        let most = xess::most();
        return xess::why_not().or_else(|| (many > most).then(|| format!("XeSS makes {}x at the most on this card", most + 1)));
    }
    if let Some(why) = WHY_NOT.get() {
        return Some(why.clone());
    }
    if FAILED.load(Relaxed) {
        return Some("it failed in this run; the log says how".into());
    }
    match MOST.load(Relaxed) {
        0 => Some("it is not ready".into()),
        most if many > most => Some(format!("this card makes {}x at the most", most + 1)),
        _ => None,
    }
}

/// How many pictures there are to be between two of the engine's now.
pub(super) fn wanted() -> u32 {
    let wanted = WANTED.load(Relaxed);
    if wanted == 0 || !super::upscaler::answers() {
        return 0;
    }
    if by_intel() {
        return wanted.min(xess::most());
    }
    if FAILED.load(Relaxed) { 0 } else { wanted.min(MOST.load(Relaxed)) }
}

/// Looks whether the card can.
///
/// # Safety
/// The program of this build is mapped at `base`. Behind [`super::upscaler`] and [`super::reflex`].
pub unsafe fn install(base: usize) {
    BASE.store(base, Relaxed);
    let there = if super::reflex::follows() { ngx::generates() } else { Err("it needs Reflex, which is not here".into()) };
    match there {
        Ok(most) => {
            MOST.store(most, Relaxed);
            tracing::info!("frame generation: DLSS has it, {}x at the most", most + 1);
        }
        Err(why) => {
            tracing::info!("frame generation: not here: {why}");
            let _ = WHY_NOT.set(why);
        }
    }
}

// ---- What a frame leaves for it -------------------------------------------------------------------------------------------------------------

/// Copies of a frame's depth and motion.
pub(super) struct Copies {
    pub(super) depth: ID3D12Resource,
    pub(super) motion: ID3D12Resource,
    of: [(u64, u32, i32); 2],
}

/// One frame's, from its upscaler to its present.
pub(super) struct Kept {
    frame: u64,
    pub(super) copies: Arc<Copies>,
    pub(super) render: [u32; 2],
    pub(super) motion_size: [u32; 2],
    pub(super) motion_scale: [f32; 2],
    pub(super) jitter: [f32; 2],
    pub(super) inverted: bool,
    pub(super) jittered: bool,
    pub(super) reset: bool,
    view: Option<View>,
}

impl Kept {
    /// Its camera: from the world into its view, and from there into the picture.
    pub(super) fn sight(&self) -> Option<[[[f32; 4]; 4]; 2]> {
        self.view.as_ref().map(|v| [single(&v.from_world), single(&v.to_clip)])
    }
}

/// What the upscaler was told.
pub(super) struct Told {
    pub(super) render: [u32; 2],
    pub(super) output: [u32; 2],
    pub(super) motion_scale: [f32; 2],
    pub(super) jitter: [f32; 2],
    /// `FFX_UPSCALE_ENABLE_*`.
    pub(super) flags: u32,
    pub(super) reset: bool,
    pub(super) planes: [f32; 2],
    /// Up and down, in radians.
    pub(super) angle: f32,
}

/// Frames that are not presented yet, the oldest first; more than so many were given up.
const WAITING: usize = 4;
/// Copies there are at the most.
const COPIES: usize = 8;
/// What nobody uses any more is kept for so long: the card may still be at it.
const GONE: Duration = Duration::from_secs(5);

#[derive(Default)]
struct Shelf {
    waiting: VecDeque<Kept>,
    copies: Vec<Arc<Copies>>,
    old: Vec<(Instant, Arc<Copies>)>,
}

static SHELF: Mutex<Shelf> = Mutex::new(Shelf { waiting: VecDeque::new(), copies: Vec::new(), old: Vec::new() });
/// Frames kept; found at their presents; generated to.
static COUNTS: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];

impl Shelf {
    fn copies(&mut self, depth: &ID3D12Resource, motion: &ID3D12Resource) -> Result<Arc<Copies>, String> {
        // SAFETY: questions about live textures.
        let all = [depth, motion].map(|t| unsafe { t.GetDesc() });
        let of = all.map(|d| (d.Width, d.Height, d.Format.0));
        let now = Instant::now();
        self.old.retain(|(since, _)| since.elapsed() < GONE);
        let (fit, other) = std::mem::take(&mut self.copies).into_iter().partition(|c| c.of == of);
        self.copies = fit;
        self.old.extend(other.into_iter().map(|c| (now, c)));
        // (One that nobody holds was read by a list that is on its way already, on the same queue the new copy goes to.)
        if let Some(free) = self.copies.iter().find(|c| Arc::strong_count(c) == 1) {
            return Ok(free.clone());
        }
        if self.copies.len() >= COPIES {
            return Err("all copies are in use".into());
        }
        let like = |d: &D3D12_RESOURCE_DESC| texture([d.Width as u32, d.Height], d.Format, d.Flags & D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL);
        let made = Arc::new(Copies { depth: like(&all[0])?, motion: like(&all[1])?, of });
        self.copies.push(made.clone());
        Ok(made)
    }
}

/// A texture of ours on the card, which lies at home (as the renderer's do between lists).
pub(super) fn texture([width, height]: [u32; 2], format: DXGI_FORMAT, flags: D3D12_RESOURCE_FLAGS) -> Result<ID3D12Resource, String> {
    let device = &super::card::get().ok_or("there is no card")?.device;
    let desc = D3D12_RESOURCE_DESC1 {
        Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
        Width: width.into(),
        Height: height,
        DepthOrArraySize: 1,
        MipLevels: 1,
        Format: format,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Flags: flags,
        ..Default::default()
    };
    let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
    let mut made: Option<ID3D12Resource> = None;
    let what = "a picture for frame generation";
    // SAFETY: a plain creation.
    unsafe {
        let device: ID3D12Device10 = device.cast().map_err(err(what))?;
        device.CreateCommittedResource3(&heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_BARRIER_LAYOUT_COMMON, None, None, None, &mut made).map_err(err(what))?;
    }
    made.ok_or_else(|| what.into())
}

/// What a texture is used for in a list of ours.
#[derive(Clone, Copy)]
pub(super) enum At {
    Home,
    Read,
    Written,
    From,
    To,
    Target,
}

impl At {
    fn api(self) -> (D3D12_BARRIER_SYNC, D3D12_BARRIER_ACCESS, D3D12_BARRIER_LAYOUT) {
        match self {
            At::Home => (D3D12_BARRIER_SYNC_ALL, D3D12_BARRIER_ACCESS_COMMON, D3D12_BARRIER_LAYOUT_COMMON),
            At::Read => (D3D12_BARRIER_SYNC_COMPUTE_SHADING, D3D12_BARRIER_ACCESS_SHADER_RESOURCE, D3D12_BARRIER_LAYOUT_SHADER_RESOURCE),
            At::Written => (D3D12_BARRIER_SYNC_COMPUTE_SHADING, D3D12_BARRIER_ACCESS_UNORDERED_ACCESS, D3D12_BARRIER_LAYOUT_UNORDERED_ACCESS),
            At::From => (D3D12_BARRIER_SYNC_COPY, D3D12_BARRIER_ACCESS_COPY_SOURCE, D3D12_BARRIER_LAYOUT_COPY_SOURCE),
            At::To => (D3D12_BARRIER_SYNC_COPY, D3D12_BARRIER_ACCESS_COPY_DEST, D3D12_BARRIER_LAYOUT_COPY_DEST),
            At::Target => (D3D12_BARRIER_SYNC_RENDER_TARGET, D3D12_BARRIER_ACCESS_RENDER_TARGET, D3D12_BARRIER_LAYOUT_RENDER_TARGET),
        }
    }
}

/// # Safety
/// An open list; the textures live until it has run.
pub(super) unsafe fn turn(list: &ID3D12GraphicsCommandList7, all: &[(&ID3D12Resource, At, At)]) {
    let barriers: Vec<_> = all
        .iter()
        .map(|&(of, from, to)| {
            let (a, b) = (from.api(), to.api());
            D3D12_TEXTURE_BARRIER {
                SyncBefore: a.0,
                SyncAfter: b.0,
                AccessBefore: a.1,
                AccessAfter: b.1,
                LayoutBefore: a.2,
                LayoutAfter: b.2,
                // SAFETY: a borrowed pointer the barrier never releases.
                pResource: unsafe { std::mem::transmute_copy(of) },
                Subresources: D3D12_BARRIER_SUBRESOURCE_RANGE { IndexOrFirstMipLevel: u32::MAX, ..Default::default() },
                Flags: D3D12_TEXTURE_BARRIER_FLAG_NONE,
            }
        })
        .collect();
    let group = [D3D12_BARRIER_GROUP {
        Type: D3D12_BARRIER_TYPE_TEXTURE,
        NumBarriers: barriers.len() as u32,
        Anonymous: D3D12_BARRIER_GROUP_0 { pTextureBarriers: barriers.as_ptr() },
    }];
    // SAFETY: the caller's.
    unsafe { list.Barrier(&group) };
}

/// The upscaler has read a frame's depth and motion in this list: they are kept for the frame's present.
///
/// # Safety
/// An open list, and two textures that shaders may read now.
pub(super) unsafe fn keep(list: *mut c_void, depth: *mut c_void, motion: *mut c_void, told: &Told) {
    if wanted() == 0 && !super::neural::wanted() {
        return;
    }
    // SAFETY: the caller's; they are only lent.
    let done = unsafe { kept(list, depth, motion, told) };
    if let Err(why) = done {
        static SAID: AtomicBool = AtomicBool::new(false);
        if !SAID.swap(true, Relaxed) {
            tracing::warn!("frame generation: a frame has nothing for it: {why}");
        }
    }
}

/// # Safety
/// As [`keep`].
unsafe fn kept(list: *mut c_void, depth: *mut c_void, motion: *mut c_void, told: &Told) -> Result<(), String> {
    // SAFETY: the caller's.
    let (list, depth, motion) = unsafe {
        let list = ID3D12GraphicsCommandList::from_raw_borrowed(&list).ok_or("no list")?;
        let list: ID3D12GraphicsCommandList7 = list.cast().map_err(err("a list that knows barriers"))?;
        (list, ID3D12Resource::from_raw_borrowed(&depth).ok_or("no depth")?, ID3D12Resource::from_raw_borrowed(&motion).ok_or("no motion")?)
    };
    let inverted = told.flags & 1 << 3 != 0;
    let view = camera().and_then(|c| View::of(&c, told.planes, told.angle, inverted));
    let mut shelf = lock(&SHELF);
    let copies = shelf.copies(depth, motion)?;
    // SAFETY: the caller's; copies of the same size and format.
    unsafe {
        turn(&list, &[(depth, At::Read, At::From), (motion, At::Read, At::From), (&copies.depth, At::Home, At::To), (&copies.motion, At::Home, At::To)]);
        list.CopyResource(&copies.depth, depth);
        list.CopyResource(&copies.motion, motion);
        turn(&list, &[(depth, At::From, At::Read), (motion, At::From, At::Read), (&copies.depth, At::To, At::Home), (&copies.motion, At::To, At::Home)]);
    }
    shelf.waiting.push_back(Kept {
        frame: super::reflex::drawing(),
        copies,
        render: told.render,
        motion_size: if told.flags & 1 << 1 != 0 { told.output } else { told.render },
        motion_scale: told.motion_scale,
        jitter: told.jitter,
        inverted,
        jittered: told.flags & 1 << 2 != 0,
        reset: told.reset,
        view,
    });
    while shelf.waiting.len() > WAITING {
        shelf.waiting.pop_front();
    }
    COUNTS[0].fetch_add(1, Relaxed);
    Ok(())
}

/// What was kept of this frame. (What is older is of frames that were never shown.)
pub(super) fn take(frame: u64) -> Option<Kept> {
    let mut shelf = lock(&SHELF);
    let mut found = None;
    while shelf.waiting.front().is_some_and(|k| k.frame <= frame) {
        found = shelf.waiting.pop_front().filter(|k| k.frame == frame);
    }
    COUNTS[1].fetch_add(found.is_some().into(), Relaxed);
    found
}

/// Nobody generates any more.
pub(super) fn forget() {
    let mut shelf = lock(&SHELF);
    shelf.waiting.clear();
    let now = Instant::now();
    let all = std::mem::take(&mut shelf.copies);
    shelf.old.extend(all.into_iter().map(|c| (now, c)));
}

// ---- The camera -----------------------------------------------------------------------------------------------------------------------------

struct Camera {
    /// Rows: right, up, back, and where it is.
    matrix: [[f32; 4]; 4],
    near: f32,
    far: f32,
    /// Up and down, in degrees.
    angle: f32,
    aspect: f32,
}

/// The camera of the frame this thread draws, picked as the engine's own way to its upscaler picks it.
fn camera() -> Option<Camera> {
    let base = BASE.load(Relaxed);
    let v = larp_game::hooks::hooks(crate::title::BUILD)?.viewports?;
    let block = crate::engine::thread_block();
    if base == 0 || block == 0 {
        return None;
    }
    // SAFETY: the engine's data of this thread and its table in the mapped image; the index is looked at first.
    unsafe {
        let flags: u32 = get(block + v.thread_flags);
        let index: i32 = get(base + v.index[usize::from(flags & v.thread_mask != 0)]);
        if !(0..16).contains(&index) {
            return None;
        }
        let record = base + v.table + index as usize * v.record;
        let [near, far, angle, aspect]: [f32; 4] = get(record + v.perspective);
        Some(Camera { matrix: get(record + v.camera), near, far, angle, aspect })
    }
}

/// The camera of the frame this thread draws: from the world into its view (right, up, forward), and from there into the picture. It has to be the
/// one the upscaler was told of.
pub(super) fn sight(planes: [f32; 2], angle: f32, inverted: bool) -> Option<[[[f32; 4]; 4]; 2]> {
    let view = View::of(&camera()?, planes, angle, inverted)?;
    Some([single(&view.from_world), single(&view.to_clip)])
}

type M4 = [[f64; 4]; 4];

fn mul(a: &M4, b: &M4) -> M4 {
    std::array::from_fn(|i| std::array::from_fn(|j| (0..4).map(|k| a[i][k] * b[k][j]).sum()))
}

fn single(m: &M4) -> [[f32; 4]; 4] {
    m.map(|row| row.map(|v| v as f32))
}

/// A camera as the generator wants it: right, up and forward are its axes, and a row of numbers stands to the left of each matrix.
#[derive(Clone, Copy)]
struct View {
    to_world: M4,
    from_world: M4,
    to_clip: M4,
    from_clip: M4,
    near: f32,
    far: f32,
    angle: f32,
    aspect: f32,
}

impl View {
    /// Of the engine's, if it is one, and the one the upscaler was told of.
    fn of(c: &Camera, planes: [f32; 2], angle: f32, inverted: bool) -> Option<View> {
        const FAR: f64 = 1e30;
        let axis = |i: usize| [0, 1, 2].map(|j| f64::from(c.matrix[i][j]));
        let [right, up, back, at] = [0, 1, 2, 3].map(axis);
        let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        let whole = [right, up, back].iter().all(|a| (dot(*a, *a) - 1.0).abs() < 0.02);
        let square = [(right, up), (up, back), (back, right)].iter().all(|(a, b)| dot(*a, *b).abs() < 0.02);
        if !(whole && square && at.iter().all(|v| v.is_finite())) || [c.near, c.far, planes[0], planes[1]].iter().any(|v| v.is_nan()) {
            return None;
        }
        // (The two planes come either way round.)
        let [near, far] = [c.near.min(c.far), c.near.max(c.far)].map(f64::from);
        let [least, most] = [planes[0].min(planes[1]), planes[0].max(planes[1])].map(f64::from);
        let (own, aspect) = (f64::from(c.angle).to_radians(), f64::from(c.aspect));
        let close = |a: f64, b: f64| (a >= FAR && b >= FAR) || (a - b).abs() <= 1e-3 * a.abs().max(b.abs());
        let sound = near > 0.0 && near < far.min(FAR) && own > 0.01 && own < 3.1 && aspect > 0.1 && aspect < 10.0;
        if !(sound && close(near, least) && close(far, most) && close(own, angle.into())) {
            return None;
        }
        let y = 1.0 / (own * 0.5).tan();
        let x = y / aspect;
        let (a, b) = match (far >= FAR, inverted) {
            (false, false) => (far / (far - near), -near * far / (far - near)),
            (false, true) => (-near / (far - near), near * far / (far - near)),
            (true, false) => (1.0, -near),
            (true, true) => (0.0, near),
        };
        let forward = back.map(|v| -v);
        let row = |a: [f64; 3], w: f64| [a[0], a[1], a[2], w];
        Some(View {
            to_world: [row(right, 0.0), row(up, 0.0), row(forward, 0.0), row(at, 1.0)],
            from_world: [
                [right[0], up[0], forward[0], 0.0],
                [right[1], up[1], forward[1], 0.0],
                [right[2], up[2], forward[2], 0.0],
                [-dot(at, right), -dot(at, up), -dot(at, forward), 1.0],
            ],
            to_clip: [[x, 0.0, 0.0, 0.0], [0.0, y, 0.0, 0.0], [0.0, 0.0, a, 1.0], [0.0, 0.0, b, 0.0]],
            from_clip: [[1.0 / x, 0.0, 0.0, 0.0], [0.0, 1.0 / y, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0 / b], [0.0, 0.0, 1.0, -a / b]],
            near: near as f32,
            far: far.min(FAR) as f32,
            angle: own as f32,
            aspect: aspect as f32,
        })
    }

    /// From where this one shows something to where `other` does.
    fn to(&self, other: &View) -> [[f32; 4]; 4] {
        single(&mul(&mul(&mul(&self.from_clip, &self.to_world), &other.from_world), &other.to_clip))
    }
}

// ---- Generating -----------------------------------------------------------------------------------------------------------------------------

/// The generator, and what it had last.
pub(super) struct Maker {
    of: Option<([u32; 2], Generator)>,
    /// The engine's picture, which it reads; and those it makes.
    picture: ID3D12Resource,
    pub(super) made: Vec<ID3D12Resource>,
    size: [u32; 2],
    format: DXGI_FORMAT,
    before: Option<(View, Instant)>,
    failures: u32,
}

/// Longer than this between two frames, and the later one has none before it.
const APART: Duration = Duration::from_millis(250);
/// So many failures in a row, and it is over for this run.
const ENOUGH: u32 = 8;

impl Maker {
    pub(super) fn new(many: u32, size: [u32; 2], format: DXGI_FORMAT) -> Result<Maker, String> {
        let one = || texture(size, format, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS);
        let picture = texture(size, format, D3D12_RESOURCE_FLAG_NONE)?;
        Ok(Maker { of: None, picture, made: (0..many).map(|_| one()).collect::<Result<_, _>>()?, size, format, before: None, failures: 0 })
    }

    /// Records what makes the pictures between the last frame and this one. Whether there are any to show.
    ///
    /// # Safety
    /// An open list of the engine's queue, whose state is anybody's afterwards. `shown` lies at home and lives until it has run, and so does this;
    /// the card is through with all earlier ones when this goes.
    pub(super) unsafe fn make(&mut self, list: &ID3D12GraphicsCommandList7, shown: &ID3D12Resource, kept: Option<&Kept>) -> bool {
        let Some((kept, view)) = kept.and_then(|k| Some((k, k.view?))) else {
            self.before = None;
            return false;
        };
        // SAFETY: the caller's.
        match unsafe { self.making(list, shown, kept, &view) } {
            Ok(there) => {
                self.failures = 0;
                COUNTS[2].fetch_add(there.into(), Relaxed);
                there
            }
            Err(why) => {
                self.failures += 1;
                self.before = None;
                if self.failures == 1 {
                    tracing::warn!("frame generation: {why}");
                }
                if self.failures >= ENOUGH && !FAILED.swap(true, Relaxed) {
                    tracing::error!("frame generation: {why}; that was {ENOUGH} times in a row, it is off for this run");
                }
                false
            }
        }
    }

    /// # Safety
    /// As [`Self::make`].
    unsafe fn making(&mut self, list: &ID3D12GraphicsCommandList7, shown: &ID3D12Resource, kept: &Kept, view: &View) -> Result<bool, String> {
        let now = Instant::now();
        let before = self.before.filter(|(_, when)| !kept.reset && now.saturating_duration_since(*when) < APART).map(|(view, _)| view);
        if self.of.as_ref().is_none_or(|(render, _)| *render != kept.render) {
            // (The one there was: the card may be at it. It is given time, as the copies are.)
            retire(self.of.take());
            // SAFETY: the caller's list.
            let made = unsafe { Generator::new(list.as_raw(), self.size, self.format.0 as u32, kept.render)? };
            tracing::info!("frame generation: DLSS makes {} between two frames of {:?}, format {}, drawn at {:?}", self.made.len(), self.size, self.format.0, kept.render);
            self.of = Some((kept.render, made));
        }
        let (_, generator) = self.of.as_ref().ok_or("no generator")?;
        let earlier = before.unwrap_or(*view);
        let scale = |i: usize| if kept.motion_scale[i] == 0.0 { 1.0 } else { kept.motion_scale[i] / kept.motion_size[i].max(1) as f32 };
        let axes = [0, 1, 2, 3].map(|i| [0, 1, 2].map(|j| view.to_world[i][j] as f32));
        let what = Between {
            picture: self.picture.as_raw(),
            depth: kept.copies.depth.as_raw(),
            motion: kept.copies.motion.as_raw(),
            to_clip: single(&view.to_clip),
            from_clip: single(&view.from_clip),
            to_earlier: view.to(&earlier),
            from_earlier: earlier.to(view),
            jitter: kept.jitter,
            motion_scale: [scale(0), scale(1)],
            motion_size: kept.motion_size,
            render: kept.render,
            axes,
            planes: [view.near, view.far],
            angle: view.angle,
            aspect: view.aspect,
            inverted: kept.inverted,
            jittered: kept.jittered,
            reset: before.is_none() || self.before.is_none(),
            many: self.made.len() as u32,
        };
        // SAFETY: the caller's; every texture is as it has to be for its use.
        let done = unsafe {
            turn(list, &[(&self.picture, At::Home, At::To)]);
            list.CopyResource(&self.picture, shown);
            let mut there = vec![(&self.picture, At::To, At::Read), (&kept.copies.depth, At::Home, At::Read), (&kept.copies.motion, At::Home, At::Read)];
            there.extend(self.made.iter().map(|t| (t, At::Home, At::Written)));
            turn(list, &there);
            let done = self.made.iter().enumerate().try_for_each(|(i, out)| generator.make(list.as_raw(), &what, i as u32 + 1, out.as_raw()));
            let mut back = vec![(&self.picture, At::Read, At::Home), (&kept.copies.depth, At::Read, At::Home), (&kept.copies.motion, At::Read, At::Home)];
            back.extend(self.made.iter().map(|t| (t, At::Written, At::Home)));
            turn(list, &back);
            done
        };
        done?;
        self.before = Some((*view, now));
        // (Between a frame and one that has none before it there is nothing.)
        Ok(!what.reset)
    }
}

/// Generators nobody uses any more, since when.
static OLD: Mutex<Vec<(Instant, Generator)>> = Mutex::new(Vec::new());

fn retire(of: Option<([u32; 2], Generator)>) {
    let mut old = lock(&OLD);
    old.retain(|(since, _)| since.elapsed() < GONE);
    old.extend(of.map(|(_, g)| (Instant::now(), g)));
}

/// Pictures the window has shown while there was generation.
static SHOWN: AtomicU64 = AtomicU64::new(0);
/// When the last one was, the times between them since the last [`line`] and from a frame's tick until the window had it (milliseconds).
static STEPS: Mutex<(Option<Instant>, Vec<f32>, Vec<f32>)> = Mutex::new((None, Vec::new(), Vec::new()));
/// Half of the frames came within so many microseconds after their ticks.
static DELAY: AtomicU64 = AtomicU64::new(0);

/// The window has got a picture; `began`: the tick of the frame it is, if it is the engine's own.
pub(super) fn showed(began: Option<Instant>) {
    const ROOM: usize = 4096;
    SHOWN.fetch_add(1, Relaxed);
    let now = Instant::now();
    let (last, steps, delays) = &mut *lock(&STEPS);
    let ms = |since: Instant| now.saturating_duration_since(since).as_secs_f32() * 1000.0;
    if let Some(before) = last.replace(now).filter(|_| steps.len() < ROOM) {
        steps.push(ms(before));
    }
    delays.extend(began.filter(|_| delays.len() < ROOM).map(ms));
}

/// The window gets so many pictures by one present of Intel's, the engine's own among them.
pub(super) fn counted(pictures: u32) {
    SHOWN.fetch_add(pictures.into(), Relaxed);
    COUNTS[2].fetch_add((pictures > 1).into(), Relaxed);
}

/// From a frame's tick until the window has it, in milliseconds; none: nothing is generated.
pub(super) fn delay() -> Option<f32> {
    let delay = DELAY.load(Relaxed);
    (delay > 0 && wanted() > 0).then_some(delay as f32 / 1000.0)
}

/// One of the sorted numbers: so many of a hundred are smaller.
fn part(all: &[f32], hundredths: usize) -> f32 {
    all.get((all.len() * hundredths / 100).min(all.len().saturating_sub(1))).copied().unwrap_or(0.0)
}

/// Pictures a second that were shown when [`line`] last counted them (a float's bits).
static RATE: AtomicU32 = AtomicU32::new(0);

/// How many pictures there are for each of the engine's, and how many a second the window shows. Nothing without generated ones.
pub(crate) fn rate() -> Option<(u32, f32)> {
    line();
    let (many, rate) = (wanted(), f32::from_bits(RATE.load(Relaxed)));
    (many > 0 && rate > 0.0).then_some((many + 1, rate))
}

/// For people: how many pictures a second the window shows with the generated ones. Counted anew once a second at the most.
pub(crate) fn line() -> Option<String> {
    static LAST: Mutex<(Option<(Instant, u64)>, Option<String>)> = Mutex::new((None, None));
    let many = wanted();
    let mut last = lock(&LAST);
    if many == 0 {
        *last = (None, None);
        RATE.store(0, Relaxed);
        return None;
    }
    let (now, all) = (Instant::now(), SHOWN.load(Relaxed));
    match last.0 {
        Some((since, before)) if now.saturating_duration_since(since) >= Duration::from_secs(1) => {
            let rate = (all - before) as f64 / now.saturating_duration_since(since).as_secs_f64();
            let [kept, found, made] = COUNTS.each_ref().map(|c| c.swap(0, Relaxed));
            let (mut steps, mut delays) = {
                let (_, steps, delays) = &mut *lock(&STEPS);
                (std::mem::take(steps), std::mem::take(delays))
            };
            steps.sort_by(f32::total_cmp);
            delays.sort_by(f32::total_cmp);
            DELAY.store((part(&delays, 50) * 1000.0) as u64, Relaxed);
            RATE.store((rate as f32).to_bits(), Relaxed);
            tracing::info!(
                "frame generation {}x by {}: {rate:.0} pictures a second shown; {kept} frames kept, {found} found at their presents, {made} generated to; from one picture to the next \
                 {:.1} ms (5 of 100 within {:.1}, 95 within {:.1}); {:.1} ms from a tick to the window",
                many + 1,
                if by_intel() { "XeSS" } else { "DLSS" },
                part(&steps, 50),
                part(&steps, 5),
                part(&steps, 95),
                part(&delays, 50)
            );
            *last = (Some((now, all)), Some(format!("{rate:.0} fps   {} {}x", if by_intel() { "XeSS" } else { "DLSS" }, many + 1)));
        }
        None => last.0 = Some((now, all)),
        _ => {}
    }
    last.1.clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn camera_at(x: f32) -> Camera {
        // Looks along -Z of its rows: forward is +X of the world.
        Camera { matrix: [[0.0, -1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [-1.0, 0.0, 0.0, 0.0], [x, 2.0, 3.0, 1.0]], near: 0.1, far: 5000.0, angle: 50.0, aspect: 16.0 / 9.0 }
    }

    #[test]
    fn a_camera_leads_from_one_frame_to_the_other() {
        let angle = 50f32.to_radians();
        let of = |x| View::of(&camera_at(x), [5000.0, 0.1], angle, true).unwrap();
        let (now, before) = (of(10.0), of(9.0));
        // A point 10 in front of it now was 11 in front of it; it stays in the middle, and its depth is near / distance as good as.
        let clip = |v: &View, forward: f64| {
            let p = [0.0, 0.0, forward, 1.0];
            let c: [f64; 4] = std::array::from_fn(|j| (0..4).map(|k| p[k] * v.to_clip[k][j]).sum());
            [c[0] / c[3], c[1] / c[3], c[2] / c[3]]
        };
        let here = clip(&now, 10.0);
        let there = now.to(&before);
        let c: [f64; 4] = std::array::from_fn(|j| (0..4).map(|k| [here[0], here[1], here[2], 1.0][k] * f64::from(there[k][j])).sum());
        let want = clip(&before, 11.0);
        assert!((0..3).all(|i| (c[i] / c[3] - want[i]).abs() < 1e-5), "{c:?} {want:?}");
        assert!((here[2] - 0.01).abs() < 1e-4, "{here:?}");
    }

    #[test]
    fn a_camera_that_is_not_the_upscalers_is_none() {
        let c = camera_at(0.0);
        assert!(View::of(&c, [0.1, 5000.0], 0.5, true).is_none() && View::of(&c, [0.2, 5000.0], 50f32.to_radians(), true).is_none());
        let bent = Camera { matrix: [[0.0; 4]; 4], ..camera_at(0.0) };
        assert!(View::of(&bent, [0.1, 5000.0], 50f32.to_radians(), true).is_none());
    }

    #[test]
    fn there_is_none_without_a_card() {
        ask(Some(1.0));
        assert_eq!((wanted(), take(5).is_none(), line()), (0, true, None));
        assert!(why_not(1).is_some());
        ask(None);
    }
}
