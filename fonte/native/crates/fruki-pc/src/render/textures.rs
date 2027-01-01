//! The textures the game draws into and computes, as ordinary textures of the card (`docs/PC_RENDER.md`, "Textures").
//!
//! A texture object of the title that is a target, a depth texture or one shaders write gets a texture of its own here, made from the
//! title's description when something is first done with it: it is bound as a target, copied into, or a barrier of the engine's says that
//! shaders write it next ([`Textures::of`]). The engine makes all it might ever need while it starts, 4 GB at 2560x1440, and works in half of
//! that; until then the views of it show nothing (`views.rs`). Between lists every one of them lies in the layout COMMON: shaders read it and copies take it
//! there without a barrier, on any queue (`barriers.rs` moves it out and home within a list).

use std::collections::{HashSet, VecDeque};
use std::sync::atomic::{
    AtomicBool, AtomicU8, AtomicU32, AtomicU64,
    Ordering::{AcqRel, Acquire, Relaxed, Release},
};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::Instant;

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::{HSTRING, Interface};

use super::decode::{self, Part, family, members, pc_format, typeless};
use super::fast::Map;
use super::resources::{self, What};
use super::{sizes, stale};
use super::space::{Space, Wants};
use crate::d3d::err;

pub(crate) const TARGET: u32 = 1;
pub(crate) const DEPTH: u32 = 2;
pub(crate) const UNORDERED: u32 = 4;
/// `D3D12_RESOURCE_FLAGS` the PC knows of the title's.
const PC_FLAGS: u32 = 0xf;
/// Frames after which no list uses a texture that was let go.
const FRAMES: u64 = 6;
/// Of so many MiB made or given up in one frame the log hears.
const MANY: u64 = 64;
/// Of the textures that others were written over ([`stale::written_over`]) so many bytes go at a time: less than [`WAITING`], so nobody waits for them.
const AT_A_TIME: u64 = 128 << 20;
/// When so many bytes wait for their frames to pass, they go before the engine makes others ([`Textures::make_room`]).
const WAITING: u64 = 256 << 20;
/// Depth formats and the typeless ones shaders read them through.
const DEPTH_FORMATS: [(u32, u32); 4] = [(20, 19), (40, 39), (45, 44), (55, 53)];
/// Formats shaders cannot write, and the ones they write them through.
const SRGB: [(u32, u32); 3] = [(29, 28), (91, 87), (93, 88)];
/// Formats the title writes as whole numbers and reads as another family (written, read).
const CASTS: [(u32, u32); 1] = [(42, 67)];
/// Formats some cards do not both render to and let shaders write, and what stands in.
const STAND_INS: [(u32, u32); 3] = [(86, 28), (115, 28), (67, 10)];

/// So many kinds of textures the game copies into are named in the log ([`Textures::took_over`]).
const KINDS: usize = 64;

/// Twins the card had no memory for: after so many frames that is tried again.
pub(super) const AGAIN: u64 = 120;

/// How often something was done with one whose place another had taken already: what was written then is lost.
static LATE: AtomicU64 = AtomicU64::new(0);

/// The title's description of a texture, read out of `D3D12_RESOURCE_DESC`'s words.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Shape {
    pub(crate) dimension: u32,
    pub(crate) width: u64,
    pub(crate) height: u32,
    /// Slices, or a volume's depth.
    pub(crate) depth: u32,
    pub(crate) mips: u32,
    pub(crate) format: u32,
    pub(crate) samples: u32,
    pub(crate) flags: u32,
}

impl Shape {
    pub(crate) fn of(words: &[u32; 14]) -> Shape {
        Shape {
            dimension: words[0],
            width: u64::from(words[4]) | u64::from(words[5]) << 32,
            height: words[6],
            depth: words[7] & 0xffff,
            mips: words[7] >> 16,
            format: words[8],
            samples: words[9].max(1),
            flags: words[12] & PC_FLAGS,
        }
    }
    pub(crate) fn volume(&self) -> bool {
        self.dimension == D3D12_RESOURCE_DIMENSION_TEXTURE3D.0 as u32
    }
    /// Slices a barrier or a view counts (a volume is one).
    pub(crate) fn slices(&self) -> u32 {
        if self.volume() { 1 } else { self.depth.max(1) }
    }
    /// The game draws or computes into it.
    pub(crate) fn drawn(&self) -> bool {
        self.flags & (TARGET | DEPTH | UNORDERED) != 0
    }
    /// One of this shape as the card is asked for it: in a format and with flags of the card's own.
    fn on_card(&self, format: u32, flags: u32) -> D3D12_RESOURCE_DESC1 {
        D3D12_RESOURCE_DESC1 {
            Dimension: D3D12_RESOURCE_DIMENSION(self.dimension as i32),
            Width: self.width,
            Height: self.height,
            DepthOrArraySize: self.depth.max(1) as u16,
            MipLevels: self.mips as u16,
            Format: DXGI_FORMAT(format as i32),
            SampleDesc: DXGI_SAMPLE_DESC { Count: self.samples, Quality: 0 },
            Layout: D3D12_TEXTURE_LAYOUT_UNKNOWN,
            Flags: D3D12_RESOURCE_FLAGS(flags as i32),
            ..Default::default()
        }
    }
}

/// Where the title's processor reads a texture that the card writes: in the title's memory, row by row, as in a buffer of the card's. (On the
/// console it is the texture itself that lies there. What a frame wrote goes there at its end, `Recorder::rows_in_place`: the title looks a frame
/// or more later.)
pub(crate) struct InPlace {
    pub(crate) rows: Rows,
    /// [`InPlace::NOT_YET`], [`InPlace::SHOWN`] or [`InPlace::GIVEN_UP`].
    stage: AtomicU8,
    /// Frames' ends at which the card still had memory of its own there.
    waited: AtomicU8,
}

/// Rows of a texture in the title's memory.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Rows {
    pub(crate) address: u64,
    pub(crate) bytes: u64,
    pub(crate) footprint: D3D12_SUBRESOURCE_FOOTPRINT,
    /// Nothing of somebody else's lies between two of them.
    pub(crate) tight: bool,
}

impl InPlace {
    const NOT_YET: u8 = 0;
    const SHOWN: u8 = 1;
    const GIVEN_UP: u8 = 2;
    /// So many frames' ends it waits for memory of the card's to go. (What nobody holds any more goes after six frames, see `space.rs`.)
    const WAITS: u8 = 60;

    /// The card has memory of its own there: whether that may go soon, and the rows are to be brought there at a later frame's end.
    pub(crate) fn waits(&self) -> bool {
        self.waited.fetch_update(AcqRel, Acquire, |n| (n < Self::WAITS).then_some(n + 1)).is_ok()
    }

    /// The title's memory there is shown to the card from now on, for as long as the engine has the texture. `Ok(false)`: not now, because the card
    /// has memory of its own there yet.
    pub(crate) fn show(&self, space: &Space) -> Result<bool, String> {
        if self.stage.load(Acquire) == Self::SHOWN {
            // (The buffer keeps it open. When that goes, lists that write there now are still under way.)
            space.also(self.rows.address, self.rows.bytes);
            return Ok(true);
        }
        let shown = space.show(self.rows.address, self.rows.bytes, Wants::Buffer)?;
        if shown && self.stage.compare_exchange(Self::NOT_YET, Self::SHOWN, AcqRel, Acquire).is_err() {
            // (Another list was first, or it was given up meanwhile.)
            space.no_longer(self.rows.address, self.rows.bytes);
        }
        Ok(shown)
    }

    pub(crate) fn given_up(&self) -> bool {
        self.stage.load(Acquire) == Self::GIVEN_UP
    }

    /// The engine gave the texture up. Whether the memory was shown for it.
    fn give_up(&self) -> bool {
        self.stage.swap(Self::GIVEN_UP, AcqRel) == Self::SHOWN
    }
}

/// A texture of ours.
pub(crate) struct Tex {
    pub(crate) resource: ID3D12Resource,
    /// At home it is in `DIRECT_QUEUE_COMMON`, not in `COMMON`: a target or depth, where nothing runs but on the graphics queue.
    pub(crate) near: bool,
    /// Told apart for good (an object's address is used again).
    pub(crate) id: u32,
    /// The title's description it was made from.
    pub(crate) title: Shape,
    /// The card's format, and those it may be viewed in besides.
    pub(crate) format: u32,
    pub(crate) casts: Vec<u32>,
    /// Its flags on the card.
    pub(crate) flags: u32,
    pub(crate) planes: u32,
    /// The card has no depth texture that shaders write. They write these of the same texels, one for each plane, which lie at home as well;
    /// the copies there and back are made where the engine says who comes next (`layouts.rs`). Once they are there they stay as long as the
    /// texture does ([`late_twins`]: they may come later than that).
    twins: OnceLock<[Option<ID3D12Resource>; 2]>,
    /// Memory of the card behind the texture itself.
    own: u64,
    pub(crate) in_place: Option<InPlace>,
    /// How the title lays it out in its memory (`D3D12_TEXTURE_LAYOUT`, its own numbers and all).
    pub(crate) laid: u32,
    pub(super) used: stale::Used,
    /// Bytes of the twins, there or yet to come (0: it needs none), and whether a view for shaders to write was ever of one (1), and whether the texels
    /// were ever theirs (2), and when last.
    pub(crate) twin_bytes: u64,
    pub(crate) twin_asked: AtomicU8,
    pub(super) twins_used: stale::Used,
    /// They count least: no shader was about to write them so far ([`stale::unwritten_go_first`]).
    twins_least: AtomicBool,
    /// It needs none, or every view for shaders to write shows them ([`super::views::Views::shaders_write`]).
    pub(super) twins_shown: AtomicBool,
    /// The frame from which on they are tried for again: the card had no memory for them.
    twins_again: AtomicU64,
    /// They lie in the PC's own memory for that, though the texture itself is on the card ([`Textures::moves`]).
    twins_apart: AtomicBool,
    /// It lies in the PC's own memory ([`Textures::moves`]).
    pub(crate) beside: bool,
    /// How often it came back from there.
    back: u32,
    /// Another one has its place.
    left: AtomicBool,
}

// SAFETY: D3D12 resources are free-threaded.
unsafe impl Send for Tex {}
// SAFETY: as above.
unsafe impl Sync for Tex {}

/// The planes of a texture made in this format.
fn planes_of(format: u32) -> u32 {
    if matches!(format, 19 | 44) { 2 } else { 1 }
}

/// The plain numbers shaders write in place of plane `plane` of a depth texture made in the typeless `format`.
fn twin_format(format: u32, plane: u32) -> u32 {
    match (format, plane) {
        (53, _) => 56,
        (19, 1) => 62,
        _ => 41,
    }
}

