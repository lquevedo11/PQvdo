//! What is made otherwise for one maker's cards ([`super::set_intel`], [`super::set_radeon`]), and that nobody else's programs change by it. After
//! OreoFR (Mandy), GPL-3.0-or-later.
//!
//! The pixel program here kills one pixel of each quad in whole-quad mode, as the title's see-through surfaces do, and adds a number up over the quad.

use super::container::SigElement;
use super::{Kills, LEAVE_AT_THE_KILL, Radeon, TEST_INTEL, TEST_RADEON, kills, lower, shader, validator};
use crate::native::{NativeProgram, StageIo};
use crate::{HwStage, io, ir, resource, structure};

const V: u32 = 256;
const EXEC: u32 = 126;
/// No program's of the title.
const ANY: u64 = 1;

const fn sop1(op: u32, sdst: u32, ssrc: u32) -> u32 {
    0xBE80_0000 | sdst << 16 | op << 8 | ssrc
}

const fn sop2(op: u32, sdst: u32, s0: u32, s1: u32) -> u32 {
    0x8000_0000 | op << 23 | sdst << 16 | s1 << 8 | s0
}

const fn vop1(op: u32, vdst: u32, src0: u32) -> u32 {
    0x7E00_0000 | vdst << 17 | op << 9 | src0
}

const fn vop2(op: u32, vdst: u32, vsrc1: u32, src0: u32) -> u32 {
    op << 25 | vdst << 17 | vsrc1 << 9 | src0
}

/// `v_mov_b32_dpp vdst, vsrc quad_perm:<pick> bound_ctrl:1 fi:1`.
const fn quad(vdst: u32, vsrc: u32, pick: u32) -> [u32; 2] {
    [vop1(0x01, vdst, 0xFA), 0xFF00_0000 | 0b11 << 18 | pick << 8 | vsrc]
}

/// A pixel program that has its pixel's x as a number in `v7`, kills the pixels whose x and y are both odd, and has `behind` run by those that go
/// on and `before` by all. The target gets `v7`.
fn killing(before: &[u32], behind: &[u32]) -> NativeProgram {
    let end = [sop2(0x0E, EXEC, EXEC, 4), 0xF800_180F, 0x0707_0707, 0xBF81_0000]; // s_and_b32 exec_lo, exec_lo, s4; exp mrt0 done vm; s_endpgm
    let mut words = vec![
        sop1(0x03, 4, EXEC),    // s_mov_b32 s4, exec_lo
        sop1(0x09, EXEC, EXEC), // s_wqm_b32 exec_lo, exec_lo
        vop1(0x07, 4, V + 2),   // v_cvt_u32_f32 v4, v2 (the pixel's x)
        vop1(0x07, 5, V + 3),   // v_cvt_u32_f32 v5, v3 (its y)
        vop1(0x06, 7, V + 4),   // v_cvt_f32_u32 v7, v4
    ];
    words.extend(before);
    words.extend([
        vop2(0x1B, 6, 4, V + 5),                             // v_and_b32 v6, v5, v4
        vop2(0x1B, 6, 6, 0x81),                              // v_and_b32 v6, 1, v6
        sop1(0x03, 0, EXEC),                                 // s_mov_b32 s0, exec_lo
        0x7C00_0000 | 0xD2 << 17 | 6 << 9 | 0x81,            // v_cmpx_eq_u32 1, v6
        sop2(0x14, 4, 4, EXEC),                              // s_andn2_b32 s4, s4, exec_lo
        0xBF84_0000 | (2 + behind.len() + end.len()) as u32, // s_cbranch_scc0 dead
        sop1(0x09, 1, 4),                                    // s_wqm_b32 s1, s4
        sop2(0x0E, EXEC, 0, 1),                              // s_and_b32 exec_lo, s0, s1
    ]);
    words.extend(behind);
    words.extend(end);
    words.extend([sop1(0x03, EXEC, 4), 0xF800_1890, 0, 0xBF81_0000]); // dead: s_mov_b32 exec_lo, s4; exp null done vm; s_endpgm
    NativeProgram {
        stage: HwStage::Ps,
        wave64: false,
        vgprs: 12,
        layout: Vec::new(),
        used: Vec::new(),
        // (i and j in v0 and v1, the pixel's place in v2 and v3.)
        io: StageIo::Ps { inputs: Vec::new(), input_addr: 0x302, db_shader_control: 0, cb_shader_mask: 0xF, patches: Vec::new() },
        code: words.iter().flat_map(|w| w.to_le_bytes()).collect(),
    }
}

/// `v7` added up over the quad.
fn quad_sum() -> Vec<u32> {
    let mut words = quad(8, 7, 0xB1).to_vec();
    words.push(vop2(0x03, 8, 8, V + 7)); // v_add_f32 v8, v7, v8
    words.extend(quad(9, 8, 0x4E));
    words.push(vop2(0x03, 7, 9, V + 8)); // v_add_f32 v7, v8, v9
    words
}

