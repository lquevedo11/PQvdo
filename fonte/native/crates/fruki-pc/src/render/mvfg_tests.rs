//! What moves is where it has to be in each picture, what stays does not move, in both kinds of picture; and nothing stays when it goes.
use std::sync::Arc;

use windows::Win32::Graphics::Dxgi::*;

use super::super::testgpu::{Gpu, committed};
use super::*;

const SDR: DXGI_FORMAT = DXGI_FORMAT_R10G10B10A2_UNORM;
const HDR: DXGI_FORMAT = DXGI_FORMAT_R16G16B16A16_FLOAT;
const SIZE: [u32; 2] = [1280, 720];
const RENDER: [u32; 2] = [640, 360];
/// How far the square and the ground go to the right with every frame, in the picture. (Each can be cut into 2, 3 and 6.)
const SQUARE: i32 = 48;
const GROUND: i32 = 24;

fn half(v: f32) -> u32 {
    let bits = v.to_bits();
    let power = (bits >> 23 & 0xFF) as i32 - 112;
    (bits >> 16 & 0x8000) | if power > 0 { (power as u32) << 10 | bits >> 13 & 0x3FF } else { 0 }
}

fn whole(bits: u32) -> f32 {
    (1.0 + (bits & 0x3FF) as f32 / 1024.0) * 2f32.powi((bits >> 10 & 31) as i32 - 15)
}

/// A grey of the picture's, from 0 to 1, as `format` has it (in HDR linear, 1 as bright as 200 nits).
fn grey(format: DXGI_FORMAT, v: f32) -> Vec<u8> {
    if format == HDR {
        let v = half(v.powf(2.2) * 2.5);
        [v | v << 16, v | 0x3C00 << 16].iter().flat_map(|v| v.to_le_bytes()).collect()
    } else {
        let v = (v * 1023.0).round() as u32;
        (v | v << 10 | v << 20 | 3 << 30).to_le_bytes().to_vec()
    }
}

fn bytes(format: DXGI_FORMAT) -> u32 {
    if format == HDR { 8 } else { 4 }
}

/// Fills a texture (its depth, if it has one) which is at home before and behind it.
fn fill(gpu: &Gpu, texture: &ID3D12Resource, format: DXGI_FORMAT, size: [u32; 2], rows: &[u8]) {
    // (Rows for a texture begin at multiples of 256.)
    let row = rows.len() / size[1] as usize;
    let pitch = row.next_multiple_of(256);
    let apart: Vec<u8> = rows.chunks_exact(row).flat_map(|r| r.iter().copied().chain(std::iter::repeat_n(0, pitch - row))).collect();
    let buffer = committed(&gpu.device, D3D12_HEAP_TYPE_DEFAULT, apart.len() as u64, D3D12_RESOURCE_FLAG_NONE);
    gpu.write_buffer(&buffer, 0, &apart);
    // SAFETY: an open list, a texture that is there.
    gpu.run(|list| unsafe {
        generate::turn(list, &[texture], Lie::Home, Lie::CopiedInto);
        Gpu::records_rows(list, texture, &buffer, format, size, pitch as u32, true);
        generate::turn(list, &[texture], Lie::CopiedInto, Lie::Home);
    });
}

/// Every place's grey.
fn greys(gpu: &Gpu, texture: &ID3D12Resource, format: DXGI_FORMAT, size: [u32; 2]) -> Vec<f32> {
    let pitch = size[0] * bytes(format);
    let buffer = committed(&gpu.device, D3D12_HEAP_TYPE_DEFAULT, u64::from(pitch * size[1]), D3D12_RESOURCE_FLAG_NONE);
    gpu.copy_rows(texture, &buffer, format, size, pitch, false);
    let first = |t: &[u8]| u32::from_le_bytes([t[0], t[1], t[2], t[3]]);
    let of = |t: &[u8]| if format == HDR { (whole(first(t) & 0xFFFF) / 2.5).powf(1.0 / 2.2) } else { (first(t) & 1023) as f32 / 1023.0 };
    gpu.read_buffer(&buffer, 0, u64::from(pitch * size[1])).chunks_exact(bytes(format) as usize).map(of).collect()
}

