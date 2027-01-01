//! The short programs ([`super::SHORT`]) beside the pack's own: both get the same made-up inputs, everything they write is compared, and the card says
//! what each takes. On WARP first, where a program that never ends takes no card down with it, and on the card where they agree there.
//!
//! The pack is a player's own: this prints what its programs answer, never what is in them.
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::mem::ManuallyDrop;

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

use super::super::bindings::{Bindings, FIRST_TAKEN_OUT};
use super::super::desc::Stage;
use super::super::pack::{Pack, tests::real};
use super::super::plan::{Plan, Source, WordsAt};
use super::super::rootsig;
use super::super::testgpu::{Gpu, committed};
use super::super::views::{ARENA, BYTES, NULL, SLOTS, SYSTEM};
use super::tiles::warp;
use crate::d3d::tests::transition;

/// What stands in a picture or a list before a program writes to it.
const BLANK: u32 = 0x5a5a_5a5a;
const UNLISTED: u32 = u32::MAX;
/// The least a root view shows here: it has no end, and what a program reads behind its own data is nought for both.
const PAGE: usize = 16384;

/// What a register or a place in the heap of views shows, in words.
enum Shown {
    /// Bytes. The view begins `early` words before them, as the title's do where the bytes are not on a multiple of 16.
    Raw { words: Vec<u32>, early: u32 },
    /// Numbers of one word each. (Whole ones: what the programs keep there are bits.)
    List(Vec<u32>),
    Constants(Vec<u32>),
    Picture { format: DXGI_FORMAT, size: [u32; 2], levels: Vec<Vec<u32>> },
}

impl Shown {
    fn early(&self) -> u32 {
        if let Shown::Raw { early, .. } = self { *early } else { 0 }
    }

    /// All the words there are to see, of a picture those of its first level.
    fn flat(&self) -> Vec<u32> {
        match self {
            Shown::Raw { words, early } => {
                let mut all = vec![BLANK; *early as usize];
                all.extend(words);
                all.resize(all.len().next_multiple_of(4).max(PAGE), 0);
                all
            }
            Shown::List(words) => words.clone(),
            Shown::Constants(words) => {
                assert!(words.len() <= PAGE, "constants end at 64 KiB");
                let mut all = words.clone();
                all.resize(PAGE, 0);
                all
            }
            Shown::Picture { levels, .. } => levels[0].clone(),
        }
    }

    /// Which place word `at` of [`Self::flat`] is, for people.
    fn place(&self, at: usize) -> String {
        match self {
            Shown::Picture { format, size, .. } => {
                let (texel, wide) = (at / words_of(*format), size[0] as usize);
                format!("el punto ({}, {}), número {}", texel % wide, texel / wide, at % words_of(*format))
            }
            _ => format!("la palabra {at}"),
        }
    }
}

/// The words of a texel.
fn words_of(format: DXGI_FORMAT) -> usize {
    match format {
        DXGI_FORMAT_R32G32B32A32_FLOAT => 4,
        DXGI_FORMAT_R32G32_FLOAT | DXGI_FORMAT_R32G32_UINT | DXGI_FORMAT_R16G16B16A16_FLOAT => 2,
        _ => 1,
    }
}

fn picture(format: DXGI_FORMAT, size: [u32; 2], words: Vec<u32>) -> Shown {
    assert_eq!(words.len(), (size[0] * size[1]) as usize * words_of(format));
    Shown::Picture { format, size, levels: vec![words] }
}

fn blank(format: DXGI_FORMAT, size: [u32; 2], with: u32) -> Shown {
    picture(format, size, vec![with; (size[0] * size[1]) as usize * words_of(format)])
}

fn numbers(all: &[f32]) -> Vec<u32> {
    all.iter().map(|x| x.to_bits()).collect()
}

fn bytes_of(words: &[u32]) -> Vec<u8> {
    words.iter().flat_map(|w| w.to_le_bytes()).collect()
}

fn read_words(bytes: &[u8]) -> Vec<u32> {
    bytes.as_chunks::<4>().0.iter().map(|w| u32::from_le_bytes(*w)).collect()
}

/// Where a program finds something: constants and bytes by their address (`b` and `t` of space 1), a view of its table (`t` or, written, `u` of space 2),
/// or a place in the heap of views.
#[derive(Clone, Copy, PartialEq)]
enum At {
    Constants(u8),
    Bytes(u8),
    View(u8),
    Slot(u32),
}

/// When two programs have written the same.
enum Same {
    Bits,
    /// Numbers no further apart than this part of their size.
    Numbers(f32),
    /// Lists one behind the other, each from its place on: the same entries, in whatever order.
    Lists(Vec<usize>),
}

/// Half of what a number of 16 bits, as the title keeps light in, can tell apart; and next to nothing, for numbers it keeps whole.
const OF_A_HALF: Same = Same::Numbers(1.0 / 4096.0);
const OF_A_WHOLE: Same = Same::Numbers(1.0 / 1_048_576.0);

struct Written {
    at: At,
    name: &'static str,
    same: Same,
    shown: Shown,
}

fn written(at: At, name: &'static str, same: Same, shown: Shown) -> Written {
    Written { at, name, same, shown }
}

/// Inputs for one dispatch.
struct Case {
    what: &'static str,
    /// Words of the title's own root constants, or tables of t252, by their number in `b0`. (The others say where bytes begin: [`Bench::ready`].)
    words: Vec<(u32, u32)>,
    seen: Vec<(At, Shown)>,
    /// What t252 has.
    tables: Vec<u32>,
    written: Vec<Written>,
    groups: [u32; 2],
}

/// How two programs' words for one thing are apart.
#[derive(Debug, Default, PartialEq)]
struct Apart {
    of: usize,
    /// Those further apart than [`Same`] bears, and those less.
    many: usize,
    little: usize,
    /// The furthest, as a part of its size, and where.
    worst: f32,
    at: usize,
    /// Of lists: entries of the first alone, and of the second alone.
    alone: [usize; 2],
}

/// How far two numbers are apart, as a part of the greater one (or of the least a number of 16 bits has whole).
fn distance(a: u32, b: u32) -> f32 {
    let (x, y) = (f32::from_bits(a), f32::from_bits(b));
    if a == b || x == y || (x.is_nan() && y.is_nan()) {
        0.0
    } else if !x.is_finite() || !y.is_finite() {
        f32::INFINITY
    } else {
        (x - y).abs() / x.abs().max(y.abs()).max(1.0 / 16384.0)
    }
}

/// How many of sorted `a` have none like them in sorted `b`, and the other way round.
fn alone(a: &[u32], b: &[u32]) -> [usize; 2] {
    let (mut i, mut j, mut both) = (0, 0, 0);
    while i < a.len() && j < b.len() {
        match a[i].cmp(&b[j]) {
            Ordering::Less => i += 1,
            Ordering::Greater => j += 1,
            Ordering::Equal => (i, j, both) = (i + 1, j + 1, both + 1),
        }
    }
    [a.len() - both, b.len() - both]
}

fn apart(same: &Same, a: &[u32], b: &[u32]) -> Apart {
    assert_eq!(a.len(), b.len());
    let mut found = Apart { of: a.len(), ..Default::default() };
    let within = match same {
        Same::Lists(starts) => {
            let listed = |of: &[u32]| {
                let mut all: Vec<u32> = of.iter().copied().filter(|&w| w != UNLISTED).collect();
                all.sort_unstable();
                all
            };
            let ends = starts.iter().copied().skip(1).chain([a.len()]);
            for (&from, to) in starts.iter().zip(ends) {
                let [first, second] = alone(&listed(&a[from..to]), &listed(&b[from..to]));
                found.alone = [found.alone[0] + first, found.alone[1] + second];
            }
            found.of = listed(a).len().max(listed(b).len());
            found.many = found.alone[0] + found.alone[1];
            return found;
        }
        Same::Bits => None,
        Same::Numbers(within) => Some(*within),
    };
    for (at, (&a, &b)) in a.iter().zip(b).enumerate() {
        let far = if within.is_some() {
            distance(a, b)
        } else if a == b {
            0.0
        } else {
            f32::INFINITY
        };
        if far == 0.0 {
            continue;
        }
        if far > within.unwrap_or(0.0) { found.many += 1 } else { found.little += 1 }
        if far > found.worst {
            (found.worst, found.at) = (far, at);
        }
    }
    found
}

impl Apart {
    /// More than one in a hundred, and more than a few (some pictures have a number for a whole tile): that is no matter of rounding.
    fn much(&self) -> bool {
        self.many > (self.of / 100).max(8)
    }

    fn says(&self, same: &Same, shown: &Shown) -> String {
        let Apart { of, many, little, worst, at, alone } = self;
        let place = shown.place(*at);
        match same {
            _ if many + little == 0 => "igual".into(),
            _ if *many == 0 => format!("igual salvo redondeo en {little} de {of} números (como mucho {worst:.1e} de su valor, en {place})"),
            Same::Bits => format!("{many} de {of} números, el primero en {place}"),
            Same::Numbers(_) => format!("{many} de {of} números (como mucho {worst:.1e} de su valor, en {place}), y {little} más por redondeo"),
            Same::Lists(_) => format!("{} entradas solo en las listas de la del paquete y {} solo en las de la corta, de {of}", alone[0], alone[1]),
        }
    }
}

/// Something of a case on the card.
struct Laid {
    it: ID3D12Resource,
    /// A buffer with what is in it at first.
    beside: ID3D12Resource,
    /// How the levels of a picture lie in that buffer; of anything else nothing.
    rows: Vec<D3D12_PLACED_SUBRESOURCE_FOOTPRINT>,
    bytes: u64,
}

