//! DLSS 5 on RTX 20, 30 and 40. NVIDIA's NGX offers its neural rendering to RTX 50 alone. openNR is that library made over for the cards before,
//! and as it is not signed any more, NGX does not load it: it is called here by itself, on the parameters of the driver's NGX.
//!
//! It is the player's own file, `dlss-nr-compat\nvngx_dlssnr.dll` beside the program, and only the one build known to work is loaded, by its
//! SHA-256. (How it is called is from VODKA's `larp-gpu/src/dlss/nr/runtime`, GPL-3.0-or-later, which has it from larpcity/larp#3157 by
//! @Git-Uzair and @morphberry, for @clshortfuse's openNR.)
use std::cell::Cell;
use std::ffi::{CStr, c_void};
use std::fs::File;
use std::io::Read;
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

use windows::core::Interface;
use windows_sys::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, HMODULE, SetLastError};
use windows_sys::Win32::System::LibraryLoader::{
    GetModuleFileNameA, GetModuleFileNameW, GetModuleHandleW, GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
};
use windows_sys::Win32::System::Memory::{PAGE_READWRITE, VirtualProtect};

use super::{CreateFeature, EvaluateFeature, Ngx, Params, ReleaseFeature, VERSION_API, succeeded, wide};

/// openNR 310.9.16.
const KNOWN: [u8; 32] = [
    0xCD, 0xFA, 0x6C, 0x1E, 0xC7, 0x84, 0x86, 0x71, 0x82, 0x16, 0x4C, 0x78, 0x36, 0xF3, 0x24, 0xF0, 0x87, 0xB5, 0xC9, 0xF3, 0x74, 0xD0, 0xC9, 0xFE, 0x46, 0xF5, 0x49, 0x99,
    0xFE, 0xAB, 0xF3, 0xED,
];
/// With an older driver the card can hang for good.
const DRIVER: u32 = 610_88;
const APP_ID: u64 = 0x2448_0451;

type Init = unsafe extern "C" fn(u64, *const u16, *mut c_void, u32, *mut Params) -> u32;

/// Its functions. It stays loaded.
pub(super) struct Direct {
    create: CreateFeature,
    evaluate: EvaluateFeature,
    release: ReleaseFeature,
}

impl Direct {
    /// # Safety
    /// As the function of NGX, whose lock is held.
    pub(super) unsafe fn create(&self, list: *mut c_void, feature: i32, params: *mut Params, handle: *mut *mut c_void) -> u32 {
        // SAFETY: the caller's.
        by_ngx(|| unsafe { (self.create)(list, feature, params, handle) })
    }

    /// # Safety
    /// As [`Self::create`].
    pub(super) unsafe fn evaluate(&self, list: *mut c_void, handle: *const c_void, params: *const Params) -> u32 {
        // SAFETY: the caller's.
        by_ngx(|| unsafe { (self.evaluate)(list, handle, params, std::ptr::null()) })
    }

    /// # Safety
    /// As [`Self::create`].
    pub(super) unsafe fn release(&self, handle: *mut c_void) -> u32 {
        // SAFETY: the caller's.
        by_ngx(|| unsafe { (self.release)(handle) })
    }
}

/// Whether it is for a card of this name: a GeForce RTX 20, 30 or 40.
fn is_for(card: &str) -> bool {
    let card = card.to_ascii_uppercase();
    let mut words = card.split_ascii_whitespace().skip_while(|w| *w != "GEFORCE").skip(1);
    if words.next() != Some("RTX") {
        return false;
    }
    let model = words.next().unwrap_or_default();
    let digits = model.strip_suffix("TI").or_else(|| model.strip_suffix('D')).unwrap_or(model);
    matches!(digits.as_bytes(), [b'2'..=b'4', b'0', b'1'..=b'9', b'0'..=b'9'])
}

fn file() -> Option<PathBuf> {
    Some(std::env::current_exe().ok()?.with_file_name("dlss-nr-compat").join("nvngx_dlssnr.dll"))
}

/// Whether this card can have it; why not, in words for the player. (The file is looked into when it is loaded: it is large.)
pub(super) fn offered(card: &str, driver: u32) -> Result<(), String> {
    can(card, driver, file().is_some_and(|f| f.is_file()))
}