/// White letters with a dark rim, which belong to the picture and stay where they are.
fn letters(x: i32, y: i32) -> Option<f32> {
    if !(200..1000).contains(&x) || !(600..632).contains(&y) {
        return None;
    }
    match (x - 200) % 20 {
        0 | 1 | 7 | 8 => Some(0.03),
        2..7 => Some(0.94),
        _ => None,
    }
}

fn in_square(x: i32, y: i32, moved: f32) -> bool {
    let left = 300.0 + moved * SQUARE as f32;
    (left..left + 160.0).contains(&(x as f32)) && (240..400).contains(&y)
}

/// The picture when `moved` frames have passed: a light square before a ground that moves half as fast, and the letters.
fn scene(x: i32, y: i32, moved: f32) -> f32 {
    letters(x, y).unwrap_or_else(|| {
        if in_square(x, y, moved) {
            return 0.9;
        }
        let x = x as f32 - moved * GROUND as f32;
        0.2 + 0.08 * (x * 0.05).sin() * (y as f32 * 0.07).cos()
    })
}

/// The textures of a frame, as the engine's are.
struct Frame<'a> {
    gpu: &'a Gpu,
    format: DXGI_FORMAT,
    size: [u32; 2],
    picture: ID3D12Resource,
    inputs: Inputs,
}

impl Frame<'_> {
    fn new(gpu: &Gpu, format: DXGI_FORMAT, size: [u32; 2], render: [u32; 2]) -> Frame<'_> {
        let texture = |size, format, flags| generate::texture(&gpu.device, &generate::plain(size, format, flags)).unwrap();
        let depth = texture(render, DXGI_FORMAT_R32G8X24_TYPELESS, D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL);
        let copies = Arc::new(Copies::for_tests(depth, texture(render, DXGI_FORMAT_R16G16_FLOAT, D3D12_RESOURCE_FLAG_NONE)));
        let said = generate::Said { render, vectors_size: render, ..generate::tests::SAID_LARGE };
        let inputs = Inputs { copies, said, view: None, consumed: Default::default() };
        Frame { gpu, format, size, picture: texture(size, format, D3D12_RESOURCE_FLAG_NONE), inputs }
    }

    fn made(&self) -> Generation {
        let of = For { size: self.size, format: self.format, render: self.inputs.said.render };
        Generation::new(&self.gpu.device, of, &self.inputs.copies).unwrap()
    }

    fn room(&self, count: usize) -> Vec<ID3D12Resource> {
        let desc = generate::plain(self.size, self.format, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS);
        (0..count).map(|_| generate::texture(&self.gpu.device, &desc).unwrap()).collect()
    }

    /// The frame when `moved` have passed.
    fn draws(&self, moved: i32) {
        let square = |x: i32, y: i32| in_square(x, y, moved as f32);
        self.shows(&|x, y| scene(x, y, moved as f32), &|x, y| if square(x, y) { (0.05, [SQUARE, 0]) } else { (0.004, [GROUND, 0]) });
    }

    /// The frame with this picture; `is` has each place's depth, and how far it has gone to the right and down since the frame before.
    fn shows(&self, picture: &dyn Fn(i32, i32) -> f32, is: &dyn Fn(i32, i32) -> (f32, [i32; 2])) {
        let places = |[wide, high]: [u32; 2]| (0..high as i32).flat_map(move |y| (0..wide as i32).map(move |x| (x, y)));
        let render = self.inputs.said.render;
        // (What a place of the drawn grid shows of the picture.)
        let (across, down) = ((self.size[0] / render[0]) as i32, (self.size[1] / render[1]) as i32);
        let drawn: Vec<_> = places(render).map(|(x, y)| is(x * across + across / 2, y * down + down / 2)).collect();
        let depth: Vec<u8> = drawn.iter().flat_map(|(depth, _)| depth.to_le_bytes()).collect();
        // (To where it was.)
        let vector = |[x, y]: [i32; 2]| half(-x as f32 / across as f32) | half(-y as f32 / down as f32) << 16;
        let vectors: Vec<u8> = drawn.iter().flat_map(|&(_, by)| vector(by).to_le_bytes()).collect();
        let picture: Vec<u8> = places(self.size).flat_map(|(x, y)| grey(self.format, picture(x, y))).collect();
        fill(self.gpu, &self.inputs.copies.depth, DXGI_FORMAT_R32_TYPELESS, render, &depth);
        fill(self.gpu, &self.inputs.copies.vectors, DXGI_FORMAT_R16G16_FLOAT, render, &vectors);
        fill(self.gpu, &self.picture, self.format, self.size, &picture);
    }

    fn records(&self, made: &Generation, into: &[ID3D12Resource], reset: bool) {
        let mut done = Ok(());
        // SAFETY: an open list; everything lives until it has run.
        self.gpu.run(|list| done = unsafe { made.record(list, &Work { picture: &self.picture, into, inputs: &self.inputs, reset }) });
        done.unwrap();
    }

    fn greys(&self, texture: &ID3D12Resource) -> Vec<f32> {
        greys(self.gpu, texture, self.format, self.size)
    }
}