fn built(native: &NativeProgram) -> ir::Program {
    ir::build(&native.code, native.wave64, native.vgprs).expect("ir::build")
}

/// One of Intel's, one of AMD's, or neither.
fn on<R>(intel: bool, radeon: Option<Radeon>, f: impl FnOnce() -> R) -> R {
    TEST_INTEL.set(Some(intel));
    TEST_RADEON.set(radeon);
    let out = f();
    TEST_INTEL.set(None);
    TEST_RADEON.set(None);
    out
}

/// The program as [`super::translate_built`] makes it on the card [`on`] says: its code, and what it was made of. Microsoft's validator looks at it
/// where there is one.
fn made(native: &NativeProgram, hash: u64) -> (Vec<u8>, Vec<String>) {
    let p = built(native);
    let row = |name: &str, kind, interp| SigElement { name: name.into(), index: 0, kind, comp: 9, interp, row: Some(0), col: 0, cols: 4, usage: 0, half: false };
    let one = || {
        let st = structure::structure(&p).expect("structure");
        let res = resource::track(&p, &native.layout, native.stage, Some(&st)).expect("resource::track");
        let io = io::raise(&p, native).expect("io::raise");
        let (inputs, outputs) = (vec![row("SV_Position", 3, 4)], vec![row("SV_Target", 16, 0)]);
        lower::lower(&lower::Parts { native, p: &p, st: &st, io: &io, res: &res, inputs, outputs, prims: Vec::new(), mesh_stride: 0 }).expect("lower")
    };
    let (lowered, ops) = shader::recording(|| match kills(hash, &p) {
        Kills::AskTheirQuad => one(),
        Kills::Leave => structure::without_live_quads(one),
        Kills::GoOn => lower::with_kills_going_on(one),
    });
    if let Ok(mut v) = validator::Validator::load(validator::Validator::default_path().as_deref()) {
        v.validate(&mut lowered.dxil.clone()).expect("DXIL validation failed");
    }
    (lowered.dxil, ops)
}

fn count(ops: &[String], what: &str) -> usize {
    ops.iter().filter(|o| o.contains(what)).count()
}

/// No lane asks its quad on an Intel card. Where the quad is read behind the kill none leaves before that; else the killed ones leave.
#[test]
fn killed_lanes_do_not_ask_their_quad_on_an_intel_card() {
    let (behind, before) = (killing(&[], &quad_sum()), killing(&quad_sum(), &[]));
    assert!(lower::reads_quad_behind_a_kill(&built(&behind)) && !lower::reads_quad_behind_a_kill(&built(&before)));
    let does = |hash, intel, radeon| [&behind, &before].map(|native| on(intel, radeon, || kills(hash, &built(native))));
    assert_eq!(does(ANY, true, None), [Kills::GoOn, Kills::Leave]);

    for native in [&behind, &before] {
        let (code, ops) = on(true, None, || made(native, ANY));
        assert_eq!((count(&ops, "isHelperLane"), count(&ops, "quadReadLaneAt")), (0, 0), "{ops:#?}");
        let (usual, asks) = on(false, None, || made(native, ANY));
        assert!(count(&asks, "isHelperLane") > 0 && usual != code, "{asks:#?}");
    }
    let (_, ops) = on(true, None, || made(&behind, ANY));
    let (last, discard) = (ops.iter().rposition(|o| o.contains("quad")), ops.iter().position(|o| o.contains("discard")));
    assert!(last.is_some() && last < discard, "{ops:#?}");

    // As before: everybody else's, of whatever kind the card is.
    assert_eq!(does(ANY, false, None), [Kills::AskTheirQuad; 2]);
    for (radeon, any, named) in [
        (Radeon::Rdna2, Kills::Leave, Kills::Leave),
        (Radeon::Rdna2GoingOn, Kills::GoOn, Kills::Leave),
        (Radeon::Later, Kills::GoOn, Kills::Leave),
        (Radeon::LaterGoingOn, Kills::GoOn, Kills::GoOn),
    ] {
        assert_eq!(does(ANY, false, Some(radeon)), [any; 2], "{radeon:?}");
        assert_eq!(does(LEAVE_AT_THE_KILL[0], false, Some(radeon)), [Kills::Leave; 2], "{radeon:?}");
        for &hash in &LEAVE_AT_THE_KILL[1..] {
            assert_eq!(does(hash, false, Some(radeon)), [named; 2], "{radeon:?}, {hash:#018x}");
        }
    }
}