fn lay(gpu: &Gpu, shown: &Shown, written: bool) -> Laid {
    let flags = if written { D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS } else { D3D12_RESOURCE_FLAG_NONE };
    let buffer = |all: &[u8], flags| {
        let b = committed(&gpu.device, D3D12_HEAP_TYPE_DEFAULT, all.len() as u64, flags);
        gpu.write_buffer(&b, 0, all);
        b
    };
    let Shown::Picture { format, size, levels } = shown else {
        let all = bytes_of(&shown.flat());
        return Laid { it: buffer(&all, flags), beside: buffer(&all, D3D12_RESOURCE_FLAG_NONE), rows: Vec::new(), bytes: all.len() as u64 };
    };
    let (mut rows, mut all) = (Vec::new(), Vec::new());
    for (level, words) in levels.iter().enumerate() {
        let [width, height] = size.map(|s| (s >> level).max(1));
        let wide = width as usize * words_of(*format);
        assert_eq!(words.len(), wide * height as usize);
        all.resize(all.len().next_multiple_of(D3D12_TEXTURE_DATA_PLACEMENT_ALIGNMENT as usize), 0u8);
        let pitch = (wide * 4).next_multiple_of(D3D12_TEXTURE_DATA_PITCH_ALIGNMENT as usize);
        rows.push(D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
            Offset: all.len() as u64,
            Footprint: D3D12_SUBRESOURCE_FOOTPRINT { Format: *format, Width: width, Height: height, Depth: 1, RowPitch: pitch as u32 },
        });
        for row in words.chunks_exact(wide) {
            let end = all.len() + pitch;
            all.extend(bytes_of(row));
            all.resize(end, 0);
        }
    }
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
        Width: size[0].into(),
        Height: size[1],
        DepthOrArraySize: 1,
        MipLevels: levels.len() as u16,
        Format: *format,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Flags: flags,
        ..Default::default()
    };
    let at_home = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
    let mut made: Option<ID3D12Resource> = None;
    // SAFETY: a plain creation.
    unsafe { gpu.device.CreateCommittedResource(&at_home, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_COMMON, None, &mut made) }.expect("a picture");
    let laid = Laid { it: made.expect("a picture"), beside: buffer(&all, D3D12_RESOURCE_FLAG_NONE), rows, bytes: all.len() as u64 };
    if !written {
        // SAFETY: a list that runs to its end before anything goes.
        gpu.run(|l| unsafe {
            l.ResourceBarrier(&[transition(&laid.it, D3D12_RESOURCE_STATE_COMMON, D3D12_RESOURCE_STATE_COPY_DEST)]);
            laid.copied(l, &laid.beside, true);
            l.ResourceBarrier(&[transition(&laid.it, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE)]);
        });
    }
    laid
}

impl Laid {
    /// Records a copy of all of it: out of `buffer`, or into it.
    ///
    /// # Safety
    /// The list is open, both are in the states of a copy, and the buffer is as long as [`Self::beside`].
    unsafe fn copied(&self, l: &ID3D12GraphicsCommandList7, buffer: &ID3D12Resource, out_of: bool) {
        // SAFETY: the caller's.
        unsafe {
            if self.rows.is_empty() {
                let (to, from) = if out_of { (&self.it, buffer) } else { (buffer, &self.it) };
                l.CopyBufferRegion(to, 0, from, 0, self.bytes);
            }
            let location = |r: &ID3D12Resource, kind, what| D3D12_TEXTURE_COPY_LOCATION {
                // (A borrowed pointer nobody releases.)
                pResource: std::mem::transmute_copy(r),
                Type: kind,
                Anonymous: what,
            };
            for (level, &rows) in (0..).zip(&self.rows) {
                let picture = location(&self.it, D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX, D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: level });
                let rows = location(buffer, D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT, D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: rows });
                let (to, from) = if out_of { (&picture, &rows) } else { (&rows, &picture) };
                l.CopyTextureRegion(to, 0, 0, 0, from, None);
            }
        }
    }

    /// The words in a buffer it was copied into, as [`Shown::flat`] has them.
    fn words(&self, bytes: &[u8]) -> Vec<u32> {
        let Some(first) = self.rows.first() else { return read_words(bytes) };
        let (pitch, wide) = (first.Footprint.RowPitch as usize, first.Footprint.Width as usize * words_of(first.Footprint.Format) * 4);
        (0..first.Footprint.Height as usize).flat_map(|y| read_words(&bytes[y * pitch..y * pitch + wide])).collect()
    }
}

/// What is set at a parameter of the root signature.
enum Root {
    Words(Vec<u32>),
    Constants(u64),
    Bytes(u64),
    Table(u32),
}

/// A case on the card, bound as the game would bind it for the pack's program.
struct Ready<'a> {
    case: &'a Case,
    roots: Vec<(u32, Root)>,
    written: Vec<Laid>,
    /// Where each of those is copied to be read.
    said: Vec<ID3D12Resource>,
    /// What else has to live as long.
    _seen: Vec<Laid>,
    _more: Vec<ID3D12Resource>,
}

impl Ready<'_> {
    /// Records that everything written goes from one state to another.
    ///
    /// # Safety
    /// The list is open and they are in the first state.
    unsafe fn goes(&self, l: &ID3D12GraphicsCommandList7, from: D3D12_RESOURCE_STATES, to: D3D12_RESOURCE_STATES) {
        let all: Vec<_> = self.written.iter().map(|w| transition(&w.it, from, to)).collect();
        // SAFETY: the caller's.
        unsafe { l.ResourceBarrier(&all) };
    }

    /// Records that everything written is as at first, for a program to write to.
    ///
    /// # Safety
    /// The list is open and they are in state `from`.
    unsafe fn begins(&self, l: &ID3D12GraphicsCommandList7, from: D3D12_RESOURCE_STATES) {
        // SAFETY: the caller's.
        unsafe {
            self.goes(l, from, D3D12_RESOURCE_STATE_COPY_DEST);
            self.written.iter().for_each(|w| w.copied(l, &w.beside, true));
            self.goes(l, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
        }
    }
}

/// A device with the two heaps the programs know by number.
struct Bench {
    gpu: Gpu,
    views: ID3D12DescriptorHeap,
    samplers: ID3D12DescriptorHeap,
    step: u32,
}

