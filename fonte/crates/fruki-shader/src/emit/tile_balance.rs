//! `CS_ShadowTileBalanceRTCost` (`7b2c3c1db2298f44`) with its tile loop bounded as the console's
//! array bounds it. Classic's rule (`FRUKI_MOTOR_TILE_BALANCE_CLAMP` there), always on here.
//!
//! The program (wave64, 8 x 6 threads) fills a 12-entry register array, `v11..v22`, reads a range
//! from slice 0 of a volume texture and goes round `for i in lo..=hi` reading entry i
//! (`v_movrels_b32 v56, v11` at 0x14e4). The counter is the array's index, so a range the
//! console's array holds is at most 12 rounds. Classic saw lanes read ranges far past that (up to
//! 65,535) and go round to the compute stage's limit (`lower.rs`, `count_iteration`), where a lane
//! leaves without writing. Whether ranges like that turn up here as well has not been seen yet.
//!
//! The rule makes the range's end `min(hi, 11)` before the loop's entry test:
//!
//! ```text
//! 0x114c  v_cmp_gt_u32 vcc, v28, v29   ->  v_min_u32 v29, 11, v29
//! 0x116c  v_mov_b32 v42, v32           ->  v_cmp_gt_u32 vcc, v28, v29
//! ```
//!
//! The compare moves into the place of a move that changes nothing (v42 has held v32's 0 since
//! 0x112c). VCC is first read behind it, at 0x1170, and v29 is not read between the two. For a
//! range with `hi <= 11` the program is the console's to the bit; with any other a lane goes round
//! at most 12 times and leaves by the loop's own test, writing its results as every lane does.

use super::{Container, by_hash};
use crate::native::{HwStage, NativeProgram};

/// The program, by its container's hash.
const PROGRAM: u64 = 0x7b2c_3c1d_b229_8f44;
/// Its code's size.
const CODE_BYTES: usize = 11_648;
/// The loop's entry test, `v_cmp_gt_u32 vcc, v28, v29` (`lo > hi`: no round).
const ENTRY_TEST: usize = 0x114c;
const ENTRY_TEST_WORD: u32 = 0x7d88_3b1c;
/// `v_mov_b32 v42, v32`, which writes the 0 v42 already holds.
const SPARE: usize = 0x116c;
const SPARE_WORD: u32 = 0x7e54_0320;
/// The last index of the console's array.
const LAST_INDEX: u32 = 11;
/// `v_min_u32 v29, 11, v29` (source 0 is an inline constant: 128 + n).
const CLAMP_WORD: u32 = 0x263a_3a00 | (128 + LAST_INDEX);

fn word(code: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(code.get(at..at + 4)?.try_into().ok()?))
}

/// Bounds the loop of `native` if `c` is the program; whether it did.
pub(super) fn apply(c: &Container, native: &mut NativeProgram) -> bool {
    by_hash::hash(c) == PROGRAM && native.stage == HwStage::Cs && native.wave64 && bound(&mut native.code)
}

/// The two words of the rule, where the code has the program's own there.
fn bound(code: &mut [u8]) -> bool {
    let found = code.len() == CODE_BYTES
        && word(code, ENTRY_TEST) == Some(ENTRY_TEST_WORD)
        && word(code, SPARE) == Some(SPARE_WORD);
    if found {
        code[ENTRY_TEST..ENTRY_TEST + 4].copy_from_slice(&CLAMP_WORD.to_le_bytes());
        code[SPARE..SPARE + 4].copy_from_slice(&ENTRY_TEST_WORD.to_le_bytes());
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gfx10;

    /// Code of the program's size with its two words, and nothing else of it.
    fn code() -> Vec<u8> {
        let mut code: Vec<u8> = std::iter::repeat_n(0xbf80_0000u32, CODE_BYTES / 4 - 1)
            .chain([0xbf81_0000])
            .flat_map(u32::to_le_bytes)
            .collect();
        code[ENTRY_TEST..ENTRY_TEST + 4].copy_from_slice(&ENTRY_TEST_WORD.to_le_bytes());
        code[SPARE..SPARE + 4].copy_from_slice(&SPARE_WORD.to_le_bytes());
        code
    }

    fn at(code: &[u8], offset: usize) -> gfx10::Instruction {
        gfx10::decode(code).unwrap().into_iter().find(|i| i.offset == offset).unwrap()
    }

    #[test]
    fn the_end_is_bounded_before_the_entry_test() {
        let before = code();
        let mut after = before.clone();
        assert!(bound(&mut after));
        assert_eq!(at(&before, ENTRY_TEST).name(), Some("v_cmp_gt_u32"));
        assert_eq!(at(&before, SPARE).name(), Some("v_mov_b32"));
        assert_eq!(at(&after, ENTRY_TEST).name(), Some("v_min_u32"));
        assert_eq!(at(&after, SPARE).name(), Some("v_cmp_gt_u32"));
        assert_eq!(after[SPARE..SPARE + 4], before[ENTRY_TEST..ENTRY_TEST + 4], "the same test");
        let changed: Vec<usize> = (0..before.len()).step_by(4).filter(|&i| before[i..i + 4] != after[i..i + 4]).collect();
        assert_eq!(changed, [ENTRY_TEST, SPARE]);
        assert!(!bound(&mut after), "once");
    }

    #[test]
    fn other_code_stays() {
        let mut other = code();
        other[SPARE] ^= 1;
        let was = other.clone();
        assert!(!bound(&mut other));
        assert_eq!(other, was);
        let mut shorter = code();
        shorter.truncate(CODE_BYTES - 4);
        assert!(!bound(&mut shorter));
    }
}
