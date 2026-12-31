//! MVFG, the built-in frame generation, the third generator of [`super::generate`] whose pictures the window shows by our pacing: from the engine's
//! movements and depth, by the programs of `shaders/mvfg.hlsl`. It needs no library and no file, so it runs on any card, and it makes one to five pictures to
//! each of the engine's. Only by name, and experimental.
//!
//! The points of a frame are carried to the time a picture is for (the nearest wins a place); the holes that leaves get their movement from coarser
//! grids; and each point is then taken from the two frames, or from the one that sees it. What the engine's movements do not tell of (a shadow that
//! goes with a car, letters drawn into the picture) is taken from the same place in both. What it needs of the frame before it keeps itself.
//! From Fruki Classic's `mvfg.rs`, which has it from the PS5 version's frame generator, ps5-mvfg by Swordpdf (GPL-3.0-or-later).
use std::mem::ManuallyDrop;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

use super::dlssg::For;
use super::generate::{self, Copies, Generator, Inputs, Lie, MOST};
use super::passes::plain;
use crate::d3d::err;

const PROGRAMS: [&[u8]; 7] = [
    include_bytes!("../../shaders/mvfg_clear.dxil"),
    include_bytes!("../../shaders/mvfg_prepare.dxil"),
    include_bytes!("../../shaders/mvfg_keys.dxil"),
    include_bytes!("../../shaders/mvfg_scatter.dxil"),
    include_bytes!("../../shaders/mvfg_down.dxil"),
    include_bytes!("../../shaders/mvfg_up.dxil"),
    include_bytes!("../../shaders/mvfg_resolve.dxil"),
];
// Their places there: the program's PASS.
const CLEAR: usize = 0;
const PREPARE: usize = 1;
const KEYS: usize = 2;
const SCATTER: usize = 3;
const DOWN: usize = 4;
const UP: usize = 5;
const RESOLVE: usize = 6;

/// The grids of movements, the first as large as what was drawn, each of the others half as large as the one before.
const GRIDS: usize = 7;
const MOVEMENT: DXGI_FORMAT = DXGI_FORMAT_R16G16B16A16_FLOAT;
/// What a picture's programs read, and write: the widened movements, the keys, the grids, the picture.
const READS: u32 = 6;
const WRITES: u32 = 2 + GRIDS as u32 + 1;
/// So many pictures may be on their way to the card at once: a dozen frames of the most there are.
const TABLES: u32 = 12 * MOST;

const DEPTH_INVERTED: u32 = 1;
const LINEAR: u32 = 2;

/// `Constants` in the programs.
#[repr(C)]
#[derive(Clone, Copy)]
struct Constants {
    render: [u32; 2],
    render_before: [u32; 2],
    size: [u32; 2],
    scale: [f32; 2],
    scale_before: [f32; 2],
    /// When the picture is, from the frame before (0) to this one (1).
    time: f32,
    /// The finer of two grids.
    grid: u32,
    flags: u32,
    planes: [f32; 2],
    pad: u32,
}
const WORDS: u32 = size_of::<Constants>() as u32 / 4;
const _: () = assert!(WORDS == 16);

/// Every card this renderer runs on can.
pub(super) fn install() {
    generate::offered(Generator::Mvfg, Ok(MOST));
}

/// Goes when the last list that used it has run: whoever records with it keeps it until then. Used by one thread at a time, whoever has the window.
pub(super) struct Generation {
    device: ID3D12Device,
    signature: ID3D12RootSignature,
    programs: [ID3D12PipelineState; PROGRAMS.len()],
    views: ID3D12DescriptorHeap,
    step: u32,
    next: AtomicU32,
    of: For,
    widened: ID3D12Resource,
    keys: ID3D12Resource,
    grids: Vec<(ID3D12Resource, [u32; 2])>,
    /// The frame before: picture, depth and movements. And what makes pixels of those movements; none: nothing was kept yet.
    before: [ID3D12Resource; 3],
    last: Mutex<Option<[f32; 2]>>,
    /// Bytes of the card's.
    memory: u64,
}

/// What one frame's pictures are made of.
pub(super) struct Work<'a> {
    /// The engine's picture without the interface, and where the generated ones go.
    pub(super) picture: &'a ID3D12Resource,
    pub(super) into: &'a [ID3D12Resource],
    pub(super) inputs: &'a Inputs,
    pub(super) reset: bool,
}

