//! The sun's shadow in tiles that have casters which let light through in a colour (ab5455fc6abb804f), on the card: a wall in a made-up picture with
//! what stands before it in the shadow map, and what the program says of the wall.
use std::mem::ManuallyDrop;

use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

use super::super::testgpu::{Gpu, committed};
use super::tiles::texture;

const RGBA: DXGI_FORMAT = DXGI_FORMAT_R32G32B32A32_FLOAT;
const FLOATS: DXGI_FORMAT = DXGI_FORMAT_R32G32_FLOAT;
const FLOAT: DXGI_FORMAT = DXGI_FORMAT_R32_FLOAT;
const WORDS: DXGI_FORMAT = DXGI_FORMAT_R32G32_UINT;
const WORD: DXGI_FORMAT = DXGI_FORMAT_R32_UINT;

/// The pictures it reads, from register 5 on. (The one at [`BITS`] is a list.)
const READ: [DXGI_FORMAT; 24] = [
    FLOAT, FLOAT, RGBA, WORD, FLOAT, FLOAT, RGBA, RGBA, FLOAT, RGBA, RGBA, FLOATS, FLOAT, RGBA, FLOAT, FLOAT, FLOATS, WORDS, RGBA, RGBA, RGBA, RGBA, RGBA, RGBA,
];
const CASTERS: usize = 0;
const CLEAR: usize = 1;
const COLOUR: usize = 2;
const DEPTH: usize = 5;
const NOISE: usize = 12;
const BITS: usize = 15;
const KIND: usize = 17;
const NORMAL: usize = 22;

/// A cascade of the shadow map is this wide and high; the four stand one below the other.
const MAP: u32 = 128;
/// How deep in the shadow map the wall is.
const WALL: f32 = 0.5;
const NOTHING: u32 = 0x7fc0_1234;

fn words(format: DXGI_FORMAT) -> usize {
    match format {
        RGBA => 4,
        FLOATS | WORDS => 2,
        _ => 1,
    }
}

/// What stands before the wall at a place of the first cascade: the depth of a caster, and depth and colour of one that lets light through.
#[derive(Clone, Copy)]
struct Before {
    caster: f32,
    clear: f32,
    colour: [f32; 3],
}

const OPEN: Before = Before { caster: 1.0, clear: 1.0, colour: [1.0; 3] };

struct Scene {
    size: [u32; 2],
    read: Vec<Vec<u32>>,
    /// The constants at registers 128 to 135, then the raw buffers at 128 to 131.
    root: [Vec<u32>; 12],
    /// The raw buffers of the table, and how many words before the console's each view begins.
    raw: [Vec<u32>; 5],
    early: [u32; 5],
    tiles: Vec<u32>,
    groups: u32,
}

struct Said {
    colour: Vec<u32>,
    light: Vec<u32>,
    tiles: Vec<u32>,
}