impl Bench {
    fn new(gpu: Gpu) -> Bench {
        let heap = |kind, count| {
            let desc = D3D12_DESCRIPTOR_HEAP_DESC { Type: kind, NumDescriptors: count, Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE, NodeMask: 0 };
            // SAFETY: a plain creation.
            unsafe { gpu.device.CreateDescriptorHeap::<ID3D12DescriptorHeap>(&desc) }.expect("a heap")
        };
        let (views, samplers) = (heap(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV, SLOTS), heap(D3D12_DESCRIPTOR_HEAP_TYPE_SAMPLER, 1));
        // SAFETY: a plain question.
        let step = unsafe { gpu.device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV) };
        Bench { gpu, views, samplers, step }
    }

    fn place(&self, slot: u32) -> D3D12_CPU_DESCRIPTOR_HANDLE {
        // SAFETY: a plain question.
        let first = unsafe { self.views.GetCPUDescriptorHandleForHeapStart() };
        D3D12_CPU_DESCRIPTOR_HANDLE { ptr: first.ptr + (slot * self.step) as usize }
    }

    /// Shows `count` words of a buffer at a place of the heap; without one, nothing.
    fn shows_words(&self, slot: u32, of: Option<&ID3D12Resource>, count: u32, raw: bool, writes: bool) {
        let format = if raw { DXGI_FORMAT_R32_TYPELESS } else { DXGI_FORMAT_R32_UINT };
        // SAFETY: a place in the heap; the buffer has as many words.
        unsafe {
            if writes {
                let flags = if raw { D3D12_BUFFER_UAV_FLAG_RAW } else { D3D12_BUFFER_UAV_FLAG_NONE };
                let desc = D3D12_UNORDERED_ACCESS_VIEW_DESC {
                    Format: format,
                    ViewDimension: D3D12_UAV_DIMENSION_BUFFER,
                    Anonymous: D3D12_UNORDERED_ACCESS_VIEW_DESC_0 { Buffer: D3D12_BUFFER_UAV { NumElements: count, Flags: flags, ..Default::default() } },
                };
                self.gpu.device.CreateUnorderedAccessView(of, None, Some(&desc), self.place(slot));
            } else {
                let flags = if raw { D3D12_BUFFER_SRV_FLAG_RAW } else { D3D12_BUFFER_SRV_FLAG_NONE };
                let desc = D3D12_SHADER_RESOURCE_VIEW_DESC {
                    Format: format,
                    ViewDimension: D3D12_SRV_DIMENSION_BUFFER,
                    Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
                    Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 { Buffer: D3D12_BUFFER_SRV { NumElements: count, Flags: flags, ..Default::default() } },
                };
                self.gpu.device.CreateShaderResourceView(of, Some(&desc), self.place(slot));
            }
        }
    }

    fn shows(&self, slot: u32, shown: &Shown, laid: &Laid, writes: bool) {
        let words = (laid.bytes / 4) as u32;
        // SAFETY: a place in the heap, and what it is to show is alive.
        unsafe {
            match shown {
                Shown::Raw { .. } => self.shows_words(slot, Some(&laid.it), words, true, writes),
                Shown::List(_) => self.shows_words(slot, Some(&laid.it), words, false, writes),
                Shown::Constants(_) => {
                    let desc = D3D12_CONSTANT_BUFFER_VIEW_DESC { BufferLocation: laid.it.GetGPUVirtualAddress(), SizeInBytes: laid.bytes as u32 };
                    self.gpu.device.CreateConstantBufferView(Some(&desc), self.place(slot));
                }
                Shown::Picture { .. } if writes => self.gpu.device.CreateUnorderedAccessView(&laid.it, None, None, self.place(slot)),
                Shown::Picture { .. } => self.gpu.device.CreateShaderResourceView(&laid.it, None, self.place(slot)),
            }
        }
    }

    /// Lays `case` out and binds it as the recorder does for the binding data `b` of the pack's program, of which `plan` is: the short one gets what the
    /// game would give it in the other's place. `notes`: what a reader should know. An error: why it cannot be done.
    fn ready<'a>(&self, case: &'a Case, b: &Bindings, plan: &Plan, notes: &mut BTreeSet<String>) -> Result<Ready<'a>, String> {
        let stage = &plan.stages[0];
        if [stage.searched.len(), stage.samplers.len(), stage.structures.len(), stage.root_srvs.len(), stage.root_uavs.len()] != [0; 5] {
            return Err("la del paquete pide cosas que esta prueba no sabe darle".into());
        }
        let seen: Vec<Laid> = case.seen.iter().map(|(_, shown)| lay(&self.gpu, shown, false)).collect();
        let written: Vec<Laid> = case.written.iter().map(|w| lay(&self.gpu, &w.shown, true)).collect();
        let find = |at: At| case.seen.iter().position(|s| s.0 == at);
        let find_written = |at: At| case.written.iter().position(|w| w.at == at);
        let buffer = |words: &[u32]| {
            let b = committed(&self.gpu.device, D3D12_HEAP_TYPE_DEFAULT, words.len() as u64 * 4, D3D12_RESOURCE_FLAG_NONE);
            self.gpu.write_buffer(&b, 0, &bytes_of(words));
            b
        };
        // SAFETY (here and below): a plain question of a live buffer.
        let address = |r: &ID3D12Resource| unsafe { r.GetGPUVirtualAddress() };
        // (With something else there than in the game, neither "alike" nor "not" would say anything.)
        let lacks = |what: String| format!("la del paquete liga {what}, que esta prueba no sabe darle");
        let (mut roots, mut more) = (Vec::new(), Vec::new());

        // Two bits for every raw view that is bound: how many words before its bytes it begins.
        let mut shifts = 0u32;
        let mut begins = |early: u32, index: u8| shifts |= early.checked_shl(2 * u32::from(index)).unwrap_or(0);
        for r in &b.raw_srvs {
            begins(find(At::Bytes(r.register)).map_or(0, |i| case.seen[i].1.early()), r.register - FIRST_TAKEN_OUT);
        }
        for (register, view) in &b.srvs {
            begins(find(At::View(*register)).map_or(0, |i| case.seen[i].1.early()), view.shift_index);
        }
        for (register, view) in &b.uavs {
            begins(find_written(At::View(*register)).map_or(0, |i| case.written[i].shown.early()), view.shift_index);
        }
        if let Some(of) = &stage.words {
            let mut words = vec![0u32; of.count as usize];
            let titles = |from: Source| matches!(from, Source::Constant { .. } | Source::Table { .. });
            for &(at, from) in &of.from {
                words[at as usize] = match from {
                    _ if titles(from) => match case.words.iter().find(|w| w.0 == at) {
                        Some(word) => word.1,
                        // (It names a table, to a program that reads none by its number.)
                        None if matches!(from, Source::Table { .. }) && !b.system => 0,
                        None => return Err(lacks(format!("la palabra {at}"))),
                    },
                    Source::RawShifts => shifts,
                    // (The recorder says nought for the first group too.)
                    Source::Zero | Source::QuadMask | Source::FirstGroupX => 0,
                    _ => return Err(format!("la palabra {at} de la del paquete viene de un sitio que esta prueba no conoce")),
                };
            }
            for &(at, _) in case.words.iter().filter(|w| w.1 != 0 && !of.from.iter().any(|&(at, from)| at == w.0 && titles(from))) {
                notes.insert(format!("la corta lee la palabra {at}, que con el paquete va a cero"));
            }
            roots.push(match of.at {
                WordsAt::Constants { param } => (param, Root::Words(words)),
                WordsAt::View { param } => {
                    words.resize(PAGE, 0);
                    more.push(buffer(&words));
                    (param, Root::Constants(address(&more[more.len() - 1])))
                }
            });
        }
        let shown_at = |at: At, name: String| find(at).map(|i| address(&seen[i].it)).ok_or_else(|| lacks(name));
        let taken_out = b.cbvs.iter().zip(&stage.cbvs).map(|(c, t)| (c.register, t.param));
        for (register, param) in taken_out.chain(stage.root_cbvs.iter().map(|v| (v.slot, v.param))) {
            roots.push((param, Root::Constants(shown_at(At::Constants(register), format!("b{register}"))?)));
        }
        for t in &stage.raw_srvs {
            let register = t.shift_index + FIRST_TAKEN_OUT;
            roots.push((t.param, Root::Bytes(shown_at(At::Bytes(register), format!("t{register}"))?)));
        }

        // The tables, one behind the other where the recorder's ring is.
        let mut next = SYSTEM + 4;
        let (own, shared) = b.split_srvs();
        let reads = own.iter().chain(shared.first()).map(|v| v.0).zip(&stage.srvs).map(|(first, run)| (first, run, false));
        let writes = b.uavs.first().map(|v| v.0).into_iter().zip(&stage.uavs).map(|(first, run)| (first, run, true));
        for (first, run, writes) in reads.chain(writes) {
            (0..run.count).for_each(|n| self.shows_words(next + n, None, 1, true, writes));
            for &(n, _) in &run.views {
                let register = first + n as u8;
                let at = At::View(register);
                if let Some(i) = find(at).filter(|_| !writes) {
                    self.shows(next + n, &case.seen[i].1, &seen[i], false);
                } else if let Some(i) = find_written(at).filter(|_| writes) {
                    self.shows(next + n, &case.written[i].shown, &written[i], true);
                } else {
                    return Err(lacks(format!("{}{register}", if writes { 'u' } else { 't' })));
                }
            }
            roots.push((run.param, Root::Table(next)));
            next += run.count;
        }

        // What stands at places of the heap by number, and what t253 and t255 say of it: how many bytes early it begins, and the rows (none: constants).
        [NULL, SLOTS - 1].into_iter().for_each(|slot| self.shows_words(slot, None, 1, true, false));
        let (mut early, mut strides) = (vec![0; ARENA as usize + 1], vec![0; ARENA as usize + 1]);
        let read = case.seen.iter().zip(&seen).map(|((at, shown), laid)| (at, shown, laid, false));
        for (at, shown, laid, writes) in read.chain(case.written.iter().zip(&written).map(|(w, laid)| (&w.at, &w.shown, laid, true))) {
            let &At::Slot(slot) = at else { continue };
            self.shows(slot, shown, laid, writes);
            early[slot as usize] = shown.early() * 4;
            strides[slot as usize] = u32::from(!matches!(shown, Shown::Constants(_)));
        }
        if let Some(param) = plan.system {
            // (A program that takes the shift from the table's word gets it there.)
            let packed = b.words.iter().any(|w| matches!(w.1, Source::Table { packed: true, .. }));
            let mut tables = case.tables.clone();
            tables.resize(tables.len().max(4), 0);
            for word in tables.iter_mut().filter(|w| packed && **w <= ARENA) {
                *word |= early[*word as usize] / 4 << 28;
            }
            for (n, words) in [(0, &tables), (1, &early), (3, &strides)] {
                more.push(buffer(words));
                self.shows_words(SYSTEM + n, more.last(), words.len() as u32, true, false);
            }
            self.shows_words(SYSTEM + 2, None, 1, true, false);
            roots.push((param, Root::Table(SYSTEM)));
        }
        let said = written.iter().map(|w| committed(&self.gpu.device, D3D12_HEAP_TYPE_DEFAULT, w.bytes, D3D12_RESOURCE_FLAG_NONE)).collect();
        Ok(Ready { case, roots, written, said, _seen: seen, _more: more })
    }

    fn pipeline(&self, signature: &ID3D12RootSignature, code: &[u8]) -> Result<ID3D12PipelineState, String> {
        let mut desc = D3D12_COMPUTE_PIPELINE_STATE_DESC {
            pRootSignature: ManuallyDrop::new(Some(signature.clone())),
            CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
            ..Default::default()
        };
        // SAFETY: a plain creation; the description lives for the call, and its signature goes after it.
        unsafe {
            let made = self.gpu.device.CreateComputePipelineState::<ID3D12PipelineState>(&desc);
            ManuallyDrop::drop(&mut desc.pRootSignature);
            made.map_err(|e| format!("Direct3D no la hace: {e}"))
        }
    }

    /// Records everything a dispatch wants set.
    ///
    /// # Safety
    /// The list is open; `ready` is the last case that was laid out here and lives until it has run.
    unsafe fn sets(&self, l: &ID3D12GraphicsCommandList7, ready: &Ready, signature: &ID3D12RootSignature, pipeline: &ID3D12PipelineState) {
        // SAFETY: the caller's.
        unsafe {
            l.SetDescriptorHeaps(&[Some(self.views.clone()), Some(self.samplers.clone())]);
            l.SetComputeRootSignature(signature);
            l.SetPipelineState(pipeline);
            let first = self.views.GetGPUDescriptorHandleForHeapStart();
            for (param, root) in &ready.roots {
                match root {
                    Root::Words(words) => l.SetComputeRoot32BitConstants(*param, words.len() as u32, words.as_ptr().cast(), 0),
                    Root::Constants(at) => l.SetComputeRootConstantBufferView(*param, *at),
                    Root::Bytes(at) => l.SetComputeRootShaderResourceView(*param, *at),
                    Root::Table(slot) => l.SetComputeRootDescriptorTable(*param, D3D12_GPU_DESCRIPTOR_HANDLE { ptr: first.ptr + u64::from(slot * self.step) }),
                }
            }
        }
    }

    /// Runs a program once on `ready`: the words of everything it writes.
    fn run(&self, ready: &Ready, signature: &ID3D12RootSignature, pipeline: &ID3D12PipelineState) -> Vec<Vec<u32>> {
        // SAFETY: a list that runs to its end before anything goes.
        self.gpu.run(|l| unsafe {
            ready.begins(l, D3D12_RESOURCE_STATE_COMMON);
            self.sets(l, ready, signature, pipeline);
            l.Dispatch(ready.case.groups[0], ready.case.groups[1], 1);
            ready.goes(l, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE);
            ready.written.iter().zip(&ready.said).for_each(|(w, to)| w.copied(l, to, false));
            ready.goes(l, D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_COMMON);
        });
        ready.written.iter().zip(&ready.said).map(|(w, from)| w.words(&self.gpu.read_buffer(from, 0, w.bytes))).collect()
    }

    /// What each of two programs takes of the card's time on `ready`, in turn and many times: the middle and the least, in milliseconds.
    fn times(&self, ready: &Ready, signature: &ID3D12RootSignature, pipelines: [&ID3D12PipelineState; 2]) -> [[f64; 2]; 2] {
        const PAIRS: u32 = 32;
        const BYTES: u64 = PAIRS as u64 * 4 * 8;
        let mut queries: Option<ID3D12QueryHeap> = None;
        // SAFETY: plain creations and questions.
        let rate = unsafe {
            let desc = D3D12_QUERY_HEAP_DESC { Type: D3D12_QUERY_HEAP_TYPE_TIMESTAMP, Count: PAIRS * 4, NodeMask: 0 };
            self.gpu.device.CreateQueryHeap(&desc, &mut queries).expect("queries");
            self.gpu.queue.GetTimestampFrequency().expect("the clock's rate") as f64
        };
        let (queries, ticks) = (queries.expect("queries"), committed(&self.gpu.device, D3D12_HEAP_TYPE_DEFAULT, BYTES, D3D12_RESOURCE_FLAG_NONE));
        let mut all = [Vec::new(), Vec::new()];
        for round in 0..ROUNDS {
            // SAFETY: as in `run`.
            self.gpu.run(|l| unsafe {
                let mut state = D3D12_RESOURCE_STATE_COMMON;
                for turn in 0..PAIRS * 2 {
                    // (Who goes first changes with every pair: a b, b a, a b.)
                    let which = (turn + turn / 2) % 2;
                    let at = (turn / 2 * 2 + which) * 2;
                    ready.begins(l, state);
                    state = D3D12_RESOURCE_STATE_UNORDERED_ACCESS;
                    self.sets(l, ready, signature, pipelines[which as usize]);
                    l.EndQuery(&queries, D3D12_QUERY_TYPE_TIMESTAMP, at);
                    l.Dispatch(ready.case.groups[0], ready.case.groups[1], 1);
                    l.ResourceBarrier(&[D3D12_RESOURCE_BARRIER { Type: D3D12_RESOURCE_BARRIER_TYPE_UAV, ..Default::default() }]);
                    l.EndQuery(&queries, D3D12_QUERY_TYPE_TIMESTAMP, at + 1);
                }
                ready.goes(l, state, D3D12_RESOURCE_STATE_COMMON);
                l.ResolveQueryData(&queries, D3D12_QUERY_TYPE_TIMESTAMP, 0, PAIRS * 4, &ticks, 0);
            });
            // (The card gets up to its speed in the first lists.)
            if round < 4 {
                continue;
            }
            let ticks: Vec<u64> = self.gpu.read_buffer(&ticks, 0, BYTES).as_chunks::<8>().0.iter().map(|t| u64::from_le_bytes(*t)).collect();
            for (n, t) in ticks.chunks_exact(2).enumerate() {
                all[n % 2].push(t[1].saturating_sub(t[0]) as f64 / rate * 1e3);
            }
        }
        all.map(|mut times| {
            times.sort_by(f64::total_cmp);
            [times[times.len() / 2], times[0]]
        })
    }
}

