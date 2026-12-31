//! What the program takes out of a small picture and what it leaves, on this machine's card.
use super::super::super::generate;
use super::super::super::testgpu::{Gpu, committed};
use super::*;

const SIZE: [u32; 2] = [32, 24];
/// Half floats: one, two, minus one, minus nought, endless, not a number, the least there is, the most.
const ONE: u16 = 0x3C00;
const TWO: u16 = 0x4000;
const LESS: u16 = 0xBC00;
const NOUGHT: u16 = 0x8000;
const ENDLESS: u16 = 0x7C00;
const NOT: u16 = 0x7E00;
const LEAST: u16 = 0x0001;
const MOST: u16 = 0x7BFF;

#[test]
fn the_program_is_its_sources_and_signed() {
    assert!(PROGRAM.starts_with(b"DXBC") && PROGRAM[4..20].iter().any(|&b| b != 0), "compiled with dxil.dll beside dxc.exe");
    let Some(again) = super::super::super::pipelines::tests::compiled("cs_6_0", include_str!("../../shaders/fsr_clean.hlsl")) else { return };
    assert!(again == PROGRAM, "shaders/fsr_clean.dxil is not this source's compile: make it again as its header says");
}

#[test]
fn it_is_done_by_itself_only_where_the_card_is_amd_s_or_intel_s() {
    assert_eq!([None, Some("1"), Some(" 0 "), Some("")].map(|said| (wanted_by(said, true), wanted_by(said, false))), [(true, false), (true, true), (false, false), (true, false)]);
}

#[test]
fn what_was_found_is_said_once_and_seldom() {
    let long_ago = Instant::now().checked_sub(QUIET);
    assert!(tells([0; COUNTS], None) && (long_ago.is_none() || tells([1, 0, 0], long_ago)));
    assert!(!tells([9; COUNTS], Some(Instant::now())), "not again so soon");
    assert!(long_ago.is_none() || !tells([0; COUNTS], long_ago), "nothing is no news");
}

