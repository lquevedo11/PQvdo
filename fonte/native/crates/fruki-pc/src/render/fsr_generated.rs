//! AMD's frame generation, the second generator of [`super::super::generate`], through the library [`super`] loads: its part for this is
//! `amd_fidelityfx_framegeneration_dx12.dll` beside the loader (`ffx_framegeneration.h`). It makes one picture between two of the engine's.
//!
//! AMD's own swap chain is not used: every call is told so (`NO_SWAPCHAIN_CONTEXT_NOTIFY`), and the window shows the pictures as it shows DLSS's. A
//! frame is given to the library in three calls, all recorded in one list: what is wanted; the frame's depth, movements and camera; and its picture,
//! with the place for the one before it. The three bear one number, which has to be one more than the last frame's.
//!
//! The library changes the picture's and the place's states by barriers of the older kind. Between those and ours a texture has to be at home, or
//! Direct3D's debug layer complains: so all of them are given to it, and taken back, by the older kind here ([`old`]). From the base's `fsrfg.rs`
//! (GPL-3.0-or-later).
use std::sync::{LazyLock, Mutex};
use std::thread::JoinHandle;

use super::super::dlssg::For;
use super::super::generate::{self, Copies, Inputs, Said, View};
use super::super::passes::{self, Is, Pass};
use super::*;

/// How many it makes to a frame.
pub(super) const MOST: u32 = 1;
pub(super) const PART: &str = "amd_fidelityfx_framegeneration_dx12.dll";

pub(super) const CREATE: u64 = 0x2_0001;
const CONFIGURE: u64 = 0x2_0002;
const GENERATE: u64 = 0x2_0003;
const MEMORY: u64 = 0x2_0007;
const PREPARE: u64 = 0x2_000C;
const VERSION: u64 = 0x2_000E;
/// The headers these descriptions are from: 4.0.2.
const HEADERS: u32 = 4 << 22 | 2;

// What a context is made for.
const VECTORS_AT_OUTPUT: u32 = 1 << 1;
const VECTORS_JITTERED: u32 = 1 << 2;
const DEPTH_INVERTED: u32 = 1 << 3;
const HDR: u32 = 1 << 5;

const NO_SWAP_CHAIN: u32 = 1 << 3;

// How a picture's colours are kept.
const SRGB: u32 = 0;
const PQ: u32 = 1;
const SCRGB: u32 = 2;

#[repr(C)]
struct Create {
    header: Header,
    flags: u32,
    display: [u32; 2],
    render: [u32; 2],
    format: u32,
}

#[repr(C)]
struct Configure {
    header: Header,
    swap_chain: *mut c_void,
    /// Two functions of the caller's, each with what it is called with: none.
    calls: [*mut c_void; 4],
    enabled: bool,
    aside: bool,
    without_interface: Named,
    flags: u32,
    only_generated: bool,
    part: [i32; 4],
    frame: u64,
}

#[repr(C)]
struct Prepare {
    header: Header,
    frame: u64,
    flags: u32,
    list: *mut c_void,
    render: [u32; 2],
    jitter: [f32; 2],
    vectors_scale: [f32; 2],
    milliseconds: f32,
    reset: bool,
    planes: [f32; 2],
    fov: f32,
    meters: f32,
    depth: Named,
    vectors: Named,
    at: [f32; 3],
    up: [f32; 3],
    right: [f32; 3],
    forward: [f32; 3],
}

#[repr(C)]
struct Generate {
    header: Header,
    list: *mut c_void,
    picture: Named,
    into: [Named; 4],
    count: u32,
    reset: bool,
    colours: u32,
    nits: [f32; 2],
    part: [i32; 4],
    frame: u64,
}

#[repr(C)]
struct Memory {
    header: Header,
    /// All of it, and what of that could be shared.
    bytes: *mut [u64; 2],
}

const _: () = assert!(size_of::<Create>() == 40 && size_of::<Configure>() == 144 && size_of::<Prepare>() == 232 && size_of::<Generate>() == 312);

