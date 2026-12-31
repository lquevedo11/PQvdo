//! The engine's events that a thread waits on until a group of jobs is done.
//!
//! There are 40 of them, and one word of 64 bits says which are free. Whoever takes one looks for the lowest free place and clears its bit, but with a
//! mask that is turned in 32 bits and then widened. For places 0 to 30 that is right. For place 31 the mask has nothing above it, so places 32 to 39
//! are gone with it, for good. The next one asked for is place 64, which does not exist: what lies there is waited on in place of an event, and given
//! back it sets the bit of place 0, which somebody may still have. It takes 32 groups waited for at once.
//!
//! The mask is turned in 64 bits now, in as many bytes of code. With all 40 in use the engine still has none to give, as before.
//!
//! Fruki (its `event_pool.rs`, GPL-3.0-or-later) has mended the same; found through issue 764 of vodka-continued, by awwab12. The change here was made
//! from the engine's code, without theirs.

/// Where the mask is made.
const AT: usize = 0x055D_43AC;
const TURNS: [u8; 10] = [0xBA, 0xFE, 0xFF, 0xFF, 0xFF, 0xD3, 0xC2, 0x48, 0x63, 0xD2]; // mov edx, -2; rol edx, cl; movsxd rdx, edx
const TURNS_ALL: [u8; 10] = [0x48, 0xC7, 0xC2, 0xFE, 0xFF, 0xFF, 0xFF, 0x48, 0xD3, 0xC2]; // mov rdx, -2; rol rdx, cl

/// # Safety
/// The program of this build is mapped at `base` and nothing of it runs yet.
pub(super) unsafe fn install(base: usize) -> Result<(), String> {
    // SAFETY: by contract; the bytes are compared.
    unsafe { super::mend(base, AT, &TURNS, &TURNS_ALL, "the events that are waited on") }
}

#[cfg(test)]
mod tests {
    use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_EXECUTE_READ, PAGE_READWRITE, VirtualAlloc, VirtualFree, VirtualProtect};

    /// Takes a place with the bytes `turns` in the middle: what is free before, to what is free after.
    fn takes(turns: &[u8; 10], free: &[u64]) -> Vec<u64> {
        let mut code = vec![0x48, 0x89, 0xC8, 0xF3, 0x48, 0x0F, 0xBC, 0xC8]; // mov rax, rcx; tzcnt rcx, rax
        code.extend(turns);
        code.extend([0x48, 0x21, 0xC2, 0x48, 0x89, 0xD0, 0xC3]); // and rdx, rax; mov rax, rdx; ret
        // SAFETY: a page of our own, written before it can be run; the code has the signature it is called with and uses rax, rcx and rdx only.
        unsafe {
            let page = VirtualAlloc(std::ptr::null(), 0x1000, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
            assert!(!page.is_null());
            std::ptr::copy_nonoverlapping(code.as_ptr(), page.cast::<u8>(), code.len());
            let mut old = 0;
            assert_ne!(VirtualProtect(page, 0x1000, PAGE_EXECUTE_READ, &mut old), 0);
            let take: unsafe extern "system" fn(u64) -> u64 = std::mem::transmute(page);
            let after = free.iter().map(|&free| take(free)).collect();
            VirtualFree(page, 0, MEM_RELEASE);
            after
        }
    }

    const ALL: u64 = (1 << 40) - 1;

    #[test]
    fn a_place_taken_leaves_the_others() {
        let free: Vec<u64> = (0..40).map(|place| ALL & (u64::MAX << place)).collect();
        let one_less: Vec<u64> = free.iter().map(|free| free & (free - 1)).collect();
        assert_eq!(takes(&super::TURNS_ALL, &free), one_less);
        // The engine's own is right up to place 30, and loses eight with place 31.
        let own = takes(&super::TURNS, &free);
        assert_eq!(own[..31], one_less[..31]);
        assert_eq!((one_less[31], own[31]), (0xFF_0000_0000, 0));
    }
}