#[test]
fn each_program_is_its_sources_and_signed() {
    for (pass, code) in PROGRAMS.iter().enumerate() {
        assert!(code.starts_with(b"DXBC") && code[4..20].iter().any(|&b| b != 0), "compiled with dxil.dll beside dxc.exe");
        let source = format!("#define PASS {pass}\n{}", include_str!("../../shaders/mvfg.hlsl"));
        let Some(again) = super::super::pipelines::tests::compiled("cs_6_0", &source) else { return };
        assert!(again == *code, "the program of pass {pass} is not this source's compile: make it again as its header says");
    }
}

#[test]
fn what_moves_is_on_its_way_in_each_picture_and_letters_stay() {
    let Some(gpu) = Gpu::get() else { return };
    for format in [SDR, HDR] {
        let frame = Frame::new(&gpu, format, SIZE, RENDER);
        let (made, into) = (frame.made(), frame.room(MOST as usize));
        frame.draws(0);
        frame.records(&made, &into[..1], true);
        for (moved, count) in [(1, 1), (2, 2), (3, 3), (4, 5)] {
            frame.draws(moved);
            frame.records(&made, &into[..count], false);
            for (n, picture) in into[..count].iter().enumerate() {
                let time = moved as f32 - 1.0 + (n + 1) as f32 / (count + 1) as f32;
                let got = frame.greys(picture);
                let light: Vec<_> = (0..SIZE[0] as usize).filter(|x| got[320 * SIZE[0] as usize + x] > 0.6).collect();
                let want = 300.0 + time * SQUARE as f32;
                let (from, to) = (light[0] as f32, light[light.len() - 1] as f32);
                let off = |by: f32, of: &dyn Fn(i32, i32) -> bool| {
                    let places = (0..SIZE[1] as i32).flat_map(|y| (0..SIZE[0] as i32).map(move |x| (x, y))).filter(|&(x, y)| of(x, y));
                    let far = |&(x, y): &(i32, i32)| (got[(y * SIZE[0] as i32 + x) as usize] - scene(x, y, time)).abs() > by;
                    let all: Vec<_> = places.collect();
                    (all.iter().filter(|p| far(p)).count(), all.len())
                };
                let (lost, all) = off(0.24, &|x, y| letters(x, y).is_some());
                // (What only just comes into the picture at its side nobody has seen before.)
                let (others, _) = off(0.08, &|x, y| letters(x, y).is_none() && !(595..637).contains(&y) && x > 2 * GROUND);
                println!("{format:?}, {} of {}: the square from {from} to {to} (it is at {want}); {lost} of {all} of the letters lost; {others} others are not as they are", n + 1, count + 1);
                assert!((from - want).abs() <= 2.0 && (to - want - 159.0).abs() <= 2.0, "{from} to {to}, not {want} to {}", want + 159.0);
                assert!(lost * 100 < all && others < 1500, "{lost} of {all} letters, {others} others");
            }
        }
    }
    let complaints = gpu.complaints();
    assert!(complaints.is_empty(), "{}", complaints.join(" | "));
}