/// How the picture's colours are kept, and from how dark to how bright they go in nits. `bright`: it is made for a screen in HDR.
fn colours(format: DXGI_FORMAT, bright: bool) -> (u32, [f32; 2]) {
    match format {
        // (1.0 is 80 nits there: so the numbers stay as they are.)
        DXGI_FORMAT_R16G16B16A16_FLOAT => (SCRGB, [0.0, 80.0]),
        DXGI_FORMAT_R10G10B10A2_UNORM if bright => (PQ, [0.0, 10_000.0]),
        _ => (SRGB, [0.0; 2]),
    }
}

/// What a context has to be made for besides sizes and format.
pub(in super::super) fn marks(said: &Said, format: DXGI_FORMAT, bright: bool) -> u32 {
    [
        // (Movements as large as the output are never as large as what was drawn, unless that is the output's size too.)
        (said.vectors_size != said.render, VECTORS_AT_OUTPUT),
        (said.vectors_jittered, VECTORS_JITTERED),
        (said.inverted, DEPTH_INVERTED),
        (colours(format, bright).0 != SRGB, HDR),
    ]
    .iter()
    .map(|&(on, mark)| if on { mark } else { 0 })
    .sum()
}

/// Textures go from one state to another by the older kind of barriers.
///
/// # Safety
/// An open list; the textures are in `from`, and live until it has run.
pub(in crate::render) unsafe fn old(list: &ID3D12GraphicsCommandList7, textures: &[&ID3D12Resource], from: D3D12_RESOURCE_STATES, to: D3D12_RESOURCE_STATES) {
    let one = |texture: &&ID3D12Resource| D3D12_RESOURCE_BARRIER {
        Type: D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
        Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
        Anonymous: D3D12_RESOURCE_BARRIER_0 {
            Transition: std::mem::ManuallyDrop::new(D3D12_RESOURCE_TRANSITION_BARRIER {
                // SAFETY: a borrowed pointer the barrier never releases.
                pResource: unsafe { std::mem::transmute_copy(*texture) },
                Subresource: D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES,
                StateBefore: from,
                StateAfter: to,
            }),
        },
    };
    let all: Vec<_> = textures.iter().map(one).collect();
    // SAFETY: the caller's.
    unsafe { list.ResourceBarrier(&all) };
}

/// Goes when the last list that used it has run: whoever records with it keeps it until then. Used by one thread at a time, whoever has the window.
pub(in super::super) struct Generation {
    library: &'static Library,
    context: usize,
    format: DXGI_FORMAT,
    size: [u32; 2],
    /// The next frame's number.
    next: AtomicU64,
    distances: Mutex<Distances>,
}

/// A frame's depth as the camera of the frame before saw it, which is what the library takes it for (`shaders/earlier_depth.hlsl`): with a frame's
/// own, the back of a car that drives on is drawn once more on the road that has just come out from under it. And its movements, with those of the
/// shadows on the ground that go with something that drives or walks (`shaders/shadow_motion.hlsl`): their own are the ground's.
#[derive(Default)]
struct Distances {
    pass: Option<Pass>,
    /// Those of each size there was: a list on its way may still use another's.
    depths: Vec<([u32; 2], ID3D12Resource)>,
    shadows: Option<[Pass; 4]>,
    /// Those programs on their way: a driver may take half a second for them the first time, and the window does not wait.
    making: Option<JoinHandle<Result<[Pass; 4], String>>>,
    ours: Vec<([u32; 2], Ours)>,
    /// Copies of what is handed over, by size and format ([`Self::plainly`]).
    plain: Vec<([u32; 2], DXGI_FORMAT, ID3D12Resource)>,
    /// What the last frame left its light in: textures of which size, the part of them it used, and which of the two.
    left: Option<([u32; 2], [u32; 2], usize)>,
    /// Neither is to be had.
    broken: bool,
    /// The depth is, but the movements stay the engine's.
    without_shadows: bool,
}