/// Lists of [`Bench::times`], the first four of which do not count.
const ROUNDS: usize = 16;

/// Whether waves of a size that `code` asks for are to be had on a device.
fn waves(device: &ID3D12Device, code: &[u8]) -> Result<(), String> {
    let mut has = D3D12_FEATURE_DATA_D3D12_OPTIONS1::default();
    // SAFETY: a plain question; the answer has the size it is said to have.
    unsafe { device.CheckFeatureSupport(D3D12_FEATURE_D3D12_OPTIONS1, (&raw mut has).cast(), size_of_val(&has) as u32) }.map_err(|e| e.to_string())?;
    let asked = super::part(code, b"PSV0").and_then(|data| Some([super::word(data, 20)?, super::word(data, 24)?]));
    let has = [has.WaveLaneCountMin, has.WaveLaneCountMax];
    match asked {
        None => Err("no dice qué ondas pide".into()),
        Some([least, most]) if least > has[1] || most < has[0] => Err(format!("pide ondas de {least} y aquí son de {} a {}", has[0], has[1])),
        Some(_) => Ok(()),
    }
}

/// What came of all cases on a device.
#[derive(Default)]
struct Found {
    /// What was not the same, with its device and its case.
    apart: Vec<String>,
    /// [`Apart::much`], of any of it.
    much: bool,
}

/// Both programs (the pack's first) on every case of `small` and, if they are alike there, on `large`, which then says what they take too.
fn on(device: &str, gpu: Gpu, codes: [&[u8]; 2], b: &Bindings, small: &[Case], large: Option<&Case>) -> Result<Found, String> {
    let whose = ["la del paquete", "la corta"];
    for (code, whose) in codes.iter().zip(whose) {
        waves(&gpu.device, code).map_err(|why| format!("{whose} {why}"))?;
    }
    let made = rootsig::build(&[(Stage::Compute, b)], false)?;
    let bench = Bench::new(gpu);
    // SAFETY: a plain creation.
    let signature: ID3D12RootSignature = unsafe { bench.gpu.device.CreateRootSignature(0, &made.bytes) }.map_err(|e| e.to_string())?;
    let pipeline = |i: usize| bench.pipeline(&signature, codes[i]).map_err(|why| format!("{}: {why}", whose[i]));
    let [theirs, ours] = [pipeline(0)?, pipeline(1)?];

    let (mut found, mut notes, mut alive) = (Found::default(), BTreeSet::new(), BTreeMap::new());
    for case in small.iter().chain(large) {
        if found.much {
            break;
        }
        // (Before it runs: if the device goes, this is the last that was said.)
        println!("  en {device}, {}:", case.what);
        let ready = bench.ready(case, b, &made.plan, &mut notes)?;
        let said = [&theirs, &ours, &theirs].map(|p| bench.run(&ready, &signature, p));
        for (i, w) in case.written.iter().enumerate() {
            let between = apart(&w.same, &said[0][i], &said[1][i]);
            let itself = apart(&w.same, &said[0][i], &said[2][i]);
            let mut says = between.says(&w.same, &w.shown);
            if itself.many + itself.little != 0 {
                says += &format!("; la del paquete consigo misma: {}", itself.says(&w.same, &w.shown));
            }
            println!("    {}: {}{says}", w.name, if between.many == 0 { "" } else { "distinto en " });
            if between.many != 0 {
                found.apart.push(format!("{device}, {}, {}: {says}", case.what, w.name));
                found.much |= between.much();
            }
            // (What nobody wrote to, or wrote one thing to everywhere, says nothing of two programs.)
            let (before, after) = (w.shown.flat(), &said[0][i]);
            let speaks = before != *after && after.iter().any(|&word| word != after[0]);
            *alive.entry(w.name).or_insert(false) |= speaks;
        }
        if large.is_some_and(|l| std::ptr::eq(l, case)) && !found.much {
            let [theirs, ours] = bench.times(&ready, &signature, [&theirs, &ours]);
            println!(
                "    tiempo: la del paquete {:.4} ms y la corta {:.4} ms (medianas, alternándolas; las mejores, {:.4} y {:.4})",
                theirs[0], ours[0], theirs[1], ours[1]
            );
        }
    }
    notes.iter().for_each(|note| println!("  nota: {note}"));
    let mute: Vec<&str> = alive.iter().filter(|(_, speaks)| !**speaks).map(|(name, _)| *name).collect();
    if found.apart.is_empty() && !mute.is_empty() {
        return Err(format!("en {device} estas entradas no le sacan nada a: {}", mute.join(", ")));
    }
    Ok(found)
}

fn tried(hash: u64, small: &[Case], large: &Case) -> Result<Vec<String>, String> {
    let pack = Pack::open(&real()).map_err(|why| format!("no se abre el paquete de FRUKI_MOTOR_TEST_PACK: {why}"))?;
    let theirs = pack.program(hash, Stage::Compute)?;
    let ours = super::short("1", hash, Stage::Compute, &theirs.code).ok_or("la del paquete no liga todo lo que lee la corta: con él no entraría")?;
    if *theirs.code == *ours {
        return Err("el paquete ya da la corta: quita FRUKI_MOTOR_SHORT_PROGRAMS".into());
    }
    let codes = [&*theirs.code, ours];
    together(on("WARP", warp(), codes, &theirs.bindings, small, None), || {
        let card = Gpu::get().ok_or("este PC no tiene una tarjeta con Direct3D 12")?;
        on("la tarjeta", card, codes, &theirs.bindings, small, Some(large))
    })
}

/// What was not the same on WARP or on the `card`, which is not asked where that was much already. What WARP told apart stands, whatever the card says.
fn together(on_warp: Result<Found, String>, card: impl FnOnce() -> Result<Found, String>) -> Result<Vec<String>, String> {
    let mut apart = match on_warp {
        Err(why) => {
            println!("  en WARP no se pudo probar, porque {why}");
            Vec::new()
        }
        Ok(found) if found.much => {
            println!("  en la tarjeta no se prueba: en WARP ya son distintas");
            return Ok(found.apart);
        }
        Ok(found) => {
            println!("  en WARP: {}", if found.apart.is_empty() { "igual" } else { "distinto en algo" });
            found.apart
        }
    };
    match card() {
        Ok(found) => apart.extend(found.apart),
        Err(why) if apart.is_empty() => return Err(why),
        Err(why) => println!("  en la tarjeta no se pudo probar, porque {why}"),
    }
    Ok(apart)
}

/// Says of the program `hash` whether the short one does what the pack's does, and fails if not or if nobody could tell.
fn beside(hash: u64, small: &[Case], large: &Case) {
    println!("{hash:016x}");
    let found = tried(hash, small, large);
    let verdict = match &found {
        Ok(apart) if apart.is_empty() => "igual".to_owned(),
        Ok(apart) => format!("distinto en {}", apart.join("; ")),
        Err(why) => format!("no se pudo probar, porque {why}"),
    };
    println!("{hash:016x}: {verdict}");
    assert!(found.is_ok_and(|apart| apart.is_empty()), "{hash:016x}: {verdict}");
}

/// Numbers by lot, the same in every run.
struct Lot(u32);

impl Lot {
    fn word(&mut self) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0
    }

    fn below(&mut self, n: u32) -> u32 {
        ((u64::from(self.word()) * u64::from(n)) >> 32) as u32
    }

    fn between(&mut self, from: f32, to: f32) -> f32 {
        from + (to - from) * ((self.word() >> 8) as f32 / 16_777_216.0)
    }

    fn once_in(&mut self, n: u32) -> bool {
        self.below(n) == 0
    }

    fn three(&mut self, from: f32, to: f32) -> [f32; 3] {
        [0; 3].map(|_| self.between(from, to))
    }
}

/// The 16 bits of the number 2^`exponent` and as many 1024ths of it.
fn half(exponent: i32, parts: u32) -> u32 {
    ((exponent + 15) as u32) << 10 | parts
}

const NEAR: f32 = 0.1;
const FAR: f32 = 4000.0;
/// The two numbers the title has metres of a depth by, x / (y + 1 - depth): its own, where what is near is 1, and the other way round.
const TITLES: [f32; 2] = [-NEAR * FAR / (FAR - NEAR), -1.0 - NEAR / (FAR - NEAR)];
const OTHER_WAY: [f32; 2] = [NEAR * FAR / (FAR - NEAR), NEAR / (FAR - NEAR)];

/// The depth of something `metres` away; of the sky (nought metres) nought.
fn depth([x, y]: [f32; 2], metres: f32) -> f32 {
    if metres == 0.0 { 0.0 } else { y + 1.0 - x / metres }
}

/// How many metres away each texel is: leaning patches of eight by eight, and now and then the sky.
fn ground(lot: &mut Lot, size: [u32; 2], sky: u32) -> Vec<f32> {
    let across = size[0] / 8 + 1;
    let patches: Vec<[f32; 3]> = (0..across * (size[1] / 8 + 1))
        .map(|_| if lot.once_in(sky) { [0.0; 3] } else { [lot.between(4.0, 60.0), lot.between(-0.2, 0.2), lot.between(-0.2, 0.2)] })
        .collect();
    let metres = |i: u32| {
        let (x, y) = (i % size[0], i / size[0]);
        let [away, right, down] = patches[(y / 8 * across + x / 8) as usize];
        away + right * (x % 8) as f32 + down * (y % 8) as f32
    };
    (0..size[0] * size[1]).map(metres).collect()
}

/// A picture of light, in numbers of 16 bits: patches of four by four of one brightness, and now and then one of `odd`.
fn light(lot: &mut Lot, size: [u32; 2], odd: &[u32]) -> Shown {
    let across = size[0] / 4 + 1;
    let patches: Vec<i32> = (0..across * (size[1] / 4 + 1)).map(|_| lot.below(15) as i32 - 9).collect();
    let mut words = Vec::with_capacity((size[0] * size[1] * 2) as usize);
    for i in 0..size[0] * size[1] {
        let bright = patches[(i / size[0] / 4 * across + i % size[0] / 4) as usize];
        let mut one = || {
            if !odd.is_empty() && lot.once_in(16) { odd[lot.below(odd.len() as u32) as usize] } else { half(bright, lot.below(1024)) }
        };
        let [r, g, b, a] = [one(), one(), one(), one()];
        words.extend([r | g << 16, b | a << 16]);
    }
    picture(DXGI_FORMAT_R16G16B16A16_FLOAT, size, words)
}

