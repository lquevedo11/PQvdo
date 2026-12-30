//! Explicit local Fruki profile/session, never an Xbox account.
use fruki_core::fruki_base_host::Session as Base;
use std::{ffi::{CString, c_char, c_void}, fmt, path::Path, ptr::NonNull, sync::atomic::{AtomicBool, Ordering}};

// Ensure the original Rust storage crate is in the link, not a second static Rust runtime.
extern crate fruki_salvos as _;

unsafe extern "C" {
    fn fruki_host_perfil_open(number: u64, name: *const c_char, root: *const c_char, out: *mut *mut c_void) -> i32;
    fn fruki_host_perfil_quota(handle: *mut c_void, bytes: *mut i64) -> i32;
    fn fruki_host_perfil_close(handle: *mut c_void);
}

static USED: AtomicBool = AtomicBool::new(false);

#[cfg(windows)]
fn disco_fixo(pasta: &Path) -> bool {
    #[link(name = "kernel32")]
    unsafe extern "system" { fn GetDriveTypeW(root: *const u16) -> u32; }
    let letra = match pasta.components().next() {
        Some(std::path::Component::Prefix(p)) => match p.kind() {
            std::path::Prefix::Disk(c) | std::path::Prefix::VerbatimDisk(c) => c,
            _ => return false,
        },
        _ => return false,
    };
    let raiz = [u16::from(letra), b':' as u16, b'\\' as u16, 0];
    // SAFETY: volume DOS NUL terminated; reads drive type, does not change system state.
    unsafe { GetDriveTypeW(raiz.as_ptr()) == 3 } // DRIVE_FIXED
}

#[derive(Debug)]
pub enum Error {
    Invalid,
    Folder(std::io::Error),
    AlreadyUsed,
    Native(i32),
    Unexpected,
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid => write!(f, "informe número local não zero, nome de 1–15 caracteres ASCII e pasta absoluta existente"),
            Self::Folder(_) => write!(f, "pasta local indisponível"),
            Self::AlreadyUsed => write!(f, "perfil local já iniciado neste processo; reabra Fruki"),
            Self::Native(hr) => write!(f, "perfil local falhou: 0x{:08X}", *hr as u32),
            Self::Unexpected => write!(f, "resposta inesperada do alicerce local"),
        }
    }
}
impl std::error::Error for Error {}

/// The underlying store keeps open directory locks until process exit.
/// Once native initialization is attempted, no other local profile or root
/// may be selected in this process. No raw handles leave this boundary.
pub struct Session<'a> {
    handle: NonNull<c_void>,
    _base: &'a mut Base,
}

impl<'a> Session<'a> {
    /// trusted_root must be an explicitly selected, dedicated local directory.
    /// It must not contain game saves or be shared with an untrusted writer.
    /// The original provider can create or reopen its own namespaced files.
    pub fn open(base: &'a mut Base, number: u64, name: &str, trusted_root: &Path) -> Result<Self, Error> {
        if USED.load(Ordering::Acquire) { return Err(Error::AlreadyUsed); }
        if number == 0 || name.is_empty() || name.len() > 15 || name.trim().is_empty()
            || !name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b' ')
            || !trusted_root.is_absolute() {
            return Err(Error::Invalid);
        }
        // The caller selects a trusted local folder, not a UNC/device path.
        #[cfg(windows)]
        if !matches!(trusted_root.components().next(),
            Some(std::path::Component::Prefix(p)) if matches!(p.kind(),
                std::path::Prefix::Disk(_) | std::path::Prefix::VerbatimDisk(_))) {
            return Err(Error::Invalid);
        }
        #[cfg(windows)]
        if !disco_fixo(trusted_root) { return Err(Error::Invalid); }
        let folder = trusted_root.canonicalize().map_err(Error::Folder)?;
        #[cfg(windows)]
        if !matches!(folder.components().next(),
            Some(std::path::Component::Prefix(p)) if matches!(p.kind(),
                std::path::Prefix::Disk(_) | std::path::Prefix::VerbatimDisk(_))) {
            return Err(Error::Invalid);
        }
        #[cfg(windows)]
        if !disco_fixo(&folder) { return Err(Error::Invalid); }
        if !folder.is_dir() { return Err(Error::Invalid); }
        let folder = folder.to_str().ok_or(Error::Invalid)?;
        let root = CString::new(folder).map_err(|_| Error::Invalid)?;
        let name = CString::new(name).map_err(|_| Error::Invalid)?;
        USED.compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .map_err(|_| Error::AlreadyUsed)?;
        let mut raw = std::ptr::null_mut();
        // SAFETY: exclusive live base, validated borrowed NUL strings copied by native
        // provider, and a writable pointer to the opaque session. No native owner escapes.
        let hr = unsafe { fruki_host_perfil_open(number, name.as_ptr(), root.as_ptr(), &mut raw) };
        if hr < 0 { return Err(Error::Native(hr)); }
        let handle = NonNull::new(raw).ok_or(Error::Unexpected)?;
        Ok(Self { handle, _base: base })
    }

    /// Real remaining bytes in the local Fruki provider, not cloud quota.
    pub fn quota_bytes(&self) -> Result<u64, Error> {
        let mut bytes = 0i64;
        // SAFETY: opaque handle stays alive for borrow duration.
        let hr = unsafe { fruki_host_perfil_quota(self.handle.as_ptr(), &mut bytes) };
        if hr < 0 { return Err(Error::Native(hr)); }
        u64::try_from(bytes).map_err(|_| Error::Unexpected)
    }
}
impl Drop for Session<'_> {
    fn drop(&mut self) {
        // SAFETY: sole owner; base is borrowed until after native handle cleanup.
        unsafe { fruki_host_perfil_close(self.handle.as_ptr()) };
    }
}
