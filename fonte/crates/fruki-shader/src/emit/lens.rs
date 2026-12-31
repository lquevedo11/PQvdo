//! `PS_LensDistortion` (`9932994fa054f8b4`), the lens of a scope, on pictures wider than 16:9.
//!
//! The program bends the picture inside a round mask and takes red, green and blue from three places. The mask is as wide as the picture at any
//! shape of it. The bending is not: it goes by the picture's height, inside a square as high as the picture, and holds a place beyond the square at
//! its edge. At 16:9 the mask ends before that. At 32:9 the square ends well inside the mask, and from there on one column is drawn over and over to
//! both sides, a different one for each colour: bright streaks in the scope.
//!
//! The rule takes a picture wider than 16:9 for one of 16:9 as wide as it is: the width the program reckons with is no more than 16/9 of the height,
//! and a point's distance from the middle up and down is made less by the same part before its radius is reckoned.
//!
//! ```text
//! 0x01f8  + v_mul_f32 v23, 1.78, v9      (v9: the height, v8: the width, s10: 1 / width)
//!         + v_min_f32 v8, v8, v23
//!         + v_mul_f32 v23, s10, v8       (1, or the part that is left of the width)
//! 0x0264  + v_mul_f32 v18, v18, v23      (before it is squared, for the first colour's radius)
//! 0x02d8  + v_mul_f32 v7, v7, v23        (and for the last one's)
//! ```
//!
//! v23 is no register of the program's own. At 16:9 and narrower the width stays as it is.

use super::{Container, by_hash};
use crate::native::{HwStage, NativeProgram, StageIo};

/// The program, by its container's hash.
const PROGRAM: u64 = 0x9932_994f_a054_f8b4;
/// Its code's size.
const CODE_BYTES: usize = 1088;
/// The widest shape the program is right for, a little more than 16/9: at 16:9 nothing is to change for a rounded number.
const WIDEST: f32 = 1.78;
/// What is put in, and before which place of the program.
const ADDED: [(usize, &[u32]); 3] = [
    (0x1f8, &[0x102E_12FF, WIDEST.to_bits(), 0x1E10_2F08, 0x102E_100A]),
    (0x264, &[0x1024_2F12]),
    (0x2d8, &[0x100E_2F07]),
];
/// What the program has at those places.
const FOUND: [u32; 3] = [0xd54b_0003, 0x0e24_2512, 0x0e0e_0f07];
/// The one branch that goes past them (`s_cbranch_execz`).
const BRANCH: usize = 0x14c;
const BRANCH_WORD: u32 = 0xbf88_0084;

fn word(code: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(code.get(at..at + 4)?.try_into().ok()?))
}

/// Puts the rule into `native` if `c` is the program; whether it did.
pub(super) fn apply(c: &Container, native: &mut NativeProgram) -> bool {
    by_hash::hash(c) == PROGRAM && native.stage == HwStage::Ps && put_in(native)
}

/// Whether program `hash` is the one.
pub fn has_wide_lens(hash: u64) -> bool {
    hash == PROGRAM
}

