//! The map's cursor on an interface that isn't 16:9.
//!
//! The map's film has a stage of 3840x2160, which is shown whole in the middle of the interface. The engine keeps the cursor's place in pixels of the
//! whole interface and gives the same numbers to the film, for the ring. On an interface of 5160x2160 the ring was 660 pixels right of the place the
//! map takes for the cursor's, unless it held on to something on the map.
//!
//! Now the place that is kept, and that the film sees, is one on its stage. Whatever else reads it gets the interface's pixels back.
//!
//! This follows LazyRedCat's patch for the base, which is adapted from the map fix of outcome's VI-Ultrawide (MIT).
use fruki_loader::callhook::place;

/// The film's stage.
const STAGE: [f32; 2] = [3840.0, 2160.0];

/// How the stage lies in an interface: its left upper corner, and how large a pixel of it is.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Lies {
    at: [f32; 2],
    by: f32,
}

/// None: the stage's pixels are the interface's.
fn lies(width: u32, height: u32) -> Option<Lies> {
    let size = [width as f32, height as f32];
    let by = (size[0] / STAGE[0]).min(size[1] / STAGE[1]);
    let lies = Lies { at: [0, 1].map(|i| (size[i] - STAGE[i] * by) / 2.0), by };
    (by > 0.0 && lies != Lies { at: [0.0; 2], by: 1.0 }).then_some(lies)
}

/// What a place of the engine's code does with the cursor's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Does {
    /// It has one of its two numbers, in the interface's pixels, in `xmm1` once its first bytes (so many) ran, and keeps it.
    Keeps(usize, usize),
    /// It has both, as they are kept, in `xmm0` once its first bytes (so many) ran, or in `xmm6`.
    Reads(usize),
    ReadsInto6(usize),
}

/// Every place where the engine keeps or reads it: the code there, whole instructions, and what it does.
const PLACES: [(usize, &[u8], Does); 8] = [
    // vmovss xmm1, [rbx]; lea rsi, [rdi+140h]
    (0x0232_4701, &[0xC5, 0xFA, 0x10, 0x0B, 0x48, 0x8D, 0xB7, 0x40, 0x01, 0, 0], Does::Keeps(0, 4)),
    // vmovss xmm1, [rbx+4]
    (0x0232_4714, &[0xC5, 0xFA, 0x10, 0x4B, 0x04], Does::Keeps(1, 5)),
    // For the map's picture: vmovsd xmm0, [rsi]; lea rdx, [rsp+40h]; vmovaps [rdx], xmm0
    (0x0232_474A, &[0xC5, 0xFB, 0x10, 0x06, 0x48, 0x8D, 0x54, 0x24, 0x40, 0xC5, 0xF8, 0x29, 0x02], Does::Reads(4)),
    // For what is under it, and for its place as a share of the interface: vmovsd xmm0, [rsi+140h], or [rdi+140h]
    (0x0232_2FEC, &[0xC5, 0xFB, 0x10, 0x86, 0x40, 0x01, 0, 0], Does::Reads(8)),
    (0x0232_40FA, &[0xC5, 0xFB, 0x10, 0x87, 0x40, 0x01, 0, 0], Does::Reads(8)),
    (0x0232_4356, &[0xC5, 0xFB, 0x10, 0x87, 0x40, 0x01, 0, 0], Does::Reads(8)),
    (0x0232_4F1D, &[0xC5, 0xFB, 0x10, 0x87, 0x40, 0x01, 0, 0], Does::Reads(8)),
    // vmovsd xmm6, [rcx+140h]
    (0x0232_415D, &[0xC5, 0xFB, 0x10, 0xB1, 0x40, 0x01, 0, 0], Does::ReadsInto6(8)),
];