impl Scene {
    /// A wall ten metres away that fills the picture, straight towards the sun. `tiles`: the tiles that are to be lit.
    fn of(size: [u32; 2], tiles: &[[u32; 2]], before: impl Fn(u32, u32) -> Before) -> Scene {
        let sizes = |i: usize| if i <= COLOUR { [MAP, MAP * 4] } else { size };
        let read = READ.iter().enumerate().map(|(i, &f)| vec![0; (sizes(i)[0] * sizes(i)[1]) as usize * words(f)]).collect();
        let bits = |all: &[(usize, f32)], len: usize| {
            let mut w = vec![0u32; len];
            all.iter().for_each(|&(at, v)| w[at] = v.to_bits());
            w
        };
        let [w, h] = size.map(|s| s as f32);
        let texel = 1.0 / MAP as f32;
        // The camera at the origin, looking against z; from the screen to its ray, and on to the sun's space, where z goes the other way.
        let camera = bits(&[(0, 1.0), (3, 1.0), (5, 1.0), (7, 1.0), (10, 1.0)], 160);
        let mut sun = bits(&[(0, 1.0), (5, 1.0), (10, -1.0), (20, 1.0), (22, 1.0), (84, 1.0), (86, texel), (87, texel)], 160);
        sun[15] = 1;
        for cascade in 0..4 {
            // The whole wall lies in the first. How far its search reaches, in texels; what a difference in depth makes a penumbra of.
            [0.045f32, 0.045, WALL / 10.0].iter().zip(36 + cascade * 4..).for_each(|(v, at)| sun[at] = v.to_bits());
            sun[24 + cascade] = 4.0f32.to_bits();
            sun[28 + cascade] = 20.0f32.to_bits();
        }
        let mut heap = vec![0; 160];
        heap[134] = 5 + DEPTH as u32;
        let view = bits(&[(2, 1.0), (4, 1.0), (8, 1.0), (12, -1.0), (17, w), (18, h), (19, 1.0 / w), (20, 1.0 / h)], 64);
        let frame = bits(&[(331, 1.0)], 400);
        let light = bits(&[(70, -1.0)], 96);
        let none = || vec![0u32; 512];
        let mut s = Scene {
            size,
            read,
            root: [camera, sun, none(), none(), none(), heap, none(), none(), view, frame, light, none()],
            raw: [(); 5].map(|()| vec![0; (size[0] * size[1]) as usize]),
            early: [0; 5],
            tiles: vec![0; (size[0].div_ceil(16) * size[1].div_ceil(16) * 3) as usize],
            groups: tiles.len() as u32,
        };
        for (word, [x, y]) in s.tiles.iter_mut().zip(tiles) {
            *word = x | y << 9;
        }
        for i in 0..(size[0] * size[1]) as usize {
            s.put(DEPTH, i, &[(1.0f32 - 1.0 / 10.0).to_bits()]);
            // Towards the camera: two numbers of twelve bits in three of eight.
            s.put(NORMAL, i, &[0.0f32, 0.25, 8.25, 128.25].map(|v| (v / 255.0).to_bits()));
        }
        for i in 0..(MAP * MAP * 4) as usize {
            let (x, y) = (i as u32 % MAP, i as u32 / MAP);
            let b = if y < MAP { before(x, y) } else { OPEN };
            s.put(CASTERS, i, &[b.caster.to_bits()]);
            s.put(CLEAR, i, &[b.clear.to_bits()]);
            s.put(COLOUR, i, &[b.colour[0], b.colour[1], b.colour[2], 1.0].map(f32::to_bits));
        }
        s
    }

    fn put(&mut self, picture: usize, at: usize, texel: &[u32]) {
        let n = words(READ[picture]);
        self.read[picture][at * n..][..texel.len()].copy_from_slice(texel);
    }

    /// What `code` makes of it.
    fn run(&self, gpu: &Gpu, code: &[u8]) -> Said {
        let buffer = |words: &[u32]| {
            let b = committed(&gpu.device, D3D12_HEAP_TYPE_DEFAULT, words.len().max(64).next_multiple_of(64) as u64 * 4, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS);
            gpu.write_buffer(&b, 0, &words.iter().flat_map(|w| w.to_le_bytes()).collect::<Vec<_>>());
            b
        };
        let fill = |f, size: [u32; 2], texels: &[u32], flags| {
            let t = texture(&gpu.device, f, size, flags);
            gpu.copy_rows(&t, &buffer(texels), f, size, size[0] * words(f) as u32 * 4, true);
            let used = if flags == D3D12_RESOURCE_FLAG_NONE { D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE } else { D3D12_RESOURCE_STATE_UNORDERED_ACCESS };
            turn(gpu, &t, D3D12_RESOURCE_STATE_COPY_DEST, used);
            t
        };
        let root = self.root.each_ref().map(|w| buffer(w));
        let raw = std::array::from_fn(|i| buffer(&[vec![u32::MAX; self.early[i] as usize], self.raw[i].clone()].concat()));
        let read: Vec<ID3D12Resource> = READ
            .iter()
            .zip(&self.read)
            .enumerate()
            .map(|(i, (&f, texels))| match i {
                BITS => buffer(texels),
                CASTERS..=COLOUR => fill(f, [MAP, MAP * 4], texels, D3D12_RESOURCE_FLAG_NONE),
                _ => fill(f, self.size, texels, D3D12_RESOURCE_FLAG_NONE),
            })
            .collect();
        let count = (self.size[0] * self.size[1]) as usize;
        let written = [RGBA, FLOAT].map(|f| fill(f, self.size, &vec![NOTHING; count * words(f)], D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS));
        let tiles = buffer(&self.tiles);
        // (Two bits each, from the top down.)
        let shifts = self.early.iter().zip([30, 28, 26, 24, 22]).fold(0, |all, (e, at)| all | e << at);
        launch(gpu, code, &root, &raw, &read, [&tiles, &written[0], &written[1]], [self.tiles.len() as u32, shifts, self.groups]);
        let said = |b: &ID3D12Resource, len: usize| gpu.read_buffer(b, 0, len as u64 * 4).as_chunks::<4>().0.iter().map(|w| u32::from_le_bytes(*w)).collect::<Vec<_>>();
        let [colour, light] = [(RGBA, 0), (FLOAT, 1)].map(|(f, i): (_, usize)| {
            let b = committed(&gpu.device, D3D12_HEAP_TYPE_DEFAULT, (count * words(f) * 4) as u64, D3D12_RESOURCE_FLAG_NONE);
            turn(gpu, &written[i], D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE);
            gpu.copy_rows(&written[i], &b, f, self.size, self.size[0] * words(f) as u32 * 4, false);
            said(&b, count * words(f))
        });
        Said { colour, light, tiles: said(&tiles, self.tiles.len()) }
    }