/// Nought, the least and the greatest there are, and what is no number.
const ENDS: [u32; 4] = [0, 1, 0x7bff, 0x0400];
const NO_NUMBERS: [u32; 3] = [0x7c00, 0x7e00, 0xfc00];

/// 93cbd0fbe56c13e3: a picture at half its size, the bright parts counting less.
fn halved(what: &'static str, size: [u32; 2], from: [u32; 2], early: u32, exposure: f32, weight: f32, odd: &[u32]) -> Case {
    let mut lot = Lot(0x93cb_d0fb ^ size[0]);
    let k = [0.9, 1.0, 1.1, 0.5, 1.0 / size[0] as f32, 1.0 / size[1] as f32, 0.0, weight];
    Case {
        what,
        words: Vec::new(),
        seen: vec![
            (At::Constants(128), Shown::Constants(numbers(&k))),
            (At::Bytes(128), Shown::Raw { words: numbers(&[exposure, 7.0, 9.0, 11.0]), early }),
            (At::View(0), light(&mut lot, from, odd)),
        ],
        tables: Vec::new(),
        written: vec![written(At::View(0), "imagen", OF_A_HALF, blank(DXGI_FORMAT_R32G32B32A32_FLOAT, size, BLANK))],
        groups: size.map(|s| s.div_ceil(14)),
    }
}

#[test]
#[ignore = "needs the pack (a player's own)"]
fn the_short_93cbd0fbe56c13e3_does_what_the_packs_does() {
    let small = [
        halved("escena", [112, 70], [224, 140], 0, 1.0, 0.5, &[]),
        halved("tamaños impares, desplazado una palabra", [61, 37], [123, 75], 1, 0.35, 1.0, &[]),
        halved("exposición cero", [28, 28], [56, 56], 2, 0.0, 1.0, &[]),
        halved("sin peso, muy expuesta", [30, 30], [60, 60], 3, 64.0, 0.0, &[]),
        halved("negros y máximos", [56, 42], [112, 84], 0, 1.0, 1.0, &ENDS),
        halved("infinitos y no números", [56, 42], [112, 84], 0, 1.0, 1.0, &NO_NUMBERS),
    ];
    beside(0x93cb_d0fb_e56c_13e3, &small, &halved("de 1920 por 1080 a la mitad", [960, 540], [1920, 1080], 0, 1.0, 0.5, &[]));
}

/// 84cab312955c0693: the same with a gradient down the picture and one across, each of three colours and a ramp's light.
fn graded(what: &'static str, size: [u32; 2], early: u32, exposure: f32, least: f32, plain: bool, odd: &[u32]) -> Case {
    let mut lot = Lot(0x84ca_b312 ^ size[0]);
    let mut k: Vec<f32> = (0..48).map(|_| lot.between(0.2, 1.5)).collect();
    k[4..8].copy_from_slice(&[1.0 / size[0] as f32, 1.0 / size[1] as f32, 0.0, 0.5]);
    // Of each gradient: how much of the ramp's light its colours take, where it begins and ends, how steeply, and where its middle is.
    let mut set = |both: [usize; 2], from: f32, to: f32| {
        for at in both {
            k[at] = if plain { 0.0 } else { lot.between(from, to) };
        }
    };
    for at in [[22, 39], [23, 40], [24, 41]] {
        set(at, -1.5, 0.5);
    }
    set([21, 38], 1.0, 4.0);
    set([15, 32], 0.0, 1.0);
    set([20, 37], 1.0, 4.0);
    set([11, 28], -0.3, 0.3);
    set([19, 36], -0.3, 0.3);
    set([42, 43], 0.0, 1.0);
    k[44] = least;
    let ramp: Vec<f32> = (0..32).map(|_| lot.between(0.0, 1.0)).collect();
    Case {
        what,
        words: Vec::new(),
        seen: vec![
            (At::Constants(128), Shown::Constants(numbers(&k))),
            (At::Bytes(128), Shown::Raw { words: numbers(&[exposure, 7.0, 9.0, 11.0]), early }),
            (At::View(0), picture(DXGI_FORMAT_R32G32B32A32_FLOAT, [8, 1], numbers(&ramp))),
            (At::View(1), light(&mut lot, size.map(|s| s * 2), odd)),
        ],
        tables: Vec::new(),
        written: vec![written(At::View(0), "imagen", OF_A_HALF, blank(DXGI_FORMAT_R32G32B32A32_FLOAT, size, BLANK))],
        groups: size.map(|s| s.div_ceil(14)),
    }
}

#[test]
#[ignore = "needs the pack (a player's own)"]
fn the_short_84cab312955c0693_does_what_the_packs_does() {
    let small = [
        graded("escena", [112, 70], 0, 1.0, 0.0, false, &[]),
        graded("tamaños impares, desplazado una palabra", [61, 37], 1, 0.35, 0.1, false, &[]),
        graded("degradado sin forma", [28, 42], 2, 1.0, 0.0, true, &[]),
        graded("colores bajo el mínimo", [58, 30], 3, 4.0, 0.9, false, &[]),
        graded("negros y máximos", [56, 42], 0, 1.0, 0.0, false, &ENDS),
        graded("infinitos y no números", [57, 42], 0, 1.0, 0.0, false, &NO_NUMBERS),
    ];
    beside(0x84ca_b312_955c_0693, &small, &graded("de 1920 por 1080 a la mitad", [960, 540], 0, 1.0, 0.0, false, &[]));
}

/// 488b12f581b37bfc: which material is around each pixel, and whether the last frame's was another or farther away. `swift`: pixels things move by.
fn outlived(what: &'static str, view: [u32; 2], held: [u32; 2], early: u32, by: [f32; 2], swift: f32, sky: u32) -> Case {
    let mut lot = Lot(0x488b_12f5 ^ view[0] ^ early);
    let metres = ground(&mut lot, held, sky);
    // What was there before: the same, a little nearer or farther (the limit is half a metre), or something else.
    let mut then = |m: f32| (m + [0.0, lot.between(-1.0, 1.0), lot.between(-9.0, 9.0)][lot.below(3) as usize]).max(0.2);
    let before: Vec<f32> = metres.iter().map(|&m| if m == 0.0 { m } else { then(m) }).collect();
    let across = held[0] / 8 + 1;
    let patches: Vec<(u32, [f32; 2])> = (0..across * (held[1] / 8 + 1))
        .map(|_| {
            let moves = [lot.between(-swift, swift), lot.between(-swift, swift)];
            (lot.below(8), [[0.0; 2], [0.005, -0.009], moves.map(f32::round), moves, moves][lot.below(5) as usize])
        })
        .collect();
    let (mut kinds, mut masks, mut moves) = (Vec::new(), Vec::new(), Vec::new());
    for i in 0..held[0] * held[1] {
        let (kind, by) = patches[(i / held[0] / 8 * across + i % held[0] / 8) as usize];
        let kind = if lot.once_in(8) { lot.below(8) } else { kind };
        kinds.extend([lot.word(), lot.word() & !7 | kind]);
        masks.push(if lot.once_in(4) { lot.below(16) } else { 1 << lot.below(4) });
        moves.extend(numbers(&by));
    }
    let depths = |of: &[f32]| picture(DXGI_FORMAT_R32_FLOAT, held, of.iter().map(|&m| depth(by, m).to_bits()).collect());
    let [w, h] = view.map(|s| s as f32);
    Case {
        what,
        words: Vec::new(),
        seen: vec![
            (At::Constants(128), Shown::Constants(numbers(&[w, h, 1.0 / w, 1.0 / h, 0.3, 0.5, 0.7, 0.9]))),
            (At::Bytes(128), Shown::Raw { words: numbers(&[5.0, 6.0, by[0], by[1]]), early }),
            (At::View(0), depths(&metres)),
            (At::View(1), picture(DXGI_FORMAT_R32G32_UINT, held, kinds)),
            (At::View(2), picture(DXGI_FORMAT_R32_UINT, held, masks)),
            (At::View(3), depths(&before)),
            (At::View(4), picture(DXGI_FORMAT_R32G32_FLOAT, held, moves)),
        ],
        tables: Vec::new(),
        written: vec![
            written(At::View(0), "máscara", Same::Bits, blank(DXGI_FORMAT_R32_UINT, held, BLANK)),
            written(At::View(1), "rechazo", OF_A_HALF, blank(DXGI_FORMAT_R32_FLOAT, held, BLANK)),
        ],
        groups: view.map(|s| s.div_ceil(8)),
    }
}

#[test]
#[ignore = "needs the pack (a player's own)"]
fn the_short_488b12f581b37bfc_does_what_the_packs_does() {
    let small = [
        outlived("casi quieto", [128, 72], [128, 72], 0, TITLES, 0.5, 20),
        outlived("en movimiento, tamaños impares, desplazado", [61, 43], [61, 43], 1, TITLES, 3.0, 20),
        outlived("vista menor que la imagen", [90, 50], [128, 72], 2, TITLES, 3.0, 20),
        outlived("giro que saca todo de la pantalla", [64, 48], [64, 48], 3, TITLES, 200.0, 20),
        outlived("casi todo cielo", [64, 48], [64, 48], 0, TITLES, 3.0, 2),
        outlived("profundidad al revés", [64, 48], [64, 48], 0, OTHER_WAY, 3.0, 20),
    ];
    beside(0x488b_12f5_81b3_7bfc, &small, &outlived("1920 por 1080", [1920, 1080], [1920, 1080], 0, TITLES, 3.0, 20));
}

/// Where the camera of the two programs that choose pieces stands: its tile of 32 metres, its place in it, and where it looks.
const TILE: [i32; 2] = [5, -3];
const STANDS: [f32; 3] = [11.5, 7.25, 1.8];
const TURN: f32 = 0.7;
const SCREEN: [u32; 2] = [640, 360];
const SUN: [f32; 3] = [0.31, -0.5, 0.808];

/// Its view, its lens and both together, by rows: a place is a row before them.
fn camera() -> [[[f32; 4]; 4]; 3] {
    let (s, c) = TURN.sin_cos();
    let view = [[s, 0.0, c, 0.0], [-c, 0.0, s, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0]];
    let lens = [[0.97, 0.0, 0.0, 0.0], [0.0, 1.73, 0.0, 0.0], [0.0, 0.0, -NEAR / (FAR - NEAR), 1.0], [0.0, 0.0, NEAR * FAR / (FAR - NEAR), 0.0]];
    let both = view.map(|row| std::array::from_fn(|j| (0..4).map(|k| row[k] * lens[k][j]).sum()));
    [view, lens, both]
}