/// The code of ours for all of [`PLACES`], wherever it lies, and where in it that for each begins. It begins with its numbers.
fn code(base: usize, lies: Lies) -> (Vec<u8>, [usize; PLACES.len()]) {
    const AT: usize = 0;
    const BY: usize = 16;
    const PER: usize = 32;
    let numbers = [lies.at, [0.0; 2], [lies.by; 2], [0.0; 2], [1.0 / lies.by; 2], [0.0; 2]];
    let mut code: Vec<u8> = numbers.as_flattened().iter().flat_map(|n| n.to_le_bytes()).collect();
    // An instruction that ends with the distance to one of the numbers.
    let with = |code: &mut Vec<u8>, instruction: [u8; 4], number: usize| {
        code.extend(instruction);
        let next = code.len() + 4;
        code.extend((number as i32 - next as i32).to_le_bytes());
    };
    let begins = PLACES.map(|(rva, theirs, does)| {
        let begins = code.len();
        let (Does::Keeps(_, first) | Does::Reads(first) | Does::ReadsInto6(first)) = does;
        code.extend(&theirs[..first]);
        match does {
            Does::Keeps(which, _) => {
                with(&mut code, [0xC5, 0xF2, 0x5C, 0x0D], AT + which * 4); // vsubss xmm1, xmm1, [..]
                with(&mut code, [0xC5, 0xF2, 0x59, 0x0D], PER); // vmulss xmm1, xmm1, [..]
            }
            Does::Reads(_) => {
                with(&mut code, [0xC5, 0xF8, 0x59, 0x05], BY); // vmulps xmm0, xmm0, [..]
                with(&mut code, [0xC5, 0xF8, 0x58, 0x05], AT); // vaddps xmm0, xmm0, [..]
            }
            Does::ReadsInto6(_) => {
                with(&mut code, [0xC5, 0xC8, 0x59, 0x35], BY); // vmulps xmm6, xmm6, [..]
                with(&mut code, [0xC5, 0xC8, 0x58, 0x35], AT); // vaddps xmm6, xmm6, [..]
            }
        }
        code.extend(&theirs[first..]);
        code.extend([0xFF, 0x25, 0, 0, 0, 0]); // jmp [the next eight bytes]
        code.extend(((base + rva + theirs.len()) as u64).to_le_bytes());
        begins
    });
    (code, begins)
}