/// `FRUKI_MOTOR_FSR_FG_REMADE`, for players to compare where shadows or cars flicker in generated frames. `0`: the library gets each frame's depth and
/// movements as the engine has them; `plain`: what is made of them ([`Distances`]) in textures no program may write to.
fn remade(word: &str) -> bool {
    static SAID: OnceLock<String> = OnceLock::new();
    let said = SAID.get_or_init(|| {
        let said = std::env::var("FRUKI_MOTOR_FSR_FG_REMADE").unwrap_or_default().trim().to_owned();
        if !said.is_empty() {
            tracing::info!("frame generation: FRUKI_MOTOR_FSR_FG_REMADE={said}");
        }
        said
    });
    said == word
}

/// The textures for shadows, of which a frame uses a part.
struct Ours {
    /// As large as the engine's.
    vectors: ID3D12Resource,
    /// So many places drawn, across and down, are one in the textures below: shadows are found as well in a smaller picture, for less of the card's time.
    each: u32,
    small: [u32; 2],
    /// How light this frame's picture is and the last one's, in turn.
    lights: [ID3D12Resource; 2],
    /// How the light changed, then the movements found for shadows: a program reads one and writes the other.
    picks: [ID3D12Resource; 2],
}

impl Ours {
    fn new(device: &ID3D12Device, size: [u32; 2]) -> Result<Ours, String> {
        let each = each(size[1]);
        let small = size.map(|n| n.div_ceil(each));
        let pair = |format| Ok::<_, String>([passes::texture(device, small, format)?, passes::texture(device, small, format)?]);
        let vectors = passes::texture(device, size, DXGI_FORMAT_R16G16_FLOAT)?;
        Ok(Ours { vectors, each, small, lights: pair(DXGI_FORMAT_R16_FLOAT)?, picks: pair(DXGI_FORMAT_R16G16_FLOAT)? })
    }
}

/// How many places drawn, down as across, are one where shadows are looked for: that has as near to 360 rows as it can, unless fewer were drawn.
fn each(rows: u32) -> u32 {
    ((rows + 180) / 360).max(1)
}

const EARLIER_DEPTH: &[u8] = include_bytes!("../../shaders/earlier_depth.dxil");
const EARLIER_DEPTH_WORDS: usize = 22;
/// The light of a picture, how it changed, the movements that explain that, and the frame's with those.
const SHADOW_MOTION: [&[u8]; 4] = [
    include_bytes!("../../shaders/shadow_motion_light.dxil"),
    include_bytes!("../../shaders/shadow_motion_changes.dxil"),
    include_bytes!("../../shaders/shadow_motion_picks.dxil"),
    include_bytes!("../../shaders/shadow_motion_vectors.dxil"),
];

/// What the program is told of the way from `view` to the camera before it; none: that is nowhere to be reckoned with.
fn distance_words(said: &Said, view: &View, earlier: &View) -> Option<[u32; EARLIER_DEPTH_WORDS]> {
    let to_earlier = generate::single(&view.to(earlier));
    if !to_earlier.iter().flatten().all(|v| v.is_finite()) {
        return None;
    }
    let mut words = [0; EARLIER_DEPTH_WORDS];
    words.iter_mut().zip(to_earlier.iter().flatten()).for_each(|(w, v)| *w = v.to_bits());
    words[16..18].copy_from_slice(&said.render);
    words[18..20].copy_from_slice(&said.vectors_size);
    words[20..22].copy_from_slice(&scale(said).map(f32::to_bits));
    Some(words)
}

/// What makes pixels of a movement.
fn scale(said: &Said) -> [f32; 2] {
    said.vectors_scale.map(|v| if v == 0.0 { 1.0 } else { v })
}

impl Distances {
    /// Makes what shadows need, for textures of a size. Whether all of it is there.
    fn for_shadows(&mut self, device: &ID3D12Device, size: [u32; 2]) -> Result<bool, String> {
        if self.shadows.is_none() {
            let making = match self.making.take() {
                Some(making) => making,
                None => {
                    let device = device.clone();
                    let make = move || -> Result<[Pass; 4], String> {
                        let [light, changes, picks, vectors] = SHADOW_MOTION.map(|code| Pass::new(&device, code, 11, 4, 1));
                        Ok([light?, changes?, picks?, vectors?])
                    };
                    std::thread::Builder::new().name("shadow motion".into()).spawn(make).map_err(|e| e.to_string())?
                }
            };
            // (Tests wait.)
            if !cfg!(test) && !making.is_finished() {
                self.making = Some(making);
                return Ok(false);
            }
            self.shadows = Some(making.join().map_err(|_| "making the programs ended early")??);
        }
        if !self.ours.iter().any(|(of, _)| *of == size) {
            self.ours.push((size, Ours::new(device, size)?));
        }
        Ok(true)
    }

