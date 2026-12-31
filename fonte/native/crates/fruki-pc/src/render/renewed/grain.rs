//! The noise by which half-rough ground takes the light probes in place of a ray (`f0c91b4d2578f5bf`): why it takes the whole number of the frame.

/// The two sources: the native renderer's and Fruki Classic's.
const SOURCES: [&str; 2] = [
    include_str!("../../../../../../shaders/replace/f0c91b4d2578f5bf.compute.hlsl"),
    include_str!("../../../../../../shaders/replace/f0c91b4d2578f5bf.compute.rooted.hlsl"),
];

#[test]
fn both_sources_take_the_whole_number_of_the_frame() {
    for source in SOURCES {
        assert_eq!(source.matches("eval_ign(pCenter, (float)((frameIdx5504 + 4u) & 255u))").count(), 1);
        assert_eq!(source.matches("eval_ign(pCenter").count(), 1);
        for number in ["5.58823776f", "52.9829178f", "0.0671105608f", "0.00583714992f"] {
            assert!(source.contains(number), "{number}: `noise` is not the program's any more");
        }
    }
}

/// `eval_ign` at a pixel in a frame.
fn noise(x: f32, y: f32, frame: u32) -> f32 {
    let shift = 5.588_237_8 * frame as f32;
    (52.982_918 * (0.067_110_56 * (x + shift) + 0.005_837_15 * (y + shift)).fract()).fract()
}

/// The largest gap, over a block of pixels, between how much is to fade and the share of frames that pass it, when one frame in `stride` is seen, as one
/// place of a jitter that long sees them: what of the noise stands still on the screen.
fn worst_gap(stride: u32, read: fn(u32) -> u32) -> f32 {
    let mut worst = 0.0f32;
    for (x, y) in (0..64).flat_map(|y| (0..64).map(move |x| (x as f32 + 0.5, y as f32 + 0.5))) {
        for fade in [0.25, 0.5, 0.75] {
            let passes = (0..8).filter(|n| fade > noise(x, y, read(n * stride))).count();
            worst = worst.max((passes as f32 / 8.0 - fade).abs());
        }
    }
    worst
}

#[test]
fn the_noise_evens_out_to_the_fade_at_every_place_of_the_jitter() {
    for stride in [8, 16, 32] {
        let (eight, whole) = (worst_gap(stride, |frame| (frame & 7) + 4), worst_gap(stride, |frame| (frame + 4) & 255));
        assert!(eight >= 0.75, "{stride}: {eight}");
        assert!(whole <= 0.26, "{stride}: {whole}");
    }
}