/// The cursor is where the map takes it to be, on an interface of this size.
///
/// # Safety
/// The program of this build is mapped at `base` and nothing of it runs yet.
pub(crate) unsafe fn install(base: usize, (width, height): (u32, u32)) -> Result<(), String> {
    let Some(lies) = lies(width, height) else { return Ok(()) };
    // SAFETY: by contract. All of the bytes are compared before any is changed.
    unsafe {
        let other = PLACES.iter().find(|(rva, theirs, _)| std::slice::from_raw_parts((base + rva) as *const u8, theirs.len()) != *theirs);
        if let Some((rva, ..)) = other {
            return Err(format!("the engine: the map's cursor at +{rva:#x}: other code is there"));
        }
        let (code, begins) = code(base, lies);
        let ours = place(base + PLACES[0].0, &code).map_err(|e| format!("the engine: the map's cursor: {e:#}"))?;
        for ((rva, theirs, _), begins) in PLACES.into_iter().zip(begins) {
            let far = i32::try_from((ours + begins) as i64 - (base + rva + 5) as i64).map_err(|_| "the engine: the map's cursor: no room near".to_owned())?;
            let mut jump = vec![0x90; theirs.len()];
            jump[0] = 0xE9;
            jump[1..5].copy_from_slice(&far.to_le_bytes());
            super::change(base, rva, theirs, &jump, "the map's cursor")?;
        }
    }
    tracing::info!("the engine: the map's cursor goes by its stage, which lies at {:.0}, {:.0} of an interface of {width}x{height}", lies.at[0], lies.at[1]);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::arch::x86_64::{__m128, _mm_setzero_ps, _mm_storeu_ps};

    #[test]
    fn the_stage_is_whole_in_the_middle() {
        assert_eq!(lies(3840, 2160), None);
        for (size, at, by) in [((5160, 2160), [660.0, 0.0], 1.0), ((7680, 2160), [1920.0, 0.0], 1.0), ((3840, 2400), [0.0, 120.0], 1.0), ((6450, 2700), [825.0, 0.0], 1.25)] {
            assert_eq!(lies(size.0, size.1), Some(Lies { at, by }), "{size:?}");
        }
    }

    /// What the registers have after a place of the engine's code ran up to where ours goes back to.
    struct After {
        kept: f32,
        read: [f32; 2],
        read6: [f32; 2],
        on_stack: [f32; 2],
        rsi: usize,
    }

    /// # Safety
    /// `at` is such code, with a `ret` behind it; `map` has 148h bytes, and `cursor` two numbers.
    unsafe fn run(at: usize, map: *mut u8, rsi: usize, cursor: *const f32) -> After {
        let two = |v: __m128| {
            let mut all = [0.0; 4];
            // SAFETY: room for all four.
            unsafe { _mm_storeu_ps(all.as_mut_ptr(), v) };
            [all[0], all[1]]
        };
        // SAFETY: by contract; the code writes into the 88h bytes only, and changes none but these registers.
        unsafe {
            let (mut x0, mut x1, mut x6, mut x7) = (_mm_setzero_ps(), _mm_setzero_ps(), _mm_setzero_ps(), _mm_setzero_ps());
            let mut after = rsi;
            std::arch::asm!(
                "mov r12, rsp", "and rsp, -16", "sub rsp, 0x88",
                "xchg rbx, r8", "call rax", "xchg rbx, r8",
                "vmovups xmm7, [rsp + 0x38]", "mov rsp, r12",
                inout("rax") at => _, inout("r8") cursor => _, inout("rcx") map => _, inout("rdi") map => _, inout("rsi") after, out("rdx") _, out("r12") _,
                inout("xmm0") x0, inout("xmm1") x1, inout("xmm6") x6, inout("xmm7") x7,
            );
            After { kept: two(x1)[0], read: two(x0), read6: two(x6), on_stack: two(x7), rsi: after }
        }
    }

    /// The engine's own code for the places, run as it is, and changed for a wide interface and for a narrower one.
    #[test]
    fn what_is_kept_is_the_stages_and_what_is_read_the_interfaces() {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn VirtualAlloc(at: *const u8, bytes: usize, kind: u32, protect: u32) -> *mut u8;
        }
        const PAGES: (usize, usize) = (0x0232_2000, 0x4000);
        for (size, cursor, stages) in [
            ((3840, 2160), [1920.0, 1080.0], [1920.0, 1080.0]),
            ((5160, 2160), [2580.0, 1080.0], [1920.0, 1080.0]),
            ((5160, 2160), [660.0, 0.0], [0.0, 0.0]),
            ((3840, 2400), [1920.0, 1200.0], [1920.0, 1080.0]),
            ((6450, 2700), [3225.0, 1350.0], [1920.0, 1080.0]),
        ] {
            // SAFETY: a reservation of the test's own, for good, and pages of it that may be written and run.
            unsafe {
                let base = VirtualAlloc(std::ptr::null(), PAGES.0 + PAGES.1, 0x2000, 4) as usize;
                assert!(base != 0 && !VirtualAlloc((base + PAGES.0) as *const u8, PAGES.1, 0x1000, 0x40).is_null());
                for (rva, theirs, _) in PLACES {
                    let to = (base + rva) as *mut u8;
                    std::ptr::copy_nonoverlapping(theirs.as_ptr(), to, theirs.len());
                    to.add(theirs.len()).write(0xC3);
                }
                install(base, size).unwrap();
                let mut map = vec![0u64; 0x148 / 8];
                let map = map.as_mut_ptr().cast::<u8>();
                let kept = map.add(0x140).cast::<f32>();
                for (rva, _, does) in PLACES {
                    if let Does::Keeps(which, _) = does {
                        let after = run(base + rva, map, 0, cursor.as_ptr());
                        assert_eq!(after.kept, stages[which], "{size:?} {rva:#x}");
                        assert!(which == 1 || after.rsi == kept as usize);
                        kept.add(which).write(after.kept);
                    }
                }
                for (rva, _, does) in PLACES {
                    let rsi = if rva == 0x0232_474A { kept as usize } else { map as usize };
                    let after = run(base + rva, map, rsi, cursor.as_ptr());
                    match does {
                        Does::Keeps(..) => {}
                        Does::Reads(first) => {
                            assert_eq!(after.read, cursor, "{size:?} {rva:#x}");
                            assert!(first != 4 || after.on_stack == cursor);
                        }
                        Does::ReadsInto6(_) => assert_eq!(after.read6, cursor, "{size:?} {rva:#x}"),
                    }
                }
                // Changed once, it isn't what it was: refused, and nothing is touched.
                assert_eq!(install(base, size).is_err(), size != (3840, 2160));
            }
        }
    }
}