    /// Records depth and movements. All is at home, before it and behind it. `words`: [`distance_words`]; without them there are neither, and the
    /// picture's light is kept for the next frame all the same. `colours`: how the picture's are kept.
    fn record(&mut self, list: &ID3D12GraphicsCommandList7, copies: &Copies, picture: &ID3D12Resource, words: Option<&[u32]>, said: &Said, colours: u32) -> Result<Option<[ID3D12Resource; 2]>, String> {
        // SAFETY: plain questions.
        let [depth, moved, shown] = [&copies.depth, &copies.vectors, picture].map(|t| unsafe { t.GetDesc() });
        let mut device: Option<ID3D12Device> = None;
        // SAFETY: a plain question.
        unsafe { copies.depth.GetDevice(&mut device) }.map_err(crate::d3d::err("the card of a texture"))?;
        let device = &device.ok_or("a texture without a card")?;
        let size = [depth.Width as u32, depth.Height];
        if !self.depths.iter().any(|(of, _)| *of == size) {
            self.depths.push((size, passes::texture(device, size, DXGI_FORMAT_R32_FLOAT)?));
        }
        if self.pass.is_none() {
            self.pass = Some(Pass::new(device, EARLIER_DEPTH, EARLIER_DEPTH_WORDS as u32, 2, 1)?);
        }
        // (Movements for each place of the output are left as they are.)
        let mut with_shadows = said.vectors_size == said.render && !self.without_shadows;
        if with_shadows {
            with_shadows = self.for_shadows(device, size).unwrap_or_else(|why| {
                tracing::warn!("frame generation: FSR gets the movements of shadows as they are from now on: {why}");
                self.without_shadows = true;
                false
            });
        }
        let last = self.left.take().filter(|&(of, part, _)| (of, part) == (size, said.render)).map(|l| l.2);
        let (Some(pass), Some((_, was))) = (&mut self.pass, self.depths.iter().find(|(of, _)| *of == size)) else { return Err("no texture for it".into()) };
        let shadows = self.shadows.as_mut().zip(self.ours.iter().find(|(of, _)| *of == size)).filter(|_| with_shadows);
        let depth = (&copies.depth, passes::plain(depth.Format));
        let own = (&copies.vectors, passes::plain(moved.Format));
        let picture = (picture, passes::plain(shown.Format));
        for read in [depth, own, picture] {
            passes::turn(list, read.0, Is::Home, Is::Read);
        }
        let run = |pass: &mut Pass, words: &[u32], reads: &[Option<passes::Seen>], into: passes::Seen, size: [u32; 2]| {
            passes::turn(list, into.0, Is::Home, Is::Written);
            pass.run(device, list, words, reads, &[into], size.map(|n| n.div_ceil(8)));
            passes::turn(list, into.0, Is::Written, Is::Home);
        };
        let mut vectors = own;
        if let Some(([light, changes, picks, corrected], (_, ours))) = shadows {
            let [wide, high] = said.render;
            let small = said.render.map(|n| (n / ours.each).max(1));
            let [a, b] = ours.small.map(|n| (1.0 / n as f32).to_bits());
            let [x, y] = scale(said).map(|v| (v / ours.each as f32).to_bits());
            let small_words = [small[0], small[1], a, b, x, y, wide, high, ours.each, said.inverted.into(), colours];
            let now = last.map_or(0, |last| 1 - last);
            let lights = [now, 1 - now].map(|i| (&ours.lights[i], DXGI_FORMAT_R16_FLOAT));
            let found = [0, 1].map(|i| (&ours.picks[i], DXGI_FORMAT_R16G16_FLOAT));
            run(light, &small_words, &[Some(picture), None, None, None], lights[0], small);
            if last.is_some() && words.is_some() {
                let seen = [Some(lights[0]), Some(lights[1]), Some(own)];
                run(changes, &small_words, &[seen[0], seen[1], seen[2], Some(depth)], found[0], small);
                // (Each place finds its own; then those around agree on one.)
                run(picks, &small_words, &[seen[0], seen[1], seen[2], Some(found[0])], found[1], small);
                run(picks, &small_words, &[seen[0], seen[1], seen[2], Some(found[1])], found[0], small);
                vectors = (&ours.vectors, DXGI_FORMAT_R16G16_FLOAT);
                run(corrected, &small_words, &[Some(found[0]), Some(own), Some(depth), None], vectors, said.render);
            }
            self.left = Some((size, said.render, now));
        }
        if let Some(words) = words {
            run(pass, words, &[Some(depth), Some(vectors)], (was, DXGI_FORMAT_R32_FLOAT), said.render);
        }
        for read in [depth, own, picture] {
            passes::turn(list, read.0, Is::Read, Is::Home);
        }
        let Some([was, vectors]) = words.map(|_| [was.clone(), vectors.0.clone()]) else { return Ok(None) };
        Ok(Some(if remade("plain") { [self.plainly(device, list, was)?, self.plainly(device, list, vectors)?] } else { [was, vectors] }))
    }