fn can(card: &str, driver: u32, there: bool) -> Result<(), String> {
    if !is_for(card) {
        return Err("it wants a GeForce RTX card".into());
    }
    if driver == 0 {
        return Err("which NVIDIA driver this is cannot be found out, and openNR needs 610.88 or newer".into());
    }
    if driver < DRIVER {
        return Err(format!("openNR needs NVIDIA driver 610.88 or newer, and this is {}.{:02}", driver / 100, driver % 100));
    }
    if !there {
        return Err(r"RTX 20, 30 and 40 need openNR for it: the launcher installs it, tab DLSS 5 (bin\dlss-nr-compat\nvngx_dlssnr.dll is not there)".into());
    }
    Ok(())
}

static OPEN: OnceLock<Result<Direct, String>> = OnceLock::new();

/// It, loaded at the first call. NGX's lock is held.
pub(super) fn get(ngx: &Ngx) -> Result<&'static Direct, String> {
    let load = || {
        let path = file().ok_or("the program's folder is not known")?;
        let held = known(&path)?;
        let direct = load(&path, ngx)?;
        // (Nobody can write to the file or put another in its place for as long as this is open.)
        std::mem::forget(held);
        Ok(direct)
    };
    OPEN.get_or_init(load).as_ref().map_err(Clone::clone)
}

/// The file, open, if it is the one we know.
fn known(path: &Path) -> Result<File, String> {
    const FILE_SHARE_READ: u32 = 1;
    let mut file = File::options().read(true).share_mode(FILE_SHARE_READ).open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if sha256(&mut file).map_err(|e| format!("{}: {e}", path.display()))? != KNOWN {
        return Err(format!("{} is not openNR 310.9.16: install it again in the launcher, tab DLSS 5", path.display()));
    }
    Ok(file)
}

fn sha256(from: &mut impl Read) -> Result<[u8; 32], String> {
    use windows_sys::Win32::Security::Cryptography::{BCRYPT_SHA256_ALG_HANDLE, BCryptCreateHash, BCryptDestroyHash, BCryptFinishHash, BCryptHashData};
    let mut hash = std::ptr::null_mut();
    // SAFETY: a place for the handle; Windows' own memory, no key.
    if unsafe { BCryptCreateHash(BCRYPT_SHA256_ALG_HANDLE, &mut hash, std::ptr::null_mut(), 0, std::ptr::null(), 0, 0) } < 0 {
        return Err("Windows makes no SHA-256".into());
    }
    let mut part = vec![0; 1 << 20];
    let mut sum = [0; 32];
    let all = loop {
        match from.read(&mut part) {
            // SAFETY: that hash, and room for its 32 bytes.
            Ok(0) => break if unsafe { BCryptFinishHash(hash, sum.as_mut_ptr(), 32, 0) } < 0 { Err("Windows ends no SHA-256".into()) } else { Ok(sum) },
            // SAFETY: that hash, and so many bytes that were just read.
            Ok(n) if unsafe { BCryptHashData(hash, part.as_ptr(), n as u32, 0) } < 0 => break Err("Windows goes on with no SHA-256".into()),
            Ok(_) => {}
            Err(e) => break Err(e.to_string()),
        }
    };
    // SAFETY: that hash, once.
    unsafe { BCryptDestroyHash(hash) };
    all
}