impl Tex {
    /// Something is written into it or copied out of it from here on ([`stale`]).
    #[inline]
    pub(super) fn touch(&self) {
        if self.used.again() {
            if self.left.load(Relaxed) {
                LATE.fetch_add(1, Relaxed);
            }
            self.counts_again();
        }
    }

    /// It counts as much as others that are drawn into, or most ([`stale::goes_last`]).
    fn counts_again(&self) {
        if stale::goes_last(self.own + self.twin_bytes, self.flags) {
            stale::count_most(&self.counted());
        } else {
            stale::count(&self.counted(), false);
        }
    }

    /// Shaders are about to write its twins: they count as what is drawn into from here on, if they counted least until now.
    #[inline]
    pub(super) fn twins_count(&self) {
        if self.twins_least.load(Relaxed) && self.twins_least.swap(false, Relaxed) {
            if stale::goes_last(self.own + self.twin_bytes, self.flags) {
                stale::count_most(&self.its_twins());
            } else {
                stale::count_by_size(&self.its_twins(), self.twin_bytes);
            }
        }
    }

    /// All that has memory of its own.
    pub(super) fn memory(&self) -> Vec<&ID3D12Resource> {
        std::iter::once(&self.resource).chain(self.its_twins()).collect()
    }

    /// The same without twins that count least whatever the texture does.
    fn counted(&self) -> Vec<&ID3D12Resource> {
        if self.twins_least.load(Relaxed) { vec![&self.resource] } else { self.memory() }
    }

    fn its_twins(&self) -> Vec<&ID3D12Resource> {
        self.twins.get().into_iter().flatten().flatten().collect()
    }

    /// How much that is.
    pub(crate) fn bytes(&self) -> u64 {
        self.own + if self.twins.get().is_some() { self.twin_bytes } else { 0 }
    }

    /// What shaders write in place of plane `plane`, if that is there.
    pub(super) fn twin(&self, plane: usize) -> Option<&ID3D12Resource> {
        self.twins.get()?.get(plane)?.as_ref()
    }

    /// It is time to look whether the card has room for twins that lie apart. (Every [`AGAIN`] frames.)
    fn twins_due(&self, now: u64) -> bool {
        self.twins_apart.load(Relaxed) && now.checked_sub(self.twins_again.load(Relaxed)).is_some_and(|n| n.is_multiple_of(AGAIN))
    }

    /// The driver has a name for these of its, for when the card stops.
    fn name(&self, these: &[&ID3D12Resource]) {
        if super::crash::watched() {
            let name = HSTRING::from(format!("picture {}, {}x{}x{} format {}", self.id, self.title.width, self.title.height, self.title.depth, self.format));
            for r in these {
                // SAFETY: a texture just made; the name is copied.
                let _ = unsafe { r.SetName(&name) };
            }
        }
    }

    pub(crate) fn depth(&self) -> bool {
        self.flags & DEPTH != 0
    }

    /// Shaders may write it as it is now. (Depth that needs twins: only once they are there.)
    pub(crate) fn written(&self) -> bool {
        self.flags & UNORDERED != 0 || self.twins.get().is_some()
    }

    /// The texture a view for shaders is of, whose plane is `plane`. `None`: they are to write twins that are not there.
    pub(crate) fn viewed(&self, unordered: bool, plane: u32) -> Option<&ID3D12Resource> {
        if !unordered || self.twin_bytes == 0 {
            return Some(&self.resource);
        }
        self.twin_asked.fetch_or(1, Relaxed);
        self.twin(plane as usize)
    }

    /// Whether it is what the title's description asks for. (The number of levels may be given as "all".)
    pub(crate) fn fits(&self, shape: &Shape) -> bool {
        Shape { mips: shape.mips, ..self.title } == *shape
    }

    /// The format a view asks for, as the card can show it of this texture; `None`: it cannot.
    pub(super) fn view_format(&self, asked: u32, unordered: bool, plane: u32) -> Option<u32> {
        let mut f = pc_format(asked);
        if self.format == 39 && matches!(pc_format(self.title.format), 53 | 55) {
            f = super::depth16::viewed_as(f);
        }
        if unordered && self.twin_bytes != 0 {
            // (Its depth format, or none: the plain numbers. 16-bit depth beside a stencil is 32-bit here, the same number.)
            let plain = twin_format(self.format, plane);
            let own = f == 0 || f == self.format || matches!(f, 20..=22 | 40 | 55) || (self.format, plane, f) == (19, 0, 56);
            let f = if own { plain } else { f };
            return (family(f) == family(plain)).then_some(f);
        }
        if self.depth() {
            // Each plane is read in the one colour format it has.
            return Some(match (self.format, plane) {
                (19, 1) => 22,
                (44, 1) => 47,
                (19, _) if f == 22 => 22,
                (44, _) if f == 47 => 47,
                (19, _) => 21,
                (44, _) => 46,
                (39, _) => 41,
                (53, _) => 56,
                _ => return None,
            });
        }
        if f == 0 {
            f = self.format;
        }
        if unordered && let Some(&(_, plain)) = SRGB.iter().find(|&&(s, _)| s == f) {
            f = plain;
        }
        if f == self.format && !typeless(f) || self.casts.contains(&f) {
            return Some(f);
        }
        if STAND_INS.iter().any(|&(of, by)| of == f && by == self.format) {
            return Some(self.format);
        }
        // A typeless texture shows as any of its family.
        (typeless(self.format) && family(f) == self.format && f != self.format).then_some(f)
    }

    /// Whether a view of this dimension can be of it (`D3D12_SRV_DIMENSION`; those for shaders' writes and for targets have the same numbers). One
    /// that cannot takes the card down.
    fn shows_as(&self, dimension: u32) -> bool {
        let t = &self.title;
        let flat = |samples: bool| t.dimension == D3D12_RESOURCE_DIMENSION_TEXTURE2D.0 as u32 && (t.samples > 1) == samples;
        match dimension {
            2 | 3 => t.dimension == D3D12_RESOURCE_DIMENSION_TEXTURE1D.0 as u32,
            4 | 5 => flat(false),
            6 | 7 => flat(true),
            8 => t.volume(),
            9 | 10 => flat(false) && t.depth >= 6 && t.width == u64::from(t.height),
            _ => false,
        }
    }

    /// The whole texture as a shader view's words, for a view with none of its own.
    fn whole(&self, unordered: bool) -> [u32; 10] {
        let array = self.title.slices() > 1;
        let kind = match (self.title.dimension, array, self.title.samples > 1) {
            (2, false, _) => 2,
            (2, true, _) => 3,
            (4, _, _) => 8,
            (_, false, false) => 4,
            (_, true, false) => 5,
            (_, false, true) => 6,
            (_, true, true) => 7,
        };
        let mut w = [0u32; 10];
        w[1] = kind;
        if unordered {
            match kind {
                8 => w[4] = u32::MAX,
                3 | 5 => w[4] = self.title.slices(),
                7 => w[3] = self.title.slices(),
                _ => {}
            }
        } else {
            w[2] = D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING;
            match kind {
                7 => w[5] = self.title.slices(),
                6 => {}
                3 | 5 => (w[5], w[7]) = (u32::MAX, self.title.slices()),
                _ => w[5] = u32::MAX,
            }
        }
        w
    }

    /// A shader (`unordered`: unordered access) view's words as the card takes them, and the part of the texture they name.
    pub(crate) fn view(&self, words: Option<&[u32; 10]>, unordered: bool) -> Option<([u32; 10], Part)> {
        if unordered && self.flags & UNORDERED == 0 && self.twin_bytes == 0 {
            return None;
        }
        let mut w = words.copied().unwrap_or_else(|| self.whole(unordered));
        if !self.shows_as(w[1]) {
            return None;
        }
        let depth = if self.title.volume() { self.title.depth } else { self.title.slices() };
        let mut part = decode::part(&w, unordered, self.title.mips, depth, self.title.volume())?;
        if part.plane >= self.planes {
            return None;
        }
        // (The plane follows the format: a stencil view that names plane 0 is of plane 1.)
        let bytes = matches!(pc_format(w[0]), 60..=62);
        if self.planes == 2 && bytes {
            part.plane = 1;
        }
        w[0] = self.view_format(w[0], unordered, part.plane)?;
        if !self.depth() {
            return Some((w, part));
        }
        if unordered {
            // (What shaders write has one plane.)
            match w[1] {
                4 => w[3] = 0,
                5 => w[5] = 0,
                _ => {}
            }
        } else if matches!(w[0], 22 | 47) {
            part.plane = 1;
            match w[1] {
                4 => w[6] = 1,
                5 => w[8] = 1,
                _ => {}
            }
            if bytes {
                // The card shows a stencil in green, a view of plain bytes has it in red.
                let of = |n: u32| [1, 4, 4, 5, 4, 5, 6, 7][(w[2] >> (3 * n) & 7) as usize] << (3 * n);
                w[2] = w[2] & !0xfff | of(0) | of(1) | of(2) | of(3);
            }
        }
        Some((w, part))
    }

    /// The words of a target view (`depth`: a depth view) and the part they name.
    pub(crate) fn target_view(&self, words: Option<&[u32; 6]>, depth: bool) -> Option<([u32; 6], Part)> {
        if self.flags & if depth { DEPTH } else { TARGET } == 0 {
            return None;
        }
        let slices = self.title.slices();
        let multi = self.title.samples > 1;
        let mut w = words.copied().unwrap_or_else(|| {
            let mut w = [0u32; 6];
            if depth {
                w[1] = match (slices > 1, multi) {
                    (false, false) => 3,
                    (true, false) => 4,
                    (false, true) => 5,
                    (true, true) => 6,
                };
                match w[1] {
                    4 => w[5] = slices,
                    6 => w[4] = slices,
                    _ => {}
                }
            } else {
                w[1] = match (self.title.volume(), slices > 1, multi) {
                    (true, _, _) => 8,
                    (_, false, false) => 4,
                    (_, true, false) => 5,
                    (_, false, true) => 6,
                    (_, true, true) => 7,
                };
                match w[1] {
                    5 | 8 => w[4] = if w[1] == 8 { u32::MAX } else { slices },
                    7 => w[3] = slices,
                    _ => {}
                }
            }
            w
        });
        // (The dimensions of depth views are one behind.)
        if !self.shows_as(w[1] + u32::from(depth)) {
            return None;
        }
        let part = |mip: u32, first: u32, count: u32| -> Option<Part> {
            let count = if count == u32::MAX { slices.checked_sub(first)? } else { count };
            (mip < self.title.mips.max(1) && count > 0 && first < slices && count <= slices - first)
                .then_some(Part { first_mip: mip, mips: 1, first_slice: first, slices: count, plane: 0 })
        };
        let part = if depth {
            // (Word 2: the flags.)
            match w[1] {
                1 | 3 => part(w[3], 0, 1),
                2 | 4 => part(w[3], w[4], w[5]),
                5 => part(0, 0, 1),
                6 => part(0, w[3], w[4]),
                _ => None,
            }
        } else {
            match w[1] {
                2 | 4 | 8 => part(w[2], 0, 1),
                3 | 5 => part(w[2], w[3], w[4]),
                6 => part(0, 0, 1),
                7 => part(0, w[2], w[3]),
                _ => None,
            }
        }?;
        w[0] = if depth {
            DEPTH_FORMATS.iter().find(|&&(_, typeless)| typeless == self.format).map(|&(typed, _)| typed).unwrap_or(self.format)
        } else {
            self.view_format(w[0], false, 0)?
        };
        Some((w, part))
    }
}