    /// The light at a pixel and its colour.
    fn says(&self, said: &Said, [x, y]: [u32; 2]) -> [f32; 4] {
        let i = (y * self.size[0] + x) as usize;
        [said.light[i], said.colour[i * 4], said.colour[i * 4 + 1], said.colour[i * 4 + 2]].map(f32::from_bits)
    }
}

fn turn(gpu: &Gpu, texture: &ID3D12Resource, from: D3D12_RESOURCE_STATES, to: D3D12_RESOURCE_STATES) {
    let barrier = D3D12_RESOURCE_BARRIER {
        Type: D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
        Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
        Anonymous: D3D12_RESOURCE_BARRIER_0 {
            Transition: ManuallyDrop::new(D3D12_RESOURCE_TRANSITION_BARRIER {
                // SAFETY: a borrowed pointer nobody releases.
                pResource: unsafe { std::mem::transmute_copy(texture) },
                Subresource: D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES,
                StateBefore: from,
                StateAfter: to,
            }),
        },
    };
    // SAFETY: the texture is there until the list has run.
    gpu.run(|l| unsafe { l.ResourceBarrier(&[barrier]) });
}

/// Binds as a pack for NVIDIA's cards does. Last, the words in the list of tiles, how early the raw views begin and how many tiles there are.
fn launch(
    gpu: &Gpu,
    code: &[u8],
    root: &[ID3D12Resource; 12],
    raw: &[ID3D12Resource; 5],
    read: &[ID3D12Resource],
    written: [&ID3D12Resource; 3],
    [words, shifts, groups]: [u32; 3],
) {
    // SAFETY: plain creations and a list that runs to its end before what it uses goes; the descriptions outlive the calls.
    unsafe {
        let heap: ID3D12DescriptorHeap = gpu
            .device
            .CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC { Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV, NumDescriptors: 32, Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE, NodeMask: 0 })
            .unwrap();
        let step = gpu.device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV) as usize;
        let place = |i: usize| D3D12_CPU_DESCRIPTOR_HANDLE { ptr: heap.GetCPUDescriptorHandleForHeapStart().ptr + i * step };
        let list = |b: &ID3D12Resource, format, flags, at| {
            let desc = D3D12_SHADER_RESOURCE_VIEW_DESC {
                Format: format,
                ViewDimension: D3D12_SRV_DIMENSION_BUFFER,
                Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
                Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 { Buffer: D3D12_BUFFER_SRV { NumElements: (b.GetDesc().Width / 4) as u32, Flags: flags, ..Default::default() } },
            };
            gpu.device.CreateShaderResourceView(b, Some(&desc), place(at));
        };
        raw.iter().enumerate().for_each(|(i, b)| list(b, DXGI_FORMAT_R32_TYPELESS, D3D12_BUFFER_SRV_FLAG_RAW, i));
        for (i, t) in read.iter().enumerate() {
            let layers = D3D12_SHADER_RESOURCE_VIEW_DESC {
                Format: READ[i],
                ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2DARRAY,
                Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
                Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 { Texture2DArray: D3D12_TEX2D_ARRAY_SRV { MipLevels: 1, ArraySize: 1, ..Default::default() } },
            };
            match i {
                BITS => list(t, FLOAT, D3D12_BUFFER_SRV_FLAG_NONE, 5 + i),
                _ => gpu.device.CreateShaderResourceView(t, (i == NOISE).then_some(&raw const layers), place(5 + i)),
            }
        }
        let tiles = D3D12_UNORDERED_ACCESS_VIEW_DESC {
            Format: WORD,
            ViewDimension: D3D12_UAV_DIMENSION_BUFFER,
            Anonymous: D3D12_UNORDERED_ACCESS_VIEW_DESC_0 { Buffer: D3D12_BUFFER_UAV { NumElements: words, ..Default::default() } },
        };
        written.iter().enumerate().for_each(|(i, w)| gpu.device.CreateUnorderedAccessView(*w, None, (i == 0).then_some(&raw const tiles), place(29 + i)));

        let range = |kind, count, at| D3D12_DESCRIPTOR_RANGE { RangeType: kind, NumDescriptors: count, BaseShaderRegister: 0, RegisterSpace: 2, OffsetInDescriptorsFromTableStart: at };
        let ranges = [range(D3D12_DESCRIPTOR_RANGE_TYPE_SRV, 29, 0), range(D3D12_DESCRIPTOR_RANGE_TYPE_UAV, 3, 29)];
        let address = |kind, register| D3D12_ROOT_PARAMETER {
            ParameterType: kind,
            Anonymous: D3D12_ROOT_PARAMETER_0 { Descriptor: D3D12_ROOT_DESCRIPTOR { ShaderRegister: register, RegisterSpace: 1 } },
            ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
        };
        let mut parameters = vec![D3D12_ROOT_PARAMETER {
            ParameterType: D3D12_ROOT_PARAMETER_TYPE_32BIT_CONSTANTS,
            Anonymous: D3D12_ROOT_PARAMETER_0 { Constants: D3D12_ROOT_CONSTANTS { ShaderRegister: 0, RegisterSpace: 0, Num32BitValues: 12 } },
            ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
        }];
        parameters.extend((128..136).map(|r| address(D3D12_ROOT_PARAMETER_TYPE_CBV, r)));
        parameters.extend((128..132).map(|r| address(D3D12_ROOT_PARAMETER_TYPE_SRV, r)));
        parameters.push(D3D12_ROOT_PARAMETER {
            ParameterType: D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE,
            Anonymous: D3D12_ROOT_PARAMETER_0 { DescriptorTable: D3D12_ROOT_DESCRIPTOR_TABLE { NumDescriptorRanges: 2, pDescriptorRanges: ranges.as_ptr() } },
            ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
        });
        // The title's five: how each is filtered, what it does past an edge, and what it compares.
        let [wrap, clamp, border] = [D3D12_TEXTURE_ADDRESS_MODE_WRAP, D3D12_TEXTURE_ADDRESS_MODE_CLAMP, D3D12_TEXTURE_ADDRESS_MODE_BORDER];
        let samplers = [
            (D3D12_FILTER_MIN_MAG_MIP_LINEAR, wrap, D3D12_COMPARISON_FUNC_NEVER),
            (D3D12_FILTER_MIN_MAG_LINEAR_MIP_POINT, clamp, D3D12_COMPARISON_FUNC_NEVER),
            (D3D12_FILTER_MIN_MAG_MIP_POINT, clamp, D3D12_COMPARISON_FUNC_NEVER),
            (D3D12_FILTER_COMPARISON_MIN_MAG_MIP_LINEAR, clamp, D3D12_COMPARISON_FUNC_LESS_EQUAL),
            (D3D12_FILTER_MIN_MAG_MIP_POINT, border, D3D12_COMPARISON_FUNC_NEVER),
        ];
        let samplers = std::array::from_fn::<_, 5, _>(|i| D3D12_STATIC_SAMPLER_DESC {
            Filter: samplers[i].0,
            AddressU: samplers[i].1,
            AddressV: samplers[i].1,
            AddressW: samplers[i].1,
            ComparisonFunc: samplers[i].2,
            MaxLOD: D3D12_FLOAT32_MAX,
            ShaderRegister: i as u32,
            ..Default::default()
        });
        let desc = D3D12_ROOT_SIGNATURE_DESC {
            NumParameters: parameters.len() as u32,
            pParameters: parameters.as_ptr(),
            NumStaticSamplers: 5,
            pStaticSamplers: samplers.as_ptr(),
            Flags: D3D12_ROOT_SIGNATURE_FLAG_CBV_SRV_UAV_HEAP_DIRECTLY_INDEXED,
        };
        let mut blob = None;
        D3D12SerializeRootSignature(&desc, D3D_ROOT_SIGNATURE_VERSION_1, &mut blob, None).unwrap();
        let blob = blob.unwrap();
        let signature: ID3D12RootSignature =
            gpu.device.CreateRootSignature(0, std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize())).unwrap();
        let mut desc = D3D12_COMPUTE_PIPELINE_STATE_DESC {
            pRootSignature: ManuallyDrop::new(Some(signature.clone())),
            CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
            ..Default::default()
        };
        let pipeline: ID3D12PipelineState = gpu.device.CreateComputePipelineState(&desc).unwrap();
        ManuallyDrop::drop(&mut desc.pRootSignature);
        gpu.run(|l| {
            l.SetDescriptorHeaps(&[Some(heap.clone())]);
            l.SetComputeRootSignature(&signature);
            l.SetPipelineState(&pipeline);
            l.SetComputeRoot32BitConstants(0, 12, [0, 0, 0, 0, 0, 0, 0, 0, shifts, 0, 0, 0].as_ptr().cast(), 0);
            root[..8].iter().zip(1..).for_each(|(b, i)| l.SetComputeRootConstantBufferView(i, b.GetGPUVirtualAddress()));
            root[8..].iter().zip(9..).for_each(|(b, i)| l.SetComputeRootShaderResourceView(i, b.GetGPUVirtualAddress()));
            l.SetComputeRootDescriptorTable(13, heap.GetGPUDescriptorHandleForHeapStart());
            l.Dispatch(groups, 1, 1);
        });
    }
}

