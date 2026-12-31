//! Strands of hair no wider than one drawn pixel, and hair that is not blurred close by, where the renderer asks for it.
//!
//! `VS_HairStrandGeometry` (`1df91ec81a678fd0`) draws a strand as a ribbon of two drawn pixels at least (a centimetre at most), and says how much of
//! that width the strand covers; the pixel program thins it out by an even pattern of dots. `PS_SingleDrawBlurLowMaskUpscale2x`
//! (`3c0e984537499224`) then blurs all hair behind the upscaler, for the dots of the title's own. What DLSS makes of such ribbons is soft, with small
//! regular waves in it, and the blur smears it once more.
//!
//! Both programs ask the renderer how wide a strand is to be at least, as a part of those two pixels ([`USER_STRANDS`], a float; nought: as the
//! title has it). Asked for a half,
//!
//! * a strand is one pixel wide, and as much more of it is there; one that covers more stays as wide as it covers, so hair is as dense as before;
//! * hair is blurred by how large it is drawn: none of it down to [`FROM`] pixels to a metre, from there on wider, as far as [`WHOLE`], where the
//!   bell is [`WIDTH`] of a drawn pixel. Small locks are where the dots' lines are plainer than the strands.
//!
//! One without the other gains little. Both are LarpSandwich Native's (MochaMishu; `strands` and `hair` in its `tools/pack`, GPL-3.0), which found this
//! out and measured it; here they are the same reckoning in the console's own instructions, put in before the program is converted.
//!
//! The word comes from an instruction that is put in for it: the whole number of [`ONE`], whose bits are those of 1.0. The lowering takes the
//! renderer's answer for it (`lower::with_told`).

use super::{Container, by_hash};
use crate::native::{HwStage, NativeProgram, StageIo};

const STRANDS: u64 = 0x1df9_1ec8_1a67_8fd0;
const BLUR: u64 = 0x3c0e_9845_3749_9224;

/// How large hair is drawn, in drawn pixels to a metre: down to the first it is not blurred, from the second on as wide as it gets.
const FROM: f32 = 420.0;
const WHOLE: f32 = 240.0;
const WIDTH: f32 = 0.5;
/// 1,065,353,216, the number with the bits of 1.0.
const ONE: f32 = 1_065_353_216.0;

const LIT: u32 = 255;
const VCC: u32 = 106;
const CLAMP: u32 = 1 << 15;
const HALF: u32 = 240;
const F1: u32 = 242;
const F_2: u32 = 245;
const fn v(n: u32) -> u32 {
    256 + n
}
const fn vop1(op: u32, to: u32, a: u32) -> u32 {
    0x7E00_0000 | to << 17 | op << 9 | a
}
/// `b` is a vector register's number.
const fn vop2(op: u32, to: u32, a: u32, b: u32) -> u32 {
    op << 25 | to << 17 | b << 9 | a
}
const fn vop3(op: u32, to: u32) -> u32 {
    0xD400_0000 | op << 16 | to
}
const fn of(a: u32, b: u32, c: u32) -> u32 {
    a | b << 9 | c << 18
}
const MOV: u32 = 0x01;
const TO_U32: u32 = 0x07;
const BYTE_1: u32 = 0x12;
const RCP: u32 = 0x2A;
const CNDMASK: u32 = 1;
const SUB: u32 = 4;
const MUL: u32 = 8;
const MAX: u32 = 0x10;
const FMA: u32 = 0x14B;
/// The two-operand ones in the long form.
const LONG: u32 = 0x100;
const WAIT_FOR_CONSTANTS: u32 = 0xBF8C_C07F;

/// Words `put` in place of the program's own `has` at `at`.
struct Edit {
    at: usize,
    has: &'static [u32],
    put: Vec<u32>,
}

struct Rule {
    bytes: usize,
    edits: Vec<Edit>,
    /// Branches (`s_cbranch_execz`) past all of them, with their words.
    branches: &'static [(usize, u32)],
    vgprs: u16,
}