/// The camera looks back at the car that is driven: the road goes away under its nose, where the car's shadow is, narrower than a step of the road.
#[test]
fn the_road_that_goes_under_a_car_leaves_its_shadow_dark() {
    let Some(gpu) = Gpu::get() else { return };
    let car = |x: i32, y: i32| (440..840).contains(&x) && (240..440).contains(&y);
    let grain = |x: i32, y: i32| {
        let n = x.wrapping_mul(374_761_393) ^ y.wrapping_mul(668_265_263);
        ((n ^ (n >> 13)).wrapping_mul(1_274_126_177) >> 16 & 7) as f32 / 255.0
    };
    for format in [SDR, HDR] {
        for (step, shadow) in [(48, 24), (96, 30), (144, 40)] {
            let shown = |frames: i32| {
                move |x: i32, y: i32| {
                    let lit = 0.45 + 2.0 * grain(x, y + frames * step);
                    match (car(x, y), (420..860).contains(&x) && (400..440 + shadow).contains(&y)) {
                        (true, _) => 0.8,
                        (_, true) => lit * 0.35,
                        _ => lit,
                    }
                }
            };
            let is = |x: i32, y: i32| if car(x, y) { (0.0125, [0, 0]) } else { (0.01, [0, -step]) };
            let frame = Frame::new(&gpu, format, SIZE, RENDER);
            let (made, into) = (frame.made(), frame.room(2));
            for n in 0..2 {
                frame.shows(&shown(n), &is);
                frame.records(&made, &into, n == 0);
            }
            for (n, picture) in into.iter().enumerate() {
                let got = frame.greys(picture);
                let places = (442..438 + shadow).flat_map(|y| (450..830).map(move |x| (x, y)));
                let lit = places.clone().filter(|&(x, y)| got[(y * SIZE[0] as i32 + x) as usize] > 0.3).count();
                println!("{format:?}, {} of 3, {step} a frame: {lit} of {} pixels of the shadow are lit road", n + 1, places.clone().count());
                assert!(lit * 100 < places.count(), "{step} a frame: {lit} pixels of lit road in the shadow");
            }
        }
    }
    let complaints = gpu.complaints();
    assert!(complaints.is_empty(), "{}", complaints.join(" | "));
}

#[test]
fn what_it_keeps_of_the_inputs_has_as_many_parts_as_they() {
    let Some(gpu) = Gpu::get() else { return };
    let mut frame = Frame::new(&gpu, SDR, SIZE, RENDER);
    let texture = |format, flags| {
        let desc = D3D12_RESOURCE_DESC1 { DepthOrArraySize: 2, MipLevels: 3, ..generate::plain(RENDER, format, flags) };
        generate::texture(&gpu.device, &desc).unwrap()
    };
    let depth = texture(DXGI_FORMAT_R32G8X24_TYPELESS, D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL);
    frame.inputs.copies = Arc::new(Copies::for_tests(depth, texture(DXGI_FORMAT_R16G16_FLOAT, D3D12_RESOURCE_FLAG_NONE)));
    let (made, into) = (frame.made(), frame.room(1));
    // SAFETY: a plain question.
    let parts = |t: &ID3D12Resource| unsafe { (t.GetDesc().DepthOrArraySize, t.GetDesc().MipLevels) };
    // (Copies of whole textures need it.)
    assert_eq!([parts(&made.before[1]), parts(&made.before[2])], [(2, 3); 2]);
    (0..2).for_each(|_| frame.records(&made, &into, false));
    let complaints = gpu.complaints();
    assert!(complaints.is_empty(), "{}", complaints.join(" | "));
}

/// Megabytes of the card's this program has.
fn has(gpu: &Gpu) -> i64 {
    // SAFETY: plain questions.
    unsafe {
        let factory: IDXGIFactory4 = CreateDXGIFactory1().unwrap();
        let adapter: IDXGIAdapter3 = factory.EnumAdapterByLuid(gpu.device.GetAdapterLuid()).unwrap();
        let mut said = DXGI_QUERY_VIDEO_MEMORY_INFO::default();
        adapter.QueryVideoMemoryInfo(0, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, &mut said).unwrap();
        (said.CurrentUsage >> 20) as i64
    }
}

