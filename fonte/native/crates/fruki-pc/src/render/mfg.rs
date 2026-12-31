//! More than one generated picture to a frame on an RTX 40, whose library allows one (`FRUKI_MOTOR_MFG_UNLOCKER`; by itself where the player asks for more at the
//! start). From the base's
//! `fruki-gpu/src/mfg.rs`: the library as it is loaded in this process is looked through for the one check it makes, and that is stepped over. No file is
//! changed. Where the check is not found exactly once and in the shape known, nothing is touched and the card keeps what its driver says.
#![allow(clippy::undocumented_unsafe_blocks)]

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering};
use std::sync::{LazyLock, Mutex, PoisonError};

/// NVIDIA GPU architecture class used for MFG unlocker policy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Arch {
    Blackwell,
    Ada,
    AmpereTuring,
    Other,
}

impl Arch {
    const fn to_u8(self) -> u8 {
        match self {
            Arch::Blackwell => 0,
            Arch::Ada => 1,
            Arch::AmpereTuring => 2,
            Arch::Other => 3,
        }
    }

    const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Arch::Blackwell),
            1 => Some(Arch::Ada),
            2 => Some(Arch::AmpereTuring),
            3 => Some(Arch::Other),
            _ => None,
        }
    }
}

const ARCH_UNSET: u8 = u8::MAX;
const IMAGE_DOS_SIGNATURE: u16 = 0x5A4D;
const IMAGE_NT_SIGNATURE: u32 = 0x0000_4550;
const IMAGE_FILE_MACHINE_AMD64: u16 = 0x8664;
const IMAGE_NT_OPTIONAL_HDR64_MAGIC: u16 = 0x020B;
const IMAGE_SCN_MEM_EXECUTE: u32 = 0x2000_0000;

/// 13-byte `ngx_mfg_gate` signature in `nvngx_dlssg.dll` (310.1+):
/// `test dl, dl; jz +disp32; mov esi, <3|5>`.
const GATE_SIG_HEAD: [u8; 2] = [0x84, 0xd2];
const GATE_ORIG_JCC: [u8; 2] = [0x0f, 0x84];
const GATE_PATCHED_JMP: [u8; 2] = [0xeb, 0x04];
const GATE_TARGET_CMP_R8D_1: [u8; 4] = [0x41, 0x83, 0xf8, 0x01];
const GATE_DISP32_MIN: i32 = 0x10;
const GATE_DISP32_MAX: i32 = 0x400;

static ARCH: AtomicU8 = AtomicU8::new(ARCH_UNSET);
/// So many pictures to a frame were asked for at the start ([`begins`]).
static ASKED: AtomicU32 = AtomicU32::new(0);
/// Another maker's unlocker is in this process, or may be: it gives more through Streamline and nothing without.
static OTHERS: AtomicBool = AtomicBool::new(false);
/// Presents wait for the screen's refresh since the start. With pictures between only Streamline's do.
static WAITS: AtomicBool = AtomicBool::new(false);
/// An earlier start found nothing to step over in the library that is here ([`remembers_in`]).
static NO_GATE: AtomicBool = AtomicBool::new(false);
static GATE_PATCHED: AtomicBool = AtomicBool::new(false);
/// Several pictures to a frame failed again and again in this start: one from here on.
static CAME_DOWN: AtomicBool = AtomicBool::new(false);
static GATE_MISSING: AtomicBool = AtomicBool::new(false);
static GATE_REJECTED: AtomicBool = AtomicBool::new(false);
static GATE_MAX_GENERATED: AtomicU32 = AtomicU32::new(5);

fn parse_enabled(value: Option<&str>) -> bool {
    value.is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "on"))
}

/// What the player says of it: on or off; none: [`on`] decides.
fn said() -> Option<bool> {
    super::warp::yes_or_no(std::env::var("FRUKI_MOTOR_MFG_UNLOCKER").ok().as_deref())
}

/// Whether it is on. (The other row, "Force 3x", asks for this one too.) Nothing said, it is on an RTX 40 where more than 2x is asked for at the start: 2x is
/// Streamline's there. `without`: the player would lose something by that ([`OTHERS`], [`WAITS`], [`NO_GATE`]).
pub(super) fn on(said: Option<bool>, forced: bool, arch: Arch, asked: u32, without: bool) -> bool {
    forced || said.unwrap_or(arch == Arch::Ada && asked > 1 && !without)
}

pub(super) fn enabled() -> bool {
    let without = [&OTHERS, &WAITS, &NO_GATE].iter().any(|is| is.load(Ordering::Acquire));
    on(said(), forced(), arch(), ASKED.load(Ordering::Acquire), without)
}

/// The card that is tried first, and how many pictures to a frame are asked for: before the device, which is when it is settled who makes them.
pub(super) fn begins(card: Arch, asked: u32) {
    ARCH.store(card.to_u8(), Ordering::Release);
    ASKED.store(asked, Ordering::Release);
    OTHERS.store(crate::mods::has_winmm() || modules().iter().any(|(_, path)| is_unlocker(path)), Ordering::Release);
    WAITS.store(super::refresh::interval() > 0, Ordering::Release);
    NO_GATE.store(card == Arch::Ada && gate_was_missing(), Ordering::Release);
    if card == Arch::Ada && asked > 1 && said().is_none() && !enabled() {
        tracing::info!("MFG Unlocker: {}", status());
    }
}

/// Whether the player asks for the other maker's library, by the row or by naming its file.
pub(super) fn others_asked() -> bool {
    enabled() || std::env::var_os("FRUKI_MOTOR_MFG_UNLOCKER_DLL").is_some_and(|v| !v.is_empty())
}

/// An RTX 20 or 30 whose player has that library and asks for it: it comes in with Streamline alone, so with our own pacing the card gets nothing from DLSS.
pub(crate) fn needs_streamline() -> bool {
    static THERE: LazyLock<bool> = LazyLock::new(|| crate::mods::unlocker().is_some());
    arch() == Arch::AmpereTuring && others_asked() && *THERE
}

/// Whether 2x is to be made 3x where the card can.
pub(super) fn forced() -> bool {
    parse_enabled(std::env::var("FRUKI_MOTOR_FORCE_MFG_RTX40").ok().as_deref())
}

pub(super) fn classify_adapter_description(description: &str) -> Arch {
    let upper = description.to_ascii_uppercase();
    let has_ada = upper
        .split(|c: char| !c.is_ascii_alphanumeric())
        .any(|w| w == "ADA");
    if has_ada || upper.contains("L40") || (upper.contains("RTX 40") && !upper.contains("QUADRO")) {
        Arch::Ada
    } else if (upper.contains("RTX 50") && !upper.contains("QUADRO")) || upper.contains("BLACKWELL") {
        Arch::Blackwell
    } else if upper.contains("RTX 30")
        || upper.contains("RTX 20")
        || upper.contains("RTX A")
        || upper.contains("QUADRO RTX")
        || upper.contains("TITAN RTX")
    {
        Arch::AmpereTuring
    } else {
        Arch::Other
    }
}

