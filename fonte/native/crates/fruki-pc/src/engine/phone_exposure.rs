//! The phone taken out or put away leaves the scene's exposure easing as it does elsewhere
//! ([`TABLE`]): around the set of the phone's timecycle
//! modifier, and around the clear while it is the one set, the auto exposure's reset counter gets back what it held
//! before, where the call only wrote its own request. The modifier and its blur stay; every other set, clear and reset
//! (camera cuts) is the title's. Only with `FRUKI_MOTOR_PHONE_EXPOSURE=1`, until it has been seen.
//!
//! Ported from PengVIn (`crates/pengvin-game/src/phone_exposure.rs`, unstable `ca1766e`, GPL-3.0-or-later), as 808squigg
//! brought it to Fidelity (`9785735`, GPL-3.0-or-later). From Fruki Classic (`crates/fruki-game/src/phone_exposure.rs`
//! and `apps/fruki/src/hooks/phone_exposure.rs`) on 2026-12-28.

use std::sync::OnceLock;
use std::sync::atomic::Ordering::{Acquire, Relaxed};
use std::sync::atomic::{AtomicI32, AtomicU32, AtomicUsize};

use fruki_game::hooks::Function;

use crate::engine::title_code;

/// The phone's script sets a timecycle modifier as the phone comes up and clears it as the phone goes away; both ask the
/// title to drop the auto exposure's history for 3 frames, which steps the scene's brightness.
/// The set and the clear are detoured.
#[derive(Debug, Clone, Copy)]
struct PhoneExposure {
    /// `timecycle_set_script_modifier_by_hash(hash)`, the native `_SET_TIMECYCLE_MODIFIER_BY_HASH`'s only callee.
    set: Function,
    /// `timecycle_clear_script_modifier()`, `CLEAR_TIMECYCLE_MODIFIER`.
    clear: Function,
    /// Offset in the image of the reset counter (u32): while above 0, the exposure's update drops its averaged history and
    /// counts it down.
    counter: usize,
    /// Offset in the image of the script's modifier index (i32, -1 for none).
    script_modifier: usize,
    /// What the set and the clear write in the counter.
    request: u32,
    /// The phone's modifier (its hash).
    phone: u32,
    /// The stretches of the title's code the fix reads, `(offset, length, FNV-1a 64)`, compared before anything is
    /// written: the set and the clear whole (their writes of the script's modifier and their request of 3), the request
    /// (the counter's write) and the counter's reader (history dropped, counted down).
    checked: [(usize, usize, u64); 4],
}

const TABLE: PhoneExposure = PhoneExposure {
    // sub rsp, 28h; mov edx, ecx.
    set: Function { rva: 0x3C2_3680, entry: &[0x48, 0x83, 0xEC, 0x28, 0x89, 0xCA], rip_relative: &[] },
    // mov rax, 3F800000FFFFFFFFh (no modifier, strength 1).
    clear: Function {
        rva: 0x3C3_5F40,
        entry: &[0x48, 0xB8, 0xFF, 0xFF, 0xFF, 0xFF, 0x00, 0x00, 0x80, 0x3F],
        rip_relative: &[],
    },
    counter: 0x765_9800,
    script_modifier: 0xAB4_BB04,
    request: 3,
    phone: 0x89FC_4A95,
    checked: [
        (0x3C2_3680, 0x30, 0x2ED4_31B6_379C_CEA2),
        (0x3C3_5F40, 0x2C, 0xAC2B_57C5_5CDE_C7C1),
        (0x5B7_D8F0, 7, 0x6479_7BED_5051_5227),
        (0x555_30A0, 0x1A5, 0x9E59_3AF1_0098_09AC),
    ],
};

/// Runs `call`; where `phone`, puts back in `counter` what it held before,
/// if what it holds after is the call's own `request` (a frame that counted
/// it down in between keeps its count).
fn keep_counter(counter: &AtomicU32, request: u32, phone: bool, call: impl FnOnce()) {
    let before = counter.load(Relaxed);
    call();
    if phone {
        let _ = counter.compare_exchange(request, before, Relaxed, Relaxed);
    }
}

/// Whether the modifier `current` is the phone's: `phone` is its index,
/// once the phone's set has run (-1 before, and for none).
fn is_phone(current: i32, phone: i32) -> bool {
    current >= 0 && current == phone
}

/// FNV-1a (64-bit) of `bytes`: how the stretches of the title's code the
/// fix reads are checked before anything is written.
fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, &b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3))
}

/// The set and the clear as they were.
static ORIG_SET: AtomicUsize = AtomicUsize::new(0);
static ORIG_CLEAR: AtomicUsize = AtomicUsize::new(0);
/// The image's base and its table entry, once both detours are in.
static AT: OnceLock<(usize, PhoneExposure)> = OnceLock::new();
/// The phone's modifier index, once its set has run (-1 before).
static PHONE_INDEX: AtomicI32 = AtomicI32::new(-1);