/// v7: the width the strand covers; v8: the least there is; v11: the width it is drawn with. s42: where the byte is that tells how much more hair grows
/// behind it, v2 the size of a picture's half at a metre, both for v2 of the end (`more`). v24 to v27 and s44 are free.
fn strands() -> Rule {
    Rule {
        bytes: 1856,
        edits: vec![
            Edit {
                at: 0x568,
                has: &[0x2016_1107, 0x7E10_5508],
                put: vec![
                    0xF420_0B08, 0x5400_0000, WAIT_FOR_CONSTANTS, // s_buffer_load_dword s44, s[16:19], s42 (as the program does later)
                    vop1(TO_U32, 24, LIT), ONE.to_bits(), // the part
                    vop1(BYTE_1, 25, 44),
                    vop2(MUL, 26, LIT, 2), 0x4034_B4B5,
                    vop3(FMA, 25), of(v(26), v(25), F1), // more
                    vop2(MUL, 26, v(24), 8), // least * part
                    vop2(MAX, 11, v(7), 8), // the title's width
                    vop1(RCP, 8, v(8)),
                    vop3(LONG + MUL, 27) | CLAMP, of(v(7), v(8), 0),
                    vop3(LONG + MUL, 27) | CLAMP, of(v(25), v(27), 0),
                    vop2(MUL, 27, v(11), 27), // what it covers
                    vop2(MAX, 11, v(27), 26), // and the width for it
                    vop1(RCP, 26, v(11)),
                    vop3(LONG + MUL, 24) | CLAMP, of(v(27), v(26), 0), // the share of that
                ],
            },
            // How much of the strand is there, on its way out.
            Edit { at: 0x664, has: &[0xD507_8003, 0x0002_0702], put: vec![vop1(MOV, 3, v(24))] },
        ],
        branches: &[],
        vgprs: 28,
    }
}

/// v5: first the drawn picture's height, then the blur's spread, squared, then how much of the blurred picture a pixel takes. v8: how many metres the
/// camera sees from its middle up, at the hair. v31 to v33 are free.
fn blur() -> Rule {
    Rule {
        bytes: 2496,
        edits: vec![
            Edit { at: 0x378, has: &[], put: vec![vop1(MOV, 31, v(5))] },
            Edit { at: 0x3d0, has: &[], put: vec![vop1(MOV, 32, v(8))] },
            Edit {
                at: 0x3f4,
                has: &[],
                put: vec![
                    vop1(TO_U32, 33, LIT), ONE.to_bits(), // the part
                    vop2(MAX, 32, LIT, 32), 0.001f32.to_bits(),
                    vop1(RCP, 32, v(32)),
                    vop2(MUL, 31, HALF, 31),
                    vop2(MUL, 31, v(31), 32), // pixels to a metre
                    vop2(SUB, 31, LIT, 31), FROM.to_bits(),
                    vop3(LONG + MUL, 31) | CLAMP, of(LIT, v(31), 0), (1.0 / (FROM - WHOLE)).to_bits(), // the way from the one size to the other
                    vop3(FMA, 32), of(v(31), F_2, LIT), 3f32.to_bits(),
                    vop2(MUL, 32, v(31), 32),
                    vop2(MUL, 32, v(31), 32),
                    vop2(MUL, 32, LIT, 32), WIDTH.to_bits(),
                    vop2(MUL, 32, v(32), 32),
                    0x7C08_0000 | 33 << 9 | F1, // v_cmp_gt_f32 vcc, 1.0, v33: asked for narrow strands
                    vop2(CNDMASK, 5, v(5), 32),
                    vop2(CNDMASK, 31, F1, 31),
                ],
            },
            // Nothing of the blurred picture where it is not blurred: the program goes past the blur then.
            Edit { at: 0x414, has: &[], put: vec![0x7C02_0000 | 31 << 9 | 128, vop2(CNDMASK, 5, 128, 5)] },
        ],
        branches: &[(0x0e0, 0xBF88_020E), (0x364, 0xBF88_016D)],
        vgprs: 34,
    }
}

/// What the program has at the places where something is only put in.
const FOUND: [(usize, u32); 4] = [(0x378, 0x0E0A_0AFF), (0x3d0, 0x2010_10FF), (0x3f4, 0x200A_0AFF), (0x414, 0x7C26_0AFF)];

fn word(code: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(code.get(at..at + 4)?.try_into().ok()?))
}

/// Puts the rule into `native` if `c` is one of the programs: the place where the renderer's word is asked for.
pub(super) fn apply(c: &Container, native: &mut NativeProgram) -> Option<usize> {
    match (by_hash::hash(c), native.stage) {
        (STRANDS, HwStage::Vs) => put_in(native, &strands(), &[]),
        (BLUR, HwStage::Ps) => put_in(native, &blur(), &FOUND),
        _ => None,
    }
}

/// Whether program `hash` is one of them.
pub fn has_told_strands(hash: u64) -> bool {
    [STRANDS, BLUR].contains(&hash)
}