impl Generation {
    pub(super) fn new(device: &ID3D12Device, of: For, copies: &Copies) -> Result<Generation, String> {
        let (signature, views) = signature(device)?;
        let program = |code: &&[u8]| {
            let mut desc = D3D12_COMPUTE_PIPELINE_STATE_DESC {
                pRootSignature: ManuallyDrop::new(Some(signature.clone())),
                CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
                ..Default::default()
            };
            // SAFETY: a program of ours and a description that lives for the call.
            let made = unsafe { device.CreateComputePipelineState(&desc) };
            // SAFETY: nobody uses it any more.
            unsafe { ManuallyDrop::drop(&mut desc.pRootSignature) };
            made.map_err(err("a program of ours"))
        };
        let programs = PROGRAMS.iter().map(program).collect::<Result<Vec<_>, _>>()?.try_into().map_err(|_| "not every program is there")?;
        let mut memory = 0;
        let mut texture = |desc: D3D12_RESOURCE_DESC1| {
            let made = generate::texture(device, &desc)?;
            // SAFETY: a plain question.
            memory += unsafe { device.GetResourceAllocationInfo(0, &[made.GetDesc()]) }.SizeInBytes;
            Ok::<_, String>(made)
        };
        let written = D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS;
        let sizes = std::iter::successors(Some(of.render), |s| Some(s.map(|n| n.div_ceil(2))));
        let grids = sizes.take(GRIDS).map(|size| Ok((texture(generate::plain(size, MOVEMENT, written))?, size))).collect::<Result<_, String>>()?;
        let widened = texture(generate::plain(of.render, MOVEMENT, written))?;

        let mut like = |of: &ID3D12Resource| {
            // SAFETY: a plain question.
            let d = unsafe { of.GetDesc() };
            texture(D3D12_RESOURCE_DESC1 {
                DepthOrArraySize: d.DepthOrArraySize,
                MipLevels: d.MipLevels,
                ..generate::plain([d.Width as u32, d.Height], d.Format, d.Flags & D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL)
            })
        };
        let (depth, vectors) = (like(&copies.depth)?, like(&copies.vectors)?);
        let before = [texture(generate::plain(of.size, of.format, D3D12_RESOURCE_FLAG_NONE))?, depth, vectors];
        let keys = keys(device, of.render)?;
        memory += u64::from(of.render[0] * of.render[1]) * 4;
        tracing::info!("frame generation: MVFG is made for {of:?}: {} MB of the card's memory", memory >> 20);
        // SAFETY: a plain question.
        let step = unsafe { device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV) };
        Ok(Generation { device: device.clone(), signature, programs, views, step, next: AtomicU32::new(0), of, widened, keys, grids, before, last: Mutex::new(None), memory })
    }

    /// Records a frame: its pictures, at even steps from the frame before to it, and what the next frame needs of it.
    ///
    /// # Safety
    /// `list` is open; the textures are those this was made for, at home, where they are left, and live, as does this, until the list has run.
    pub(super) unsafe fn record(&self, list: &ID3D12GraphicsCommandList7, work: &Work) -> Result<(), String> {
        let said = &work.inputs.said;
        let mut last = self.last.lock().unwrap_or_else(|e| e.into_inner());
        let before = last.take().filter(|_| !work.reset);
        if said.vectors_size != said.render {
            return Err(format!("MVFG takes movements as large as what was drawn: {:?}, not {:?}", said.render, said.vectors_size));
        }
        let scale = said.vectors_scale.map(|v| if v == 0.0 { 1.0 } else { v });
        let now = [work.picture, &work.inputs.copies.depth, &work.inputs.copies.vectors];
        // SAFETY: the caller's; what is ours is kept with this.
        unsafe {
            match before {
                Some(scale_before) => self.pictures(list, work, now, [scale, scale_before]),
                // (Nothing was before it: each is the frame's own.)
                None => work.into.iter().for_each(|into| copy(list, work.picture, into)),
            }
            now.iter().zip(&self.before).for_each(|(from, to)| copy(list, from, to));
        }
        *last = Some(scale);
        Ok(())
    }

    /// The pictures between the frame before and `now`.
    ///
    /// # Safety
    /// As [`Self::record`].
    unsafe fn pictures(&self, list: &ID3D12GraphicsCommandList7, work: &Work, now: [&ID3D12Resource; 3], [scale, scale_before]: [[f32; 2]; 2]) {
        let said = &work.inputs.said;
        let render = self.of.render;
        let mut words = Constants {
            render,
            render_before: render,
            size: self.of.size,
            scale,
            scale_before,
            time: 0.0,
            grid: 0,
            flags: if said.inverted { DEPTH_INVERTED } else { 0 } | if plain(self.of.format) == DXGI_FORMAT_R16G16B16A16_FLOAT { LINEAR } else { 0 },
            planes: said.planes,
            pad: 0,
        };
        let reads: Vec<_> = now.into_iter().chain(&self.before).collect();
        let writes: Vec<_> = work.into.iter().chain([&self.widened]).chain(self.grids.iter().map(|g| &g.0)).collect();
        // SAFETY: the caller's; views inside our heap, of textures that are there.
        unsafe {
            generate::turn(list, &reads, Lie::Home, Lie::Read);
            generate::turn(list, &writes, Lie::Home, Lie::Written);
            list.SetDescriptorHeaps(&[Some(self.views.clone())]);
            list.SetComputeRootSignature(&self.signature);
            let run = |program: usize, words: &Constants, size: [u32; 2]| {
                list.SetPipelineState(&self.programs[program]);
                list.SetComputeRoot32BitConstants(0, WORDS, (&raw const *words).cast(), 0);
                list.Dispatch(size[0].div_ceil(8), size[1].div_ceil(8), 1);
                written(list);
            };
            for (i, into) in work.into.iter().enumerate() {
                list.SetComputeRootDescriptorTable(1, self.table(now, into));
                if i == 0 {
                    run(PREPARE, &words, render);
                }
                (words.time, words.grid) = ((i + 1) as f32 / (work.into.len() + 1) as f32, 0);
                [CLEAR, KEYS, SCATTER].into_iter().for_each(|program| run(program, &words, render));
                for grid in 0..GRIDS - 1 {
                    words.grid = grid as u32;
                    run(DOWN, &words, self.grids[grid + 1].1);
                }
                for grid in (0..GRIDS - 1).rev() {
                    words.grid = grid as u32;
                    run(UP, &words, self.grids[grid].1);
                }
                run(RESOLVE, &words, self.of.size);
            }
            generate::turn(list, &writes, Lie::Written, Lie::Home);
            generate::turn(list, &reads, Lie::Read, Lie::Home);
        }
    }

    /// The views for one picture's programs.
    fn table(&self, [picture, depth, vectors]: [&ID3D12Resource; 3], into: &ID3D12Resource) -> D3D12_GPU_DESCRIPTOR_HANDLE {
        let first = self.next.fetch_add(1, Relaxed) % TABLES * (READS + WRITES) * self.step;
        // SAFETY: views inside our heap, of textures that are there.
        unsafe {
            let start = self.views.GetCPUDescriptorHandleForHeapStart().ptr + first as usize;
            let at = |n: usize| D3D12_CPU_DESCRIPTOR_HANDLE { ptr: start + n * self.step as usize };
            let [picture_before, depth_before, vectors_before] = &self.before;
            for (n, read) in [picture_before, picture, depth, vectors, depth_before, vectors_before].into_iter().enumerate() {
                let desc = D3D12_SHADER_RESOURCE_VIEW_DESC {
                    Format: plain(read.GetDesc().Format),
                    ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
                    Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
                    Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 { Texture2D: D3D12_TEX2D_SRV { MipLevels: 1, ..Default::default() } },
                };
                self.device.CreateShaderResourceView(read, Some(&desc), at(n));
            }
            let write = |texture: &ID3D12Resource, n: u32| {
                let desc = D3D12_UNORDERED_ACCESS_VIEW_DESC { Format: plain(texture.GetDesc().Format), ViewDimension: D3D12_UAV_DIMENSION_TEXTURE2D, ..Default::default() };
                self.device.CreateUnorderedAccessView(texture, None::<&ID3D12Resource>, Some(&desc), at((READS + n) as usize));
            };
            write(&self.widened, 0);
            let keys = D3D12_UNORDERED_ACCESS_VIEW_DESC {
                Format: DXGI_FORMAT_R32_UINT,
                ViewDimension: D3D12_UAV_DIMENSION_BUFFER,
                Anonymous: D3D12_UNORDERED_ACCESS_VIEW_DESC_0 { Buffer: D3D12_BUFFER_UAV { NumElements: self.of.render[0] * self.of.render[1], ..Default::default() } },
            };
            self.device.CreateUnorderedAccessView(&self.keys, None::<&ID3D12Resource>, Some(&keys), at(READS as usize + 1));
            (2..).zip(&self.grids).for_each(|(n, grid)| write(&grid.0, n));
            write(into, WRITES - 1);
            D3D12_GPU_DESCRIPTOR_HANDLE { ptr: self.views.GetGPUDescriptorHandleForHeapStart().ptr + u64::from(first) }
        }
    }
}

