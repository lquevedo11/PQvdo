//! What the upscaler gets of small pictures, on this machine's card.
use super::super::generate;
use super::super::testgpu::{Gpu, committed};
use super::*;

const SIZE: [u32; 2] = [64, 32];
const COLOUR: DXGI_FORMAT = DXGI_FORMAT_R16G16B16A16_FLOAT;
/// The bytes of a row of the picture, and of one of depths or movements.
const WIDE: u32 = 512;
/// Half floats: the grey of the picture, a hundred times that, and one (as alpha).
const GREY: u16 = 0x3400;
const BRIGHT: u16 = 0x4E40;
const ONE: u16 = 0x3C00;

#[test]
fn the_program_is_its_sources_and_signed() {
    assert!(PROGRAM.starts_with(b"DXBC") && PROGRAM[4..20].iter().any(|&b| b != 0), "compiled with dxil.dll beside dxc.exe");
    let Some(again) = super::super::pipelines::tests::compiled("cs_6_0", include_str!("../../shaders/calm.hlsl")) else { return };
    assert!(again == PROGRAM, "shaders/calm.dxil is not this source's compile: make it again as its header says");
}

/// A texture at home with these bytes, row by row.
fn filled(gpu: &Gpu, format: DXGI_FORMAT, rows: &[u8]) -> ID3D12Resource {
    let to = generate::texture(&gpu.device, &generate::plain(SIZE, format, D3D12_RESOURCE_FLAG_NONE)).unwrap();
    let buffer = committed(&gpu.device, D3D12_HEAP_TYPE_DEFAULT, rows.len() as u64, D3D12_RESOURCE_FLAG_NONE);
    gpu.write_buffer(&buffer, 0, rows);
    gpu.copy_rows(&to, &buffer, format, SIZE, WIDE, true);
    // SAFETY: an open list, a texture that is there.
    gpu.run(|list| unsafe { super::super::fsr::generated::old(list, &[&to], D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COMMON) });
    to
}

/// A picture of grey with these points bright, in half floats.
fn points(bright: &[(u32, u32)]) -> Vec<u16> {
    let of = |x, y| if bright.contains(&(x, y)) { [BRIGHT, GREY, 0, ONE] } else { [GREY, GREY, 0, ONE] };
    (0..SIZE[1]).flat_map(|y| (0..SIZE[0]).flat_map(move |x| of(x, y))).collect()
}

fn bytes(words: &[u16]) -> Vec<u8> {
    words.iter().flat_map(|w| w.to_le_bytes()).collect()
}

struct Looks {
    gpu: Gpu,
    depth: ID3D12Resource,
    vectors: ID3D12Resource,
    kept: Kept,
}

impl Looks {
    fn new(scale: f32) -> Option<Looks> {
        let gpu = Gpu::get()?;
        let row = |texel: &[u8], n: usize| texel.repeat(n);
        // (Rows of depths are half as long as they are apart.)
        let depths: Vec<u8> = (0..SIZE[1]).flat_map(|_| [row(&0.5f32.to_le_bytes(), 64), vec![0; 256]].concat()).collect();
        let moves: Vec<u8> = (0..SIZE[1]).flat_map(|_| row(&[scale.to_le_bytes(), 0f32.to_le_bytes()].concat(), 64)).collect();
        let (depth, vectors) = (filled(&gpu, DXGI_FORMAT_R32_FLOAT, &depths), filled(&gpu, DXGI_FORMAT_R32G32_FLOAT, &moves));
        Some(Looks { gpu, depth, vectors, kept: Kept::default() })
    }

    fn at(&mut self, picture: &[u16], reset: bool) -> Vec<u16> {
        let colour = filled(&self.gpu, COLOUR, &bytes(picture));
        let of = Picture { colour: (&colour, COLOUR), depth: &self.depth, vectors: &self.vectors, render: SIZE, scale: [1.0, 0.0], inverted: true, reset, exposure: 1.0 };
        let (kept, device) = (&mut self.kept, &self.gpu.device);
        let mut got = None;
        // (A test may stand still for longer than a picture before counts.)
        if let Some(used) = kept.made.as_mut().and_then(|m| m.used.as_mut()) {
            *used = Instant::now();
        }
        self.gpu.run(|list| got = Some(kept.record(device, list, &of).unwrap()));
        let buffer = committed(device, D3D12_HEAP_TYPE_DEFAULT, u64::from(WIDE * SIZE[1]), D3D12_RESOURCE_FLAG_NONE);
        self.gpu.copy_rows(&got.unwrap(), &buffer, COLOUR, SIZE, WIDE, false);
        self.gpu.read_buffer(&buffer, 0, u64::from(WIDE * SIZE[1])).as_chunks::<2>().0.iter().map(|b| u16::from_le_bytes(*b)).collect()
    }
}