fn load(path: &Path, ngx: &Ngx) -> Result<Direct, String> {
    let name = wide(&path.to_string_lossy());
    // SAFETY: a whole path with its end. What it needs itself is only looked for among Windows' own.
    let module = unsafe { LoadLibraryExW(name.as_ptr(), std::ptr::null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32) };
    if module.is_null() {
        return Err(format!("{} does not load: {}", path.display(), std::io::Error::last_os_error()));
    }
    let export = |name: &CStr| {
        // SAFETY: a loaded library and a name with its end.
        let f = unsafe { GetProcAddress(module, name.as_ptr().cast()) };
        f.map(|f| f as usize).ok_or_else(|| format!("openNR has no {}", name.to_string_lossy()))
    };
    // SAFETY: the library's functions, as `nvsdk_ngx.h` declares them.
    let (init, direct) = unsafe {
        (
            std::mem::transmute::<usize, Init>(export(c"NVSDK_NGX_D3D12_Init_Ext")?),
            Direct {
                create: std::mem::transmute::<usize, CreateFeature>(export(c"NVSDK_NGX_D3D12_CreateFeature")?),
                evaluate: std::mem::transmute::<usize, EvaluateFeature>(export(c"NVSDK_NGX_D3D12_EvaluateFeature")?),
                release: std::mem::transmute::<usize, ReleaseFeature>(export(c"NVSDK_NGX_D3D12_ReleaseFeature")?),
            },
        )
    };
    // SAFETY: a library Windows has just loaded, for good.
    unsafe { answer_its_question(module)? };
    // (It keeps the map: that is never given back.)
    let mut params = std::ptr::null_mut();
    // SAFETY: the driver's function; it writes the map's address.
    let result = unsafe { (ngx.capability)(&mut params) };
    if !succeeded(result) || params.is_null() {
        return Err(format!("NGX does not say what it can do ({result:#x})"));
    }
    let data = wide(&std::env::temp_dir().to_string_lossy());
    // SAFETY: a text with its end, the live device, and that map.
    let result = by_ngx(|| unsafe { init(APP_ID, data.as_ptr(), ngx.device.as_raw(), VERSION_API, params) });
    if !succeeded(result) {
        return Err(format!("openNR does not begin ({result:#x}): is the NVIDIA driver a current one?"));
    }
    tracing::info!("DLSS 5: openNR is loaded from {}", path.display());
    Ok(direct)
}

// ---- Who calls ---------------------------------------------------------------------------------------------------------------------------
//
// It asks Windows for the name of the program that calls it, and works for `nvngx.dll` alone, which would load it otherwise. So its own import of
// that function goes to one of ours. That answers so only while one of the calls above runs, on that thread, and about this program.

thread_local! {
    static CALLED: Cell<bool> = const { Cell::new(false) };
}

fn by_ngx<T>(call: impl FnOnce() -> T) -> T {
    struct Before(bool);
    impl Drop for Before {
        fn drop(&mut self) {
            CALLED.set(self.0);
        }
    }
    let _before = Before(CALLED.replace(true));
    call()
}

fn is_us(module: HMODULE) -> bool {
    // SAFETY: a plain question.
    CALLED.get() && !module.is_null() && module == unsafe { GetModuleHandleW(std::ptr::null()) }
}

/// # Safety
/// `to` has room for `size`.
unsafe fn answer<T: From<u8>>(to: *mut T, size: u32) -> u32 {
    const NAME: &[u8] = b"nvngx.dll";
    let fits = NAME.len().min((size as usize).saturating_sub(1));
    // SAFETY: the caller's; nothing is written where there is no room.
    unsafe {
        if !to.is_null() && size > 0 {
            NAME[..fits].iter().chain(&[0]).enumerate().for_each(|(i, &c)| to.add(i).write(T::from(c)));
        }
        if to.is_null() || fits < NAME.len() {
            SetLastError(ERROR_INSUFFICIENT_BUFFER);
            return if to.is_null() { 0 } else { size };
        }
    }
    fits as u32
}

unsafe extern "system" fn name_w(module: HMODULE, to: *mut u16, size: u32) -> u32 {
    // SAFETY: the caller's, as Windows' function has it.
    unsafe { if is_us(module) { answer(to, size) } else { GetModuleFileNameW(module, to, size) } }
}

unsafe extern "system" fn name_a(module: HMODULE, to: *mut u8, size: u32) -> u32 {
    // SAFETY: as above.
    unsafe { if is_us(module) { answer(to, size) } else { GetModuleFileNameA(module, to, size) } }
}