fn put_in(native: &mut NativeProgram, rule: &Rule, found: &[(usize, u32)]) -> Option<usize> {
    let code = &mut native.code;
    let known = code.len() == rule.bytes
        && found.iter().chain(rule.branches).all(|&(at, is)| word(code, at) == Some(is))
        && rule.edits.iter().all(|e| e.has.iter().enumerate().all(|(i, &is)| word(code, e.at + 4 * i) == Some(is)));
    if !known {
        return None;
    }
    let more: isize = rule.edits.iter().map(|e| e.put.len() as isize - e.has.len() as isize).sum();
    for &(at, is) in rule.branches {
        code[at..at + 4].copy_from_slice(&is.wrapping_add_signed(more as i32).to_le_bytes());
    }
    // (From the last to the first: a place before is where it was.)
    for e in rule.edits.iter().rev() {
        code.splice(e.at..e.at + 4 * e.has.len(), e.put.iter().flat_map(|w| w.to_le_bytes()));
    }
    native.vgprs = native.vgprs.max(rule.vgprs);
    // The exports stand behind all of it.
    if let StageIo::Ps { patches, .. } = &mut native.io {
        patches.iter_mut().for_each(|p| p.offset = p.offset.wrapping_add_signed(more as i32));
    }
    let mut moved = 0;
    for e in &rule.edits {
        if let Some(i) = e.put.windows(2).position(|w| w[0] & 0xFE01_FFFF == vop1(TO_U32, 0, LIT) && w[1] == ONE.to_bits()) {
            return Some((e.at as isize + moved + 4 * i as isize) as usize);
        }
        moved += 4 * (e.put.len() as isize - e.has.len() as isize);
    }
    None
}