fn ours() -> &'static [u8] {
    super::SUN_ON_NVIDIA.1[0]
}

fn every_tile(size: [u32; 2]) -> Vec<[u32; 2]> {
    (0..size[1].div_ceil(16)).flat_map(|y| (0..size[0].div_ceil(16)).map(move |x| [x, y])).collect()
}

#[track_caller]
fn about(said: &[f32], want: &[f32], what: &str) {
    assert!(said.iter().zip(want).all(|(s, w)| (s - w).abs() < 0.01), "{what}: {said:?}, not {want:?}");
}

#[test]
fn a_caster_takes_the_light_and_one_that_lets_it_through_gives_it_a_colour() {
    let Some(gpu) = Gpu::get() else { return };
    let size = [128, 128];
    let red = Before { clear: 0.3, colour: [1.0, 0.25, 0.0], ..OPEN };
    // Quarters: nothing, a caster, one that lets red through, and both.
    let s = Scene::of(size, &every_tile(size), |x, y| match (x < MAP / 2, y < MAP / 2) {
        (true, true) => OPEN,
        (false, true) => Before { caster: 0.3, ..OPEN },
        (true, false) => red,
        (false, false) => Before { caster: 0.2, ..red },
    });
    let said = s.run(&gpu, ours());
    // (The picture's rows go down, the wall's height up. Where no light arrives its colour says nothing.)
    for d in [0, 5, 11] {
        about(&s.says(&said, [24 + d, 88 + d]), &[1.0; 4], "nothing before it");
        about(&s.says(&said, [88 + d, 88 + d])[..1], &[0.0], "a caster");
        about(&s.says(&said, [24 + d, 24 + d]), &[1.0, 1.0, 0.25, 0.0], "red");
        about(&s.says(&said, [88 + d, 24 + d])[..1], &[0.0], "a caster before red");
    }
}

