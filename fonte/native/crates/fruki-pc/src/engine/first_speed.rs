//! The speed the title stores for an object that had no place the frame before.
//!
//! Adapted from manupa14's pull request 578 of larp-more-better (e99775e, GPL-3.0-or-later).
//!
//! When the title takes an entity's state over into its drawable (title+0x8_EEE0) it stores how far the
//! drawable moved: the entity's position less the one the drawable still has, packed into 32 bits at
//! `drawable+0xF4`. Every record of the ray tracing scene's table carries that word, and the ray traced
//! passes read it as the speed of what a ray hit; the sun shadows give up the smoothing over time where
//! the caster moves. A drawable just made, as when an object changes to its next level of detail, has
//! no place yet, so its first "speed" is its whole position on the map, thousands of metres in one
//! frame. A thing that stands still is not taken over again, so the word stays: the shadow of a fence
//! was dots for as long as the camera moved.
//!
//! This stores 0 for a drawable whose old position is 0, 0, 0, and for a move of 64 m or more in one
//! frame, faster than anything the title moves. Any other speed is stored as it was.
//! Only with `FRUKI_MOTOR_FIRST_SPEED=1`, until it has been seen.
//!
//! From Fruki Classic (`crates/fruki-hle/src/first_speed.rs`), where the title is the game, on 2026-12-28.
use crate::engine::title_code::{self, Site};

/// `mov [rdi+0xF4], eax`: the packed move (eax) goes into the drawable (rdi). `rsi` points at the
/// drawable's old matrix (a stack copy, `[rsp+0x50]`, which the call at title+0x8_FAD5 filled), its
/// position in floats of whole metres at `+0x30`.
///
/// The stand-in changes `eax`, `ecx` and the flags. The title needs none of them behind the site: it
/// jumps to title+0x8_FBE5, sets `rcx` there, calls title+0x4E3_EFF0, takes `rax` from it, and the
/// next flags it reads are those of the `cmp` at title+0x8_FC1B.
const STORE: Site = Site { at: 0x0008_fbd8, bytes: &[0x89, 0x87, 0xf4, 0x00, 0x00, 0x00] };
/// Stand-in. The word is three signed parts of nine bits and their shared exponent in the top five; from
/// the exponent 22 on the largest part is 64 m or more.
///
/// ```text
/// mov ecx, [rsi+0x30]; or ecx, [rsi+0x34]; or ecx, [rsi+0x38]; jz none
/// cmp eax, 22 << 27; jb keep
/// none: xor eax, eax
/// keep: mov [rdi+0xf4], eax; ret
/// ```
const STORE_STUB: [u8; 27] = [
    0x8b, 0x4e, 0x30, 0x0b, 0x4e, 0x34, 0x0b, 0x4e, 0x38, 0x74, 0x07, 0x3d, 0x00, 0x00, 0x00, 0xb0,
    0x72, 0x02, 0x31, 0xc0, 0x89, 0x87, 0xf4, 0x00, 0x00, 0x00, 0xc3,
];

/// # Safety
/// `base` is the mapped program of the build, of which nothing runs yet.
unsafe fn place(base: usize) -> Result<(), String> {
    // SAFETY: by contract; no branch enters the instruction but at its start.
    unsafe {
        title_code::compare(base, &[&STORE])?;
        fruki_loader::call_stub(base + STORE.at, STORE.bytes, &STORE_STUB).map_err(|e| e.to_string())
    }
}

/// Call before the game runs.
pub(super) fn install(base: usize) {
    title_code::on_request(
        "FRUKI_MOTOR_FIRST_SPEED",
        "the speed of an object that had no place the frame before",
        "the ray-traced shadow of a thing that stands still can be dots",
        // SAFETY: the mapped program of the build, before any thread of the game runs.
        || unsafe { place(base) },
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::title_code::image::Image;
    /// The title's packing (title+0x8_FB01..0x8_FBD5): the parts to the nearest step of the largest's
    /// exponent, signs in bits 0, 9 and 18, eight bits above each, the shared exponent on top.
    fn pack(v: [f32; 3]) -> u32 {
        let most = v.iter().fold(0f32, |m, c| m.max(c.abs()));
        let exponent = if most == 0.0 {
            0
        } else {
            (most.log2().floor() as i32 + 16).clamp(0, 31)
        };
        v.iter()
            .enumerate()
            .fold((exponent as u32) << 27, |w, (i, c)| {
                let part = ((c.abs() / 2f32.powi(exponent - 24)) as u32) & 0x1fe;
                w | (part | u32::from(*c < 0.0)) << (9 * i)
            })
    }

    #[test]
    fn a_first_place_is_no_move_and_real_moves_stay() {
        let image = Image::new(&[&STORE]);
        image.write(STORE.at + STORE.bytes.len(), &[0xC3]);
        // SAFETY: the test's own image.
        unsafe { place(image.base) }.unwrap();
        // What is stored for a drawable that was at `old_position`.
        let stored = |old_position: [f32; 3], word: u32| {
            let mut matrix = [0f32; 16];
            matrix[12..15].copy_from_slice(&old_position);
            // (What the fourth word holds is no part of it.)
            matrix[15] = f32::from_bits(0x1234);
            let mut drawable = [0xffff_ffffu32; 0x100 / 4];
            // SAFETY: the site's code and a return: it reads the matrix, writes the one word of the drawable, and changes eax, ecx and the flags.
            unsafe {
                std::arch::asm!(
                    "call {code}",
                    code = in(reg) image.base + STORE.at,
                    inout("eax") word => _,
                    out("ecx") _,
                    in("rsi") matrix.as_ptr(),
                    in("rdi") drawable.as_mut_ptr(),
                );
            }
            assert!(drawable.iter().enumerate().all(|(i, w)| i == 0xf4 / 4 || *w == 0xffff_ffff), "a word beside the speed was written");
            drawable[0xf4 / 4]
        };
        // A fence by the motel, as read from the title's table: its position, not a speed.
        assert_eq!(stored([0.0; 3], 0xe011_b54f), 0);
        assert_eq!(stored([-5332.0, 3505.0, 66.0], 0xe011_b54f), 0);
        // Near the map's origin the position is small: the old place tells.
        assert_eq!(stored([0.0; 3], pack([12.0, -30.0, 5.0])), 0);
        // A walk, a car, a jet at 30 frames a second.
        for v in [
            [0.0244f32, -0.05, 0.0],
            [1.5, 0.2, -0.01],
            [-10.0, 12.0, 3.0],
            [0.0, 63.0, 0.0],
        ] {
            assert_ne!(pack(v), 0, "{v:?}");
            assert_eq!(stored([-5332.0, 3505.0, 66.0], pack(v)), pack(v), "{v:?}");
            assert_eq!(stored([0.0, 3505.0, 0.0], pack(v)), pack(v), "{v:?}");
        }
        assert_eq!(stored([0.0, 0.0, -7.0], 0), 0);
        assert_eq!(stored([5.0; 3], pack([0.0, 64.0, 0.0])), 0);
    }

    #[test]
    fn other_code_is_left_as_it_is() {
        Image::new(&[&STORE]).refuses_other_code(&[&STORE], place);
    }
}