    /// The texture, or where programs may write to it a copy of it to which none may, as the library makes a worse frame of a picture they may write to. At
    /// home, before it and behind it. (Seen by larpxiaohu, Xiaohu Launcher 4.1.2, GPL-3.0-or-later.)
    fn plainly(&mut self, device: &ID3D12Device, list: &ID3D12GraphicsCommandList7, texture: ID3D12Resource) -> Result<ID3D12Resource, String> {
        // SAFETY: a plain question.
        let desc = unsafe { texture.GetDesc() };
        if !desc.Flags.contains(D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS) {
            return Ok(texture);
        }
        let (size, format) = ([desc.Width as u32, desc.Height], desc.Format);
        if !self.plain.iter().any(|(s, f, _)| (*s, *f) == (size, format)) {
            self.plain.push((size, format, generate::texture(device, &generate::plain(size, format, D3D12_RESOURCE_FLAG_NONE))?));
        }
        let copy = self.plain.iter().find(|(s, f, _)| (*s, *f) == (size, format)).ok_or("no texture for it")?.2.clone();
        let (home, from, to) = (D3D12_RESOURCE_STATE_COMMON, D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_COPY_DEST);
        // SAFETY: the caller's open list; two textures alike, both at home, which live as long as this does.
        unsafe {
            old(list, &[&texture], home, from);
            old(list, &[&copy], home, to);
            list.CopyResource(&copy, &texture);
            old(list, &[&texture], from, home);
            old(list, &[&copy], to, home);
        }
        Ok(copy)
    }
}

impl Drop for Generation {
    fn drop(&mut self) {
        let mut context = self.context as *mut c_void;
        // SAFETY: made by the library, and no list uses it any more.
        let said = unsafe { (self.library.destroy)(&mut context, std::ptr::null()) };
        if said != 0 {
            tracing::warn!("frame generation: FSR's does not go ({said})");
        }
    }
}