/// A tile's column has nine bits here and eight on the console: read as the console does, light lands in other rows and the picture has dark bars.
#[test]
fn it_lights_the_tiles_its_list_names() {
    let Some(gpu) = Gpu::get() else { return };
    let (size, tiles) = ([4160, 128], [[3, 5], [0, 1], [255, 6], [256, 2], [259, 7]]);
    let s = Scene::of(size, &tiles, |_, _| OPEN);
    let said = s.run(&gpu, ours());
    for [x, y] in every_tile(size) {
        let lit = tiles.contains(&[x, y]);
        for [dx, dy] in [[0, 0], [15, 0], [7, 9], [15, 15]] {
            let at = ((y * 16 + dy) * size[0] + x * 16 + dx) as usize;
            assert_eq!(said.light[at] != NOTHING, lit, "tile {x} {y}, {dx} {dy}");
        }
    }
}

/// Made-up pictures with everything the program looks at in them, through the title's own and through ours.
#[test]
#[ignore = "needs the pack (a player's own)"]
fn it_says_what_the_titles_own_program_says() {
    use super::super::desc::Stage;
    use super::super::pack::{Pack, tests::real};
    let Some(gpu) = Gpu::get() else { return };
    let pack = Pack::open(&real()).unwrap();
    let theirs = pack.program(super::SUN_ON_NVIDIA.0, Stage::Compute).unwrap().code;
    assert!(super::on([false, true], super::SUN_ON_NVIDIA.0, Stage::Compute, &theirs).is_some(), "this pack's binds something else, and stays");
    let mut seed = 0x1234_5678u32;
    let mut any = move || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed >> 4
    };
    let size = [640u32, 368];
    // Lit, in part, dark, and in a colour.
    let mut seen = [0; 4];
    for round in 0..16 {
        let tinted = round % 4 != 0;
        let mut unit = |top: f32| any() as f32 / 268_435_456.0 * top;
        // One value to a block of eight by eight.
        let blocks: Vec<[f32; 8]> = (0..(MAP / 8) * (MAP / 8) * 4 + (size[0] / 8) * (size[1] / 8)).map(|_| [0; 8].map(|_| unit(1.0))).collect();
        let mut s = Scene::of(size, &every_tile(size), |_, _| OPEN);
        for i in 0..(MAP * MAP * 4) as usize {
            let b = blocks[i / MAP as usize / 8 * (MAP as usize / 8) + i % MAP as usize / 8];
            s.put(CASTERS, i, &[(if b[0] < 0.4 { 0.2 + b[1] * 0.5 } else { 1.0 }).to_bits()]);
            if tinted && b[2] < 0.4 {
                s.put(CLEAR, i, &[(0.2 + b[3] * 0.5).to_bits()]);
                s.put(COLOUR, i, &[b[4], b[5], b[6], 1.0].map(f32::to_bits));
            }
        }
        for i in 0..(size[0] * size[1]) as usize {
            let b = blocks[(MAP / 8 * MAP / 8 * 4) as usize + i / size[0] as usize / 8 * (size[0] as usize / 8) + i % size[0] as usize / 8];
            let byte = |v: f32| (v * 255.0).floor() / 255.0;
            for (picture, &format) in READ.iter().enumerate().skip(3) {
                let texel = [0; 4].map(|_| match format {
                    WORD | WORDS => unit(65536.0) as u32,
                    _ => byte(unit(1.0)).to_bits(),
                });
                s.put(picture, i, &texel[..words(format)]);
            }
            // Surfaces: four in ten plain, the rest of any kind; most of them turned to the camera more or less, at 6 to 14 metres.
            let plain = b[0] < 0.4;
            s.put(KIND, i, &[0, if plain { 0 } else { (b[1] * 256.0) as u32 }]);
            s.put(READ.len() - 6, i, &[b[4], b[5], b[6], if plain { 0.0 } else { byte(b[2]) }].map(f32::to_bits));
            if b[7] < 0.7 {
                s.put(NORMAL, i, &[byte(b[3]), byte(unit(1.0)), 8.25 / 255.0, 128.25 / 255.0].map(f32::to_bits));
            }
            s.put(DEPTH, i, &[(1.0 - 1.0 / (6.0 + b[6] * 8.0 + unit(0.02))).to_bits()]);
            s.put(4, i, &[(6.0 + b[6] * 8.0 + unit(0.2)).to_bits()]);
            s.put(BITS, i, &[unit(1e9) as u32]);
        }
        let mut set = |at: usize, first: usize, values: &[f32]| values.iter().zip(first..).for_each(|(v, i)| s.root[at][i] = v.to_bits());
        // The march towards the sun over the picture's depth: its lengths, thicknesses and strengths, and from the camera's space to the screen.
        set(0, 24, &[0.05, 0.9, 0.25, 1e-4, -0.01, 0.01, 0.4]);
        [(38, 0.5), (39, 0.007), (45, 0.016), (46, 0.9), (68, 0.9), (69, 0.5)].iter().for_each(|&(i, v)| set(0, i, &[v]));
        set(0, 60, &[0.98, 0.005, 0.9]);
        set(0, 64, &[300.0, 400.0, 0.97, 0.03]);
        set(0, 124, &[1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, -1.0, -1.0, 0.0, 0.0, -1.0, 0.0]);
        set(2, 98, &[-1.0, -1.0, 0.0, 0.0, -1.0, 0.0]);
        // The cascades: how far each reaches, its search, its penumbra and its bias; and the clouds' shadow.
        for (cascade, across) in [0.09, 0.06, 0.04, 0.02].into_iter().enumerate() {
            set(1, 36 + cascade * 4, &[across, across, 0.05]);
        }
        set(1, 19, &[0.03, 0.005, 0.08, 0.25, 0.0, 9.0, 6.0, 1.5, 3.0, 4000.0, 2000.0, 1000.0, 500.0]);
        set(1, 68, &[5e-4, 5e-4, 1e-3, 1e-3, 2e-3, 2e-3, 3e-3, 3e-3, 3e-3, 3e-3, 4e-3, 4e-3]);
        set(1, 132, &[0.05, 0.0, 0.0, 0.5, 0.0, 0.05, 0.0, 0.5, 0.1, 0.0, 0.0, 0.5]);
        set(11, 145, &[0.8, 0.1]);
        // What the air takes of the light, and marks on the ground.
        set(3, 448, &[0.1; 12]);
        set(3, 460, &[0.01, 0.02, 0.03]);
        set(3, 464, &[0.02, 0.01, 0.03, 5.0]);
        set(4, 14, &[0.3, 0.4, 0.5, 0.0, 0.0, 0.0, 0.2, 0.3, 0.4]);
        set(6, 0, &[0.05, 0.0, 0.0, 0.5, 0.0, 0.05, 0.0, 0.5]);
        set(9, 77, &[0.5]);
        set(9, 331, &[(round / 2 % 2) as f32]);
        // Switches.
        let mut number = |below: f32| unit(below) as u32;
        [(63, 8192.0), (70, 4.0), (73, 2.0), (74, 2.0)].iter().for_each(|&(i, n)| s.root[0][i] = number(n));
        (s.root[1][34], s.root[1][35], s.root[1][113]) = (number(2.0), (3.0 + (round / 8) as f32).to_bits(), number(2.0));
        s.root[3][463] = number(16.0);
        [(380, 64.0), (383, 9.0), (384, 9.0)].iter().for_each(|&(i, n)| s.root[9][i] = number(n));
        s.raw[..4].iter_mut().flatten().for_each(|w| *w = number(4_194_304.0));
        // (The second has directions: of zeros, each program would divide by none in its own way.)
        s.raw[1].iter_mut().for_each(|w| *w = (number(2001.0) as f32 / 1000.0 - 1.0).to_bits());
        s.early = [0; 5].map(|_| number(4.0));
        s.tiles[..s.groups as usize].iter_mut().for_each(|w| *w |= number(65536.0) << 16);

        let [a, b] = [&*theirs, ours()].map(|code| s.run(&gpu, code));
        // (To what a picture of eight bits shows.)
        let near = |a: &u32, b: &u32| {
            let [a, b] = [*a, *b].map(f32::from_bits);
            a.to_bits() == b.to_bits() || a.is_nan() && b.is_nan() || (a - b).abs() < 0.5 / 255.0
        };
        let off = [(&a.light, &b.light), (&a.colour, &b.colour)].map(|(a, b)| a.iter().zip(b).filter(|(a, b)| !near(a, b)).count());
        println!("{round}: {off:?} of {} values differ", a.light.len() * 5);
        assert!(off.iter().sum::<usize>() * 10_000 < a.light.len() * 5, "{round}: {off:?}");
        assert!(a.tiles == b.tiles, "{round}: the marks in the list of tiles");
        for (light, colour) in a.light.iter().zip(a.colour.as_chunks::<4>().0) {
            let light = f32::from_bits(*light);
            seen[usize::from(light < 0.99) + usize::from(light < 0.01)] += 1;
            seen[3] += usize::from(colour[0] != colour[1] && light >= 0.01);
        }
    }
    println!("lit, in part, dark, in a colour: {seen:?}");
    assert!(seen.iter().all(|&n| n > 50_000));
}