fn tile_word([x, y]: [i32; 2]) -> u32 {
    x as u32 & 0xffff | (y as u32) << 16
}

/// A place before the camera, seen from it: metres east, north and up.
fn before_it(lot: &mut Lot, near: bool) -> [f32; 3] {
    let (away, way) = (if near { lot.between(0.3, 6.0) } else { lot.between(3.0, 250.0) }, TURN + lot.between(-1.0, 1.0));
    [away * way.cos(), away * way.sin(), lot.between(-2.0, 3.0)]
}

/// An object's three rows: where its axes go, a unit as long as `scale`, and its place behind them.
fn placed(lot: &mut Lot, scale: f32, at: [f32; 3]) -> [u32; 12] {
    let ((s, c), (t, d)) = (lot.between(0.0, std::f32::consts::TAU).sin_cos(), lot.between(-1.5, 1.5).sin_cos());
    let axes = [[c * d, s * d, t], [-s, c, 0.0], [-c * t, -s * t, d]];
    std::array::from_fn(|i| if i % 4 == 3 { at[i / 4].to_bits() } else { (axes[i / 4][i % 4] * scale).to_bits() })
}

/// A mesh: `head`, its number of pieces in the first word, and of each piece how large it is, where, and the cone it faces (now and then none).
fn mesh(lot: &mut Lot, head: [u32; 3], pieces: u32, wild: bool) -> Vec<u32> {
    let mut words = vec![pieces | head[0], head[1], head[2]];
    for _ in 0..pieces {
        let reach = if wild && lot.once_in(10) { 0 } else { half(lot.below(3) as i32 + 2, lot.below(1024)) };
        let mut cell = || if wild && lot.once_in(8) { lot.below(2) * 4095 } else { lot.below(4096) };
        let [x, y, z] = [cell(), cell(), cell()];
        let doubled = if wild { lot.below(5) } else { 0 };
        let faces = if lot.once_in(8) { 0 } else { lot.below(64) | lot.below(64) << 6 | lot.below(64) << 12 };
        words.extend([reach << 16 | lot.below(65536), lot.word(), x | y << 12 | doubled << 28, z | faces << 14]);
    }
    words
}
const PIECES: [u32; 6] = [1, 63, 64, 130, 200, 317];

/// The farthest there is in every square of the screen, half as fine at each level: boxes before the sky.
fn farthest(lot: &mut Lot) -> Shown {
    let size: [u32; 2] = SCREEN.map(|s| 1 << (s / 2).ilog2());
    let [w, h] = size;
    let mut finest = vec![0f32; (w * h) as usize];
    for _ in 0..60 {
        let (from, wide, high) = ([lot.below(w), lot.below(h)], 8 + lot.below(64), 8 + lot.below(48));
        let there = depth(TITLES, lot.between(5.0, 150.0));
        for y in from[1]..(from[1] + high).min(h) {
            for x in from[0]..(from[0] + wide).min(w) {
                finest[(y * w + x) as usize] = there;
            }
        }
    }
    let mut levels = vec![finest];
    for level in 1..=w.max(h).ilog2() {
        let ([above, tall], [wide, high]) = (size.map(|s| (s >> (level - 1)).max(1)), size.map(|s| (s >> level).max(1)));
        let finer = &levels[levels.len() - 1];
        let four = |i: u32| {
            let (x, y) = (i % wide * 2, i / wide * 2);
            let one = |(r, d): (u32, u32)| finer[((y + d).min(tall - 1) * above + (x + r).min(above - 1)) as usize];
            [(0, 0), (1, 0), (0, 1), (1, 1)].map(one).into_iter().fold(1.0, f32::min)
        };
        let coarser = (0..wide * high).map(four).collect();
        levels.push(coarser);
    }
    Shown::Picture { format: DXGI_FORMAT_R32_FLOAT, size, levels: levels.iter().map(|l| numbers(l)).collect() }
}

/// 4fb416369fc50b6e: `count` groups of 64 pieces, each with its own tests, into six lists by number; of the last one only how many there are.
/// `early`: groups, counters, the screen's words, objects, meshes. `fixed`: objects and meshes are constants.
fn chosen(what: &'static str, count: u32, early: [u32; 5], fixed: bool, to_sun: bool, near: bool) -> Case {
    const LISTS: [u32; 6] = [0, 1, 2, 5, 700, 1029];
    let mut lot = Lot(0x4fb4_1636 ^ count ^ early[0]);
    let block = |words: Vec<u32>, early: u32| if fixed { Shown::Constants(words) } else { Shown::Raw { words, early } };
    let mut seen: Vec<(At, Shown)> =
        (1000..).zip(PIECES).map(|(slot, pieces)| (At::Slot(slot), block(mesh(&mut lot, [0; 3], pieces, near), early[4]))).collect();
    // Half of the objects three rows apart, the other half four.
    let mut things = Vec::new();
    for n in 0..128 {
        let ([x, y, z], scale) = (before_it(&mut lot, near), lot.between(0.015, 0.06));
        let at = [32.0 * TILE[0] as f32 + STANDS[0] + x, 32.0 * TILE[1] as f32 + STANDS[1] + y, STANDS[2] + z];
        things.extend(placed(&mut lot, scale, at));
        things.extend([lot.word(); 4].iter().filter(|_| n >= 64));
    }
    let first = early[0];
    let mut held = [0u32; 6];
    let mut batches = Vec::new();
    for n in 0..count + first {
        let (m, list, object) = (lot.below(6), lot.below(6) as usize, lot.below(128));
        let from = lot.below(PIECES[m as usize].div_ceil(64)) * 64;
        let (apart, place) = if object < 64 { (0, object * 3) } else { (1, object - 16) };
        held[list] += 64;
        batches.extend([(1000 + m) | lot.below(16) << 21, 2000 | apart << 21 | (LISTS[list] & 1023) << 22, place | LISTS[list] >> 10 << 24, from | n << 16]);
    }
    let mut end = 0;
    let begin = held.map(|n| {
        end += n / 16;
        end - n / 16
    });
    let mut starts = vec![0; 1030];
    LISTS.iter().zip(begin).for_each(|(&list, at)| starts[list as usize] = at);
    starts[LISTS[5] as usize] = u32::MAX;
    let mut sight = vec![0f32; 104];
    let [view, lens, both] = camera();
    for (at, rows) in [(0, view), (16, lens), (88, both)] {
        sight[at..at + 16].copy_from_slice(rows.as_flattened());
    }
    sight[40..43].copy_from_slice(&SUN);
    sight[52..55].copy_from_slice(&STANDS);
    sight[55] = f32::from_bits(tile_word(TILE));
    let mut screen = vec![0f32; 20];
    screen[17..19].copy_from_slice(&SCREEN.map(|s| s as f32));
    seen.extend([
        (At::Slot(2000), block(things, early[3])),
        (At::Constants(128), Shown::Constants(numbers(&sight))),
        (At::Bytes(128), Shown::Raw { words: numbers(&screen), early: early[2] }),
        (At::View(0), Shown::Raw { words: batches, early: early[0] }),
        (At::View(1), farthest(&mut lot)),
        (At::View(2), Shown::List(starts)),
    ]);
    Case {
        what,
        words: vec![(5, first), (6, 16 | u32::from(to_sun) << 26)],
        seen,
        tables: Vec::new(),
        written: vec![
            written(At::View(0), "contadores", Same::Bits, Shown::Raw { words: vec![0; 1030 * 4], early: early[1] }),
            written(At::View(1), "listas", Same::Lists(begin.map(|at| at as usize * 16).to_vec()), Shown::List(vec![UNLISTED; end.max(1) as usize * 16])),
        ],
        groups: [count, 1],
    }
}

#[test]
#[ignore = "needs the pack (a player's own)"]
fn the_short_4fb416369fc50b6e_does_what_the_packs_does() {
    let small = [
        chosen("todas las pruebas", 200, [0; 5], false, false, false),
        chosen("todo desplazado", 200, [3, 2, 1, 1, 3], false, false, false),
        chosen("objetos y mallas en constantes", 200, [0; 5], true, false, false),
        chosen("conos hacia el sol", 200, [0, 1, 2, 2, 1], false, true, false),
        chosen("muy cerca, tamaños y celdas límite", 200, [0; 5], false, false, true),
    ];
    beside(0x4fb4_1636_9fc5_0b6e, &small, &chosen("4000 grupos", 4000, [0; 5], false, false, false));
}

/// Puts `words` behind `all`, on a multiple of 16 bytes: the byte they begin at.
fn added(all: &mut Vec<u32>, words: &[u32]) -> u32 {
    all.resize(all.len().next_multiple_of(4), 0);
    let at = all.len() as u32 * 4;
    all.extend(words);
    at
}