/// Where on the picture new ones are made: left, top, width, height. All of it, or between the rows `FRUKI_MOTOR_FG_RECT` names
/// (`<top>,<bottom>`, each in pixels or `%` of the height), for a picture with bars.
fn part(size: [u32; 2]) -> [i32; 4] {
    static BETWEEN: LazyLock<Option<[Edge; 2]>> = LazyLock::new(|| {
        let said = std::env::var("FRUKI_MOTOR_FG_RECT").ok()?;
        between(&said).unwrap_or_else(|| {
            tracing::warn!("frame generation: FRUKI_MOTOR_FG_RECT is not <top>,<bottom>: \"{said}\"; it takes the whole picture");
            None
        })
    });
    rows(*BETWEEN, size)
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Edge {
    Row(u32),
    Percent(f32),
}

/// None: it says nothing that is known; `Some(None)`: the whole picture.
fn between(said: &str) -> Option<Option<[Edge; 2]>> {
    let edge = |text: &str| match text.trim().strip_suffix('%') {
        Some(n) => n.trim().parse().ok().filter(|n| (0.0..=100.0).contains(n)).map(Edge::Percent),
        None => text.trim().parse().ok().map(Edge::Row),
    };
    let said = said.trim();
    if said.is_empty() || said == "0" || said.eq_ignore_ascii_case("off") {
        return Some(None);
    }
    let (top, bottom) = said.split_once(',')?;
    Some(Some([edge(top)?, edge(bottom)?]))
}

fn rows(between: Option<[Edge; 2]>, [wide, high]: [u32; 2]) -> [i32; 4] {
    let row = |edge| match edge {
        Edge::Row(n) => high.min(n),
        Edge::Percent(n) => (n / 100.0 * high as f32).round() as u32,
    };
    let [top, bottom] = between.map(|edges| edges.map(row)).filter(|[top, bottom]| top < bottom).unwrap_or([0, high]);
    [0, top as i32, wide as i32, (bottom - top) as i32]
}

/// What one frame's picture is made of.
pub(in super::super) struct Work<'a> {
    pub(in super::super) swap_chain: *mut c_void,
    /// The engine's picture without the interface, and where the generated ones go.
    pub(in super::super) picture: &'a ID3D12Resource,
    pub(in super::super) into: &'a [ID3D12Resource],
    pub(in super::super) inputs: &'a Inputs,
    pub(in super::super) view: &'a View,
    /// The camera of the frame before; none: this one begins anew.
    pub(in super::super) earlier: Option<&'a View>,
    /// Since the engine's last frame.
    pub(in super::super) milliseconds: f32,
    pub(in super::super) reset: bool,
    pub(in super::super) bright: bool,
}

impl Generation {
    pub(in super::super) fn new(device: &ID3D12Device, of: For, marks: u32) -> Result<Generation, String> {
        Generation::of(FSR.get().ok_or("AMD's library is not there")?, device, of, marks)
    }

    pub(super) fn of(library: &'static Library, device: &ID3D12Device, of: For, marks: u32) -> Result<Generation, String> {
        let mut backend = Backend { header: alone(BACKEND), device: device.as_raw() };
        let mut version = Version { header: Header { kind: VERSION, next: &mut backend.header }, version: HEADERS };
        let mut create =
            Create { header: Header { kind: CREATE, next: &mut version.header }, flags: marks, display: of.size, render: of.render, format: number(of.format) };
        let mut context = std::ptr::null_mut();
        // SAFETY: a chain of our descriptions, there for the call.
        let said = unsafe { (library.create)(&mut context, &mut create.header, std::ptr::null()) };
        if said != 0 || context.is_null() {
            return Err(format!("FSR refuses {of:?}, marks {marks:#x} ({said})"));
        }
        let made = Generation { library, context: context as usize, format: of.format, size: of.size, next: AtomicU64::new(0), distances: Mutex::default() };
        let (mut provider, mut bytes) = (Provider { header: alone(PROVIDER), id: 0, name: std::ptr::null() }, [0u64; 2]);
        let mut memory = Memory { header: alone(MEMORY), bytes: &mut bytes };
        // SAFETY: the context just made, and places for the answers.
        let named = unsafe {
            (library.query)(&mut context, &mut memory.header);
            (library.query)(&mut context, &mut provider.header) == 0
        };
        let name = text(if named { provider.name } else { std::ptr::null() });
        tracing::info!("frame generation: FSR's is made for {of:?}, marks {marks:#x}: {name}, {} MB of the card's memory", bytes[0] >> 20);
        Ok(made)
    }