/// What the card says of formats, asked once.
struct Cards {
    /// Of [`STAND_INS`]: whether the other one is needed.
    stand_in: [bool; 3],
    /// See [`Textures::on_one_queue`].
    one_queue: bool,
    device: ID3D12Device10,
}

/// A texture that was given up: in which frame, and whether it was to go before that has passed, but somebody had it. Its bytes then: twins that come
/// later, for a list that still has it, are not among them.
struct Gone {
    frame: u64,
    held: bool,
    bytes: u64,
    tex: Arc<Tex>,
}

/// Takes the textures with these numbers out of every view when no list is begun that the card is not through with. An error: it did not come to
/// that, and nothing was done; so many lists were not sent, and so many the card had.
type Room = dyn Fn(&HashSet<u32>) -> Result<(), [usize; 2]> + Send + Sync;

/// See the module.
pub(crate) struct Textures {
    cards: Cards,
    by_object: RwLock<Map<usize, Arc<Tex>>>,
    /// Objects of textures the card writes, by the address of their memory: the last that was made there.
    targets: RwLock<Map<u64, usize>>,
    /// Objects of textures that are only copied into, by the address of their memory or their handle.
    copied: RwLock<Map<u64, usize>>,
    next: AtomicU32,
    /// Those with a place in the title's memory ([`Tex::in_place`]) that the frame's lists wrote so far.
    wrote: Mutex<Vec<Arc<Tex>>>,
    pub(crate) counts: Counts,
    /// The last few creations that failed, for the report.
    failed: Mutex<Vec<String>>,
    /// Released or made anew: lists in flight may still use them. The bytes of those that are not held, and with how many they do not wait for the
    /// frames.
    gone: Mutex<VecDeque<Gone>>,
    pub(super) waiting: AtomicU64,
    pub(super) enough: AtomicU64,
    room: OnceLock<Box<Room>>,
    /// The frame in which it did not come to that. (Held by whoever makes room.)
    in_vain: Mutex<Option<u64>>,
    frame: AtomicU64,
    /// Is told the objects of textures just made.
    born: OnceLock<Box<dyn Fn(usize) + Send + Sync>>,
    /// Is told the bytes of the title's memory that were shown for a texture ([`InPlace::show`]) when it is given up.
    left: OnceLock<Box<dyn Fn(u64, u64) + Send + Sync>>,
    /// Some may lie beside the card, or their twins.
    beside: AtomicBool,
    /// [`late_twins`].
    late: bool,
    /// Those the log has heard of ([`Self::took_over`]).
    kinds: Mutex<HashSet<(Shape, bool)>>,
}

#[derive(Default)]
pub(crate) struct Counts {
    pub(crate) made: AtomicU64,
    pub(crate) again: AtomicU64,
    pub(crate) failed: AtomicU64,
    pub(crate) released: AtomicU64,
    pub(crate) twins: AtomicU64,
    /// Of those made when shaders were about to write them: microseconds in all, with their views, and the longest.
    pub(super) twins_took: AtomicU64,
    pub(super) twins_longest: AtomicU64,
    /// Textures of the files' kind the game copied into.
    pub(crate) taken_over: AtomicU64,
    pub(crate) bytes: AtomicU64,
    /// Textures the title's processor reads in place; copies of rows for it, and their bytes.
    pub(crate) in_place: AtomicU64,
    pub(crate) rows: AtomicU64,
    pub(crate) row_bytes: AtomicU64,
    /// Those of them that a queue of their own brings there.
    pub(crate) rows_away: AtomicU64,
    /// Copies put off to the next frame's end, because the card had memory of its own there.
    pub(crate) rows_later: AtomicU64,
    /// Textures others were written over that went, and their bytes.
    let_go: AtomicU64,
    let_go_bytes: AtomicU64,
    /// Textures that came back to the card, and that went beside it; the bytes of both.
    moved: [AtomicU64; 2],
    moved_bytes: AtomicU64,
    /// Looks at a full card from which none went: none was old enough, or the PC had no memory for them.
    stayed: [AtomicU64; 2],
    /// Bytes of those that went beside it only for a switch, and whether those that go now do: before it was full ([`stale::soon`]), and on what the page
    /// files may grow by ([`stale::by_growth`]).
    pub(super) switched_bytes: [AtomicU64; 2],
    switched: [AtomicBool; 2],
    /// Bytes given up so far.
    given_up: AtomicU64,
    /// Bytes made and given up until the frame before.
    before: [AtomicU64; 2],
}

impl Textures {
    pub(crate) fn new(device: &ID3D12Device) -> Result<Textures, String> {
        let stand_in = STAND_INS.map(|(f, _)| {
            let mut s = D3D12_FEATURE_DATA_FORMAT_SUPPORT { Format: DXGI_FORMAT(f as i32), ..Default::default() };
            let both = D3D12_FORMAT_SUPPORT1_RENDER_TARGET.0 | D3D12_FORMAT_SUPPORT1_TYPED_UNORDERED_ACCESS_VIEW.0;
            // SAFETY: a plain query into our own structure.
            let r = unsafe { device.CheckFeatureSupport(D3D12_FEATURE_FORMAT_SUPPORT, (&raw mut s).cast(), size_of_val(&s) as u32) };
            r.is_err() || s.Support1.0 & both != both
        });
        Ok(Textures {
            cards: Cards { stand_in, one_queue: false, device: device.cast().map_err(err("the device is no ID3D12Device10"))? },
            by_object: RwLock::default(),
            targets: RwLock::default(),
            copied: RwLock::default(),
            next: AtomicU32::new(1),
            wrote: Mutex::default(),
            counts: Counts::default(),
            failed: Mutex::new(Vec::new()),
            gone: Mutex::new(VecDeque::new()),
            waiting: AtomicU64::new(0),
            enough: AtomicU64::new(WAITING),
            room: OnceLock::new(),
            in_vain: Mutex::default(),
            frame: AtomicU64::new(0),
            born: OnceLock::new(),
            left: OnceLock::new(),
            beside: AtomicBool::new(false),
            late: late_twins(),
            kinds: Mutex::default(),
        })
    }

    /// Who is told the object of each texture that is made, on the thread that needed it. (Once.)
    pub(crate) fn on_birth(&self, tell: Box<dyn Fn(usize) + Send + Sync>) {
        let _ = self.born.set(tell);
    }

    /// Who is told of memory that was shown for a texture and needs to be no longer. (Once.)
    pub(crate) fn on_leaving(&self, tell: Box<dyn Fn(u64, u64) + Send + Sync>) {
        let _ = self.left.set(tell);
    }

    /// Who makes room before many are made ([`Self::make_room`]). (Once.)
    pub(crate) fn on_want_of_room(&self, make: Box<Room>) {
        let _ = self.room.set(make);
    }

    /// The card's description of a title texture: format, castable formats, flags.
    fn plan(&self, t: &Shape) -> (u32, Vec<u32>, u32) {
        let mut flags = t.flags;
        let mut format = pc_format(t.format);
        if flags & DEPTH != 0 {
            // A PC depth texture is never written by shaders.
            flags &= !UNORDERED;
            if let Some(&(_, typeless)) = DEPTH_FORMATS.iter().find(|&&(typed, _)| typed == format) {
                format = typeless;
            }
            return (super::depth16::made_in(format), Vec::new(), flags);
        }
        if flags & (TARGET | UNORDERED) != 0
            && let Some(i) = STAND_INS.iter().position(|&(f, _)| f == format)
            && self.cards.stand_in[i]
        {
            format = STAND_INS[i].1;
        }
        // (An sRGB texture shaders write is made in its plain twin: the views say which is meant.)
        if flags & UNORDERED != 0 && let Some(&(_, plain)) = SRGB.iter().find(|&&(s, _)| s == format) {
            format = plain;
        }
        let mut casts: Vec<u32> = if typeless(format) { Vec::new() } else { members(format).filter(|&m| m != format).collect() };
        if flags & UNORDERED != 0 {
            casts.extend(CASTS.iter().filter(|c| c.0 == format).map(|c| c.1));
        }
        (format, casts, flags)
    }

    /// Makes a texture for a description.
    pub(crate) fn make(&self, title: Shape) -> Result<Tex, String> {
        self.make_there(title, false)
    }

    /// The same in the card's memory, or `beside` it in the PC's own.
    fn make_there(&self, title: Shape, beside: bool) -> Result<Tex, String> {
        let (format, mut casts, flags) = self.plan(&title);
        let mut used = format;
        let mut made = self.create(&title, beside, format, flags, &casts);
        if !matches!(made, Ok(Some(_))) && !casts.is_empty() {
            // Typeless shows as all of its family; only what other families read is lost.
            casts.clear();
            used = family(format);
            made = self.create(&title, beside, used, flags, &[]);
        }
        let resource = match made {
            Ok(Some(r)) => r,
            Ok(None) => return Err(format!("{title:?}: nothing came back")),
            Err(e) => return Err(format!("{title:?} as format {used}: {e}")),
        };
        let planes = planes_of(used);
        // (24-bit depth is copied to and from nothing else; the console has none.)
        let needs = title.flags & (DEPTH | UNORDERED) == DEPTH | UNORDERED && matches!(used, 19 | 39 | 53) && title.samples == 1;
        let twin_bytes: u64 = if needs { (0..planes).map(|plane| self.size(&title, family(twin_format(used, plane)), UNORDERED)).sum() } else { 0 };
        let twins = OnceLock::new();
        if needs && !self.late {
            let _ = twins.set(self.twins(&title, used, beside)?);
            self.counts.twins.fetch_add(1, Relaxed);
        }
        // (All levels: the title may leave their number to the API.)
        // SAFETY: a plain query of a live texture's description.
        let mips = unsafe { resource.GetDesc() }.MipLevels.into();
        let t = Tex {
            near: self.near(flags),
            id: self.next.fetch_add(1, Relaxed),
            own: self.size(&title, used, flags),
            title: Shape { mips, ..title },
            format: used,
            casts,
            flags,
            planes,
            in_place: None,
            laid: 0,
            used: stale::Used::now(),
            twin_bytes,
            twin_asked: AtomicU8::new(0),
            twins_used: stale::Used::now(),
            // (Those that come late are written at once. Beside the card there is nothing to make room for.)
            twins_least: AtomicBool::new(needs && !self.late && !beside && stale::unwritten_go_first()),
            twins_shown: AtomicBool::new(!(needs && self.late)),
            twins_again: AtomicU64::new(0),
            twins_apart: AtomicBool::new(false),
            beside,
            back: 0,
            left: AtomicBool::new(false),
            twins,
            resource,
        };
        self.counts.bytes.fetch_add(t.bytes(), Relaxed);
        // (By what it may come to: one with twins that are yet to come counts as if it had them.)
        if stale::goes_last(t.own + t.twin_bytes, flags) {
            stale::count_most(&t.counted());
        }
        if t.twins_least.load(Relaxed) {
            stale::count(&t.its_twins(), true);
        }
        super::listing::made(t.id, title.width, title.height, format);
        t.name(&t.memory());
        Ok(t)
    }