fn texel(of: &[u16], x: u32, y: u32) -> [u16; 4] {
    of[4 * (y * SIZE[0] + x) as usize..][..4].try_into().unwrap()
}

/// Off by itself: nobody asks for it in the tests, so nothing is made.
#[test]
fn off_nothing_is_made() {
    let Some(looks) = Looks::new(0.0) else { return };
    let of = Picture { colour: (&looks.vectors, COLOUR), depth: &looks.depth, vectors: &looks.vectors, render: SIZE, scale: [1.0; 2], inverted: true, reset: false, exposure: 1.0 };
    looks.gpu.run(|list| assert!(record(&looks.gpu.device, list, &of).is_none()));
    frame();
    assert!(KEPT.lock().unwrap().is_none());
}

#[test]
fn a_lone_point_that_flashes_is_brought_down_and_nothing_else() {
    let Some(mut looks) = Looks::new(0.0) else { return };
    let (still, flash) = (points(&[]), points(&[(20, 10)]));
    for n in 0..5 {
        assert!(looks.at(&still, false) == still, "picture {n} has no such point");
    }
    let got = looks.at(&flash, false);
    let [r, g, b, a] = texel(&got, 20, 10);
    assert!(r < 0x4000 && r > GREY && g < GREY && b == 0 && a == ONE, "{r:x} {g:x} {b:x} {a:x}");
    let mut rest = got.clone();
    rest[4 * (10 * SIZE[0] + 20) as usize..][..4].copy_from_slice(&texel(&still, 20, 10));
    assert!(rest == still, "all else is as it was, to the bit");
    // A light that stays is let through after a few pictures.
    let through: Vec<bool> = (0..4).map(|_| looks.at(&flash, false) == flash).collect();
    assert_eq!(through, [false, false, false, true]);
    // A cut has no picture before it.
    looks.at(&still, true);
    assert!(looks.at(&flash, true) == flash);
    let complaints = looks.gpu.complaints();
    assert!(complaints.is_empty(), "{}", complaints.join(" | "));
}

#[test]
fn a_light_that_comes_on_over_more_than_a_point_shows_at_once() {
    let Some(mut looks) = Looks::new(0.0) else { return };
    looks.at(&points(&[]), false);
    let lit = points(&(0..5).flat_map(|y| (0..5).map(move |x| (30 + x, 12 + y))).collect::<Vec<_>>());
    let got = looks.at(&lit, false);
    // (Its rim is let through some pictures later, as a point is.)
    for (x, y) in (31..34).flat_map(|x| (13..16).map(move |y| (x, y))) {
        assert_eq!(texel(&got, x, y), texel(&lit, x, y), "{x} {y}");
    }
    assert_ne!(texel(&got, 30, 12), texel(&lit, 30, 12));
}

/// Everything goes four pixels to the right in a picture (the vectors say where it was): a light that moves with it is no point that flashes.
#[test]
fn a_light_that_moves_is_looked_for_where_it_was() {
    let Some(mut looks) = Looks::new(-4.0) else { return };
    looks.at(&points(&[(20, 10)]), true);
    let moved = points(&[(24, 10)]);
    assert!(looks.at(&moved, false) == moved);
    let elsewhere = points(&[(40, 10)]);
    assert_ne!(texel(&looks.at(&elsewhere, false), 40, 10), texel(&elsewhere, 40, 10));
}

#[test]
fn what_no_picture_needs_any_more_goes() {
    let Some(mut looks) = Looks::new(0.0) else { return };
    looks.at(&points(&[]), false);
    let colour = texture(&looks.gpu.device, [32, 16], COLOUR).unwrap();
    let of = Picture { colour: (&colour, COLOUR), depth: &looks.depth, vectors: &looks.vectors, render: SIZE, scale: [1.0; 2], inverted: true, reset: false, exposure: 0.0 };
    let (kept, device) = (&mut looks.kept, &looks.gpu.device);
    looks.gpu.run(|list| drop(kept.record(device, list, &of).unwrap()));
    // Another size gets others, and those before stay for the lists on their way.
    assert!(kept.left.len() == 1 && kept.made.as_ref().is_some_and(|m| m.render == [32, 16] && m.now == 1));
    kept.sweep(Instant::now());
    assert!(kept.made.is_some() && kept.left.len() == 1);
    kept.sweep(Instant::now() + STAYS);
    assert!(kept.made.is_none() && kept.left.is_empty());
}