    /// Records a frame.
    ///
    /// # Safety
    /// `list` is open; the textures are at home, where they are left, and live, as does this, until the list has run.
    pub(in super::super) unsafe fn record(&self, list: &ID3D12GraphicsCommandList7, work: &Work) -> Result<(), String> {
        let earlier = self.distances(list, work);
        let copies = &work.inputs.copies;
        let [depth, vectors] = earlier.as_ref().map_or([&copies.depth, &copies.vectors], |[depth, vectors]| [depth, vectors]);
        let (home, read, written) = (D3D12_RESOURCE_STATE_COMMON, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
        let reads = [work.picture, depth, vectors];
        let writes: Vec<_> = work.into.iter().collect();
        // SAFETY: the caller's.
        unsafe {
            old(list, &reads, home, read);
            old(list, &writes, home, written);
            let done = self.calls(list, work, depth, vectors);
            old(list, &writes, written, home);
            old(list, &reads, read, home);
            done
        }
    }

    /// Records the frame's depth as it was for the camera before, and its movements with those of shadows, at home. None: there was no such camera, or
    /// they are not to be had.
    fn distances(&self, list: &ID3D12GraphicsCommandList7, work: &Work) -> Option<[ID3D12Resource; 2]> {
        let (said, copies) = (&work.inputs.said, &work.inputs.copies);
        let mut distances = self.distances.lock().unwrap_or_else(|e| e.into_inner());
        if distances.broken || remade("0") {
            return None;
        }
        let words = work.earlier.filter(|_| !work.reset).and_then(|earlier| distance_words(said, work.view, earlier));
        let made = distances.record(list, copies, work.picture, words.as_ref().map(|words| &words[..]), said, colours(self.format, work.bright).0);
        distances.broken = made.is_err();
        made.inspect_err(|why| tracing::warn!("frame generation: FSR gets each frame's depth and movements as they are from now on: {why}")).ok().flatten()
    }

    /// The three calls.
    ///
    /// # Safety
    /// As [`Self::record`], but what the library reads is there for compute programs to read, and what it writes for them to write.
    unsafe fn calls(&self, list: &ID3D12GraphicsCommandList7, work: &Work, depth: &ID3D12Resource, vectors: &ID3D12Resource) -> Result<(), String> {
        let said = &work.inputs.said;
        let frame = self.next.fetch_add(1, Relaxed);
        let part = part(self.size);
        let mut context = self.context as *mut c_void;
        let well = |what: &str, said: u32| if said == 0 { Ok(()) } else { Err(format!("FSR refuses {what} ({said})")) };
        let configure = Configure {
            header: alone(CONFIGURE),
            swap_chain: work.swap_chain,
            calls: [std::ptr::null_mut(); 4],
            enabled: true,
            aside: false,
            // (The picture has no interface in it: that is laid over it afterwards.)
            without_interface: NONE,
            flags: NO_SWAP_CHAIN,
            only_generated: false,
            part,
            frame,
        };
        // SAFETY: a context of the library's, a description that is there for the call.
        well("what is wanted of a picture", unsafe { (self.library.configure)(&mut context, &configure.header) })?;
        let [right, up, forward, at] = work.view.axes();
        let prepare = Prepare {
            header: alone(PREPARE),
            frame,
            flags: NO_SWAP_CHAIN,
            list: list.as_raw(),
            render: said.render,
            jitter: said.jitter,
            vectors_scale: scale(said),
            milliseconds: work.milliseconds,
            reset: work.reset,
            planes: said.planes,
            fov: said.fov,
            // (The library's own.)
            meters: 0.0,
            depth: describe(depth, READ),
            vectors: describe(vectors, READ),
            at,
            up,
            right,
            forward,
        };
        // SAFETY: as above; the list and the textures are the caller's.
        well("a frame's depth and movements", unsafe { (self.library.dispatch)(&mut context, &prepare.header) })?;
        let mut into = [NONE; 4];
        into.iter_mut().zip(work.into).for_each(|(named, texture)| *named = describe(texture, WRITTEN));
        let (colours, nits) = colours(self.format, work.bright);
        let generate = Generate {
            header: alone(GENERATE),
            list: list.as_raw(),
            picture: describe(work.picture, READ),
            into,
            count: work.into.len().min(4) as u32,
            reset: work.reset,
            colours,
            nits,
            part,
            frame,
        };
        // SAFETY: as above.
        well("a picture", unsafe { (self.library.dispatch)(&mut context, &generate.header) })
    }
}

#[cfg(test)]
#[path = "fsr_generated_tests.rs"]
pub(in super::super) mod tests;