    /// [`Tex::near`]. (Not the twins of depth, which are neither.)
    fn near(&self, flags: u32) -> bool {
        self.cards.one_queue && flags & (TARGET | DEPTH) != 0
    }

    fn create(&self, title: &Shape, beside: bool, format: u32, flags: u32, casts: &[u32]) -> windows::core::Result<Option<ID3D12Resource>> {
        let list: Vec<DXGI_FORMAT> = casts.iter().map(|&f| DXGI_FORMAT(f as i32)).collect();
        let mut r: Option<ID3D12Resource> = None;
        // SAFETY: a plain creation; the descriptions and the list live for the call.
        unsafe {
            self.cards.device.CreateCommittedResource3(
                &if beside { super::limit::ordinary() } else { D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() } },
                D3D12_HEAP_FLAG_NONE,
                &title.on_card(format, flags),
                if self.near(flags) { D3D12_BARRIER_LAYOUT_DIRECT_QUEUE_COMMON } else { D3D12_BARRIER_LAYOUT_COMMON },
                None,
                None,
                if list.is_empty() { None } else { Some(&list) },
                &mut r,
            )?;
        }
        Ok(r)
    }

    /// The memory such a texture takes.
    fn size(&self, title: &Shape, format: u32, flags: u32) -> u64 {
        // SAFETY: a plain query about a description.
        unsafe { self.cards.device.GetResourceAllocationInfo2(0, 1, &title.on_card(format, flags), None) }.SizeInBytes
    }

    /// What shaders write in place of the planes of a depth texture made in the typeless `format`.
    fn twins(&self, title: &Shape, format: u32, beside: bool) -> Result<[Option<ID3D12Resource>; 2], String> {
        #[cfg(test)]
        if TEST_NO_TWINS.get() > 0 {
            TEST_NO_TWINS.set(TEST_NO_TWINS.get() - 1);
            return Err("no memory for one shaders write, says the test".to_owned());
        }
        let mut twins = [None, None];
        for (plane, twin) in (0..planes_of(format)).zip(&mut twins) {
            *twin = self.create(title, beside, family(twin_format(format, plane)), UNORDERED, &[]).map_err(|e| format!("{title:?}, the one shaders write: {e}"))?;
        }
        Ok(twins)
    }

    /// A depth texture that was made without its twins ([`late_twins`]) gets them, in the PC's own memory where the card has none for them (until it has:
    /// [`Self::moves`]). `false`: there are none. The texture goes on without, what shaders write of it is lost, and after [`AGAIN`] frames that is tried
    /// again. (One at a time, and not for one that has them: [`super::views::Views::shaders_write`].)
    pub(super) fn add_twins(&self, t: &Tex) -> bool {
        let now = self.frame.load(Relaxed);
        if now < t.twins_again.load(Relaxed) {
            return false;
        }
        let mut made = self.twins(&t.title, t.format, t.beside);
        let apart = made.is_err() && !t.beside && super::limit::ordinary_has(t.twin_bytes);
        if apart {
            made = self.twins(&t.title, t.format, true);
        }
        let twins = match made {
            Ok(twins) => twins,
            Err(why) => {
                t.twins_again.store(now + AGAIN, Relaxed);
                self.fails(why);
                return false;
            }
        };
        let these: Vec<&ID3D12Resource> = twins.iter().flatten().collect();
        if stale::goes_last(t.own + t.twin_bytes, t.flags) {
            stale::count_most(&these);
        }
        t.name(&these);
        let _ = t.twins.set(twins);
        if apart {
            t.twins_again.store(now + AGAIN, Relaxed);
            t.twins_apart.store(true, Relaxed);
            // (After that: whoever takes this back looks at all of them next.)
            self.beside.store(true, Release);
        }
        self.counts.twins.fetch_add(1, Relaxed);
        self.counts.bytes.fetch_add(t.twin_bytes, Relaxed);
        true
    }

    /// A texture could not be made: the log hears of each kind once.
    fn fails(&self, why: String) {
        self.counts.failed.fetch_add(1, Relaxed);
        let mut f = self.failed.lock().unwrap_or_else(|e| e.into_inner());
        if f.len() < 16 && !f.contains(&why) {
            tracing::warn!(why, "PC renderer: a texture could not be made");
            f.push(why);
        }
    }

    /// Which are to have another place from this frame's end on, their objects, and whether that is beside the card. On the card: those beside it that
    /// something was done with since they lie there, and those whose twins had to go there without them, once the card has room for both (every write of
    /// such a one goes over the bus twice; in its new place it gets twins with the next). Beside it, if the card is `full` (in that frame): some of those
    /// on it that are over with ([`stale::over_with`]) and that nobody wrote for long ([`stale::go_beside`]). (An old one that is only read, as maps of
    /// shadows are, would be read over the bus from then on: reading brings none back.)
    pub(super) fn moves(&self, full: Option<u32>) -> Vec<(usize, Arc<Tex>, bool)> {
        let mut these = Vec::new();
        // (Taken back before they are looked at: another thread may say so again meanwhile, and that has to stay.)
        if self.beside.swap(false, AcqRel) {
            let now = self.frame.load(Relaxed);
            let all = self.by_object.read().unwrap_or_else(|e| e.into_inner());
            self.beside.fetch_or(all.values().any(|t| t.beside || t.twins_apart.load(Relaxed)), AcqRel);
            super::limit::set_idle(all.values().filter(|t| t.beside).map(|t| t.bytes()).sum());
            let mut comes = 0;
            for (&object, t) in all.iter().filter(|(_, t)| !t.used.is_least()) {
                let bytes = t.own + t.twin_bytes;
                if t.beside || t.twins_due(now) && stale::has_room(comes + bytes) {
                    comes += bytes;
                    these.push((object, t.clone(), false));
                }
            }
        }
        if let Some(now) = full {
            // (What the title's processor reads in place is written for it; one with samples is no picture that waits for anybody.)
            let all: Vec<_> = self.all().into_iter().filter(|(_, t)| !t.beside && t.used.is_least() && t.in_place.is_none() && t.title.samples == 1).collect();
            let idle: Vec<_> = all.iter().map(|(_, t)| stale::Idle { bytes: t.bytes(), last: t.used.last(), back: t.back }).collect();
            let go = stale::go_beside(&idle, now);
            if go.is_empty() {
                self.counts.stayed[0].fetch_add(1, Relaxed);
            } else if let Some(grows) = super::limit::ordinary_has_for_idle(go.iter().map(|&i| idle[i].bytes).sum()) {
                self.counts.switched.iter().zip([stale::has_room(0), grows]).for_each(|(switched, only)| switched.store(only, Relaxed));
                these.extend(go.into_iter().map(|i| (all[i].0, all[i].1.clone(), true)));
            } else {
                self.counts.stayed[1].fetch_add(1, Relaxed);
            }
        }
        these
    }

    /// One like `t` for its place, on the card or `beside` it. (Nothing is in it yet.)
    pub(super) fn elsewhere(&self, t: &Tex, beside: bool) -> Result<Arc<Tex>, String> {
        let new = self.make_there(t.title, beside)?;
        Ok(Arc::new(Tex { laid: t.laid, used: stale::Used::of_another(t.used.last(), beside), back: t.back + u32::from(t.beside), ..new }))
    }

    /// `new` has everything that is in `old`, the texture of `object`, when the open list has run: it takes its place. `false`: the object has
    /// another one by now, or none. (Whichever goes, goes with the frames.)
    pub(super) fn takes_place(&self, object: usize, old: &Arc<Tex>, new: &Arc<Tex>) -> bool {
        let took = match self.by_object.write().unwrap_or_else(|e| e.into_inner()).get_mut(&object) {
            Some(t) if t.id == old.id => {
                *t = new.clone();
                true
            }
            _ => false,
        };
        if took {
            self.beside.fetch_or(new.beside, Relaxed);
            old.left.store(true, Relaxed);
            old.used.goes_first();
            self.counts.moved[usize::from(new.beside)].fetch_add(1, Relaxed);
            self.counts.moved_bytes.fetch_add(new.bytes(), Relaxed);
            for (bytes, only) in self.counts.switched_bytes.iter().zip(&self.counts.switched) {
                if new.beside && only.load(Relaxed) {
                    bytes.fetch_add(old.bytes(), Relaxed);
                }
            }
        }
        self.retire(if took { old } else { new }.clone());
        took
    }

    /// `one`: everything that uses these textures runs on the graphics queue. Targets and depth then rest in its own layout ([`Tex::near`]): on an
    /// RX 6600 it takes 1 to 4 us to put one of 2560x1440 there and take it back, and 47 to 51 us by way of `COMMON` (`barriers_cost.rs`).
    pub(crate) fn on_one_queue(mut self, one: bool) -> Textures {
        self.cards.one_queue = one;
        self
    }

    /// Whether the title's processor reads the texture in place, and where: the title lays those out in plain rows (which begin on 256 bytes, as a
    /// copy's into a buffer do), and nothing else that the card writes.
    fn in_place(&self, t: &Tex, object: usize, words: &[u32; 14]) -> Option<InPlace> {
        /// `D3D12_TEXTURE_LAYOUT_ROW_MAJOR`, and the console's own word for it.
        const PLAIN: [u32; 2] = [1, 0x100];
        let simple = t.title.mips == 1 && t.title.depth <= 1 && t.title.samples == 1 && !t.depth() && family(t.format) == family(pc_format(t.title.format));
        if !PLAIN.contains(&words[11]) || !simple {
            return None;
        }
        let Some(What::Texture { address, .. }) = resources::what(object) else { return None };
        if address == 0 || super::files::is_handle(address) || super::files::word(address).is_none() {
            return None;
        }
        let (mut at, mut rows, mut row) = (D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default(), 0, 0);
        // SAFETY: plain questions about a live texture.
        unsafe { self.cards.device.GetCopyableFootprints(&t.resource.GetDesc(), 0, 1, 0, Some(&mut at), Some(&mut rows), Some(&mut row), None) };
        let bytes = u64::from(at.Footprint.RowPitch) * u64::from(rows);
        let tight = row == u64::from(at.Footprint.RowPitch);
        Some(InPlace { rows: Rows { address, bytes, footprint: at.Footprint, tight }, stage: AtomicU8::new(InPlace::NOT_YET), waited: AtomicU8::new(0) })
    }

    /// The texture of the title's object at `object`, if something was done with it already. (One of another object that had the address
    /// before goes.)
    pub(crate) fn fitting(&self, object: usize, words: &[u32; 14]) -> Option<Arc<Tex>> {
        let t = self.get(object)?;
        if t.fits(&Shape::of(words)) {
            return Some(t);
        }
        self.counts.again.fetch_add(1, Relaxed);
        self.released(object, t.id);
        None
    }

    /// The same for whoever draws, computes or copies into it: made now if it is not there.
    ///
    /// It is made outside the lock: that takes 0.05 to 0.5 ms, and every draw of every other list looks textures up meanwhile. When two lists want
    /// the same one at the same time, the one that is there first stays.
    pub(crate) fn of(&self, object: usize, words: &[u32; 14]) -> Option<Arc<Tex>> {
        let shape = Shape::of(words);
        let there = |all: &Map<usize, Arc<Tex>>| all.get(&object).filter(|t| t.fits(&shape)).cloned();
        let known = there(&self.by_object.read().unwrap_or_else(|e| e.into_inner()));
        if known.is_some() {
            return known;
        }
        match self.make(shape) {
            Ok(mut t) => {
                (t.laid, t.in_place) = (words[11], self.in_place(&t, object, words));
                let t = Arc::new(t);
                #[cfg(test)]
                tests::MEANWHILE.take().into_iter().for_each(|f| f());
                let before = {
                    let mut all = self.by_object.write().unwrap_or_else(|e| e.into_inner());
                    if let Some(first) = there(&all) {
                        // (Nobody has seen this one.)
                        self.counts.given_up.fetch_add(t.bytes(), Relaxed);
                        return Some(first);
                    }
                    all.insert(object, t.clone())
                };
                self.counts.made.fetch_add(1, Relaxed);
                self.counts.in_place.fetch_add(t.in_place.is_some().into(), Relaxed);
                if let Some(before) = before {
                    self.counts.again.fetch_add(1, Relaxed);
                    self.retire(before);
                }
                if let Some(tell) = self.born.get() {
                    tell(object);
                }
                Some(t)
            }
            Err(why) => {
                self.fails(why);
                None
            }
        }
    }

    /// The engine made an object for a texture the card writes, whose memory begins at `address`.
    pub(crate) fn made_at(&self, address: u64, object: usize) {
        if address != 0 {
            self.targets.write().unwrap_or_else(|e| e.into_inner()).insert(address, object);
        }
    }
    /// The last one it made there, for a view that names it by the address.
    pub(crate) fn target_at(&self, address: u64) -> Option<usize> {
        self.targets.read().unwrap_or_else(|e| e.into_inner()).get(&address).copied()
    }

    /// The engine gave up an object, whose memory is at `address`: its texture goes when the last list and view that hold it are done, and no view
    /// finds it by the address.
    pub(crate) fn let_go(&self, object: usize, address: u64) {
        for book in [&self.targets, &self.copied] {
            // (Most stand in neither.)
            let its = |all: &Map<u64, usize>| all.get(&address) == Some(&object);
            if its(&book.read().unwrap_or_else(|e| e.into_inner())) {
                let mut all = book.write().unwrap_or_else(|e| e.into_inner());
                if its(&all) {
                    all.remove(&address);
                }
            }
        }
        if let Some(id) = self.get(object).map(|t| t.id) {
            self.released(object, id);
        }
    }

    /// Texture `id` is an object's no longer: it goes as said above. (The object may have another by now.)
    fn released(&self, object: usize, id: u32) {
        let mut all = self.by_object.write().unwrap_or_else(|e| e.into_inner());
        if all.get(&object).is_some_and(|t| t.id == id)
            && let Some(t) = all.remove(&object)
        {
            drop(all);
            self.counts.released.fetch_add(1, Relaxed);
            self.retire(t);
        }
    }

    /// A list wrote these, which the title's processor reads in place.
    pub(crate) fn wrote(&self, these: Vec<Arc<Tex>>) {
        if !these.is_empty() {
            let mut all = self.wrote.lock().unwrap_or_else(|e| e.into_inner());
            for t in these {
                // (The last that was written goes last: two may lie in the same memory.)
                all.retain(|o| o.id != t.id);
                all.push(t);
            }
        }
    }

    /// All of those since the last time it was asked.
    pub(crate) fn written(&self) -> Vec<Arc<Tex>> {
        std::mem::take(&mut *self.wrote.lock().unwrap_or_else(|e| e.into_inner()))
    }

    fn retire(&self, t: Arc<Tex>) {
        if let Some(p) = &t.in_place {
            // (Nobody reads it there any more, and by the frame's end the memory may be somebody else's.)
            self.wrote.lock().unwrap_or_else(|e| e.into_inner()).retain(|o| o.id != t.id);
            if p.give_up()
                && let Some(tell) = self.left.get()
            {
                tell(p.rows.address, p.rows.bytes);
            }
        }
        let bytes = t.bytes();
        self.counts.given_up.fetch_add(bytes, Relaxed);
        self.waiting.fetch_add(bytes, Relaxed);
        let mut gone = self.gone.lock().unwrap_or_else(|e| e.into_inner());
        gone.push_back(Gone { frame: self.frame.load(Relaxed), held: false, bytes, tex: t });
    }

    /// How many bytes were given up and are not gone yet.
    pub(crate) fn given_up(&self) -> u64 {
        self.gone.lock().unwrap_or_else(|e| e.into_inner()).iter().map(|g| g.bytes).sum()
    }

    /// The engine is about to make a texture the card writes. If much was given up and waits for its frames to pass, that goes first: when a setting
    /// wants other pictures it gives up 2 GB and makes as much in one frame, more than a card has beside the rest; and whoever goes through such a
    /// setting's values in a menu would have one set more with each of them, until there is no memory at all.
    ///
    /// The engine puts the new ones into the memory of the old, so at this moment nobody uses them any more, neither the card nor who records for it.
    /// (Later, when lists are begun again, there is no such moment: they may look at places that still show an old one.)
    pub(crate) fn make_room(&self) {
        let much = || self.waiting.load(Relaxed) >= self.enough.load(Relaxed);
        if !much() {
            return;
        }
        let Some(room) = self.room.get() else { return };
        let mut in_vain = self.in_vain.lock().unwrap_or_else(|e| e.into_inner());
        let frame = Some(self.frame.load(Relaxed));
        // (Another thread may have made room meanwhile, or waited in vain.)
        if !much() || *in_vain == frame {
            return;
        }
        let these: HashSet<u32> = self.gone.lock().unwrap_or_else(|e| e.into_inner()).iter().map(|g| g.tex.id).collect();
        let began = Instant::now();
        let still = room(&these);
        let after = began.elapsed().as_secs_f32() * 1e3;
        if let Err([unsent, sent]) = still {
            *in_vain = frame;
            tracing::warn!(
                "PC renderer: pictures anew: {} given up wait for their frames: {unsent} lists were not sent, the card had {sent}, after {after:.1} ms",
                these.len()
            );
            return;
        }
        let (mut went, mut held) = (Vec::new(), 0);
        {
            let mut gone = self.gone.lock().unwrap_or_else(|e| e.into_inner());
            for mut g in std::mem::take(&mut *gone) {
                // Who still has one may begin a list with it: that waits as before. (Nobody comes to have one any more.)
                if these.contains(&g.tex.id) && !g.held {
                    self.waiting.fetch_sub(g.bytes, Relaxed);
                    g.held = Arc::strong_count(&g.tex) > 1;
                    held += if g.held { g.bytes } else { 0 };
                }
                if these.contains(&g.tex.id) && Arc::strong_count(&g.tex) == 1 { went.push(g.tex) } else { gone.push_back(g) }
            }
        }
        let (count, bytes) = (went.len(), went.iter().map(|t| t.bytes()).sum::<u64>());
        // (Released outside the lock.)
        drop(went);
        tracing::info!(
            "PC renderer: pictures anew: {count} given up went before others are made, {} MiB (and {} are held), after {after:.1} + {:.1} ms",
            bytes >> 20,
            held >> 20,
            began.elapsed().as_secs_f32() * 1e3 - after
        );
    }

    /// The texture of an object, if it has one.
    #[inline]
    pub(crate) fn get(&self, object: usize) -> Option<Arc<Tex>> {
        self.by_object.read().unwrap_or_else(|e| e.into_inner()).get(&object).cloned()
    }

    /// A texture in memory at `address` is ours because something is copied into it.
    pub(crate) fn copied(&self, address: u64, object: usize) {
        if address != 0 {
            self.copied.write().unwrap_or_else(|e| e.into_inner()).insert(address, object);
        }
    }
    /// Its object, for a view that names it by the address.
    pub(crate) fn copied_at(&self, address: u64) -> Option<usize> {
        let object = *self.copied.read().unwrap_or_else(|e| e.into_inner()).get(&address)?;
        self.get(object).map(|_| object)
    }

    /// A frame ended: what was released [`FRAMES`] ago is used by no list. The numbers of those that are no object's any more because others were
    /// written over them: the views have to know ([`super::views::Views::wait_again`]).
    pub(crate) fn frame(&self) -> HashSet<u32> {
        let now = self.frame.fetch_add(1, Relaxed) + 1;
        let mut done = Vec::new();
        {
            let mut gone = self.gone.lock().unwrap_or_else(|e| e.into_inner());
            while gone.front().is_some_and(|g| g.frame + FRAMES <= now) {
                done.extend(gone.pop_front());
            }
        }
        self.waiting.fetch_sub(done.iter().filter(|g| !g.held).map(|g| g.bytes).sum(), Relaxed);
        self.tell_of_many(done.iter().map(|g| g.bytes).sum());
        // (Freed outside the lock, and not by the engine's thread: [`super::away`].)
        super::away::goes(done.into_iter().map(|g| g.tex));
        let Some(now) = stale::frame() else { return HashSet::new() };
        self.put_behind(now);
        if lets_go() { self.written_over(now) } else { HashSet::new() }
    }

    /// Lets go of what others were written over. When something is done with such an object again it gets another texture, as at first.
    fn written_over(&self, now: u32) -> HashSet<u32> {
        let all = self.all();
        let over = stale::written_over(&lies(&all), now);
        let (mut these, mut bytes) = (HashSet::new(), 0);
        for (object, t) in all.iter().zip(over).filter(|((_, t), over)| *over && t.in_place.is_none() && t.title.drawn()).map(|(t, _)| t) {
            if bytes + t.bytes() > AT_A_TIME && bytes != 0 {
                break;
            }
            // (Something may have been done with it just now.)
            if now.saturating_sub(t.used.last()) >= stale::OLD {
                bytes += t.bytes();
                self.released(*object, t.id);
                these.insert(t.id);
            }
        }
        self.counts.let_go.fetch_add(these.len() as u64, Relaxed);
        self.counts.let_go_bytes.fetch_add(bytes, Relaxed);
        these
    }

    /// What is no part of the picture any more counts least when the card is full ([`stale`]).
    fn put_behind(&self, now: u32) {
        let all = self.all();
        let over = stale::over_with(&lies(&all), now);
        let these: Vec<&Arc<Tex>> = all.iter().zip(&over).filter(|((_, t), over)| **over && t.used.goes_first()).map(|((_, t), _)| t).collect();
        stale::count(&these.iter().flat_map(|t| t.memory()).collect::<Vec<_>>(), true);
        // (Something may have been done with one just now, before it counted least or while it was told to: then it may say already that it does not.)
        these.iter().filter(|t| now.saturating_sub(t.used.last()) < stale::OLD_PICTURE).for_each(|t| {
            t.used.again();
            t.counts_again();
        });
    }

    /// Those nobody wrote for long, for the log: which sizes have most of it, and how much is surely no part of the picture any more ([`stale`]).
    fn old_ones(&self) -> String {
        let all = self.all();
        let now = all.iter().map(|(_, t)| t.used.last()).max().unwrap_or(0);
        let lies = lies(&all);
        let over_with = stale::over_with(&lies, now);
        let whole: u64 = all.iter().zip(stale::written_over(&lies, now)).filter(|((_, t), over)| *over && !t.beside).map(|((_, t), _)| t.bytes()).sum();
        let mut kinds: Vec<([u64; 4], u64, u64)> = Vec::new();
        let (mut old, mut over, mut least, mut beside) = ([0; 2], [0; 2], 0, [0; 2]);
        for ((_, t), over_with) in all.iter().zip(over_with) {
            if t.beside {
                beside = [beside[0] + 1, beside[1] + t.bytes()];
                continue;
            }
            if over_with {
                over = [over[0] + 1, over[1] + t.bytes()];
            }
            if t.used.is_least() {
                least += t.bytes();
            }
            if !stale::is_old(t.used.last(), now) {
                continue;
            }
            old = [old[0] + 1, old[1] + t.bytes()];
            let kind = [t.title.width, t.title.height.into(), t.title.depth.into(), t.title.format.into()];
            match kinds.iter_mut().find(|(k, ..)| *k == kind) {
                Some((_, n, bytes)) => (*n, *bytes) = (*n + 1, *bytes + t.bytes()),
                None => kinds.push((kind, 1, t.bytes())),
            }
        }
        kinds.sort_by_key(|&(_, _, bytes)| std::cmp::Reverse(bytes));
        let most: Vec<String> = kinds.iter().take(8).map(|([w, h, d, f], n, bytes)| format!("{n}x {w}x{h}x{d} f{f} {}", bytes >> 20)).collect();
        let moved = [&self.counts.moved[1], &self.counts.moved[0], &self.counts.moved_bytes, &LATE].map(|n| n.load(Relaxed));
        let stayed = self.counts.stayed.each_ref().map(|n| n.load(Relaxed));
        let switched = self.counts.switched_bytes.each_ref().map(|n| n.load(Relaxed) >> 20);
        format!(
            "; {} with {} MiB nobody wrote for {} frames ({}); {} with {} MiB are surely over with, {} MiB go first when the card is full, {} MiB lie wholly under others; {} with {} MiB went for that; {} with {} MiB lie beside the card ({} went there, {} came back, {} MiB in all, {} written too late; of the looks at a full card {} found none to go there, and {} no memory of the PC's for them: {}; {} MiB went before it was full: {}, and {} only on what the page files may grow by: {})",
            old[0], old[1] >> 20, stale::OLD, most.join(", "), over[0], over[1] >> 20, least >> 20, whole >> 20, self.counts.let_go.load(Relaxed), self.counts.let_go_bytes.load(Relaxed) >> 20,
            beside[0], beside[1] >> 20, moved[0], moved[1], moved[2] >> 20, moved[3], stayed[0], stayed[1], super::limit::idle_line(),
            switched[0], stale::soon(), switched[1], stale::by_growth()
        )
    }

    /// The log hears of a frame in which the game made its pictures anew (after some of its settings changed): both the old and the new ones take
    /// memory of the card for a while.
    fn tell_of_many(&self, freed: u64) {
        let c = &self.counts;
        let [made, given_up] = [&c.bytes, &c.given_up].map(|n| n.load(Relaxed));
        let [made, given_up] = [made - c.before[0].swap(made, Relaxed), given_up - c.before[1].swap(given_up, Relaxed)].map(|n| n >> 20);
        let freed = freed >> 20;
        if made.max(given_up).max(freed) >= MANY {
            let memory = super::card::memory().map(super::card::memory_line).unwrap_or_default();
            tracing::info!("PC renderer: pictures anew in frame {}: {made} MiB made, {given_up} given up, {freed} freed; {memory}", self.frame.load(Relaxed));
        }
    }

    /// The game copies into a texture of the files' kind for the first time; `begun`: what the files say is in it first. The log hears of each kind
    /// once. (They are the ones the game puts together itself, as skin with its tattoos.)
    pub(crate) fn took_over(&self, t: &Shape, begun: bool) {
        self.counts.taken_over.fetch_add(1, Relaxed);
        let mut kinds = self.kinds.lock().unwrap_or_else(|e| e.into_inner());
        if kinds.len() < KINDS && kinds.insert((*t, begun)) {
            let first = if begun { "what the files say is in it first" } else { "filled by copies alone" };
            tracing::info!("PC renderer: the game copies into a texture of the files' kind: {}x{}x{} f{}, {} levels, {first}", t.width, t.height, t.depth, t.format, t.mips);
        }
    }

    /// Every texture there is, for the debug view.
    pub(crate) fn all(&self) -> Vec<(usize, Arc<Tex>)> {
        self.by_object.read().unwrap_or_else(|e| e.into_inner()).iter().map(|(&o, t)| (o, t.clone())).collect()
    }

    /// The bytes of those that are there.
    pub(super) fn bytes_there(&self) -> u64 {
        self.by_object.read().unwrap_or_else(|e| e.into_inner()).values().map(|t| t.bytes()).sum()
    }

    pub(crate) fn line(&self) -> String {
        let c = &self.counts;
        let (there, bytes) = self.by_object.read().unwrap_or_else(|e| e.into_inner()).values().fold((0, 0), |(n, all), t| (n + 1, all + t.bytes()));
        // Of the twins there are: their bytes, those no view was ever of, those that never had the texels, and those that did not have them lately. And
        // the bytes of those nobody needed so far, and how many lie apart from their textures.
        let now = self.by_object.read().unwrap_or_else(|e| e.into_inner()).values().map(|t| t.used.last()).max().unwrap_or(0);
        let twins = self.by_object.read().unwrap_or_else(|e| e.into_inner()).values().fold([0; 6], |[all, unseen, unused, old, not_yet, apart], t| {
            let (asked, n) = (t.twin_asked.load(Relaxed), t.bytes() - t.own);
            let old_too = now.saturating_sub(t.twins_used.last()) >= stale::OLD_PICTURE;
            [
                all + n,
                unseen + if asked & 1 == 0 { n } else { 0 },
                unused + if asked & 2 == 0 { n } else { 0 },
                old + if old_too { n } else { 0 },
                not_yet + t.twin_bytes - n,
                apart + u64::from(t.twins_apart.load(Relaxed)),
            ]
        });
        format!(
            "textures: {there} there with {} MiB; {} made ({} at a used address, {} released, {} failed, {} depth ones with another for shaders to write: {} MiB there, {} of them in no view so far, {} never written and {} not for {} frames, {} MiB more not needed so far; those made late took {:.1} ms, the longest {:.2}, and those of {} lie in the PC's own memory until the card has room; {} in place of a file's), {} MiB asked for in all; {} the title's processor \
             reads, for which {} copies carried {} MiB ({} of them by a queue of their own, {} put off by a frame){}",
            bytes >> 20,
            c.made.load(Relaxed),
            c.again.load(Relaxed),
            c.released.load(Relaxed),
            c.failed.load(Relaxed),
            c.twins.load(Relaxed),
            twins[0] >> 20,
            twins[1] >> 20,
            twins[2] >> 20,
            twins[3] >> 20,
            stale::OLD_PICTURE,
            twins[4] >> 20,
            c.twins_took.load(Relaxed) as f32 / 1e3,
            c.twins_longest.load(Relaxed) as f32 / 1e3,
            twins[5],
            c.taken_over.load(Relaxed),
            c.bytes.load(Relaxed) >> 20,
            c.in_place.load(Relaxed),
            c.rows.load(Relaxed),
            c.row_bytes.load(Relaxed) >> 20,
            c.rows_away.load(Relaxed),
            c.rows_later.load(Relaxed),
            self.old_ones()
        )
    }
}