/// For tests: what is put in for a strand's width, without its load of the byte in s44, and for the blur's spread; for a part asked for.
#[cfg(test)]
pub(super) fn pieces(part: f32) -> (Vec<u32>, Vec<u32>) {
    let told = |mut words: Vec<u32>| {
        let one = words.iter().position(|&w| w == ONE.to_bits()).unwrap();
        words[one - 1] ^= (TO_U32 ^ MOV) << 9;
        words[one] = part.to_bits();
        words
    };
    (told(strands().edits[0].put[3..].to_vec()), told(blur().edits[2].put.clone()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gfx10;
    use crate::native::ExportPatch;

    /// A program of the size with its words where the rule looks for them, and nothing else of it.
    fn program(rule: &Rule, found: &[(usize, u32)], stage: HwStage) -> NativeProgram {
        let mut code: Vec<u8> = std::iter::repeat_n(0xbf80_0000u32, rule.bytes / 4 - 1).chain([0xbf81_0000]).flat_map(u32::to_le_bytes).collect();
        let own = rule.edits.iter().flat_map(|e| e.has.iter().enumerate().map(|(i, &w)| (e.at + 4 * i, w)));
        for (at, word) in own.chain(found.iter().chain(rule.branches).copied()) {
            code[at..at + 4].copy_from_slice(&word.to_le_bytes());
        }
        let patches = vec![ExportPatch { mrt: 0, offset: 0x930 / 4, code: vec![0] }];
        let io = match stage {
            HwStage::Ps => StageIo::Ps { inputs: Vec::new(), input_addr: 0, db_shader_control: 0, cb_shader_mask: 0xF, patches },
            _ => StageIo::Vs { inputs: Vec::new(), outputs: Vec::new() },
        };
        NativeProgram { stage, wave64: true, vgprs: 24, layout: Vec::new(), used: Vec::new(), io, code }
    }

    fn text(p: &NativeProgram) -> Vec<(usize, String)> {
        gfx10::decode(&p.code).unwrap().iter().map(|i| (i.offset, i.text(true))).collect()
    }

    #[test]
    fn a_strands_width_and_share_are_reckoned_anew() {
        let mut p = program(&strands(), &[], HwStage::Vs);
        let told = put_in(&mut p, &strands(), &[]).unwrap();
        let now = text(&p);
        let first = now.iter().position(|i| i.0 == 0x568).unwrap();
        let new: Vec<&str> = now[first..first + 17].iter().map(|i| i.1.as_str()).collect();
        assert_eq!(now[first + 2].0, told);
        assert_eq!(
            new,
            [
                "s_buffer_load_dword s44, s[16:19], s42",
                "s_waitcnt lgkmcnt(0)",
                "v_cvt_u32_f32 v24, lit(0x4e7e0000)",
                "v_cvt_f32_ubyte1 v25, s44",
                "v_mul_f32 v26, lit(0x4034b4b5), v2",
                "v_fma_f32 v25, v26, v25, 1.0",
                "v_mul_f32 v26, v24, v8",
                "v_max_f32 v11, v7, v8",
                "v_rcp_f32 v8, v8",
                "v_mul_f32 v27, v7, v8 clamp",
                "v_mul_f32 v27, v25, v27 clamp",
                "v_mul_f32 v27, v11, v27",
                "v_max_f32 v11, v27, v26",
                "v_rcp_f32 v26, v11",
                "v_mul_f32 v24, v27, v26 clamp",
                "s_nop 0x0000",
                "s_nop 0x0000",
            ]
        );
        assert_eq!(now.iter().filter(|i| i.1 == "v_mov_b32 v3, v24").count(), 1);
        assert_eq!(p.vgprs, 28);
        assert!(put_in(&mut p, &strands(), &[]).is_none(), "once");
    }

    #[test]
    fn the_blurs_branches_and_exports_move_with_it() {
        let before = program(&blur(), &FOUND, HwStage::Ps);
        let mut p = before.clone();
        let told = put_in(&mut p, &blur(), &FOUND).unwrap();
        let more = p.code.len() - before.code.len();
        let now = text(&p);
        assert_eq!(now.iter().find(|i| i.0 == told).unwrap().1, "v_cvt_u32_f32 v33, lit(0x4e7e0000)");
        for line in [
            "v_mov_b32 v31, v5",
            "v_mov_b32 v32, v8",
            "v_max_f32 v32, lit(0x3a83126f), v32",
            "v_mul_f32 v31, 0.5, v31",
            "v_sub_f32 v31, lit(0x43d20000), v31",
            "v_fma_f32 v32, v31, -2.0, lit(0x40400000)",
            "v_cmp_gt_f32 vcc, 1.0, v33",
            "v_cndmask_b32 v5, v5, v32, vcc",
            "v_cndmask_b32 v31, 1.0, v31, vcc",
            "v_cmp_lt_f32 vcc, 0, v31",
            "v_cndmask_b32 v5, 0, v5, vcc",
        ] {
            assert_eq!(now.iter().filter(|i| i.1 == line).count(), 1, "{line}\n{now:?}");
        }
        for (at, is) in blur().branches {
            let to = |code: &[u8]| at + 4 + 4 * (word(code, *at).unwrap() & 0xFFFF) as usize;
            assert_eq!((to(&before.code), to(&p.code)), (0x91c, 0x91c + more), "{is:#x}");
        }
        let StageIo::Ps { patches, .. } = &p.io else { panic!() };
        assert_eq!(patches[0].offset as usize, (0x930 + more) / 4);
        assert_eq!(p.vgprs, 34);
    }

    #[test]
    fn other_code_stays() {
        for at in [0x568, 0x56c, 0x664, 0x668] {
            let mut other = program(&strands(), &[], HwStage::Vs);
            other.code[at] ^= 1;
            let was = other.clone();
            assert!(put_in(&mut other, &strands(), &[]).is_none() && other == was);
        }
        for at in [0x378, 0x3d0, 0x3f4, 0x414, 0x0e0, 0x364] {
            let mut other = program(&blur(), &FOUND, HwStage::Ps);
            other.code[at] ^= 1;
            let was = other.clone();
            assert!(put_in(&mut other, &blur(), &FOUND).is_none() && other == was);
        }
    }

    /// The very programs, as `<hash>.bin` in the folder `FRUKI_MOTOR_TEST_STRANDS` names: both take the rule and are translated, with one word more each.
    #[test]
    #[ignore = "wants the title's programs"]
    fn both_programs_take_it() {
        let folder = std::path::PathBuf::from(std::env::var_os("FRUKI_MOTOR_TEST_STRANDS").unwrap());
        for hash in [STRANDS, BLUR] {
            let bytes = std::fs::read(folder.join(format!("{hash:016x}.bin"))).unwrap();
            let c = Container::parse(&bytes).unwrap();
            let mut native = crate::emit::translated_program(&c).unwrap();
            println!("{hash:016x}: {} bytes, {} vgprs, {:?}", native.code.len(), native.vgprs, native.stage);
            let told = apply(&c, &mut native).expect("the rule");
            let lines = text(&native);
            println!("{}", lines.iter().filter(|l| (told.saturating_sub(24)..told + 120).contains(&l.0)).map(|l| format!("{:04x} {}\n", l.0, l.1)).collect::<String>());
            let shader = crate::emit::translate(&bytes).unwrap();
            let asks = shader.user_data.iter().filter(|u| u.root == crate::RootType::Other(crate::emit::USER_STRANDS)).count();
            assert_eq!(asks, 1, "{:?}", shader.user_data);
        }
    }
}