/// Points its imports of the two functions at ours.
///
/// # Safety
/// `module` is a library Windows has loaded, and it stays.
unsafe fn answer_its_question(module: HMODULE) -> Result<(), String> {
    const WHAT: &str = "openNR is built otherwise than the one we know";
    let base = module.cast::<u8>();
    // SAFETY: the headers of a loaded library, and its table of imported addresses, which they name.
    unsafe {
        let word = |at: usize| base.add(at).cast::<u32>().read_unaligned() as usize;
        // (`IMAGE_NT_HEADERS64`: the optional header, the size of all, and the twelfth of its folders.)
        let nt = word(0x3c);
        let optional = nt + 24;
        if word(nt) != 0x4550 || word(optional) & 0xffff != 0x20b || word(optional + 108) <= 12 {
            return Err(WHAT.into());
        }
        let (from, len) = (word(optional + 112 + 96), word(optional + 112 + 100));
        if from == 0 || from + len > word(optional + 56) || from % 8 != 0 || len % 8 != 0 {
            return Err(WHAT.into());
        }
        let kernel = GetModuleHandleW(windows_sys::w!("kernel32.dll"));
        for (name, ours) in [(c"GetModuleFileNameW", name_w as *const () as usize), (c"GetModuleFileNameA", name_a as *const () as usize)] {
            let theirs = GetProcAddress(kernel, name.as_ptr().cast()).ok_or(WHAT)? as usize;
            let mut found = false;
            for at in (from..from + len).step_by(8) {
                let slot = base.add(at).cast::<usize>();
                if slot.read() != theirs {
                    continue;
                }
                let mut before = 0;
                if VirtualProtect(slot.cast(), 8, PAGE_READWRITE, &mut before) == 0 {
                    return Err(format!("openNR's imports cannot be written: {}", std::io::Error::last_os_error()));
                }
                AtomicUsize::from_ptr(slot).store(ours, SeqCst);
                if VirtualProtect(slot.cast(), 8, before, &mut before) == 0 {
                    AtomicUsize::from_ptr(slot).store(theirs, SeqCst);
                    return Err(format!("openNR's imports cannot be closed again: {}", std::io::Error::last_os_error()));
                }
                found = true;
            }
            if !found {
                return Err(WHAT.into());
            }
        }
    }
    Ok(())
}

/// For tests: that library, whatever it is, in the place of the one we know.
#[cfg(test)]
pub(super) fn instead(path: &Path, ngx: &Ngx) -> Result<(), String> {
    OPEN.get_or_init(|| load(path, ngx)).as_ref().map(drop).map_err(Clone::clone)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_for_the_cards_ngx_leaves_out() {
        for card in ["NVIDIA GeForce RTX 4090", "NVIDIA GeForce RTX 4060 Laptop GPU", "NVIDIA GeForce RTX 3070 Ti", "GeForce RTX 2080Ti", "NVIDIA GeForce RTX 4090D", "nvidia geforce rtx 2060 super"] {
            assert!(is_for(card), "{card}");
        }
        for card in ["NVIDIA GeForce RTX 5070", "NVIDIA GeForce GTX 1080 Ti", "NVIDIA RTX 4000 Ada Generation", "AMD Radeon RX 7900 XTX", "NVIDIA GeForce RTX 4000", "GeForce RTX", ""] {
            assert!(!is_for(card), "{card}");
        }
    }

    #[test]
    fn an_old_driver_never_gets_it() {
        const CARD: &str = "NVIDIA GeForce RTX 4090";
        assert!(can(CARD, 610_88, true).is_ok() && can(CARD, 621_47, true).is_ok());
        assert!(can(CARD, 610_87, true).unwrap_err().contains("610.87"));
        assert!(can(CARD, 0, true).is_err() && can(CARD, 621_47, false).is_err() && can("NVIDIA GeForce RTX 5070", 621_47, true).is_err());
    }

    #[test]
    fn only_the_known_file_is_loaded() {
        assert_eq!(sha256(&mut &b"abc"[..]).unwrap()[..4], [0xBA, 0x78, 0x16, 0xBF]);
        let path = std::env::temp_dir().join(format!("hustler-opennr-{}.dll", std::process::id()));
        std::fs::write(&path, b"another").unwrap();
        assert!(known(&path).unwrap_err().contains("is not openNR"));
        std::fs::remove_file(&path).unwrap();
        assert!(known(&path).is_err());
    }

    #[test]
    fn only_in_a_call_and_on_its_thread_is_the_program_another() {
        // SAFETY: this program, and room as said.
        unsafe {
            let us = GetModuleHandleW(std::ptr::null());
            assert!(!is_us(us));
            by_ngx(|| {
                assert!(is_us(us) && !is_us(std::ptr::null_mut()));
                assert!(std::thread::spawn(|| !is_us(GetModuleHandleW(std::ptr::null()))).join().unwrap());
                let (mut whole, mut short) = ([1u8; 10], [1u16; 5]);
                assert_eq!((name_a(us, whole.as_mut_ptr(), 10), &whole), (9, b"nvngx.dll\0"));
                assert_eq!((name_w(us, short.as_mut_ptr(), 4), short), (4, [110, 118, 110, 0, 1]));
            });
            assert!(!is_us(us));
        }
    }
}