/// Room for a key to each place of what was drawn: which point was carried there.
fn keys(device: &ID3D12Device, [width, height]: [u32; 2]) -> Result<ID3D12Resource, String> {
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
        Width: u64::from(width * height) * 4,
        Height: 1,
        DepthOrArraySize: 1,
        MipLevels: 1,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
        Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
        ..Default::default()
    };
    let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
    let mut made = None;
    // SAFETY: a plain creation; the descriptions live for the call.
    unsafe { device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_COMMON, None, &mut made) }.map_err(err("a buffer of ours"))?;
    made.ok_or_else(|| "no buffer".into())
}

/// What the programs are given: the constants, one table, and at `s0` one that goes from texel to texel evenly and stops at the edges. And room for tables.
fn signature(device: &ID3D12Device) -> Result<(ID3D12RootSignature, ID3D12DescriptorHeap), String> {
    let range = |kind, count, at| D3D12_DESCRIPTOR_RANGE { RangeType: kind, NumDescriptors: count, OffsetInDescriptorsFromTableStart: at, ..Default::default() };
    let ranges = [range(D3D12_DESCRIPTOR_RANGE_TYPE_SRV, READS, 0), range(D3D12_DESCRIPTOR_RANGE_TYPE_UAV, WRITES, READS)];
    let parameters = [
        D3D12_ROOT_PARAMETER {
            ParameterType: D3D12_ROOT_PARAMETER_TYPE_32BIT_CONSTANTS,
            Anonymous: D3D12_ROOT_PARAMETER_0 { Constants: D3D12_ROOT_CONSTANTS { Num32BitValues: WORDS, ..Default::default() } },
            ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
        },
        D3D12_ROOT_PARAMETER {
            ParameterType: D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE,
            Anonymous: D3D12_ROOT_PARAMETER_0 { DescriptorTable: D3D12_ROOT_DESCRIPTOR_TABLE { NumDescriptorRanges: 2, pDescriptorRanges: ranges.as_ptr() } },
            ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
        },
    ];
    let sampler = D3D12_STATIC_SAMPLER_DESC {
        Filter: D3D12_FILTER_MIN_MAG_MIP_LINEAR,
        AddressU: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
        AddressV: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
        AddressW: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
        ComparisonFunc: D3D12_COMPARISON_FUNC_NEVER,
        MaxLOD: f32::MAX,
        ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
        ..Default::default()
    };
    let desc = D3D12_ROOT_SIGNATURE_DESC { NumParameters: 2, pParameters: parameters.as_ptr(), NumStaticSamplers: 1, pStaticSamplers: &sampler, ..Default::default() };
    let heap = D3D12_DESCRIPTOR_HEAP_DESC {
        Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
        NumDescriptors: TABLES * (READS + WRITES),
        Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
        NodeMask: 0,
    };
    // SAFETY: descriptions that live for the calls.
    unsafe {
        let mut blob = None;
        D3D12SerializeRootSignature(&desc, D3D_ROOT_SIGNATURE_VERSION_1, &mut blob, None).map_err(err("a root signature of ours"))?;
        let blob = blob.ok_or("no root signature")?;
        let bytes = std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize());
        Ok((device.CreateRootSignature(0, bytes).map_err(err("a root signature of ours"))?, device.CreateDescriptorHeap(&heap).map_err(err("the views for programs of ours"))?))
    }
}