fn counter(base: usize, p: &PhoneExposure) -> &'static AtomicU32 {
    // SAFETY: the title's aligned u32 in its mapped data, for the process (the one its request and its reader use, whose
    // code was checked).
    unsafe { AtomicU32::from_ptr((base + p.counter) as *mut u32) }
}

fn script_modifier(base: usize, p: &PhoneExposure) -> i32 {
    // SAFETY: the title's i32 in its mapped data.
    unsafe { ((base + p.script_modifier) as *const i32).read_volatile() }
}

/// In place of `timecycle_set_script_modifier_by_hash(hash)`.
extern "system" fn set(hash: u32) -> u64 {
    // SAFETY: the function as it was, stored before its first bytes were changed.
    let title = unsafe { std::mem::transmute::<usize, extern "system" fn(u32) -> u64>(ORIG_SET.load(Acquire)) };
    let Some((base, p)) = AT.get() else { return title(hash) };
    let phone = hash == p.phone;
    let mut made = 0;
    keep_counter(counter(*base, p), p.request, phone, || made = title(hash));
    if phone {
        PHONE_INDEX.store(script_modifier(*base, p), Relaxed);
    }
    made
}

/// In place of `timecycle_clear_script_modifier()`.
extern "system" fn clear() -> u64 {
    // SAFETY: the function as it was, stored before its first bytes were changed.
    let title = unsafe { std::mem::transmute::<usize, extern "system" fn() -> u64>(ORIG_CLEAR.load(Acquire)) };
    let Some((base, p)) = AT.get() else { return title() };
    let phone = is_phone(script_modifier(*base, p), PHONE_INDEX.load(Relaxed));
    let mut made = 0;
    keep_counter(counter(*base, p), p.request, phone, || made = title());
    made
}

/// Detours the set and the clear that `p` names: every stretch of code the fix reads is compared first.
///
/// # Safety
/// `p`'s offsets are in an image mapped at `base` for the process, whose code no thread is executing.
unsafe fn place(base: usize, p: PhoneExposure) -> Result<(), String> {
    for (at, len, hash) in p.checked {
        // SAFETY: inside the image, by contract.
        if fnv1a(unsafe { std::slice::from_raw_parts((base + at) as *const u8, len) }) != hash {
            return Err(format!("title+{at:#x} is not the code the table names"));
        }
    }
    let detour = |name: &str, f: &Function, hook: usize, original: &AtomicUsize| {
        // SAFETY: the function of this image, compared above; the rest by contract.
        unsafe { fruki_loader::detour(base + f.rva, f.entry, f.rip_relative, hook, original) }
            .map_err(|e| format!("{name} at title+{:#x} not placed: {e}", f.rva))
    };
    detour("the set", &p.set, set as *const () as usize, &ORIG_SET)?;
    // (Without this one the set only calls the title's: [`AT`] stays empty.)
    detour("the clear", &p.clear, clear as *const () as usize, &ORIG_CLEAR)?;
    let _ = AT.set((base, p));
    Ok(())
}

/// Call before the game runs.
pub(super) fn install(base: usize) {
    title_code::on_request(
        "FRUKI_MOTOR_PHONE_EXPOSURE",
        "the exposure when the phone is taken out",
        "the picture's brightness may step",
        // SAFETY: the mapped program of the build, before any thread of the game runs.
        || unsafe { place(base, TABLE) },
    );
}