#[test]
fn only_what_is_no_light_and_no_movement_is_changed() {
    let Some(gpu) = Gpu::get() else { return };
    // (Rows are 256 bytes long: 32 points of the picture, 64 of the movements.)
    let at = |x: usize, y: usize| y * SIZE[0] as usize + x;
    let mut color: Vec<[u16; 4]> = (0..SIZE[0] * SIZE[1]).map(|n| [0x3800 + n as u16, 0x2E66, MOST, 0x3555]).collect();
    // A point alone, among points that are well but for one of less than nothing.
    for (x, y) in [(9, 9), (10, 9), (11, 9), (9, 10), (11, 10), (9, 11), (10, 11), (11, 11)] {
        color[at(x, y)] = [ONE, TWO, 0, ONE];
    }
    color[at(9, 9)] = [LESS, TWO, 0, ONE];
    color[at(10, 10)] = [ONE, NOT, ONE, ONE];
    // One with nothing well around it, in the corner.
    for (x, y) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
        color[at(x, y)] = [ENDLESS, NOT, 0xFC00, NOT];
    }
    color[at(20, 3)] = [LEAST, NOUGHT, 0, ONE];
    let mut vectors: Vec<[u16; 2]> = (0..SIZE[0] * SIZE[1]).map(|n| [0xB800 + n as u16, LEAST]).collect();
    vectors[at(4, 4)] = [ONE, NOT];
    vectors[at(31, 23)] = [ENDLESS, ONE];

    let textures = FORMATS.map(|f| generate::texture(&gpu.device, &generate::plain(SIZE, f, D3D12_RESOURCE_FLAG_NONE)).unwrap());
    let buffer = committed(&gpu.device, D3D12_HEAP_TYPE_DEFAULT, 256 * u64::from(SIZE[1]), D3D12_RESOURCE_FLAG_NONE);
    let rows = |bytes: Vec<u8>| bytes.chunks(bytes.len() / SIZE[1] as usize).flat_map(|row| row.iter().copied().chain([0; 256]).take(256).collect::<Vec<_>>()).collect::<Vec<u8>>();
    for (texture, format, bytes) in [(&textures[0], FORMATS[0], color.iter().flatten().flat_map(|v| v.to_le_bytes()).collect()), (&textures[1], FORMATS[1], vectors.iter().flatten().flat_map(|v| v.to_le_bytes()).collect())] {
        gpu.write_buffer(&buffer, 0, &rows(bytes));
        gpu.copy_rows(texture, &buffer, format, SIZE, 256, true);
        // SAFETY: an open list, a texture that is there.
        gpu.run(|list| unsafe { old(list, &[texture], D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COMMON) });
    }
    let mut kept = Kept::default();
    let mut ours = None;
    // (Until the counts were copied and read.)
    for _ in 0..EVERY + EVERY / 2 {
        gpu.run(|list| {
            textures.iter().for_each(|t| turn(list, t, Is::Home, Is::Read));
            let made = kept.record(&gpu.device, list, (&textures[0], FORMATS[0]), (&textures[1], FORMATS[1])).unwrap();
            home(list, &made);
            textures.iter().for_each(|t| turn(list, t, Is::Read, Is::Home));
            ours = Some(made);
        });
    }
    let ours = ours.unwrap();
    let words = |n: usize, long: usize| -> Vec<u16> {
        gpu.copy_rows(&ours[n], &buffer, FORMATS[n], SIZE, 256, false);
        let all = gpu.read_buffer(&buffer, 0, 256 * u64::from(SIZE[1]));
        all.chunks(256).flat_map(|row| row[..long].chunks(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect::<Vec<_>>()).collect()
    };
    let (light, moved) = (words(0, 256), words(1, 128));
    for (n, (got, was)) in light.chunks(4).zip(&color).enumerate() {
        let (x, y) = (n % SIZE[0] as usize, n / SIZE[0] as usize);
        match (x, y) {
            // (Seven ones and a nought: 0.875.)
            (10, 10) => assert_eq!(got, [0x3B00, TWO, 0, ONE]),
            (9, 9) => assert_eq!(got, [0, TWO, 0, ONE]),
            (0, 0) => assert_eq!(got, [MOST, 0, 0, ONE]),
            (0..=1, 0..=1) => assert!(got.iter().all(|v| v & 0x7C00 != 0x7C00 && v >> 15 == 0), "{x} {y}: {got:x?}"),
            _ => assert_eq!(got, was, "{x} {y}"),
        }
    }
    for (n, (got, was)) in moved.chunks(2).zip(&vectors).enumerate() {
        let bad = n == at(4, 4) || n == at(31, 23);
        assert_eq!(got, if bad { &[0, 0] } else { was }, "{n}");
    }
    assert_eq!(kept.before, (EVERY, [5, 1, 2].map(|n| n * EVERY)), "what was found in so many pictures");
    // Another size gets other textures, and those before stay for the lists on their way.
    let small = FORMATS.map(|f| texture(&gpu.device, [16, 8], f).unwrap());
    gpu.run(|list| {
        small.iter().for_each(|t| turn(list, t, Is::Home, Is::Read));
        let made = kept.record(&gpu.device, list, (&small[0], FORMATS[0]), (&small[1], FORMATS[1])).unwrap();
        home(list, &made);
        assert_eq!(made.each_ref().map(size), [[16, 8]; 2]);
        small.iter().for_each(|t| turn(list, t, Is::Read, Is::Home));
    });
    assert_eq!(kept.left.len(), 1);
    // Whoever goes to another upscaler does not keep them on the card.
    kept.sweep(Instant::now());
    assert!(kept.made.is_some() && kept.left.len() == 1);
    kept.sweep(Instant::now() + STAYS);
    assert!(kept.made.is_none() && kept.left.is_empty());
    assert!(kept.record(&gpu.device, &list_of_none(&gpu), (&small[1], FORMATS[1]), (&small[1], FORMATS[1])).is_err(), "a picture of another kind stays as it is");
    let complaints = gpu.complaints();
    assert!(complaints.is_empty(), "{}", complaints.join(" | "));
}

/// A list nothing is recorded into.
fn list_of_none(gpu: &Gpu) -> ID3D12GraphicsCommandList7 {
    let mut of = None;
    gpu.run(|list| of = Some(list.clone()));
    of.unwrap()
}
