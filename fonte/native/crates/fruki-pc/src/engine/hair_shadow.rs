//! Hair stands in the sun's shadow.
//!
//! The sun's shadows are reckoned tile by tile, and a tile goes to the programs for hair only where it lies in a box around some. The engine puts those
//! boxes on its list when bit 28 of a flag is set, and takes that bit from bytes which say, once at the start, that lamps have traced shadows of a
//! higher level than the title's own. Without boxes no hair is in the shadow of anything: with the sun behind a head, all its hair glows.
//!
//! Here the bit is always set. The bytes stay as they are, so nothing changes for the lamps; the list has an end the engine does not go beyond.
//! Taken from LarpSandwich Native (MochaMishu), which has it from LMB 0.8.1 (larp-more-better); GPL-3.0-or-later. `FRUKI_MOTOR_HAIR_SHADOW=0`: as it was.

/// `cmp byte [..], 0; je +1Ah; mov cl, [..]`: from here the bit is made; both ways meet at [`MEET`].
const AT: usize = 0x003B_10A5;
const MEET: usize = 0x003B_10CD;
const OLD: [u8; 15] = [0x80, 0x3D, 0x34, 0x9A, 0x9C, 0x08, 0x00, 0x74, 0x1A, 0x8A, 0x0D, 0x75, 0x8B, 0x9A, 0x08];
/// `mov eax, [rbp-10h]; mov ecx, 1 << 28; jmp MEET; nop`: what the way with the bit has in its registers there.
const NEW: [u8; 15] = [0x8B, 0x45, 0xF0, 0xB9, 0x00, 0x00, 0x00, 0x10, 0xEB, 0x1E, 0x0F, 0x1F, 0x44, 0x00, 0x00];

/// # Safety
/// The program of this build is mapped at `base` and nothing of it runs yet.
pub(super) unsafe fn install(base: usize) -> Result<(), String> {
    if std::env::var("FRUKI_MOTOR_HAIR_SHADOW").is_ok_and(|v| v.trim() == "0") {
        tracing::info!("the sun's shadow on hair: the engine's own way (FRUKI_MOTOR_HAIR_SHADOW=0)");
        return Ok(());
    }
    // SAFETY: by contract.
    unsafe { super::mend(base, AT, &OLD, &NEW, "the sun's shadow on hair") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bit_is_set_and_both_ways_meet_where_they_did() {
        assert_eq!(u32::from_le_bytes(NEW[4..8].try_into().unwrap()), 1 << 28);
        // (A short jump, reckoned from behind itself.)
        assert_eq!((NEW[8], AT + 10 + usize::from(NEW[9])), (0xEB, MEET));
        // The engine's own jump past the bytes goes to five before that.
        assert_eq!((OLD[7], AT + 9 + usize::from(OLD[8])), (0x74, MEET - 5));
    }

    #[test]
    fn the_place_is_changed_once_and_other_code_stays() {
        let page = fruki_loader_page(&OLD);
        // SAFETY: a page of the test's own, with the engine's bytes at the place.
        unsafe { install(page - AT) }.unwrap();
        // SAFETY: as above.
        let now = || unsafe { std::slice::from_raw_parts(page as *const u8, 15) }.to_vec();
        assert_eq!(now(), NEW);
        // (A second time it finds other code, as with a mod's change, and leaves it.)
        // SAFETY: as above.
        unsafe { install(page - AT) }.unwrap();
        assert_eq!(now(), NEW);
    }

    fn fruki_loader_page(bytes: &[u8]) -> usize {
        use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RESERVE, PAGE_EXECUTE_READWRITE, VirtualAlloc};
        // SAFETY: a page of its own, never given back.
        unsafe {
            let page = VirtualAlloc(std::ptr::null(), 4096, MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE).cast::<u8>();
            assert!(!page.is_null());
            page.copy_from_nonoverlapping(bytes.as_ptr(), bytes.len());
            page as usize
        }
    }
}