/// 3b471c122be79b3e: `count` groups of 64 pieces of objects placed in each of the ways the title has, into five lists by number.
/// `early`: the camera's words, the screen's, counters, and the scene and its meshes. `fixed`: the scene is constants.
fn drawn(what: &'static str, count: u32, early: [u32; 4], fixed: bool, near: bool) -> Case {
    const LISTS: [u32; 5] = [0, 1, 2, 9, 1023];
    let mut lot = Lot(0x3b47_1c12 ^ count ^ early[0]);
    let mut seen = Vec::new();
    for (slot, pieces) in (1000..).zip(PIECES) {
        // Every other mesh is of one material, the others have a list of them behind their pieces: one of 32 for each piece, or none.
        let head = if slot % 2 == 0 { [1 << 29 | (slot - 995) << 17, 0, 0] } else { [0, 1, 2] };
        let mut words = mesh(&mut lot, head, pieces, near);
        words.extend([lot.word(), lot.word()]);
        let mut material = || if lot.once_in(5) { 0xffff } else { lot.below(32) };
        words.extend((0..pieces.div_ceil(2)).map(|_| material() | material() << 16));
        seen.push((At::Slot(slot), Shown::Raw { words, early: early[3] }));
    }

    let (mut from_it, mut in_world, mut in_tiles, mut between_rows) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for _ in 0..64 {
        let mut one = |tiled: Option<bool>| {
            let ([x, y, z], scale) = (before_it(&mut lot, near), lot.between(0.015, 0.06));
            let in_tile = [STANDS[0] + x, STANDS[1] + y];
            let there: [i32; 2] = in_tile.map(|a| (a / 32.0).floor() as i32);
            let at = match tiled {
                None => [x, y, z],
                Some(false) => [32.0 * TILE[0] as f32 + in_tile[0], 32.0 * TILE[1] as f32 + in_tile[1], STANDS[2] + z],
                Some(true) => [in_tile[0] - 32.0 * there[0] as f32, in_tile[1] - 32.0 * there[1] as f32, STANDS[2] + z],
            };
            (placed(&mut lot, scale, at), tile_word([TILE[0] + there[0], TILE[1] + there[1]]))
        };
        from_it.extend(one(None).0);
        in_world.extend(one(Some(false)).0);
        between_rows.extend(one(Some(false)).0.into_iter().chain([BLANK]));
        // (112 bytes apart, the tile at byte 100.)
        let (rows, tile) = one(Some(true));
        in_tiles.extend(rows.into_iter().chain([BLANK; 13]).chain([tile, BLANK, BLANK]));
    }
    let instances: Vec<u32> = (0..64).map(|_| lot.below(64) | lot.word() << 16).collect();
    let mut locals = Vec::new();
    for _ in 0..40 {
        let (scale, at) = (lot.between(0.7, 1.3), lot.three(-16.0, 16.0));
        locals.extend(placed(&mut lot, scale, at));
    }
    // Which materials of a mesh have a place of their own: 16 bits a word, and above them how many there are before.
    let mut before = 0;
    let mut own = Vec::new();
    for n in 0..256 {
        let bits = if n == 3 || n == 4 { lot.below(65536) } else { 0 };
        own.push(bits | before << 16);
        before += bits.count_ones();
    }

    let mut scene = vec![BLANK; 4];
    let [from_it, in_world, in_tiles, between_rows, instances, locals, own] =
        [from_it, in_world, in_tiles, between_rows, instances, locals, own].map(|words| added(&mut scene, &words));
    let lists: Vec<usize> = (0..count).map(|_| lot.below(5) as usize).collect();
    let mut end = 0;
    let begin: [u32; 5] = std::array::from_fn(|list| {
        end += lists.iter().filter(|&&l| l == list).count() as u32 * 64;
        end - lists.iter().filter(|&&l| l == list).count() as u32 * 64
    });
    let mut records = Vec::new();
    for (n, &list) in (0..).zip(&lists) {
        let (m, way, row) = (lot.below(6), lot.below(if fixed { 4 } else { 6 }), n % 64);
        let first = lot.below(PIECES[m as usize].div_ceil(64)) * 64;
        // Where the object's rows are and how far apart, by whom they are counted, and what else its materials want.
        let (rows, by, name, more) = match way {
            0 => (row, lot.word(), n, lot.word()),
            1 => (in_world / 16 | 12 << 24 | 1 << 30, instances / 16 | 1 << 24 | 1 << 30, row, lot.word()),
            2 => (in_tiles / 16 | 28 << 24 | 3 << 30, 0, row, lot.word()),
            3 => (between_rows / 16 | 13 << 24 | 1 << 30, 0, row, lot.word()),
            4 => (row, locals / 16 | 48 << 24, n, own / 16),
            _ => (in_world / 16 | 12 << 24 | 1 << 30, locals / 16, row, 0),
        };
        let list = begin[list] | LISTS[list] << 20 | u32::from(way > 3) << 31;
        records.extend([(1000 + m) | lot.below(16) << 24, rows, by, first | name << 16, list, more]);
    }
    let records = added(&mut scene, &records);

    let mut sight = vec![records, from_it, BLANK];
    camera().iter().for_each(|rows| sight.extend(numbers(rows.as_flattened())));
    sight.extend(numbers(&STANDS));
    sight.push(tile_word(TILE));
    sight.extend(numbers(&SUN));
    sight.extend(numbers(&[0.05, -0.02, 0.01]));
    let mut screen = vec![0f32; 20];
    screen[17..19].copy_from_slice(&SCREEN.map(|s| s as f32));
    seen.extend([
        (At::Slot(3000), if fixed { Shown::Constants(scene) } else { Shown::Raw { words: scene, early: early[3] } }),
        (At::Bytes(128), Shown::Raw { words: sight, early: early[0] }),
        (At::Bytes(129), Shown::Raw { words: numbers(&screen), early: early[1] }),
        (At::View(0), farthest(&mut lot)),
    ]);
    Case {
        what,
        words: vec![(5, 8), (6, 3000)],
        seen,
        tables: Vec::new(),
        written: vec![
            written(At::View(0), "contadores", Same::Bits, Shown::Raw { words: vec![0; 2048], early: early[2] }),
            written(At::View(1), "listas", Same::Lists(begin.map(|at| at as usize).to_vec()), Shown::List(vec![UNLISTED; end as usize])),
        ],
        groups: [count, 1],
    }
}

#[test]
#[ignore = "needs the pack (a player's own)"]
fn the_short_3b471c122be79b3e_does_what_the_packs_does() {
    let small = [
        drawn("objetos de todas las formas", 300, [0; 4], false, false),
        drawn("todo desplazado", 300, [1, 2, 3, 1], false, false),
        drawn("desplazado de otra forma", 300, [3, 1, 1, 2], false, false),
        drawn("escena en constantes", 300, [0; 4], true, false),
        drawn("muy cerca, tamaños y celdas límite", 300, [0; 4], false, true),
    ];
    beside(0x3b47_1c12_2be7_9b3e, &small, &drawn("4000 grupos", 4000, [0; 4], false, false));
}

/// What a case of [`cones`] has that the usual one has not.
#[derive(Clone, Copy, Default)]
struct Cones {
    early: u32,
    /// The first frame: nothing before it to go by.
    first: bool,
    sky: u32,
    /// Tiles that are left out, and depths with a sign.
    marked: bool,
    /// Both limits of trust in the last frame are one.
    sharp: bool,
    /// The depths are twice as fine as what is written.
    fine: u32,
}

/// 117143a278e9a631: how open the sky is over each pixel, from the depths around it, and how far the last frame's can be trusted.
fn cones(what: &'static str, size: [u32; 2], of: Cones) -> Case {
    let mut lot = Lot(0x1171_43a2 ^ size[0] ^ of.early);
    let held = size.map(|s| s * of.fine);
    let metres = ground(&mut lot, held, of.sky);
    let texels = (held[0] * held[1]) as usize;
    let depths = |lot: &mut Lot, signed: bool| {
        let one = |&m: &f32| if signed && lot.once_in(3) { (-depth(TITLES, m)).to_bits() } else { depth(TITLES, m).to_bits() };
        picture(DXGI_FORMAT_R32_FLOAT, held, metres.iter().map(one).collect())
    };
    let [w, h] = size.map(|s| s as f32);
    let mut ao = vec![0u32; 68];
    ao[4..8].copy_from_slice(&numbers(&[w, h, 1.0 / w, 1.0 / h]));
    (ao[8], ao[10]) = (u32::from(!of.first), 13);
    ao[46..48].copy_from_slice(&numbers(if of.sharp { &[0.2, 0.2] } else { &[0.5, 0.1] }));
    ao[49..53].copy_from_slice(&numbers(&[40.0, 1.0, 0.5, 64.0]));
    (ao[63], ao[64 + 3]) = (0.4f32.to_bits(), 0.02f32.to_bits());
    let ([view, lens, _], mut eye) = (camera(), vec![0f32; 44]);
    eye[..16].copy_from_slice(view.as_flattened());
    (eye[16], eye[21]) = (lens[0][0], lens[1][1]);
    eye[32..44].copy_from_slice(view[..3].as_flattened());
    let mut tiles = vec![0u32; 632];
    tiles[630..632].fill(u32::from(of.marked));
    let mut sizes = vec![0f32; 24];
    (sizes[2], sizes[3], sizes[14]) = (TITLES[0], TITLES[1], 50.0);
    sizes[17..21].copy_from_slice(&[held[0] as f32, held[1] as f32, 1.0 / w, 1.0 / h]);

    // The last frame's metres: about the same, or something else; and things that moved.
    let mut then = |m: f32| m * [1.0, lot.between(0.98, 1.02), lot.between(0.5, 2.0)][lot.below(3) as usize] * [1.0, -1.0][lot.below(2) as usize];
    let last = metres.iter().map(|&m| then(m).to_bits()).collect();
    let across = held[0] / 8 + 1;
    let patches: Vec<([u32; 2], [f32; 2])> = (0..across * (held[1] / 8 + 1))
        .map(|_| ([lot.below(4000), lot.below(4000)], if lot.once_in(3) { [0.0; 2] } else { [lot.between(-3.0, 3.0), lot.between(-3.0, 3.0)] }))
        .collect();
    let (mut moves, mut normals) = (Vec::new(), Vec::new());
    for i in 0..held[0] * held[1] {
        let ([x, y], by) = patches[(i / held[0] / 8 * across + i % held[0] / 8) as usize];
        moves.extend(numbers(&by));
        normals.push((x + lot.below(96)) | (y + lot.below(96)) << 12 | lot.below(256) << 24);
    }
    Case {
        what,
        words: Vec::new(),
        seen: vec![
            (At::Constants(128), Shown::Constants(ao)),
            (At::Constants(129), Shown::Constants(numbers(&eye))),
            (At::Constants(130), Shown::Constants(tiles)),
            (At::Bytes(128), Shown::Raw { words: numbers(&sizes), early: of.early }),
            (At::View(0), depths(&mut lot, false)),
            (At::View(1), depths(&mut lot, of.marked)),
            (At::View(2), Shown::List((0..128 * 128 * 8).map(|_| lot.word()).collect())),
            (At::View(3), {
                let size = held.map(|s| s.div_ceil(16));
                picture(DXGI_FORMAT_R32_UINT, size, (0..size[0] * size[1]).map(|_| lot.below(3) / 2).collect())
            }),
            (At::View(4), picture(DXGI_FORMAT_R32G32_FLOAT, held, moves)),
            (At::View(5), picture(DXGI_FORMAT_R32_FLOAT, held, last)),
            (At::View(6), picture(DXGI_FORMAT_R8G8B8A8_UNORM, held, normals)),
            (At::View(7), picture(DXGI_FORMAT_R32_UINT, held, (0..texels).map(|_| lot.below(256)).collect())),
        ],
        tables: Vec::new(),
        written: vec![
            written(At::View(0), "conos", OF_A_HALF, blank(DXGI_FORMAT_R32G32B32A32_FLOAT, size, BLANK)),
            written(At::View(1), "confianza y metros", OF_A_HALF, blank(DXGI_FORMAT_R32G32_FLOAT, size.map(|s| s.div_ceil(8)), BLANK)),
        ],
        groups: [size[0].div_ceil(16), size[1].div_ceil(8)],
    }
}

#[test]
#[ignore = "needs the pack (a player's own)"]
fn the_short_117143a278e9a631_does_what_the_packs_does() {
    let usual = Cones { sky: 20, fine: 1, ..Default::default() };
    let small = [
        cones("escena", [128, 64], usual),
        cones("primer fotograma, desplazado", [128, 64], Cones { early: 1, first: true, ..usual }),
        cones("tamaños que no llenan los grupos", [109, 51], Cones { early: 2, ..usual }),
        cones("mucho cielo, zonas quitadas y signos", [128, 64], Cones { early: 3, sky: 3, marked: true, ..usual }),
        cones("límites de confianza iguales", [64, 64], Cones { sharp: true, ..usual }),
        cones("profundidad el doble de fina", [96, 64], Cones { fine: 2, ..usual }),
    ];
    beside(0x1171_43a2_78e9_a631, &small, &cones("1920 por 1080", [1920, 1080], usual));
}