/// Bytes from several distances are taken one by one on an Intel card, and give the console's word; what moves by one distance, or repeats a sign,
/// is made as for every other card.
#[cfg(windows)]
#[test]
fn bytes_put_together_apart_give_the_same_word() {
    use super::buffer_tests::gpu::{build_valu_cs, run_cases};
    let model = |a: u32, b: u32, sel: u32| {
        (0..4).fold(0, |sum, i| {
            let byte = match sel >> (8 * i) & 0xff {
                pick @ 0..=3 => b >> (8 * pick) & 0xff,
                pick @ 4..=7 => a >> (8 * (pick - 4)) & 0xff,
                12 => 0,
                13.. => 0xff,
                sign => 0xff * ([b, a][(sign as usize - 8) / 2] >> [15, 31][sign as usize % 2] & 1),
            };
            sum | byte << (8 * i)
        })
    };
    let cases = [[0x8142_a3c4, 0x1526_f7e8, 0, 0], [0, u32::MAX, 0, 0], [0x0102_0304, 0x7f80_ff00, 0, 0]];
    for (sel, apart) in [
        (0x0001_0203, 4), // the bytes of src1 the other way round
        (0x0405_0607, 4),
        (0x0504_0706, 4),
        (0x0c02_0406, 3),
        (0x0d0c_0301, 2),
        (0x0605_0201, 4),
        (0x0c06_0504, 0), // one distance
        (0x0302_0100, 0),
        (0x0908_0100, 0), // signs
    ] {
        // v_perm_b32 v0, v1, v2, sel
        let body = [0xd744_0000, 0xff << 18 | 258 << 9 | 257, sel];
        let build = |intel| on(intel, None, || shader::recording(|| build_valu_cs(&body)));
        let ((shader, ops), (plain, plain_ops)) = (build(true), build(false));
        assert_eq!((count(&ops, "tertiary.i32"), count(&plain_ops, "tertiary.i32")), (apart, 0), "{sel:#010x}");
        assert_eq!(apart == 0, shader.dxil == plain.dxil, "{sel:#010x}: another program, or the same");
        run_cases(&shader, &cases, |backend, case, got| {
            assert_eq!(got, model(case[0], case[1], sel), "{backend}: {sel:#010x} of {case:x?}");
        });
    }
}

/// A fence before each access to the group's memory where a console wave is one of the host's, on an Intel card alone; where the halves of a wave
/// meet around their accesses, the meetings alone.
#[cfg(windows)]
#[test]
fn a_wave_of_an_intel_card_fences_each_access_to_its_groups_memory() {
    use super::buffer_tests::gpu::barriers_at_accesses;
    let barriers = |threads| [true, false].map(|intel| on(intel, None, || barriers_at_accesses(threads)));
    assert_eq!([barriers(32), barriers(8)], [[3, 0]; 2]);
    let [intel, usual] = barriers(64);
    assert!(intel == usual && usual > 0, "{intel}, {usual}: two host waves, which meet");
}

/// The programs of NVIDIA's cards, of each kind of AMD's and of every other nobody here has care for have none of it: their players have nothing to
/// make again.
#[cfg(windows)]
#[test]
fn everybody_elses_programs_have_nothing_of_intels() {
    use super::buffer_tests::gpu::{barriers_at_accesses, build_valu_cs};
    for radeon in [None, Some(Radeon::Rdna2), Some(Radeon::Rdna2GoingOn), Some(Radeon::Later)] {
        // (The bytes of a word the other way round.)
        let (_, swap) = on(false, radeon, || shader::recording(|| build_valu_cs(&[0xd744_0000, 0xff << 18 | 258 << 9 | 257, 0x0001_0203])));
        assert_eq!((count(&swap, "tertiary.i32"), on(false, radeon, || barriers_at_accesses(32))), (0, 0), "{radeon:?}");
    }
}

/// The unordered buffers with a format are found in `PSV0`, and nothing else is.
#[test]
fn the_buffers_declared_with_a_format_are_those_of_psv0() {
    // Its type, space, first and last register and kind (10 a typed buffer, 2 a texture, 11 a raw buffer, 12 a structured one).
    let part = |size: u32, resources: &[[u32; 5]]| {
        let mut words = vec![52];
        words.extend([0; 13]);
        words.extend([resources.len() as u32, size]);
        for r in resources {
            words.extend_from_slice(r);
            words.extend(std::iter::repeat_n(7, (size as usize / 4).saturating_sub(5)));
        }
        words.iter().flat_map(|w: &u32| w.to_le_bytes()).collect::<Vec<u8>>()
    };
    let resources = [
        [6, 1, 43, 43, 10], [6, 1, 45, 46, 10], [6, 1, 47, 47, 2], [8, 1, 15, 15, 12], [7, 0, 16, 16, 11], [3, 0, 17, 17, 10],
        // One that has a format, and in another space none.
        [6, 0, 20, 20, 10], [8, 1, 20, 20, 12],
        [6, 0, 126, u32::MAX, 10],
    ];
    let found = super::typed_buffers(&part(24, &resources)).unwrap();
    assert_eq!((0..128).filter(|r| found >> r & 1 == 1).collect::<Vec<u32>>(), [43, 45, 46, 126, 127]);
    assert_eq!(super::typed_buffers(&part(32, &resources)), Some(found), "a later version's");
    for nothing in [&[][..], &part(20, &[]), &part(24, &resources)[..100]] {
        assert_eq!(super::typed_buffers(nothing), None);
    }
}