/// The card the game runs on.
pub(super) fn card_is(device: &windows::Win32::Graphics::Direct3D12::ID3D12Device) {
    use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIAdapter1, IDXGIFactory4};
    // SAFETY: a live device, and what the factory answers for its card.
    let desc = unsafe {
        CreateDXGIFactory1::<IDXGIFactory4>().and_then(|factory| factory.EnumAdapterByLuid::<IDXGIAdapter1>(device.GetAdapterLuid())).and_then(|card| card.GetDesc1())
    };
    let Ok(desc) = desc else { return };
    let end = desc.Description.iter().position(|&c| c == 0).unwrap_or(desc.Description.len());
    let kind = if desc.VendorId == 0x10DE { classify_adapter_description(&String::from_utf16_lossy(&desc.Description[..end])) } else { Arch::Other };
    ARCH.store(kind.to_u8(), Ordering::Release);
}

pub(super) fn arch() -> Arch {
    Arch::from_u8(ARCH.load(Ordering::Acquire)).unwrap_or(Arch::Other)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ExecSection {
    rva: u32,
    size: u32,
}

#[derive(Debug, PartialEq, Eq)]
struct PeLayout {
    size_of_image: u32,
    exec_sections: Vec<ExecSection>,
}

fn read_u16_le(bytes: &[u8], off: usize) -> Option<u16> {
    let slice = bytes.get(off..off.checked_add(2)?)?;
    Some(u16::from_le_bytes([slice[0], slice[1]]))
}

fn read_u32_le(bytes: &[u8], off: usize) -> Option<u32> {
    let slice = bytes.get(off..off.checked_add(4)?)?;
    Some(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

fn read_i32_le(bytes: &[u8], off: usize) -> Option<i32> {
    let slice = bytes.get(off..off.checked_add(4)?)?;
    Some(i32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

fn parse_pe_layout(headers: &[u8]) -> Option<PeLayout> {
    if read_u16_le(headers, 0)? != IMAGE_DOS_SIGNATURE {
        return None;
    }
    let e_lfanew = read_i32_le(headers, 0x3C)?;
    if !(0x40..=0x10_000).contains(&e_lfanew) {
        return None;
    }
    let nt = e_lfanew as usize;
    if read_u32_le(headers, nt)? != IMAGE_NT_SIGNATURE {
        return None;
    }
    let file_header = nt.checked_add(4)?;
    if read_u16_le(headers, file_header)? != IMAGE_FILE_MACHINE_AMD64 {
        return None;
    }
    let num_sections = usize::from(read_u16_le(headers, file_header + 2)?);
    let opt_size = usize::from(read_u16_le(headers, file_header + 16)?);
    if opt_size < 112 {
        return None;
    }
    let opt_header = file_header.checked_add(20)?;
    if read_u16_le(headers, opt_header)? != IMAGE_NT_OPTIONAL_HDR64_MAGIC {
        return None;
    }
    let size_of_image = read_u32_le(headers, opt_header + 56)?;
    let sec_table = opt_header.checked_add(opt_size)?;
    let table_bytes = num_sections.checked_mul(40)?;
    let _ = headers.get(sec_table..sec_table.checked_add(table_bytes)?)?;

    let mut exec_sections = Vec::new();
    for idx in 0..num_sections {
        let sec = sec_table + idx * 40;
        let virtual_size = read_u32_le(headers, sec + 8)?;
        let virtual_address = read_u32_le(headers, sec + 12)?;
        let raw_size = read_u32_le(headers, sec + 16)?;
        let characteristics = read_u32_le(headers, sec + 36)?;
        if (characteristics & IMAGE_SCN_MEM_EXECUTE) == 0 {
            continue;
        }
        let span = if virtual_size != 0 { virtual_size } else { raw_size };
        if virtual_address < size_of_image && span > 0 {
            exec_sections.push(ExecSection {
                rva: virtual_address,
                size: span.min(size_of_image - virtual_address),
            });
        }
    }
    Some(PeLayout { size_of_image, exec_sections })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum GateKind {
    Unpatched,
    AlreadyPatched,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct GateCandidate {
    rva: u32,
    patch_rva: u32,
    disp32: i32,
    target_rva: u32,
    kind: GateKind,
    max_gen: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum GateScanResult {
    Found(GateCandidate),
    NotFound,
    Ambiguous(usize),
    Invalid(&'static str),
}

struct ExecSlice<'a> {
    rva: u32,
    bytes: &'a [u8],
}

fn match_gate_window(win: &[u8]) -> Option<(GateKind, i32, u32)> {
    if win.len() < 13 || win[0..2] != GATE_SIG_HEAD {
        return None;
    }
    let kind = if win[2..4] == GATE_ORIG_JCC {
        GateKind::Unpatched
    } else if win[2..4] == GATE_PATCHED_JMP {
        GateKind::AlreadyPatched
    } else {
        return None;
    };
    let disp32 = i32::from_le_bytes([win[4], win[5], win[6], win[7]]);
    if !(GATE_DISP32_MIN..=GATE_DISP32_MAX).contains(&disp32) {
        return None;
    }
    if win[8] != 0xbe || !matches!(win[9], 3 | 5) || win[10..13] != [0x00, 0x00, 0x00] {
        return None;
    }
    Some((kind, disp32, u32::from(win[9])))
}

fn scan_and_validate_gate(
    sections: &[ExecSlice<'_>],
    size_of_image: u32,
    read_target_4: impl Fn(u32) -> Option<[u8; 4]>,
    verify_seh: impl Fn(u32, u32) -> bool,
) -> GateScanResult {
    let mut matches: Vec<(u32, GateKind, i32, u32)> = Vec::new();
    for sec in sections {
        for (offset, win) in sec.bytes.windows(13).enumerate() {
            if let Some((kind, disp32, max_gen)) = match_gate_window(win) {
                let Some(rva) = u32::try_from(offset).ok().and_then(|o| sec.rva.checked_add(o)) else {
                    continue;
                };
                matches.push((rva, kind, disp32, max_gen));
            }
        }
    }
    if matches.is_empty() {
        return GateScanResult::NotFound;
    }
    if matches.len() != 1 {
        return GateScanResult::Ambiguous(matches.len());
    }

    let (rva, kind, disp32, max_gen) = matches[0];
    let Some(patch_rva) = rva.checked_add(2) else {
        return GateScanResult::Invalid("patch RVA overflow");
    };
    let target = i64::from(rva) + 8 + i64::from(disp32);
    if target < 0 || target + 4 > i64::from(size_of_image) {
        return GateScanResult::Invalid("gate branch target is outside module bounds");
    }
    let target_rva = target as u32;
    if read_target_4(target_rva) != Some(GATE_TARGET_CMP_R8D_1) {
        return GateScanResult::Invalid("gate branch target does not start with cmp r8d, 1");
    }
    let Some(seh_end_rva) = target_rva.checked_add(3) else {
        return GateScanResult::Invalid("SEH target RVA overflow");
    };
    if !verify_seh(rva, seh_end_rva) {
        return GateScanResult::Invalid("gate site and branch target do not share valid SEH entries in this image");
    }
    GateScanResult::Found(GateCandidate {
        rva,
        patch_rva,
        disp32,
        target_rva,
        kind,
        max_gen,
    })
}

fn is_readable_protect(protect: u32) -> bool {
    use windows_sys::Win32::System::Memory::{
        PAGE_EXECUTE_READ, PAGE_EXECUTE_READWRITE, PAGE_EXECUTE_WRITECOPY, PAGE_GUARD,
        PAGE_NOCACHE, PAGE_READONLY, PAGE_READWRITE, PAGE_WRITECOMBINE, PAGE_WRITECOPY,
    };

    if (protect & (PAGE_GUARD | PAGE_NOCACHE | PAGE_WRITECOMBINE)) != 0 {
        return false;
    }
    matches!(
        protect & 0xFF,
        PAGE_READONLY
            | PAGE_READWRITE
            | PAGE_WRITECOPY
            | PAGE_EXECUTE_READ
            | PAGE_EXECUTE_READWRITE
            | PAGE_EXECUTE_WRITECOPY
    )
}

fn range_is_readable(start: *const u8, len: usize) -> bool {
    use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEMORY_BASIC_INFORMATION, VirtualQuery};

    if len == 0 {
        return true;
    }
    let mut cursor = start as usize;
    let Some(end) = cursor.checked_add(len) else {
        return false;
    };
    while cursor < end {
        let mut mbi = MEMORY_BASIC_INFORMATION::default();
        // SAFETY: `mbi` is valid stack storage for `VirtualQuery`.
        let queried = unsafe { VirtualQuery(cursor as *const _, &mut mbi, size_of_val(&mbi)) };
        if queried == 0 || mbi.State != MEM_COMMIT || !is_readable_protect(mbi.Protect) {
            return false;
        }
        let region_end = (mbi.BaseAddress as usize).saturating_add(mbi.RegionSize);
        if region_end <= cursor {
            return false;
        }
        cursor = region_end;
    }
    true
}

#[derive(Debug, PartialEq, Eq)]
enum PatchOutcome {
    Patched { rva: u32, max_gen: u32 },
    AlreadyPatched { max_gen: u32 },
    GateMissing,
    Rejected(&'static str),
}

fn inspect_and_patch_module(module: windows_sys::Win32::Foundation::HMODULE) -> PatchOutcome {
    use std::sync::atomic::AtomicU16;
    use windows_sys::Win32::System::Diagnostics::Debug::{FlushInstructionCache, RtlLookupFunctionEntry};
    use windows_sys::Win32::System::Memory::{
        MEM_COMMIT, MEMORY_BASIC_INFORMATION, PAGE_EXECUTE_READ, PAGE_EXECUTE_READWRITE,
        PAGE_EXECUTE_WRITECOPY, PAGE_GUARD, VirtualProtect, VirtualQuery,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcess;

    let base = module as *const u8;
    if base.is_null() {
        return PatchOutcome::Rejected("null module handle");
    }

    let mut hdr_mbi = MEMORY_BASIC_INFORMATION::default();
    // SAFETY: `hdr_mbi` is valid stack storage for `VirtualQuery`.
    if unsafe { VirtualQuery(base.cast(), &mut hdr_mbi, size_of_val(&hdr_mbi)) } == 0
        || hdr_mbi.State != MEM_COMMIT
        || !is_readable_protect(hdr_mbi.Protect)
    {
        return PatchOutcome::Rejected("module header is not readable");
    }
    let hdr_avail = (hdr_mbi.BaseAddress as usize)
        .saturating_add(hdr_mbi.RegionSize)
        .saturating_sub(base as usize)
        .min(0x10_000);
    if hdr_avail < 0x100 {
        return PatchOutcome::Rejected("module header region too small");
    }
    // SAFETY: `VirtualQuery` confirmed `hdr_avail` committed readable bytes starting at `base`.
    let header_bytes = unsafe { std::slice::from_raw_parts(base, hdr_avail) };
    let Some(layout) = parse_pe_layout(header_bytes) else {
        return PatchOutcome::Rejected("invalid PE64 header");
    };

    let mut sections = Vec::with_capacity(layout.exec_sections.len());
    for sec in &layout.exec_sections {
        // SAFETY: `sec.rva` is bounded by `size_of_image`, and `range_is_readable` checks pages before slicing.
        let sec_ptr = unsafe { base.add(sec.rva as usize) };
        if !range_is_readable(sec_ptr, sec.size as usize) {
            continue;
        }
        // SAFETY: `range_is_readable` confirmed every page in `[sec_ptr .. sec_ptr + sec.size]` is committed & readable.
        let bytes = unsafe { std::slice::from_raw_parts(sec_ptr, sec.size as usize) };
        sections.push(ExecSlice { rva: sec.rva, bytes });
    }

    let scan = scan_and_validate_gate(
        &sections,
        layout.size_of_image,
        |target_rva| {
            let end = target_rva.checked_add(4)?;
            if end > layout.size_of_image {
                return None;
            }
            // SAFETY: `target_rva + 4 <= size_of_image`, guarded by `range_is_readable`.
            let ptr = unsafe { base.add(target_rva as usize) };
            if !range_is_readable(ptr, 4) {
                return None;
            }
            // SAFETY: 4 readable bytes verified by `range_is_readable`.
            Some(unsafe { ptr.cast::<[u8; 4]>().read_unaligned() })
        },
        |rva, seh_end_rva| {
            let base_u64 = base as u64;
            let mut img_a = 0u64;
            let mut img_b = 0u64;
            // SAFETY: querying SEH unwind metadata for addresses within the loaded module.
            let fn_a = unsafe { RtlLookupFunctionEntry(base_u64 + u64::from(rva), &mut img_a, std::ptr::null_mut()) };
            // SAFETY: querying SEH unwind metadata for addresses within the loaded module.
            let fn_b = unsafe { RtlLookupFunctionEntry(base_u64 + u64::from(seh_end_rva), &mut img_b, std::ptr::null_mut()) };
            !fn_a.is_null() && !fn_b.is_null() && img_a == base_u64 && img_b == base_u64
        },
    );

    let cand = match scan {
        GateScanResult::Found(cand) => cand,
        GateScanResult::NotFound => return PatchOutcome::GateMissing,
        GateScanResult::Ambiguous(_) => return PatchOutcome::Rejected("multiple gate signature matches"),
        GateScanResult::Invalid(why) => return PatchOutcome::Rejected(why),
    };

    // SAFETY: `cand.patch_rva` lies inside a validated executable section of `module`.
    let patch_ptr = unsafe { base.add(cand.patch_rva as usize) };

    let mut mbi = MEMORY_BASIC_INFORMATION::default();
    // SAFETY: `mbi` is valid stack storage for `VirtualQuery`.
    if unsafe { VirtualQuery(patch_ptr.cast(), &mut mbi, size_of_val(&mbi)) } == 0 || mbi.State != MEM_COMMIT {
        return PatchOutcome::Rejected("patch page is not committed");
    }
    let remaining = (mbi.BaseAddress as usize)
        .saturating_add(mbi.RegionSize)
        .saturating_sub(patch_ptr as usize);
    if remaining < 2 {
        return PatchOutcome::Rejected("patch crosses memory region");
    }

    if cand.kind == GateKind::AlreadyPatched {
        let base_prot = mbi.Protect & 0xFF;
        if (mbi.Protect & PAGE_GUARD) == 0
            && matches!(base_prot, PAGE_EXECUTE_READ | PAGE_EXECUTE_WRITECOPY | PAGE_EXECUTE_READWRITE)
        {
            return PatchOutcome::AlreadyPatched { max_gen: cand.max_gen };
        }
        return PatchOutcome::Rejected("unexpected page protection on already-patched gate");
    }

    if (mbi.Protect & 0xFF) != PAGE_EXECUTE_READ || (mbi.Protect & PAGE_GUARD) != 0 {
        return PatchOutcome::Rejected("gate page is not PAGE_EXECUTE_READ");
    }

    let mut old_protect = 0u32;
    // SAFETY: `patch_ptr` is within a committed `PAGE_EXECUTE_READ` region of at least 2 bytes.
    if unsafe { VirtualProtect(patch_ptr.cast(), 2, PAGE_EXECUTE_WRITECOPY, &mut old_protect) } == 0 {
        return PatchOutcome::Rejected("VirtualProtect(PAGE_EXECUTE_WRITECOPY) failed");
    }

    // SAFETY: `patch_ptr` is committed and writable for 2 bytes under `PAGE_EXECUTE_WRITECOPY`.
    unsafe {
        if (patch_ptr as usize).is_multiple_of(2) {
            (*(patch_ptr as *const AtomicU16)).store(u16::from_le_bytes(GATE_PATCHED_JMP), Ordering::SeqCst);
        } else {
            std::ptr::write_unaligned(
                patch_ptr.cast::<u16>().cast_mut(),
                u16::from_le_bytes(GATE_PATCHED_JMP),
            );
        }
        FlushInstructionCache(GetCurrentProcess(), patch_ptr.cast(), 2);
    }

    let mut restored = 0u32;
    // SAFETY: restores `old_protect` on the patched 2-byte range.
    unsafe {
        VirtualProtect(patch_ptr.cast(), 2, old_protect, &mut restored);
    }

    PatchOutcome::Patched {
        rva: cand.rva,
        max_gen: cand.max_gen,
    }
}

fn is_dlssg_provider_path(full_path: &str, file_name: &str) -> bool {
    let file_name_lower = file_name.to_ascii_lowercase();
    if file_name_lower.contains("nvngx_dlssg") {
        return true;
    }
    let full_path_lower = full_path.to_ascii_lowercase();
    (full_path_lower.contains("\\models\\dlssg\\") || full_path_lower.contains("/models/dlssg/"))
        && file_name_lower.ends_with(".bin")
}

/// Whether a library is another maker's unlocker, by its name: whatever loaded it, and from wherever. (`winmm.dll` is what they go by most often, and
/// Windows' own is none.)
fn is_unlocker(path: &str) -> bool {
    let path = path.to_ascii_lowercase().replace('/', "\\");
    let name = name_of(&path);
    name.replace(['-', '_', ' '], "").contains("mfgunlock") || name == "winmm.dll" && !path.ends_with("\\system32\\winmm.dll")
}

/// The libraries of frame generation that are loaded by now, and where from.
fn providers() -> Vec<(windows_sys::Win32::Foundation::HMODULE, String)> {
    modules().into_iter().filter(|(_, path)| is_dlssg_provider_path(path, name_of(path))).collect()
}

/// All libraries that are loaded by now, and where from.
fn modules() -> Vec<(windows_sys::Win32::Foundation::HMODULE, String)> {
    use windows_sys::Win32::Foundation::HMODULE;
    use windows_sys::Win32::System::LibraryLoader::GetModuleFileNameW;
    use windows_sys::Win32::System::ProcessStatus::EnumProcessModules;
    use windows_sys::Win32::System::Threading::GetCurrentProcess;

    // SAFETY: `GetCurrentProcess()` returns a pseudo-handle requiring no close.
    let process = unsafe { GetCurrentProcess() };
    let mut modules: Vec<HMODULE> = vec![std::ptr::null_mut(); 512];
    let mut needed = 0u32;
    loop {
        let cap_bytes = (modules.len() * size_of::<HMODULE>()) as u32;
        // SAFETY: `modules` is writable for `cap_bytes` bytes.
        if unsafe { EnumProcessModules(process, modules.as_mut_ptr(), cap_bytes, &mut needed) } == 0 {
            return Vec::new();
        }
        let count = (needed as usize) / size_of::<HMODULE>();
        if count <= modules.len() {
            modules.truncate(count);
            break;
        }
        modules.resize(count, std::ptr::null_mut());
    }
    let mut path_buf = [0u16; 1024];
    let mut all = Vec::new();
    for module in modules.into_iter().filter(|module| !module.is_null()) {
        // SAFETY: `module` was returned by `EnumProcessModules`; `path_buf` is valid UTF-16 storage.
        let len = unsafe { GetModuleFileNameW(module, path_buf.as_mut_ptr(), path_buf.len() as u32) };
        all.push((module, String::from_utf16_lossy(&path_buf[..len as usize])));
    }
    all
}

fn name_of(path: &str) -> &str {
    path.rsplit(['\\', '/']).next().unwrap_or(path)
}

/// Those libraries with their versions, for the log.
pub(super) fn libraries() -> String {
    let all: Vec<String> = providers()
        .iter()
        .map(|(_, path)| match std::fs::read(path).ok().and_then(|file| super::warp::version(&file)) {
            Some([a, b, c, d]) => format!("{} {a}.{b}.{c}.{d}", name_of(path)),
            None => format!("{}, version not known", name_of(path)),
        })
        .collect();
    if all.is_empty() { "nvngx_dlssg.dll is not loaded".into() } else { all.join(", ") }
}

// ---- A library without the check ----------------------------------------------------------------------------------------------------------

/// Goes up when more kinds of the check are known: what was kept of a library before that says nothing any more.
const KNOWS: u32 = 1;
static GATE_FILE: Mutex<Option<PathBuf>> = Mutex::new(None);

/// Where it is kept that the library has no check known here. The next start knows it before the card is opened, and leaves an RTX 40 its 2x by Streamline.
pub(crate) fn remembers_in(folder: &Path) {
    *GATE_FILE.lock().unwrap_or_else(PoisonError::into_inner) = Some(folder.join("mfg-no-gate.txt"));
}

/// The library in the first of `folders` that has it, as it is now.
fn library_of(folders: &[PathBuf]) -> Option<String> {
    let file = folders.iter().map(|f| f.join("nvngx_dlssg.dll")).find(|f| f.is_file())?;
    let said = file.metadata().ok()?;
    let changed = said.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
    Some(format!("{KNOWS}\n{}\n{} {changed}\n", file.display(), said.len()))
}

fn gate_was_missing() -> bool {
    let kept = GATE_FILE.lock().unwrap_or_else(PoisonError::into_inner).as_ref().and_then(|file| std::fs::read_to_string(file).ok());
    kept.is_some_and(|kept| library_of(&super::nvidia_files::folders()) == Some(kept))
}

/// `library`: the one without it; none: it was found, and what was kept goes.
fn keep_gate(library: Option<String>) {
    let file = GATE_FILE.lock().unwrap_or_else(PoisonError::into_inner);
    let Some(file) = file.as_ref() else { return };
    let went = match library {
        Some(library) => std::fs::write(file, library),
        None if file.is_file() => std::fs::remove_file(file),
        None => Ok(()),
    };
    if let Err(e) = went {
        tracing::warn!("MFG Unlocker: {}: {e}", file.display());
    }
}

/// Looks through the libraries of frame generation loaded by now, on an RTX 40 where it is on. Once it is done, no more. Never while Streamline is at work: the
/// library may be in its use.
pub(super) fn try_unlock_loaded_providers() {
    if GATE_PATCHED.load(Ordering::Acquire) || !enabled() || arch() != Arch::Ada || super::streamline::is_at_work() {
        return;
    }

    let mut any_patched = false;
    let mut any_missing = false;
    let mut any_rejected = false;
    let mut discovered_max_gen: Option<u32> = None;

    for (module, full_path) in providers() {
        let file_name = name_of(&full_path);
        match inspect_and_patch_module(module) {
            PatchOutcome::Patched { rva, max_gen } => {
                any_patched = true;
                discovered_max_gen = Some(max_gen);
                tracing::info!(
                    module = %file_name,
                    rva = format_args!("{rva:#x}"),
                    max_x = max_gen + 1,
                    "MFG Unlocker: Ada ngx_mfg_gate patched"
                );
            }
            PatchOutcome::AlreadyPatched { max_gen } => {
                any_patched = true;
                discovered_max_gen = Some(max_gen);
                tracing::debug!(
                    module = %file_name,
                    max_x = max_gen + 1,
                    "MFG Unlocker: Ada ngx_mfg_gate already patched"
                );
            }
            PatchOutcome::GateMissing => {
                any_missing = true;
                tracing::warn!(
                    module = %file_name,
                    "MFG Unlocker: nvngx_dlssg lacks multi-frame gate; 2x stays the most"
                );
            }
            PatchOutcome::Rejected(why) => {
                any_rejected = true;
                tracing::warn!(
                    module = %file_name,
                    reason = why,
                    "MFG Unlocker: Ada ngx_mfg_gate validation rejected patch; holding safe cap"
                );
            }
        }
    }

    if any_patched {
        if let Some(max_gen) = discovered_max_gen {
            GATE_MAX_GENERATED.store(max_gen.clamp(1, 5), Ordering::Release);
        }
        GATE_PATCHED.store(true, Ordering::Release);
        GATE_MISSING.store(false, Ordering::Release);
        GATE_REJECTED.store(false, Ordering::Release);
        keep_gate(None);
    } else if !GATE_PATCHED.load(Ordering::Acquire) {
        if any_missing {
            GATE_MISSING.store(true, Ordering::Release);
        }
        if any_rejected {
            GATE_REJECTED.store(true, Ordering::Release);
        }
        if (any_missing || any_rejected)
            && let Some(library) = library_of(&super::nvidia_files::folders())
        {
            keep_gate(Some(library));
        }
    }
}

/// How many pictures to a frame there may be, where the driver says `native`.
pub(super) fn most(native: u32) -> u32 {
    let patched = GATE_PATCHED.load(Ordering::Acquire).then(|| GATE_MAX_GENERATED.load(Ordering::Acquire));
    most_with(native, patched, CAME_DOWN.load(Ordering::Acquire))
}

fn most_with(native: u32, patched: Option<u32>, down: bool) -> u32 {
    if down {
        return 1;
    }
    patched.map_or(native, |most| native.max(most)).clamp(1, super::generate::MOST)
}

/// What the log says beside the number the driver has for this card, which knows nothing of the unlock.
pub(super) fn beside(native: u32) -> String {
    beside_with(native, most(native), arch() == Arch::Ada && enabled())
}

fn beside_with(native: u32, most: u32, on: bool) -> String {
    match most > native {
        true => format!(", and up to {most} ({}x) with the RTX 40's unlock", most + 1),
        false if on => ", before the RTX 40's unlock, which is on and comes when its library is loaded".into(),
        false => String::new(),
    }
}

/// `each` pictures to a frame failed again and again: whether it goes on with one instead, until the next start. Once, and only where the unlock gave more.
pub(super) fn comes_down(each: u32) -> bool {
    let down = may_come_down(each, GATE_PATCHED.load(Ordering::Acquire), CAME_DOWN.load(Ordering::Acquire));
    if down {
        CAME_DOWN.store(true, Ordering::Release);
    }
    down
}

/// It did.
pub(super) fn came_down() -> bool {
    CAME_DOWN.load(Ordering::Acquire)
}

fn may_come_down(each: u32, patched: bool, did: bool) -> bool {
    each > 1 && patched && !did
}

/// Whether the card is one of those the unlockers are made for, ours or the other maker's.
pub(crate) fn is_for_this_card() -> bool {
    matches!(arch(), Arch::Ada | Arch::AmpereTuring)
}

pub(super) const TURN_ON: &str = "For more, turn on the MFG unlocker and restart";
pub(super) const NEXT_START: &str = "More than 2x counts from the next start on";
const REFRESH: &str = "For more, turn VSync (Sync interval) off, or the MFG unlocker on, and restart";
const PACING: &str = "More than 2x needs Frame generation pacing on auto or Fruki, from the next start on";

const FAILED: &str = "More than 2x failed here, and the log says how";

/// How an RTX 40 comes to more than the 2x it makes in this start, or why not; none: it does not, or this start has it.
pub(super) fn more() -> Option<&'static str> {
    if came_down() {
        return Some(FAILED);
    }
    let never = OTHERS.load(Ordering::Acquire) || NO_GATE.load(Ordering::Acquire);
    more_with(arch(), said(), enabled(), [never, super::streamline::is_named(), super::refresh::interval() > 0])
}

/// `never`: it does not come on by itself here. `named`: Streamline was chosen by name, and is there at the next start as well. `waits`: VSync is on now.
fn more_with(arch: Arch, said: Option<bool>, enabled: bool, [never, named, waits]: [bool; 3]) -> Option<&'static str> {
    match said {
        _ if enabled || arch != Arch::Ada => None,
        Some(_) => (!named).then_some(TURN_ON),
        None if never => None,
        None if named => Some(PACING),
        None if waits => Some(REFRESH),
        None => Some(NEXT_START),
    }
}

/// The other maker's library is there and was not loaded this time.
const LEFT_OUT: &str = "Not in use now: on an RTX 20 or 30 this mod works through Streamline only. Set Frame generation pacing to auto or Streamline, have frame generation and the upscaler on, and start the game again.";

/// Streamline asks nobody but the card, so an RTX 40 stays at one picture to a frame there however the library in use was changed. (Unless a mod of the
/// player's changes Streamline as well: then it says more.)
const HELD: &str = "On, but Streamline paces the pictures now, and through it an RTX 40 stays at 2x. For 3x and more set Frame generation pacing to auto or fruki and restart.";

fn held_at_two(arch: Arch, enabled: bool, most: Option<u32>) -> bool {
    arch == Arch::Ada && enabled && most == Some(1)
}

/// The player wants more than 2x on an RTX 40, and Streamline, which makes the pictures now, gives no more.
pub(crate) fn is_held_by_streamline() -> bool {
    held_at_two(arch(), enabled(), super::streamline::most())
}

/// What became of it, for the menu's row.
pub(crate) fn status() -> &'static str {
    if arch() == Arch::AmpereTuring && crate::mods::unlocker_loaded() {
        return "On: the mod for the RTX 20 and 30 is loaded. DLSS's upscaler may refuse to start beside it.";
    }
    if needs_streamline() {
        return LEFT_OUT;
    }
    if is_held_by_streamline() {
        return HELD;
    }
    if came_down() {
        return "On, but more than 2x failed again and again in this start. The log says how.";
    }
    if arch() == Arch::Ada && said().is_none() && !enabled() {
        return by_itself([OTHERS.load(Ordering::Acquire), NO_GATE.load(Ordering::Acquire), super::refresh::interval() > 0]);
    }
    status_with(arch(), enabled(), GATE_PATCHED.load(Ordering::Acquire), GATE_MISSING.load(Ordering::Acquire) || GATE_REJECTED.load(Ordering::Acquire))
}

/// What the row says where nothing is said of it and it is not on.
fn by_itself([others, no_gate, waits]: [bool; 3]) -> &'static str {
    match () {
        () if others => "Automatic: off, because a mod of another maker is loaded that may be an unlocker itself (MFGUnlocker or winmm.dll).",
        () if no_gate => "Automatic: off, because the nvngx_dlssg.dll here is too old or unknown to it, so 2x is the most. A newer one, or on, tries it again.",
        () if waits => "Automatic: off while VSync (Sync interval) is on, because 3x and more do not wait for the screen's refresh. For 3x and more turn VSync off, or this on, and restart.",
        () => "Automatic: it turns on by itself when 3x or more is chosen at the start of the game. 2x does not need it.",
    }
}

fn status_with(arch: Arch, enabled: bool, patched: bool, refused: bool) -> &'static str {
    match arch {
        Arch::Blackwell => "Not needed on this card: it makes several pictures to a frame by itself.",
        Arch::AmpereTuring if !enabled => "Off now. It counts from the next start on.",
        Arch::AmpereTuring => "Does nothing yet: on an RTX 20 or 30 it needs that mod's own file (winmm.dll or MFGUnlocker.dll in a folder mfg), Streamline's files, and frame generation on at the start.",
        Arch::Other => "Does nothing on this card: it is for the RTX 40.",
        Arch::Ada if !enabled => "Off now. It counts from the next start on.",
        Arch::Ada if patched => "On: this card may make more than one picture to a frame.",
        Arch::Ada if refused => "On, but the nvngx_dlssg.dll in use is too old or unknown to it, so 2x is the most. `fruki-motor.exe get-dlss` fetches a newer one.",
        Arch::Ada => "On. It acts when frame generation begins.",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build_test_pe(sections: &[(u32, u32, &[u8])], size_of_image: u32) -> Vec<u8> {
        let mut img = vec![0u8; size_of_image as usize];
        // DOS header
        img[0..2].copy_from_slice(&IMAGE_DOS_SIGNATURE.to_le_bytes());
        let nt: usize = 0x80;
        img[0x3C..0x40].copy_from_slice(&(nt as u32).to_le_bytes());
        // NT signature + COFF header
        img[nt..nt + 4].copy_from_slice(&IMAGE_NT_SIGNATURE.to_le_bytes());
        img[nt + 4..nt + 6].copy_from_slice(&IMAGE_FILE_MACHINE_AMD64.to_le_bytes());
        img[nt + 6..nt + 8].copy_from_slice(&(sections.len() as u16).to_le_bytes());
        let opt_size: u16 = 0xF0;
        img[nt + 20..nt + 22].copy_from_slice(&opt_size.to_le_bytes());
        // Optional header (PE32+)
        let opt = nt + 24;
        img[opt..opt + 2].copy_from_slice(&IMAGE_NT_OPTIONAL_HDR64_MAGIC.to_le_bytes());
        img[opt + 56..opt + 60].copy_from_slice(&size_of_image.to_le_bytes());
        img[opt + 60..opt + 64].copy_from_slice(&0x400u32.to_le_bytes());
        // Section headers
        let sec_table = opt + usize::from(opt_size);
        for (i, &(rva, chars, bytes)) in sections.iter().enumerate() {
            let s = sec_table + i * 40;
            let vsize = bytes.len() as u32;
            img[s + 8..s + 12].copy_from_slice(&vsize.to_le_bytes());
            img[s + 12..s + 16].copy_from_slice(&rva.to_le_bytes());
            img[s + 16..s + 20].copy_from_slice(&vsize.to_le_bytes());
            img[s + 36..s + 40].copy_from_slice(&chars.to_le_bytes());
            img[rva as usize..rva as usize + bytes.len()].copy_from_slice(bytes);
        }
        img
    }

    fn scan_pe_bytes(image: &[u8], seh_ok: bool) -> GateScanResult {
        let layout = parse_pe_layout(image).expect("valid test PE");
        let slices: Vec<ExecSlice<'_>> = layout
            .exec_sections
            .iter()
            .map(|sec| ExecSlice {
                rva: sec.rva,
                bytes: &image[sec.rva as usize..sec.rva as usize + sec.size as usize],
            })
            .collect();
        scan_and_validate_gate(
            &slices,
            layout.size_of_image,
            |target_rva| {
                let s = image.get(target_rva as usize..target_rva as usize + 4)?;
                Some([s[0], s[1], s[2], s[3]])
            },
            |_, _| seh_ok,
        )
    }

    fn gate_bytes_with(patched: bool, disp32: i32, max_gen: u8) -> [u8; 13] {
        let jcc = if patched { GATE_PATCHED_JMP } else { GATE_ORIG_JCC };
        let d = disp32.to_le_bytes();
        [
            0x84, 0xd2,
            jcc[0], jcc[1],
            d[0], d[1], d[2], d[3],
            0xbe, max_gen, 0x00, 0x00, 0x00,
        ]
    }

    fn gate_bytes(patched: bool) -> [u8; 13] {
        gate_bytes_with(patched, 0x0103, 5)
    }

    #[test]
    fn pe_gate_finder_unique_match_and_already_patched() {
        let mut text = vec![0x90u8; 0x400];
        let gate_off = 0x40usize;
        text[gate_off..gate_off + 13].copy_from_slice(&gate_bytes(false));
        let target_off = gate_off + 8 + 0x0103;
        text[target_off..target_off + 4].copy_from_slice(&GATE_TARGET_CMP_R8D_1);

        let pe = build_test_pe(&[(0x1000, IMAGE_SCN_MEM_EXECUTE, &text)], 0x2000);
        assert_eq!(
            scan_pe_bytes(&pe, true),
            GateScanResult::Found(GateCandidate {
                rva: 0x1040,
                patch_rva: 0x1042,
                disp32: 0x0103,
                target_rva: 0x1040 + 8 + 0x0103,
                kind: GateKind::Unpatched,
                max_gen: 5,
            })
        );

        // Already patched [0xeb, 0x04] is recognized cleanly.
        let mut text_patched = text.clone();
        text_patched[gate_off..gate_off + 13].copy_from_slice(&gate_bytes(true));
        let pe_patched = build_test_pe(&[(0x1000, IMAGE_SCN_MEM_EXECUTE, &text_patched)], 0x2000);
        assert_eq!(
            scan_pe_bytes(&pe_patched, true),
            GateScanResult::Found(GateCandidate {
                rva: 0x1040,
                patch_rva: 0x1042,
                disp32: 0x0103,
                target_rva: 0x1040 + 8 + 0x0103,
                kind: GateKind::AlreadyPatched,
                max_gen: 5,
            })
        );
    }

    #[test]
    fn pe_gate_finder_supports_4x_310_1_variants_custom_disp32_unaligned_and_seh_end_byte() {
        // 1) DLSS-G 310.1-310.6 (max_gen = 3), custom disp32 = 0x240, odd (unaligned) RVA!
        let mut text = vec![0x90u8; 0x500];
        let gate_off = 0x41usize; // patch_rva = 0x1043 (odd)
        let disp32 = 0x0240i32;
        text[gate_off..gate_off + 13].copy_from_slice(&gate_bytes_with(false, disp32, 3));
        let target_off = gate_off + 8 + disp32 as usize;
        text[target_off..target_off + 4].copy_from_slice(&GATE_TARGET_CMP_R8D_1);
        let pe = build_test_pe(&[(0x1000, IMAGE_SCN_MEM_EXECUTE, &text)], 0x2000);

        let layout = parse_pe_layout(&pe).unwrap();
        let slices: Vec<ExecSlice<'_>> = layout
            .exec_sections
            .iter()
            .map(|sec| ExecSlice {
                rva: sec.rva,
                bytes: &pe[sec.rva as usize..sec.rva as usize + sec.size as usize],
            })
            .collect();
        let observed_seh_end = std::cell::Cell::new(0u32);
        let res = scan_and_validate_gate(
            &slices,
            layout.size_of_image,
            |target_rva| {
                let s = pe.get(target_rva as usize..target_rva as usize + 4)?;
                Some([s[0], s[1], s[2], s[3]])
            },
            |rva, seh_end| {
                assert_eq!(rva, 0x1041);
                observed_seh_end.set(seh_end);
                true
            },
        );
        let expected_target = 0x1041 + 8 + disp32 as u32;
        assert_eq!(observed_seh_end.get(), expected_target + 3);
        assert_eq!(
            res,
            GateScanResult::Found(GateCandidate {
                rva: 0x1041,
                patch_rva: 0x1043,
                disp32,
                target_rva: expected_target,
                kind: GateKind::Unpatched,
                max_gen: 3,
            })
        );

        // 2) Reject disp32 outside 0x10..=0x400 or unsupported max_gen (e.g. 7)
        let mut out_of_range = vec![0x90u8; 0x600];
        out_of_range[0x40..0x40 + 13].copy_from_slice(&gate_bytes_with(false, 0x0401, 5));
        out_of_range[0x100..0x100 + 13].copy_from_slice(&gate_bytes_with(false, 0x0008, 5));
        out_of_range[0x200..0x200 + 13].copy_from_slice(&gate_bytes_with(false, 0x0103, 7));
        let pe_bad = build_test_pe(&[(0x1000, IMAGE_SCN_MEM_EXECUTE, &out_of_range)], 0x2000);
        assert_eq!(scan_pe_bytes(&pe_bad, true), GateScanResult::NotFound);
    }

    #[test]
    fn pe_gate_finder_rejects_duplicates_bad_target_and_seh() {
        // 1) Missing gate -> NotFound (also verify non-executable section is ignored)
        let mut rdata = vec![0u8; 0x300];
        rdata[0x20..0x20 + 13].copy_from_slice(&gate_bytes(false));
        let pe_non_exec = build_test_pe(
            &[
                (0x1000, IMAGE_SCN_MEM_EXECUTE, &[0x90u8; 0x100]),
                (0x2000, 0x4000_0000, &rdata), // IMAGE_SCN_MEM_READ only
            ],
            0x3000,
        );
        assert_eq!(scan_pe_bytes(&pe_non_exec, true), GateScanResult::NotFound);

        // 2) Duplicate matches -> Ambiguous(2)
        let mut dup_text = vec![0x90u8; 0x600];
        dup_text[0x20..0x20 + 13].copy_from_slice(&gate_bytes(false));
        dup_text[0x20 + 8 + 0x103..0x20 + 8 + 0x103 + 4].copy_from_slice(&GATE_TARGET_CMP_R8D_1);
        dup_text[0x200..0x200 + 13].copy_from_slice(&gate_bytes(false));
        dup_text[0x200 + 8 + 0x103..0x200 + 8 + 0x103 + 4].copy_from_slice(&GATE_TARGET_CMP_R8D_1);
        let pe_dup = build_test_pe(&[(0x1000, IMAGE_SCN_MEM_EXECUTE, &dup_text)], 0x2000);
        assert_eq!(scan_pe_bytes(&pe_dup, true), GateScanResult::Ambiguous(2));

        // 3) Wrong instruction at branch target -> Invalid
        let mut bad_target = vec![0x90u8; 0x400];
        bad_target[0x40..0x40 + 13].copy_from_slice(&gate_bytes(false));
        let pe_bad_target = build_test_pe(&[(0x1000, IMAGE_SCN_MEM_EXECUTE, &bad_target)], 0x2000);
        assert!(matches!(scan_pe_bytes(&pe_bad_target, true), GateScanResult::Invalid(_)));

        // 4) SEH unwind mismatch -> Invalid
        let mut valid_text = vec![0x90u8; 0x400];
        valid_text[0x40..0x40 + 13].copy_from_slice(&gate_bytes(false));
        valid_text[0x40 + 8 + 0x103..0x40 + 8 + 0x103 + 4].copy_from_slice(&GATE_TARGET_CMP_R8D_1);
        let pe_seh_fail = build_test_pe(&[(0x1000, IMAGE_SCN_MEM_EXECUTE, &valid_text)], 0x2000);
        assert!(matches!(scan_pe_bytes(&pe_seh_fail, false), GateScanResult::Invalid(_)));
    }

    #[test]
    fn dlssg_provider_path_matches_dll_and_ota_bin() {
        assert!(is_dlssg_provider_path(
            r"C:\Fruki\bin\dlss\nvngx_dlssg.dll",
            "nvngx_dlssg.dll"
        ));
        assert!(is_dlssg_provider_path(
            r"C:\ProgramData\NVIDIA\NGX\models\dlssg\versions\190_E658703.bin",
            "190_E658703.bin"
        ));
        assert!(!is_dlssg_provider_path(
            r"C:\ProgramData\NVIDIA\NGX\models\dlss\versions\190_E658703.bin",
            "190_E658703.bin"
        ));
        assert!(!is_dlssg_provider_path(r"C:\Fruki\bin\dlss\nvngx_dlss.dll", "nvngx_dlss.dll"));
    }

    #[test]
    fn gpu_architecture_classification() {
        assert_eq!(classify_adapter_description("NVIDIA GeForce RTX 5090"), Arch::Blackwell);
        assert_eq!(classify_adapter_description("nvidia geforce rtx 5070 ti"), Arch::Blackwell);
        assert_eq!(classify_adapter_description("NVIDIA RTX PRO 6000 Blackwell"), Arch::Blackwell);
        assert_eq!(classify_adapter_description("NVIDIA GeForce RTX 4090"), Arch::Ada);
        assert_eq!(classify_adapter_description("NVIDIA GeForce RTX 4060 Laptop GPU"), Arch::Ada);
        assert_eq!(classify_adapter_description("NVIDIA RTX 5000 Ada Generation"), Arch::Ada);
        assert_eq!(classify_adapter_description("NVIDIA RTX 6000 Ada"), Arch::Ada);
        assert_eq!(classify_adapter_description("NVIDIA RTX 2000 Ada Generation"), Arch::Ada);
        assert_eq!(classify_adapter_description("NVIDIA L40S"), Arch::Ada);
        assert_eq!(classify_adapter_description("NVIDIA L40"), Arch::Ada);
        assert_eq!(classify_adapter_description("NVIDIA GeForce RTX 3080"), Arch::AmpereTuring);
        assert_eq!(classify_adapter_description("NVIDIA GeForce RTX 2080 Ti"), Arch::AmpereTuring);
        assert_eq!(classify_adapter_description("NVIDIA RTX A5000"), Arch::AmpereTuring);
        assert_eq!(classify_adapter_description("Quadro RTX 4000"), Arch::AmpereTuring);
        assert_eq!(classify_adapter_description("Quadro RTX 6000"), Arch::AmpereTuring);
        assert_eq!(classify_adapter_description("NVIDIA TITAN RTX"), Arch::AmpereTuring);
        assert_eq!(classify_adapter_description("AMD Radeon RX 7900 XTX"), Arch::Other);
        assert_eq!(classify_adapter_description("Microsoft Basic Display Adapter"), Arch::Other);
    }

    #[test]
    fn a_card_makes_more_only_once_its_check_is_stepped_over() {
        assert_eq!([(1, None), (3, None), (0, None)].map(|(native, patched)| most_with(native, patched, false)), [1, 3, 1]);
        // (More than the settings offer is no use.)
        assert_eq!([(1, Some(3)), (1, Some(5))].map(|(native, patched)| most_with(native, patched, false)), [3, 5]);
    }

    #[test]
    fn the_log_has_the_number_with_the_unlock_too() {
        assert_eq!(beside_with(1, 5, true), ", and up to 5 (6x) with the RTX 40's unlock");
        assert!(beside_with(1, 1, true).contains("before the RTX 40's unlock"));
        assert_eq!([beside_with(1, 1, false), beside_with(5, 5, false)], ["", ""]);
    }

    #[test]
    fn what_fails_with_the_unlock_goes_on_at_2x_once() {
        assert!(may_come_down(2, true, false) && may_come_down(5, true, false));
        // At 2x already, a second time, or on a card that makes them by itself: DLSS's is given up.
        assert!(!may_come_down(1, true, false) && !may_come_down(5, true, true) && !may_come_down(5, false, false));
        assert_eq!([(1, Some(5)), (3, None)].map(|(native, patched)| most_with(native, patched, true)), [1, 1]);
        // (Nothing of it is loaded in a test.)
        assert_eq!((name_of(r"C:\a\nvngx_dlssg.dll"), libraries().as_str()), ("nvngx_dlssg.dll", "nvngx_dlssg.dll is not loaded"));
    }

    #[test]
    fn it_is_on_by_itself_where_an_rtx_40_is_asked_for_more_than_2x() {
        let by_itself = |arch, asked| on(None, false, arch, asked, false);
        assert_eq!([0, 1, 2, 5].map(|asked| by_itself(Arch::Ada, asked)), [false, false, true, true]);
        for other in [Arch::Blackwell, Arch::AmpereTuring, Arch::Other] {
            assert!(!by_itself(other, 1) && !by_itself(other, 2), "{other:?}");
        }
        // Said, it is as said, at any number and on any card.
        assert!(!on(Some(false), false, Arch::Ada, 5, false) && on(Some(true), false, Arch::Ada, 1, false) && on(Some(true), false, Arch::AmpereTuring, 1, true));
        // "Force 3x" asks for it, and it is not on by itself where the player would lose something by it.
        assert!(on(Some(false), true, Arch::Ada, 1, false) && !on(None, false, Arch::Ada, 5, true));
    }

    /// A library of Windows under that name is the mod, in the folder a player puts it in.
    #[test]
    fn another_maker_s_unlocker_is_known_wherever_it_came_from() {
        for path in [r"C:\Fruki\mods\MFGUnlocker.dll", r"D:\mods\mfg-unlocker.asi", r"C:\Fruki\native\winmm.dll", "Z:/fruki/mods/WINMM.dll"] {
            assert!(is_unlocker(path), "{path}");
        }
        for path in [r"C:\Windows\System32\winmm.dll", "C:/windows/system32/WINMM.DLL", r"C:\Fruki\mods\ViceHook.dll", r"C:\Fruki\mfg\nvngx_dlssg.dll"] {
            assert!(!is_unlocker(path), "{path}");
        }
        let folder = std::env::temp_dir().join(format!("fruki-unlocker-test-{}", std::process::id())).join("mods");
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("MFGUnlocker.dll");
        std::fs::copy(PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32").join("version.dll"), &file).unwrap();
        let there = || modules().iter().any(|(_, path)| is_unlocker(path));
        assert!(!there());
        let wide: Vec<u16> = std::os::windows::ffi::OsStrExt::encode_wide(file.as_os_str()).chain([0]).collect();
        // SAFETY: a library of Windows, which goes again before anybody uses it.
        unsafe {
            let library = windows_sys::Win32::System::LibraryLoader::LoadLibraryW(wide.as_ptr());
            assert!(!library.is_null() && there());
            windows_sys::Win32::Foundation::FreeLibrary(library);
        }
        assert!(!there());
        std::fs::remove_dir_all(folder.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_library_without_the_check_is_known_at_the_next_start_until_it_is_another() {
        let folder = std::env::temp_dir().join(format!("fruki-gate-test-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let (folders, file) = ([folder.join("none"), folder.clone()], folder.join("mfg-no-gate.txt"));
        // (The driver's own has no file here to know it by.)
        assert_eq!(library_of(&folders), None);
        std::fs::write(folder.join("nvngx_dlssg.dll"), "old").unwrap();
        remembers_in(&folder);
        keep_gate(library_of(&folders));
        let kept = || std::fs::read_to_string(&file).ok();
        assert!(kept().is_some() && kept() == library_of(&folders));
        std::fs::write(folder.join("nvngx_dlssg.dll"), "newer").unwrap();
        assert!(kept().is_some() && kept() != library_of(&folders));
        keep_gate(None);
        assert_eq!(kept(), None);
        *GATE_FILE.lock().unwrap() = None;
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn the_row_says_what_became_of_it() {
        assert!(status_with(Arch::AmpereTuring, false, false, false).starts_with("Off"));
        assert!([Arch::AmpereTuring, Arch::Other].iter().all(|&arch| status_with(arch, true, false, false).starts_with("Does nothing")));
        assert!(status_with(Arch::Ada, false, false, false).starts_with("Off"));
        assert!(status_with(Arch::Ada, true, false, true).contains("2x is the most"));
        assert!(status_with(Arch::Ada, true, true, false).contains("more than one"));
        assert!(held_at_two(Arch::Ada, true, Some(1)), "Streamline makes them, and one to a frame");
        assert!(![(Arch::Ada, true, Some(5)), (Arch::Ada, true, None), (Arch::Ada, false, Some(1)), (Arch::Blackwell, true, Some(1))].iter().any(|&(a, on, most)| held_at_two(a, on, most)));
        const PLAIN: [bool; 3] = [false; 3];
        let (never, named, waits) = ([true, false, false], [false, true, true], [false, false, true]);
        assert_eq!([PLAIN, waits, named].map(|is| more_with(Arch::Ada, Some(false), false, is)), [Some(TURN_ON), Some(TURN_ON), None]);
        assert_eq!([PLAIN, never, named, waits].map(|is| more_with(Arch::Ada, None, false, is)), [Some(NEXT_START), None, Some(PACING), Some(REFRESH)]);
        assert_eq!([more_with(Arch::Ada, None, true, PLAIN), more_with(Arch::Blackwell, None, false, PLAIN)], [None; 2]);
        assert!([PLAIN, never, waits].map(by_itself).iter().zip(["it turns on by itself", "another maker", "VSync"]).all(|(said, part)| said.contains(part)));
        assert!(parse_enabled(Some(" true ")) && parse_enabled(Some("1")) && !parse_enabled(Some("0")) && !parse_enabled(None));
    }
}