/// 2f03a2df10503cef: the depths of a frame at each size, what is in every tile of 16, and which voxels light has to be found for.
/// `early`: the scene, the displacement's words, the camera. `odd`: depths with a sign, and numbers at their limits.
fn sorted_out(what: &'static str, size: [u32; 2], early: [u32; 3], sky: u32, wet: bool, odd: bool) -> Case {
    // The words of t252 at which both tables begin, and a slot for each entry of theirs that is read.
    const TABLES: [usize; 2] = [64, 256];
    const LEVELS: usize = 4;
    let mut lot = Lot(0x2f03_a2df ^ size[0] ^ early[0]);
    let metres = ground(&mut lot, size, sky);
    let across = size[0] / 8 + 1;
    let patches: Vec<[u32; 3]> = (0..across * (size[1] / 8 + 1)).map(|_| [lot.below(8), lot.below(7), lot.word()]).collect();
    let (mut depths, mut flags, mut materials, mut surface) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for (i, &m) in (0..).zip(&metres) {
        let [kind, material, bits] = patches[(i / size[0] / 8 * across + i % size[0] / 8) as usize];
        let there = depth(TITLES, m);
        let there = if odd && lot.once_in(20) { -there } else { there };
        depths.push(there.to_bits());
        let (kind, material) = if lot.once_in(10) { (lot.below(8), lot.below(7)) } else { (kind, material) };
        let more = if bits & 1 == 0 { 0x30 } else { 0x78 };
        flags.extend([lot.word(), bits & more | kind]);
        let material = [0, 5, 6, 21, 22, 29, lot.below(256)][material as usize];
        materials.push(lot.word() >> 8 | material << 24);
        let green = [0.0, 0.02, 0.05, lot.between(-0.1, 0.1), lot.between(-1.0, 1.0)][lot.below(5) as usize];
        surface.extend(numbers(&[if odd { [0.0, 0.5, 1.0][lot.below(3) as usize] } else { lot.between(0.3, 0.7) }, green]));
    }

    let mut scene = vec![0u32; 460];
    scene[126] = half(-2, 100) << 16;
    scene[131..134].copy_from_slice(&[half(-4, 300) << 16 | half(-4, 200), half(-1, 0) << 16 | half(-1, 500), if wet { 4096 } else { 0 }]);
    let voxels = [32u32, 16];
    scene[258..260].copy_from_slice(&voxels);
    for level in 0..LEVELS {
        let reach = 8.0 * (1 << level) as f32;
        let [x, y, z] = lot.three(-0.1, 0.1);
        scene[300 + level * 4..304 + level * 4].copy_from_slice(&numbers(&[x, y, z, 1.0 / reach]));
        scene[323 + level * 4] = (2.0 / reach).to_bits();
    }
    scene[459] = LEVELS as u32;
    let mut displaced = vec![0f32; 80];
    displaced[77] = 0.05;
    // The rows of a ray: how far it goes right, up and ahead.
    let (s, c) = TURN.sin_cos();
    let mut eye = vec![0f32; 16];
    eye[4..13].copy_from_slice(&[s / 0.97, 0.0, c, -c / 0.97, 0.0, s, 0.0, 1.0 / 1.73, 0.0]);
    eye[14] = FAR;
    // Two blocks of constants, which tables name by their place in the arena in units of 16 bytes.
    let mut arena = vec![0f32; 1024];
    arena[64 + 48..64 + 50].copy_from_slice(&[1.5, -2.5]);
    arena[256..260].copy_from_slice(&[1.0 / size[0] as f32, 1.0 / size[1] as f32, TITLES[0], TITLES[1]]);

    let tiles = size.map(|s| s.div_ceil(16));
    let halved = tiles.map(|t| t * 8);
    let read = [
        ([0, 22], Shown::Raw { words: scene, early: early[0] }),
        ([0, 24], Shown::Raw { words: numbers(&displaced), early: early[1] }),
        ([0, 54], picture(DXGI_FORMAT_R32G32_UINT, size, flags)),
        ([0, 73], picture(DXGI_FORMAT_R8G8B8A8_UNORM, size, materials)),
        ([0, 110], picture(DXGI_FORMAT_R32_FLOAT, size, depths)),
        ([0, 125], picture(DXGI_FORMAT_R32G32_FLOAT, size, surface)),
        ([1, 0], Shown::Raw { words: numbers(&eye), early: early[2] }),
        ([1, 1], light(&mut lot, [64, 64], &[])),
    ];
    let count = LEVELS * (voxels[0] * voxels[0] * voxels[1]) as usize;
    let wrote = [
        ([0, 169], "vóxeles", Same::Bits, Shown::List(vec![0; count])),
        ([1, 2], "margen de cada zona", OF_A_WHOLE, blank(DXGI_FORMAT_R32G32_FLOAT, tiles, BLANK)),
        ([1, 3], "profundidad menor de 2 por 2", OF_A_WHOLE, blank(DXGI_FORMAT_R32_FLOAT, halved, BLANK)),
        ([1, 4], "clases de cada zona", Same::Bits, blank(DXGI_FORMAT_R32_UINT, tiles, BLANK)),
        ([1, 5], "profundidad menor de 4 por 4", OF_A_WHOLE, blank(DXGI_FORMAT_R32_FLOAT, tiles.map(|t| t * 4), BLANK)),
        ([1, 6], "máscara de cada región", Same::Bits, blank(DXGI_FORMAT_R32_UINT, tiles.map(|t| t.div_ceil(2)), 0)),
        ([1, 7], "lo más lejano de cada zona", OF_A_WHOLE, blank(DXGI_FORMAT_R32_FLOAT, tiles, BLANK)),
        ([1, 8], "dónde está en cada zona", Same::Bits, blank(DXGI_FORMAT_R32_UINT, tiles, BLANK)),
        ([1, 9], "distancia mayor de 2 por 2", OF_A_WHOLE, blank(DXGI_FORMAT_R32_FLOAT, halved, BLANK)),
        ([1, 10], "profundidad con signo", OF_A_WHOLE, blank(DXGI_FORMAT_R32_FLOAT, size, BLANK)),
    ];
    let mut tables = vec![NULL; 512];
    (tables[TABLES[1] + 11], tables[TABLES[1] + 12]) = (BYTES | 64 / 4, BYTES | 256 / 4);
    let mut next = 1000..;
    let mut slot = |[table, entry]: [usize; 2]| {
        let slot = next.next().unwrap();
        tables[TABLES[table] + entry] = slot;
        At::Slot(slot)
    };
    let mut seen: Vec<(At, Shown)> = read.into_iter().map(|(at, shown)| (slot(at), shown)).collect();
    let written = wrote.into_iter().map(|(at, name, same, shown)| written(slot(at), name, same, shown)).collect();
    seen.push((At::Slot(ARENA), Shown::Raw { words: numbers(&arena), early: 0 }));
    // (The word that names a table is its byte times eight.)
    Case { what, words: vec![(4, TABLES[0] as u32 * 32), (5, TABLES[1] as u32 * 32)], seen, tables, written, groups: tiles }
}

#[test]
#[ignore = "needs the pack (a player's own)"]
fn the_short_2f03a2df10503cef_does_what_the_packs_does() {
    let small = [
        sorted_out("escena", [128, 64], [0; 3], 20, false, false),
        sorted_out("mojado, todo desplazado", [128, 64], [1, 2, 3], 20, true, false),
        sorted_out("tamaños que no llenan las zonas", [117, 75], [3, 1, 2], 20, true, false),
        sorted_out("casi todo cielo", [96, 64], [0; 3], 2, true, false),
        sorted_out("signos y límites", [128, 64], [0; 3], 20, true, true),
    ];
    beside(0x2f03_a2df_1050_3cef, &small, &sorted_out("1920 por 1080", [1920, 1080], [0; 3], 20, true, false));
}

/// What the verdicts rest on: an order in a list is no difference and an entry is, a rounding is told from more, the worst one is found, and what WARP
/// alone told apart is not lost.
#[test]
fn what_is_alike_and_what_is_not_is_told_apart() {
    let lists = Same::Lists(vec![0, 4]);
    let one = [7, 3, 3, UNLISTED, 9, UNLISTED];
    assert_eq!(apart(&lists, &one, &[3, 7, 3, UNLISTED, UNLISTED, 9]), Apart { of: 4, ..Default::default() });
    let other = apart(&lists, &one, &[3, 7, 9, UNLISTED, 3, UNLISTED]);
    assert_eq!((other.many, other.alone), (4, [2, 2]), "an entry in another list is not the same");
    assert_eq!(apart(&lists, &one, &[3, 7, 3, UNLISTED, UNLISTED, UNLISTED]).alone, [1, 0]);

    let of = numbers(&[1.0, 0.0, 100.0, f32::NAN, 2.0]);
    let near = apart(&OF_A_HALF, &of, &numbers(&[1.0001, -0.0, 100.0, -f32::NAN, 2.0]));
    assert_eq!((near.many, near.little, near.at), (0, 1, 0));
    let far = apart(&OF_A_HALF, &of, &numbers(&[1.0001, 0.0, 101.0, f32::INFINITY, 2.0]));
    assert_eq!((far.many, far.little, far.worst, far.at), (2, 1, f32::INFINITY, 3));
    assert_eq!(apart(&Same::Bits, &of, &numbers(&[1.0, -0.0, 100.0, f32::NAN, 2.0])).many, 1);

    let much = |many, of| Apart { many, of, ..Default::default() }.much();
    assert!(!much(1, 8) && !much(8, 32) && much(9, 32) && !much(20, 2000) && much(21, 2000));

    let found = |what: &[&str], much| Ok(Found { apart: what.iter().map(|&w| w.to_owned()).collect(), much });
    let all = |what: &[&str]| Ok(what.iter().map(|&w| w.to_owned()).collect::<Vec<_>>());
    assert_eq!(together(found(&["a"], false), || found(&[], false)), all(&["a"]));
    assert_eq!(together(found(&["a"], false), || found(&["b"], true)), all(&["a", "b"]));
    assert_eq!(together(found(&["a"], false), || Err("no card".into())), all(&["a"]));
    assert_eq!(together(found(&["a"], true), || unreachable!("much on WARP is enough")), all(&["a"]));
    assert_eq!(together(found(&[], false), || Err("no card".into())), Err("no card".into()));
    assert_eq!(together(Err("no waves".into()), || found(&[], false)), all(&[]));
}