/// Records a copy of all of `from` into `to`, both of one kind and at home, where copies read.
///
/// # Safety
/// An open list; both live until it has run.
unsafe fn copy(list: &ID3D12GraphicsCommandList7, from: &ID3D12Resource, to: &ID3D12Resource) {
    // SAFETY: the caller's.
    unsafe {
        generate::turn(list, &[to], Lie::Home, Lie::CopiedInto);
        list.CopyResource(to, from);
        generate::turn(list, &[to], Lie::CopiedInto, Lie::Home);
    }
}

/// What programs wrote is there for the next.
///
/// # Safety
/// An open list.
unsafe fn written(list: &ID3D12GraphicsCommandList7) {
    let barrier = D3D12_GLOBAL_BARRIER {
        SyncBefore: D3D12_BARRIER_SYNC_COMPUTE_SHADING,
        SyncAfter: D3D12_BARRIER_SYNC_COMPUTE_SHADING,
        AccessBefore: D3D12_BARRIER_ACCESS_UNORDERED_ACCESS,
        AccessAfter: D3D12_BARRIER_ACCESS_UNORDERED_ACCESS,
    };
    let group = D3D12_BARRIER_GROUP { Type: D3D12_BARRIER_TYPE_GLOBAL, NumBarriers: 1, Anonymous: D3D12_BARRIER_GROUP_0 { pGlobalBarriers: &barrier } };
    // SAFETY: the caller's.
    unsafe { list.Barrier(&[group]) };
}

#[cfg(test)]
#[path = "mvfg_tests.rs"]
mod tests;