/// Whether the memory of textures others were written over goes: only with `FRUKI_MOTOR_PC_RENDER_KEEPS_ALL=0`, until a picture has shown one that comes back.
fn lets_go() -> bool {
    static KEEPS: OnceLock<bool> = OnceLock::new();
    !*KEEPS.get_or_init(|| !std::env::var("FRUKI_MOTOR_PC_RENDER_KEEPS_ALL").is_ok_and(|v| v.trim() == "0"))
}

/// With `FRUKI_MOTOR_PC_RENDER_LATE_TWINS=1` a depth texture begins without its twins and gets them at the first write ([`Textures::add_twins`]). On trial:
/// nobody has looked yet for dark blocks or broken shadows with it, neither on NVIDIA's cards nor on AMD's.
fn late_twins() -> bool {
    static ASKED: OnceLock<bool> = OnceLock::new();
    #[cfg(test)]
    if TEST_LATE.get() {
        return true;
    }
    *ASKED.get_or_init(|| std::env::var("FRUKI_MOTOR_PC_RENDER_LATE_TWINS").is_ok_and(|v| v.trim() == "1"))
}

#[cfg(test)]
thread_local! {
    /// The textures made from here on get their twins late.
    pub(super) static TEST_LATE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// So many times there is no memory for twins, on the card or beside it.
    pub(super) static TEST_NO_TWINS: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// A view description from its words.
pub(crate) fn as_desc<T, const N: usize>(words: &[u32; N]) -> T {
    assert!(size_of::<T>() <= size_of::<[u32; N]>());
    // SAFETY: the D3D12 view descriptions are plain words in this order (`decode`'s test holds the layout to it).
    unsafe { words.as_ptr().cast::<T>().read_unaligned() }
}

/// Where these lie in the engine's memory, how large they are, and when each was last written.
fn lies(all: &[(usize, Arc<Tex>)]) -> Vec<stale::Lies> {
    all.iter()
        .map(|(object, t)| {
            // (No memory lies this low: a test's texture, which stands for no object.)
            let (at, bytes) = match (*object >= 0x1_0000).then(|| resources::what(*object)).flatten() {
                Some(What::Texture { desc, address }) => (address, sizes::of(&desc).map_or(0, |s| s.bytes)),
                _ => (0, 0),
            };
            stale::Lies { at, bytes, size: [t.title.width, t.title.height.into()], last: t.used.last() }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::testgpu::Gpu;

    thread_local! {
        /// What another thread does while a texture is made and not known yet ([`Textures::of`]).
        pub(super) static MEANWHILE: std::cell::RefCell<Option<Box<dyn FnOnce()>>> = const { std::cell::RefCell::new(None) };
    }

    fn words(dimension: u32, width: u32, height: u32, depth: u32, mips: u32, format: u32, samples: u32, flags: u32) -> [u32; 14] {
        [dimension, 0, 0, 0, width, 0, height, depth | mips << 16, format, samples, 0, 0, flags, 0]
    }

    #[test]
    fn the_log_hears_of_each_kind_the_game_copies_into_once() {
        let Some(gpu) = Gpu::get() else { return };
        let all = Textures::new(&gpu.device).expect("textures");
        let ground = Shape::of(&words(3, 1024, 1024, 1, 11, 98, 1, 0));
        for begun in [true, true, false, true] {
            all.took_over(&ground, begun);
        }
        assert_eq!((all.counts.taken_over.load(Relaxed), all.kinds.lock().unwrap().len()), (4, 2));
        (0..200).for_each(|n| all.took_over(&Shape { width: 1 << 14 | n, ..ground }, true));
        assert_eq!((all.counts.taken_over.load(Relaxed), all.kinds.lock().unwrap().len()), (204, KINDS));
    }

    #[test]
    fn a_description_reads_as_the_api_lays_it_out() {
        let d = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE3D,
            Alignment: 65536,
            Width: 64,
            Height: 32,
            DepthOrArraySize: 16,
            MipLevels: 3,
            Format: DXGI_FORMAT_R16G16B16A16_FLOAT,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Layout: D3D12_TEXTURE_LAYOUT_UNKNOWN,
            Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
        };
        // SAFETY: 56 bytes of plain data.
        let w: [u32; 14] = unsafe { std::mem::transmute(d) };
        let s = Shape::of(&w);
        assert_eq!((s.dimension, s.width, s.height, s.depth, s.mips, s.format, s.samples, s.flags), (4, 64, 32, 16, 3, 10, 1, 4));
        assert!(s.volume() && s.slices() == 1 && s.drawn());
    }

    /// While one thread makes a texture others find theirs, and the same one if they want it: the first in stays.
    #[test]
    fn nobody_waits_while_a_texture_is_made() {
        let Some(gpu) = Gpu::get() else { return };
        let all = Arc::new(Textures::new(&gpu.device).expect("textures"));
        let born = Arc::new(Mutex::new(Vec::new()));
        let told = born.clone();
        all.on_birth(Box::new(move |object| told.lock().unwrap().push(object)));
        let shape = words(3, 64, 64, 1, 1, 10, 1, TARGET);
        let other = all.of(0x1000, &shape).unwrap();
        // (A lock held here would stop this thread for good.)
        let (find, seen) = (all.clone(), Arc::new(Mutex::new(None)));
        let first = seen.clone();
        MEANWHILE.set(Some(Box::new(move || {
            assert_eq!(find.get(0x1000).map(|t| t.id), Some(other.id));
            assert!(find.get(0x2000).is_none());
            *first.lock().unwrap() = find.of(0x2000, &shape);
        })));
        let mine = all.of(0x2000, &shape).unwrap();
        let first = seen.lock().unwrap().take().expect("made meanwhile");
        assert!(Arc::ptr_eq(&mine, &first) && Arc::ptr_eq(&mine, &all.get(0x2000).unwrap()));
        assert_eq!(*born.lock().unwrap(), [0x1000, 0x2000]);
        let c = &all.counts;
        assert_eq!([&c.made, &c.again, &c.released].map(|n| n.load(Relaxed)), [2, 0, 0]);
        // One of another shape is put in its place, and the one before goes with the frames.
        let next = all.of(0x2000, &words(3, 128, 64, 1, 1, 10, 1, TARGET)).unwrap();
        assert!(next.id != first.id && all.given_up() == first.bytes());
        assert_eq!([&c.made, &c.again].map(|n| n.load(Relaxed)), [3, 1]);
        let said = gpu.complaints();
        assert!(said.is_empty(), "{}", said.join(" | "));
    }

    /// Twins that come late count from then on, are tried for again after a while when there was no memory for them, and what was given up is taken off as
    /// it was put on, also when they come to a texture that is given up already.
    #[test]
    fn twins_that_come_late_count_from_then_on() {
        let Some(gpu) = Gpu::get() else { return };
        TEST_LATE.set(true);
        let all = Textures::new(&gpu.device).expect("textures");
        TEST_LATE.set(false);
        let depth = |object| all.of(object, &words(3, 128, 128, 1, 1, 40, 1, DEPTH | UNORDERED)).expect("made");
        let (with, without, after) = (depth(0x1000), depth(0x2000), depth(0x3000));
        let (own, twin) = (with.bytes(), with.twin_bytes);
        assert!(twin != 0 && with.viewed(true, 0).is_none() && with.viewed(false, 0).is_some() && with.view(None, true).is_some());
        TEST_NO_TWINS.set(2);
        assert!(!all.add_twins(&with));
        TEST_NO_TWINS.set(0);
        assert!(!all.add_twins(&with), "not at once");
        assert_eq!((with.written(), with.bytes(), all.counts.failed.load(Relaxed)), (false, own, 1));
        all.frame.fetch_add(AGAIN, Relaxed);
        assert!(all.add_twins(&with) && with.written() && with.viewed(true, 0).is_some());
        assert_eq!((with.bytes(), all.bytes_there()), (own + twin, 3 * own + twin));
        for object in [0x1000, 0x2000, 0x3000] {
            all.let_go(object, 0);
        }
        assert!(all.add_twins(&after));
        assert_eq!((all.given_up(), all.waiting.load(Relaxed)), (3 * own + twin, 3 * own + twin));
        drop((with, without, after));
        (0..FRAMES).for_each(|_| _ = all.frame());
        assert_eq!((all.given_up(), all.waiting.load(Relaxed)), (0, 0));
        let said = gpu.complaints();
        assert!(said.is_empty(), "{}", said.join(" | "));
    }

    /// The log says how many textures nobody wrote for long, and how much of that is old pictures of the frame's size.
    #[test]
    fn the_log_says_what_nobody_writes_any_more() {
        let Some(gpu) = Gpu::get() else { return };
        let all = Textures::new(&gpu.device).expect("textures");
        let frame = |object: usize, format, flags| all.of(object, &words(3, 1280, 720, 1, 1, format, 1, flags)).expect("a texture");
        let now = 5 * stale::OLD;
        let (old, depth) = (frame(0x100, 28, TARGET), frame(0x200, 39, DEPTH | UNORDERED));
        let map = all.of(0x300, &words(3, 1024, 1024, 1, 1, 28, 1, TARGET)).expect("a texture");
        [&old, &depth, &map].iter().for_each(|t| t.used.was(1));
        (0..8).for_each(|n| frame(0x400 + n, 28, TARGET).used.was(now));
        let line = all.line();
        assert!(line.contains("; 3 with ") && line.contains("1x 1280x720x1 f28 ") && line.contains("; 2 with ") && line.contains(", 0 MiB go first"), "{line}");
        all.put_behind(now);
        assert_eq!([&old, &depth, &map].map(|t| t.used.is_least()), [true, true, false]);
        assert!(!all.line().contains(", 0 MiB go first"));
        old.touch();
        old.used.was(now);
        all.put_behind(now + 1);
        assert_eq!([&old, &depth].map(|t| t.used.is_least()), [false, true]);
        assert!(all.line().contains("; 1 with "));
        let said = gpu.complaints();
        assert!(said.is_empty(), "{}", said.join(" | "));
    }

    /// 16-bit depth in 32 bits, as on an Arc of the B series: the depth the title names in 16 bits is that of 32 for every view.
    #[test]
    fn depth_of_16_bits_is_32_on_the_b_series() {
        super::super::card::TEST_INTEL.set(Some(super::super::card::Intel::Second));
        textures_and_their_views_are_what_the_card_takes();
        if let Some(gpu) = Gpu::get() {
            let all = Textures::new(&gpu.device).expect("textures");
            let t = all.of(0x9000, &words(3, 128, 128, 6, 1, 53, 1, DEPTH | UNORDERED)).expect("made");
            assert_eq!((t.format, t.planes, t.twin(0).is_some()), (39, 1, true));
            let seen = |asked: u32, unordered| t.view_format(asked, unordered, 0);
            assert_eq!([54, 56, 0].map(|f| seen(f, false)), [Some(41); 3]);
            assert_eq!(([55, 56, 57, 0].map(|f| seen(f, true)), seen(28, true)), ([Some(41), Some(41), Some(42), Some(41)], None));
            assert_eq!(t.target_view(None, true).map(|(w, _)| w[0]), Some(40));
        }
        super::super::card::TEST_INTEL.set(None);
    }

    /// What shaders are to write of a depth texture counts least, where that is asked for, until they do, whatever else is done with the texture, and as much
    /// as Windows has it from then on. With twins that come late there is nothing to put away.
    #[test]
    fn twins_go_first_until_shaders_write_them() {
        let Some(gpu) = Gpu::get() else { return };
        let ranked = || stale::TEST_RANKED.take();
        let depth = |all: &Textures, object| all.of(object, &words(3, 2048, 2048, 1, 1, 40, 1, DEPTH | UNORDERED)).expect("made");
        let all = Textures::new(&gpu.device).expect("textures");
        ranked();
        depth(&all, 0x1000).twins_count();
        assert!(ranked().is_empty(), "nobody asked");
        stale::TEST_UNWRITTEN.set(true);
        let t = depth(&all, 0x2000);
        let of = |r: &ID3D12Resource| r.as_raw() as usize;
        let (own, twin) = (of(&t.resource), of(t.twin(0).expect("a twin")));
        assert_eq!(ranked(), [(twin, D3D12_RESIDENCY_PRIORITY_MINIMUM.0)]);
        // Drawn into again after it counted least itself.
        t.used.goes_first();
        t.touch();
        assert_eq!(ranked(), [(own, D3D12_RESIDENCY_PRIORITY_HIGH.0)]);
        t.twins_count();
        t.twins_count();
        assert_eq!(ranked(), [(twin, D3D12_RESIDENCY_PRIORITY_HIGH.0 + 1)], "16 MiB, and once");
        t.used.goes_first();
        t.touch();
        assert_eq!(ranked().len(), 2);
        TEST_LATE.set(true);
        let late = Textures::new(&gpu.device).expect("textures");
        TEST_LATE.set(false);
        let t = depth(&late, 0x3000);
        assert!(late.add_twins(&t));
        t.twins_count();
        stale::TEST_UNWRITTEN.set(false);
        assert!(ranked().is_empty());
        let said = gpu.complaints();
        assert!(said.is_empty(), "{}", said.join(" | "));
    }

    /// Every kind of texture the game draws into, made on the card, with views of every kind made of it: the debug layer has no word
    /// against any (`FRUKI_MOTOR_D3D_DEBUG=1`), and formats turn out as the views need them.
    #[test]
    fn textures_and_their_views_are_what_the_card_takes() {
        let Some(gpu) = Gpu::get() else { return };
        let all = Textures::new(&gpu.device).expect("textures");
        // SAFETY: heaps of our own; views of live textures.
        unsafe {
            let heap = |ty| -> D3D12_CPU_DESCRIPTOR_HANDLE {
                let h: ID3D12DescriptorHeap =
                    gpu.device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC { Type: ty, NumDescriptors: 1, ..Default::default() }).expect("heap");
                let at = h.GetCPUDescriptorHandleForHeapStart();
                std::mem::forget(h);
                at
            };
            let (views, targets, depths) = (heap(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV), heap(D3D12_DESCRIPTOR_HEAP_TYPE_RTV), heap(D3D12_DESCRIPTOR_HEAP_TYPE_DSV));
            let cases = [
                (words(3, 256, 256, 1, 1, 10, 1, TARGET | UNORDERED), "a half-float target shaders write"),
                (words(3, 256, 256, 1, 9, 29, 1, TARGET | UNORDERED), "an sRGB target shaders write"),
                (words(3, 256, 256, 1, 1, 91, 1, TARGET), "a BGRA sRGB target"),
                (words(3, 256, 256, 4, 1, 40, 1, DEPTH), "a depth array"),
                (words(3, 256, 256, 1, 1, 20, 1, DEPTH | UNORDERED), "depth with a stencil plane the title says shaders write"),
                (words(3, 256, 256, 1, 1, 55, 1, DEPTH), "16-bit depth"),
                (words(3, 128, 128, 6, 1, 53, 1, DEPTH | UNORDERED), "16-bit depth shaders write"),
                (words(3, 128, 128, 1, 1, 40, 1, DEPTH | UNORDERED), "32-bit depth shaders write"),
                (words(3, 256, 128, 1, 1, 118, 1, DEPTH | UNORDERED), "16-bit depth with stencil shaders write"),
                (words(3, 256, 256, 1, 1, 42, 1, UNORDERED), "whole numbers read as shared exponents"),
                (words(3, 256, 256, 1, 1, 67, 1, TARGET), "shared exponents rendered to"),
                (words(4, 64, 64, 64, 4, 10, 1, UNORDERED), "a volume"),
                (words(3, 256, 256, 6, 3, 26, 1, TARGET | UNORDERED), "a cube"),
                (words(3, 256, 256, 1, 1, 27, 1, TARGET | UNORDERED), "a typeless one"),
                (words(2, 256, 1, 1, 1, 41, 1, UNORDERED), "one dimension"),
                (words(3, 256, 256, 1, 1, 61, 1, TARGET | UNORDERED), "one channel of eight bits"),
                (words(3, 256, 256, 1, 1, 24, 1, TARGET | UNORDERED), "ten bits a channel"),
                (words(3, 256, 256, 1, 1, 10, 4, TARGET), "four samples"),
            ];
            for (n, (w, name)) in cases.iter().enumerate() {
                let t = all.of(0x1000 + n, w).unwrap_or_else(|| panic!("{name}: not made: {:?} {:?}", all.failed.lock().unwrap(), gpu.complaints()));
                assert!(Arc::ptr_eq(&t, &all.of(0x1000 + n, w).unwrap()), "{name}: made twice");
                // A view of everything needs a format where the texture has none itself.
                let typed = |w: &mut Option<[u32; 10]>, unordered: bool| {
                    if typeless(t.format) && !t.depth() {
                        let mut all = t.whole(unordered);
                        all[0] = 28;
                        *w = Some(all);
                    }
                };
                let mut asked = None;
                typed(&mut asked, false);
                let (d, _) = t.view(asked.as_ref(), false).unwrap_or_else(|| panic!("{name}: no shader view"));
                gpu.device.CreateShaderResourceView(&t.resource, Some(&as_desc::<D3D12_SHADER_RESOURCE_VIEW_DESC, 10>(&d)), views);
                for cast in t.casts.iter().copied() {
                    let mut asked = t.whole(false);
                    asked[0] = cast;
                    let (d, _) = t.view(Some(&asked), false).unwrap_or_else(|| panic!("{name}: no view as {cast}"));
                    gpu.device.CreateShaderResourceView(&t.resource, Some(&as_desc::<D3D12_SHADER_RESOURCE_VIEW_DESC, 10>(&d)), views);
                }
                if t.written() {
                    let mut asked = None;
                    typed(&mut asked, true);
                    let (d, _) = t.view(asked.as_ref(), true).unwrap_or_else(|| panic!("{name}: no unordered view"));
                    gpu.device.CreateUnorderedAccessView(t.viewed(true, 0).expect("there"), None, Some(&as_desc::<D3D12_UNORDERED_ACCESS_VIEW_DESC, 10>(&d)), views);
                } else {
                    assert!(t.view(None, true).is_none(), "{name}");
                }
                if t.flags & TARGET != 0 {
                    let mut asked = None;
                    if t.format == 27 {
                        asked = Some([28, 4, 0, 0, 0, 0]);
                    }
                    let (d, _) = t.target_view(asked.as_ref(), false).unwrap_or_else(|| panic!("{name}: no target view"));
                    gpu.device.CreateRenderTargetView(&t.resource, Some(&as_desc::<D3D12_RENDER_TARGET_VIEW_DESC, 6>(&d)), targets);
                }
                if t.flags & DEPTH != 0 {
                    let (d, _) = t.target_view(None, true).unwrap_or_else(|| panic!("{name}: no depth view"));
                    gpu.device.CreateDepthStencilView(&t.resource, Some(&as_desc::<D3D12_DEPTH_STENCIL_VIEW_DESC, 6>(&d)), depths);
                }
                let said = gpu.complaints();
                assert!(said.is_empty(), "{name}: {:?} casts {:?}: {}", t.format, t.casts, said.join(" | "));
            }
            // The stencil plane, named by its format alone.
            let t = all.of(0x1004, &cases[4].0).unwrap();
            let mut stencil = t.whole(false);
            stencil[0] = 22;
            let (d, part) = t.view(Some(&stencil), false).expect("the stencil plane");
            assert_eq!((d[0], d[6], part.plane, t.planes), (22, 1, 1, 2));
            gpu.device.CreateShaderResourceView(&t.resource, Some(&as_desc::<D3D12_SHADER_RESOURCE_VIEW_DESC, 10>(&d)), views);
            // The engine's 16-bit depth with stencil: compute programs write its halves as 16-bit numbers and as bytes, others read the
            // stencil as bytes, in red.
            let (n, _) = cases.iter().enumerate().find(|(_, c)| c.0[8] == 118).expect("a case");
            let t = all.of(0x1000 + n, &cases[n].0).unwrap();
            for (asked, plane, is, dimension) in [(56, 0, 41, 4), (62, 1, 62, 4), (62, 0, 62, 4), (62, 1, 62, 5)] {
                let asked = if dimension == 4 { [asked, 4, 0, plane, 0, 0, 0, 0, 0, 0] } else { [asked, 5, 0, 0, 1, plane, 0, 0, 0, 0] };
                let (d, part) = t.view(Some(&asked), true).expect("a half shaders write");
                assert_eq!((d[0], part.plane, d[if dimension == 4 { 3 } else { 5 }]), (is, u32::from(is == 62), 0));
                let of = t.viewed(true, part.plane).expect("the half's own");
                gpu.device.CreateUnorderedAccessView(of, None, Some(&as_desc::<D3D12_UNORDERED_ACCESS_VIEW_DESC, 10>(&d)), views);
            }
            let mut asked = t.whole(false);
            (asked[0], asked[6]) = (62, 1);
            let (d, part) = t.view(Some(&asked), false).expect("the stencil as bytes");
            assert_eq!((d[0], d[2] & 0xfff, d[6], part.plane), (22, 0o5441, 1, 1));
            gpu.device.CreateShaderResourceView(&t.resource, Some(&as_desc::<D3D12_SHADER_RESOURCE_VIEW_DESC, 10>(&d)), views);
            let said = gpu.complaints();
            assert!(said.is_empty(), "{}", said.join(" | "));
            gpu.device.GetDeviceRemovedReason().expect("every view was one the card takes");
        }
        // An address used again with another shape is another texture; a released one goes.
        let first = all.of(0x1000, &cases_first()).unwrap();
        let other = all.of(0x1000, &words(3, 128, 128, 1, 1, 10, 1, TARGET)).unwrap();
        assert_ne!(first.id, other.id);
        // (Word of the first one that comes late does not take the second away.)
        all.released(0x1000, first.id);
        assert_eq!(all.get(0x1000).map(|t| t.id), Some(other.id));
        all.released(0x1000, other.id);
        assert!(all.get(0x1000).is_none());
        assert_eq!((all.counts.again.load(Relaxed), all.counts.released.load(Relaxed), all.counts.failed.load(Relaxed)), (1, 1, 0));
        println!("{}", all.line());
    }

    fn cases_first() -> [u32; 14] {
        words(3, 256, 256, 1, 1, 10, 1, TARGET | UNORDERED)
    }
}