/// The words of the rule, where the code has the program's own around them.
fn put_in(native: &mut NativeProgram) -> bool {
    let code = &mut native.code;
    let known = code.len() == CODE_BYTES
        && word(code, BRANCH) == Some(BRANCH_WORD)
        && ADDED.iter().zip(FOUND).all(|(&(at, _), found)| word(code, at) == Some(found));
    if !known {
        return false;
    }
    let words = ADDED.iter().map(|(_, words)| words.len()).sum::<usize>() as u32;
    code[BRANCH..BRANCH + 4].copy_from_slice(&(BRANCH_WORD + words).to_le_bytes());
    // (From the last to the first: a place before is where it was.)
    for (at, words) in ADDED.iter().rev() {
        code.splice(at..at, words.iter().flat_map(|w| w.to_le_bytes()));
    }
    native.vgprs = native.vgprs.max(24);
    // The exports stand behind all of it.
    if let StageIo::Ps { patches, .. } = &mut native.io {
        patches.iter_mut().for_each(|p| p.offset += words);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gfx10;
    use crate::native::ExportPatch;

    /// A program of the size with its words where the rule looks for them, and nothing else of it.
    fn program() -> NativeProgram {
        let mut code: Vec<u8> =
            std::iter::repeat_n(0xbf80_0000u32, CODE_BYTES / 4 - 1).chain([0xbf81_0000]).flat_map(u32::to_le_bytes).collect();
        // (The first is an instruction of three words.)
        let whole = [(0x1f8, 0xd54b_0003), (0x1fc, 0x03fd_eb02), (0x200, 0x4040_0000), (0x264, 0x0e24_2512), (0x2d8, 0x0e0e_0f07), (BRANCH, BRANCH_WORD)];
        for (at, word) in whole {
            code[at..at + 4].copy_from_slice(&u32::to_le_bytes(word));
        }
        NativeProgram {
            stage: HwStage::Ps,
            wave64: true,
            vgprs: 23,
            layout: Vec::new(),
            used: Vec::new(),
            io: StageIo::Ps {
                inputs: Vec::new(),
                input_addr: 0,
                db_shader_control: 0,
                cb_shader_mask: 0xF,
                patches: vec![ExportPatch { mrt: 0, offset: 0x374 / 4, code: vec![0] }],
            },
            code,
        }
    }

    #[test]
    fn the_width_is_held_and_the_rest_moves_on() {
        let before = program();
        let mut after = program();
        assert!(put_in(&mut after));
        let text = |p: &NativeProgram| -> Vec<(usize, String)> {
            gfx10::decode(&p.code).unwrap().iter().map(|i| (i.offset, i.text(true))).collect()
        };
        let (was, now) = (text(&before), text(&after));
        let added: Vec<&str> = [0x1f8, 0x200, 0x204, 0x274, 0x2ec].map(|at| now.iter().find(|i| i.0 == at).unwrap().1.as_str()).to_vec();
        assert!(added[0].starts_with("v_mul_f32 v23, ") && added[0].ends_with(", v9"), "{}", added[0]);
        assert_eq!(added[1..], ["v_min_f32 v8, v8, v23", "v_mul_f32 v23, s10, v8", "v_mul_f32 v18, v18, v23", "v_mul_f32 v7, v7, v23"]);
        assert_eq!(now.len(), was.len() + 5);
        // The branch goes to the same instruction as before, and the export's place is the same one.
        let target = |p: &NativeProgram| BRANCH + 4 + 4 * (word(&p.code, BRANCH).unwrap() & 0xFFFF) as usize;
        assert_eq!((target(&before), target(&after)), (0x360, 0x378));
        let StageIo::Ps { patches, .. } = &after.io else { panic!() };
        assert_eq!(patches[0].offset, 0x38c / 4);
        assert_eq!(after.vgprs, 24);
        assert!(!put_in(&mut after), "once");
    }

    #[test]
    fn other_code_stays() {
        for at in [0x1f8, 0x264, 0x2d8, BRANCH] {
            let mut other = program();
            other.code[at] ^= 1;
            let was = other.clone();
            assert!(!put_in(&mut other));
            assert_eq!(other, was);
        }
    }

    /// The rule reckoned out: how far from the middle, as a part of the picture's width, the edge of the square lies, and the radius at a place.
    #[test]
    fn a_wide_picture_bends_as_one_of_16_to_9_does() {
        let held = |w: f32, h: f32| w.min(WIDEST * h);
        for (w, h) in [(1280., 720.), (1920., 1080.), (2560., 1440.), (3840., 2160.), (1920., 1200.), (1024., 768.)] {
            assert_eq!(held(w, h), w, "{w}x{h} as before");
        }
        let radius = |w: f32, h: f32, x: f32, y: f32| (x * held(w, h) / h).hypot(y / h * held(w, h) / w);
        // (Places in parts of the width, which the scope goes by.)
        for (x, y) in [(0.35, 0.), (0.2, 0.1), (0., 0.14)] {
            let usual = radius(2560., 1440., x, y * 2560.);
            for (w, h) in [(3440., 1440.), (5120., 1440.)] {
                assert!((radius(w, h, x, y * w) - usual).abs() < 0.002, "{w}x{h} at {x}, {y}");
            }
        }
    }
}