#[test]
fn another_size_and_a_new_beginning_know_nothing_of_before() {
    let Some(gpu) = Gpu::get() else { return };
    for (size, render) in [(SIZE, RENDER), ([2560, 1440], [1280, 720]), (SIZE, RENDER), (SIZE, RENDER)] {
        let frame = Frame::new(&gpu, SDR, size, render);
        let into = frame.room(2);
        frame.draws(0);
        let first = has(&gpu);
        let made = frame.made();
        let takes = has(&gpu) - first;
        println!("{size:?}: {takes} MB more in use, {} MB by its own count", made.memory >> 20);
        assert!(takes.abs_diff((made.memory >> 20) as i64) <= 12, "{takes} MB");
        // The first has nothing before it, nor has one after a cut: each is the frame's own.
        for (moved, reset) in [(0, false), (1, false), (9, true)] {
            frame.draws(moved);
            frame.records(&made, &into, reset);
            let own = frame.greys(&frame.picture);
            assert_eq!(into.iter().all(|i| frame.greys(i) == own), moved != 1, "{moved}");
        }
        // Movements of another size than what was drawn: it says so, and makes nothing.
        let inputs = Inputs { copies: frame.inputs.copies.clone(), said: generate::Said { vectors_size: size, ..frame.inputs.said }, view: None, consumed: Default::default() };
        // SAFETY: an open list; everything lives until it has run.
        gpu.run(|list| assert!(unsafe { made.record(list, &Work { picture: &frame.picture, into: &into, inputs: &inputs, reset: false }) }.is_err()));
        drop(made);
        let left = has(&gpu) - first;
        assert!(left <= 4, "{left} MB stay");
    }
    let complaints = gpu.complaints();
    assert!(complaints.is_empty(), "{}", complaints.join(" | "));
}

/// How long the card is at it, and what it takes. `cargo test -- --ignored --nocapture what_it_costs`, with nothing else on the card.
#[test]
#[ignore = "measures"]
fn what_it_costs() {
    let Some(gpu) = Gpu::get() else { return };
    const TIMES: usize = 40;
    let desc = D3D12_QUERY_HEAP_DESC { Type: D3D12_QUERY_HEAP_TYPE_TIMESTAMP, Count: 2, NodeMask: 0 };
    let mut heap = None::<ID3D12QueryHeap>;
    // SAFETY: plain creations and questions.
    let rate = unsafe {
        gpu.device.CreateQueryHeap(&desc, &mut heap).unwrap();
        gpu.queue.GetTimestampFrequency().unwrap() as f64 / 1000.0
    };
    let (heap, answers) = (heap.unwrap(), committed(&gpu.device, D3D12_HEAP_TYPE_DEFAULT, 16, D3D12_RESOURCE_FLAG_NONE));
    for (size, render, format) in [([3840, 2160], [2560, 1440], SDR), ([3840, 2160], [1920, 1080], SDR), ([3840, 2160], [2560, 1440], HDR), ([2560, 1440], [1704, 960], SDR), ([2560, 1440], [1704, 960], HDR)] {
        let frame = Frame::new(&gpu, format, size, render);
        let begun = std::time::Instant::now();
        let made = frame.made();
        let begins = begun.elapsed().as_secs_f64() * 1000.0;
        let into = frame.room(MOST as usize);
        frame.draws(1);
        // (First so often that the card is awake.)
        for (round, count) in [3, 1, 2, 3, 5].into_iter().enumerate() {
            let mut times: Vec<f64> = (0..if round == 0 { 4 * TIMES } else { TIMES })
                .map(|_| {
                    let work = Work { picture: &frame.picture, into: &into[..count], inputs: &frame.inputs, reset: false };
                    // SAFETY: an open list; everything lives until it has run.
                    gpu.run(|list| unsafe {
                        list.EndQuery(&heap, D3D12_QUERY_TYPE_TIMESTAMP, 0);
                        made.record(list, &work).unwrap();
                        list.EndQuery(&heap, D3D12_QUERY_TYPE_TIMESTAMP, 1);
                        list.ResolveQueryData(&heap, D3D12_QUERY_TYPE_TIMESTAMP, 0, 2, &answers, 0);
                    });
                    let at = |n: u64| u64::from_le_bytes(gpu.read_buffer(&answers, n * 8, 8).try_into().unwrap());
                    (at(1) - at(0)) as f64 / rate
                })
                .collect();
            if round == 0 {
                continue;
            }
            times.sort_by(f64::total_cmp);
            let own = made.memory + count as u64 * u64::from(size[0] * size[1] * bytes(format));
            println!(
                "{size:?} from {render:?}, {format:?}, {}x: {:.2} ms of the card to a real frame (from {:.2} to {:.2}), {} MB with the pictures ({} without); begun in {begins:.0} ms",
                count + 1, times[TIMES / 2], times[0], times[TIMES - 1], own >> 20, made.memory >> 20
            );
        }
    }
}