#[cfg(test)]
mod tests {
    use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RESERVE, PAGE_EXECUTE_READWRITE, VirtualAlloc};

    use super::*;

    const SET: usize = 0x100;
    const CLEAR: usize = 0x200;
    const COUNTER: usize = 0x800;
    const MODIFIER: usize = 0x804;
    /// The test's modifiers are their own indexes.
    const PHONE: u32 = 3553;
    const OTHER: u32 = 63;

    /// The set and the clear as the title has them in little: each writes the script's modifier and a request of 3.
    fn image() -> (usize, PhoneExposure) {
        // SAFETY: a fresh page, never freed: the detours stay in it.
        let page = unsafe { VirtualAlloc(std::ptr::null(), 0x1000, MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE) } as *mut u8;
        assert!(!page.is_null());
        // The operand of an instruction that ends at `end`.
        let to = |data: usize, end: usize| ((data - end) as i32).to_le_bytes();
        // sub rsp, 28h; mov edx, ecx; mov [modifier], edx; mov dword [counter], 3; add rsp, 28h; mov eax, edx; ret.
        let set = [
            &[0x48, 0x83, 0xEC, 0x28, 0x89, 0xCA, 0x89, 0x15][..],
            &to(MODIFIER, SET + 12),
            &[0xC7, 0x05],
            &to(COUNTER, SET + 22),
            &[3, 0, 0, 0, 0x48, 0x83, 0xC4, 0x28, 0x89, 0xD0, 0xC3],
        ]
        .concat();
        // mov rax, 3F800000FFFFFFFFh; mov [modifier], eax; mov dword [counter], 3; ret.
        let clear = [
            &[0x48, 0xB8, 0xFF, 0xFF, 0xFF, 0xFF, 0x00, 0x00, 0x80, 0x3F, 0x89, 0x05][..],
            &to(MODIFIER, CLEAR + 16),
            &[0xC7, 0x05],
            &to(COUNTER, CLEAR + 26),
            &[3, 0, 0, 0, 0xC3],
        ]
        .concat();
        for (at, code) in [(SET, &set), (CLEAR, &clear)] {
            // SAFETY: inside the page.
            unsafe { std::ptr::copy_nonoverlapping(code.as_ptr(), page.add(at), code.len()) };
        }
        let whole = [(SET, set.len(), fnv1a(&set)), (CLEAR, clear.len(), fnv1a(&clear))];
        let table = PhoneExposure {
            set: Function { rva: SET, entry: &[0x48, 0x83, 0xEC, 0x28, 0x89, 0xCA], rip_relative: &[] },
            clear: Function { rva: CLEAR, entry: &[0x48, 0xB8, 0xFF, 0xFF, 0xFF, 0xFF, 0x00, 0x00, 0x80, 0x3F], rip_relative: &[] },
            counter: COUNTER,
            script_modifier: MODIFIER,
            request: 3,
            phone: PHONE,
            checked: [whole[0], whole[1], whole[0], whole[1]],
        };
        (page as usize, table)
    }

    /// One test for all of it: the hooks' state is one for the program.
    #[test]
    fn other_code_is_left_alone_and_only_the_phone_keeps_the_counter() {
        let (base, p) = image();
        // SAFETY: the test's page.
        let page = || unsafe { std::slice::from_raw_parts(base as *const u8, 0x1000) }.to_vec();
        let before = page();
        let mut other_code = p;
        other_code.checked[3].2 ^= 1;
        // SAFETY: the page is the image the table is of, and nothing else runs it.
        assert!(unsafe { place(base, other_code) }.is_err());
        assert_eq!(page(), before);

        // SAFETY: the two functions of `image`.
        let (set, clear) = unsafe {
            (
                std::mem::transmute::<usize, extern "system" fn(u32) -> u64>(base + SET),
                std::mem::transmute::<usize, extern "system" fn() -> u64>(base + CLEAR),
            )
        };
        let pending = counter(base, &p);
        set(PHONE);
        assert_eq!(pending.load(Relaxed), 3, "as the title has it");
        clear();

        // SAFETY: as above.
        unsafe { place(base, p) }.expect("the table's own code");
        let after = |held: u32, call: &dyn Fn() -> u64| {
            pending.store(held, Relaxed);
            let answer = call();
            (pending.load(Relaxed), script_modifier(base, &p), answer)
        };
        let cleared = 0x3F80_0000_FFFF_FFFF;
        assert_eq!(after(0, &|| set(OTHER)), (3, OTHER as i32, OTHER.into()), "another modifier resets");
        assert_eq!(after(0, &|| clear()), (3, -1, cleared), "and so does its clear");
        assert_eq!(after(0, &|| set(PHONE)), (0, PHONE as i32, PHONE.into()), "the phone's does not");
        assert_eq!(after(2, &|| clear()), (2, -1, cleared), "nor its clear, which leaves a cut's reset pending");
        assert_eq!(after(0, &|| clear()), (3, -1, cleared), "a clear with none set is the title's");
    }

    #[test]
    fn the_phone_s_request_gives_the_counter_back_what_it_held() {
        const REQUEST: u32 = 3;
        let cases = [
            ("nothing pending", true, 0, REQUEST, 0),
            ("a cut's reset pending", true, 2, REQUEST, 2),
            ("another modifier", false, 0, REQUEST, REQUEST),
            ("a frame counted it down", true, 0, 2, 2),
        ];
        for (name, phone, before, after, want) in cases {
            let counter = AtomicU32::new(before);
            keep_counter(&counter, REQUEST, phone, || counter.store(after, Relaxed));
            assert_eq!(counter.load(Relaxed), want, "{name}");
        }
    }

    #[test]
    fn only_the_phone_s_modifier_set_is_the_phone_s() {
        assert!(is_phone(3553, 3553));
        assert!(!is_phone(63, 3553), "another modifier");
        assert!(!is_phone(-1, -1), "none set and the phone's never set");
    }

    #[test]
    fn fnv1a_is_the_64_bit_one() {
        assert_eq!(fnv1a(b""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fnv1a(b"a"), 0xaf63_dc4c_8601_ec8c);
        assert_eq!(fnv1a(b"foobar"), 0x8594_4171_f739_67e8);
    }
}
