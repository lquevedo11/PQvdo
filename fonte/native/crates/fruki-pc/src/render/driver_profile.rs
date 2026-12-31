//! A setting of NVIDIA's driver for this program: more room for programs on the card.
//!
//! The driver keeps settings by program ("profiles", which its control panel shows too). One of them has no name in NVIDIA's own list, [`SETTING`]:
//! the bytes the driver keeps programs in, 512 MiB if nothing is set. It has been seen to crash with that when a program has as many of them as this
//! game. It is read here once at the start, and written if it is less than [`ENOUGH`]. The driver lets only an administrator write it, so Windows asks the
//! player for that ([`super::driver_room`]), and the line in the log says what to do if it still is too little; it stays when this program is gone.
//!
//! Which card there is, what the profile has, whether it may be changed and what the driver keeps on disk are four things: one that is not known says
//! nothing of the others. Under Wine the profile can be asked for and not changed, and the driver's files are Linux' own, of which nobody here knows.
use std::ffi::c_void;
use std::sync::{Mutex, OnceLock, PoisonError};

use windows::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
use windows::core::{s, w};

pub(super) const NVIDIA: u32 = 0x10de;

const SETTING: u32 = 0x001a_bc0f;
const ENOUGH: u32 = 1 << 30;
/// What the driver keeps where nothing is set.
const UNSET: u32 = 512 << 20;
/// Whether the driver keeps on disk what it compiled, and the most MiB of it (NVIDIA's own list has both: PS_SHADERDISKCACHE and its MAX_SIZE).
const ON_DISK: u32 = 0x0019_8fff;
const ON_DISK_MIB: u32 = 0x00ac_8497;
/// Whether the driver holds the pictures by the screen, whatever a program asks for, and its own limit of frames a second (NVIDIA's own list:
/// VSYNCMODE and FRL_FPS).
const BY_THE_SCREEN: u32 = 0x00a8_79cf;
const MOST_FRAMES: u32 = 0x1083_5002;
/// The profile a program without one gets: the one `fruki-motor.exe nv-profile` makes too (`apps/fruki/src/nvprofile.rs`), whose `--remove` takes it away.
const PROFILE: &str = "FRUKI (shader heap)";

/// Answers of the driver's that mean something here.
const NO_SUCH_SETTING: i32 = -160;
const NO_SUCH_PROFILE: i32 = -163;
const NO_SUCH_PROGRAM: i32 = -166;
const ADMINISTRATORS_ONLY: i32 = -137;
const NOT_SUPPORTED: i32 = -104;

/// NVIDIA's card on a PC whose driver has no profile to change ([`NOT_SUPPORTED`]).
static NO_PROFILE: Mutex<Option<String>> = Mutex::new(None);

/// The card, if its driver's profile cannot be changed here, whoever asks.
pub(crate) fn no_profile() -> Option<String> {
    NO_PROFILE.lock().unwrap_or_else(PoisonError::into_inner).clone()
}

type Text = [u16; 2048];
type Handle = *mut c_void;

#[repr(C)]
struct Profile {
    version: u32,
    name: Text,
    cards: u32,
    predefined: u32,
    programs: u32,
    settings: u32,
}

#[repr(C)]
struct Program {
    version: u32,
    predefined: u32,
    name: Text,
    friendly: Text,
    launcher: Text,
}

/// (Its values are a number, a text or bytes, whichever is longest.)
#[repr(C)]
struct Setting {
    version: u32,
    name: Text,
    id: u32,
    kind: u32,
    place: u32,
    predefined_now: u32,
    predefined_valid: u32,
    predefined: [u32; 1025],
    value: [u32; 1025],
}

const _: () = assert!(size_of::<Profile>() == 4116 && size_of::<Program>() == 12296 && size_of::<Setting>() == 12320);

/// A structure of the driver's: numbers throughout, with its version (which has its size in it).
fn empty<T>() -> Box<T> {
    // SAFETY: only the three above are made, for which noughts are fine; each begins with its version.
    unsafe {
        let mut new: Box<T> = Box::new(std::mem::zeroed());
        (&raw mut *new).cast::<u32>().write(size_of::<T>() as u32 | 1 << 16);
        new
    }
}

fn text(from: &str) -> Option<Text> {
    let mut to = [0; 2048];
    let mut n = 0;
    for c in from.encode_utf16() {
        *to[..2047].get_mut(n)? = c;
        n += 1;
    }
    Some(to)
}

/// Why it did not work, with the driver's answer if it gave one.
pub(super) struct Refused(pub(super) String, i32);

impl<T: Into<String>> From<T> for Refused {
    fn from(why: T) -> Refused {
        Refused(why.into(), 0)
    }
}

/// The driver's functions, by their numbers.
pub(super) struct Driver(unsafe extern "C" fn(u32) -> *const c_void);

impl Driver {
    pub(super) fn load() -> Result<Driver, Refused> {
        // SAFETY: the driver's library from Windows' folder, for good; its one export has this signature.
        unsafe {
            let library = LoadLibraryExW(w!("nvapi64.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).map_err(|e| format!("nvapi64.dll: {e}"))?;
            let query = GetProcAddress(library, s!("nvapi_QueryInterface")).ok_or("nvapi64.dll has no nvapi_QueryInterface")?;
            let driver = Driver(std::mem::transmute::<unsafe extern "system" fn() -> isize, unsafe extern "C" fn(u32) -> *const c_void>(query));
            let begin: unsafe extern "C" fn() -> i32 = driver.get(0x0150_e828)?;
            good(begin(), "NvAPI_Initialize")?;
            Ok(driver)
        }
    }

    /// Function `id`.
    ///
    /// # Safety
    /// `F` is the type of a pointer to it.
    pub(super) unsafe fn get<F: Copy>(&self, id: u32) -> Result<F, Refused> {
        const { assert!(size_of::<F>() == size_of::<*const c_void>()) };
        // SAFETY: the driver's question for its own functions, and the caller's word for the type.
        unsafe {
            let at = (self.0)(id);
            if at.is_null() { Err(format!("the driver has no function {id:#010x}").into()) } else { Ok(std::mem::transmute_copy(&at)) }
        }
    }
}

fn good(answer: i32, what: &str) -> Result<(), Refused> {
    if answer == 0 { Ok(()) } else { Err(Refused(format!("{what}: {answer}"), answer)) }
}

/// How busy the card was in the last moments, in percent: with everything that draws, not only the game.
pub(super) fn busy() -> Option<f32> {
    #[repr(C)]
    struct States {
        version: u32,
        flags: u32,
        /// For the card's parts, the one that draws first: whether there is a number, and the number.
        parts: [[u32; 2]; 8],
    }
    type Ask = unsafe extern "C" fn(Handle, *mut States) -> i32;
    /// (A card of the driver's is a place in memory.)
    static CARD: OnceLock<Option<(Ask, usize)>> = OnceLock::new();
    let card = || -> Result<(Ask, usize), Refused> {
        let driver = Driver::load()?;
        // SAFETY: the driver's functions as its header has them, with room for as many cards as there can be.
        unsafe {
            let cards: unsafe extern "C" fn(*mut [Handle; 64], *mut u32) -> i32 = driver.get(0xe5ac_921f)?;
            let (mut all, mut n) = ([std::ptr::null_mut(); 64], 0);
            good(cards(&mut all, &mut n), "NvAPI_EnumPhysicalGPUs")?;
            if n == 0 { Err("no card of NVIDIA's".into()) } else { Ok((driver.get::<Ask>(0x60de_d2ed)?, all[0] as usize)) }
        }
    };
    let &(ask, of) = CARD.get_or_init(|| card().ok()).as_ref()?;
    let mut states = States { version: size_of::<States>() as u32 | 1 << 16, flags: 0, parts: [[0; 2]; 8] };
    // SAFETY: as above; the structure says its size.
    let answer = unsafe { ask(of as Handle, &mut states) };
    (answer == 0 && states.parts[0][0] & 1 != 0).then_some(states.parts[0][1] as f32)
}

/// What the driver's word for a screen's variable refresh (G-Sync) comes to: `NV_GET_VRR_INFO`'s bits.
fn refresh_says(bits: u32) -> &'static str {
    let [ENABLED, POSSIBLE, ASKED, IN_IT]: [u32; 4] = [1, 2, 4, 16];
    match bits {
        b if b & (ENABLED | IN_IT) != 0 => "on: the screen follows the pictures (G-Sync)",
        b if b & ASKED != 0 => "asked for, but not in use now",
        b if b & POSSIBLE != 0 => "off, though the screen can do it",
        _ => "not to be had on this screen",
    }
}

/// Whether the screen `name` (as Windows calls it, `\\.\DISPLAY1`) refreshes when a picture is there, by NVIDIA's driver. None: it does not say.
pub(super) fn follows_the_pictures(name: &str) -> Option<&'static str> {
    #[repr(C)]
    struct Said {
        version: u32,
        bits: u32,
        more: [u32; 4],
    }
    type Find = unsafe extern "C" fn(*const std::ffi::c_char, *mut u32) -> i32;
    type Ask = unsafe extern "C" fn(u32, *mut Said) -> i32;
    static ASKS: OnceLock<Option<(Find, Ask)>> = OnceLock::new();
    // SAFETY: the driver's functions as its header has them.
    let functions = || Driver::load().and_then(|driver| unsafe { Ok((driver.get::<Find>(0xae45_7190)?, driver.get::<Ask>(0xdf8f_da57)?)) }).ok();
    let &(find, ask) = ASKS.get_or_init(functions).as_ref()?;
    let name = std::ffi::CString::new(name).ok()?;
    let (mut screen, mut said) = (0, Said { version: size_of::<Said>() as u32 | 1 << 16, bits: 0, more: [0; 4] });
    // SAFETY: a name that ends, and room for both answers; the structure says its size.
    let answered = unsafe { find(name.as_ptr(), &mut screen) == 0 && ask(screen, &mut said) == 0 };
    answered.then(|| refresh_says(said.bits))
}

/// A path as the driver knows programs: without the mark (`\\?\`) of one that Windows is to take as it stands.
fn plain(path: &str) -> &str {
    path.strip_prefix(r"\\?\").filter(|rest| rest.as_bytes().get(1) == Some(&b':')).unwrap_or(path)
}

/// The setting's value after a start that found `before` (nought: nothing is set) and is content with `least`.
fn at_least(before: u32, least: u32) -> u32 {
    let has = if before == 0 { UNSET } else { before };
    if has >= least { before } else { least }
}

/// The value there was, and the one there is now or why it could not be written.
type Profiled = (u32, Result<u32, Refused>);

/// Sees to it that this program's profile has [`ENOUGH`] (or what the player chose, if that is less), or `exactly` that. (An error: not even the value
/// there is could be read.)
fn set(exactly: Option<u32>) -> Result<Profiled, Refused> {
    let path = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut whole = path.to_str().map(plain).and_then(text).ok_or("the program's path is too long for the driver")?;
    let name = path.file_name().and_then(|n| n.to_str()).and_then(text).ok_or("the program's name is too long for the driver")?;
    let driver = Driver::load()?;
    // SAFETY: the driver's functions as its header has them; every pointer is to a value of ours that lives through the call.
    unsafe {
        let open: unsafe extern "C" fn(*mut Handle) -> i32 = driver.get(0x0694_d52e)?;
        let close: unsafe extern "C" fn(Handle) -> i32 = driver.get(0xdad9_cff8)?;
        let mut all: Handle = std::ptr::null_mut();
        good(open(&mut all), "NvAPI_DRS_CreateSession")?;
        let done = in_session(&driver, all, &mut whole, name, exactly);
        close(all);
        done
    }
}

/// # Safety
/// `all` is an open session.
unsafe fn in_session(driver: &Driver, all: Handle, whole: &mut Text, name: Text, exactly: Option<u32>) -> Result<Profiled, Refused> {
    // SAFETY: as in `set`.
    unsafe {
        let load: unsafe extern "C" fn(Handle) -> i32 = driver.get(0x375d_bd6b)?;
        let save: unsafe extern "C" fn(Handle) -> i32 = driver.get(0xfcbc_7e14)?;
        let find: unsafe extern "C" fn(Handle, *mut u16, *mut Handle, *mut Program) -> i32 = driver.get(0xeee5_66b2)?;
        let by_name: unsafe extern "C" fn(Handle, *mut u16, *mut Handle) -> i32 = driver.get(0x7e4a_9a0b)?;
        let new_profile: unsafe extern "C" fn(Handle, *mut Profile, *mut Handle) -> i32 = driver.get(0xcc17_6068)?;
        let new_program: unsafe extern "C" fn(Handle, Handle, *mut Program) -> i32 = driver.get(0x4347_a9de)?;
        let read: unsafe extern "C" fn(Handle, Handle, u32, *mut Setting) -> i32 = driver.get(0x73bf_8338)?;
        let write: unsafe extern "C" fn(Handle, Handle, *mut Setting) -> i32 = driver.get(0x577d_d202)?;
        good(load(all), "NvAPI_DRS_LoadSettings")?;
        let mut profile: Handle = std::ptr::null_mut();
        let found = find(all, whole.as_mut_ptr(), &mut profile, &mut *empty::<Program>());
        let new = found == NO_SUCH_PROGRAM;
        let least = if cfg!(test) { ENOUGH } else { super::driver_room::least(ENOUGH) };
        // (Nothing is set, and the player wants no more: no profile is made for that.)
        if new && exactly.is_none() && at_least(0, least) == 0 {
            return Ok((0, Ok(0)));
        }
        let mut ours = text(PROFILE).ok_or("a name")?;
        let mut there = true;
        if new {
            let by_name = by_name(all, ours.as_mut_ptr(), &mut profile);
            there = by_name != NO_SUCH_PROFILE;
            if there {
                good(by_name, "NvAPI_DRS_FindProfileByName")?;
            }
        } else {
            good(found, "NvAPI_DRS_FindApplicationByName")?;
        }
        let mut setting = empty::<Setting>();
        let before = match if there { read(all, profile, SETTING, &mut *setting) } else { NO_SUCH_SETTING } {
            NO_SUCH_SETTING => 0,
            answer => {
                good(answer, "NvAPI_DRS_GetSetting")?;
                setting.value[0]
            }
        };
        // (By a program's whole path the driver finds the profile it goes by, which need not be ours: NVIDIA's own app makes some for a path.)
        let tell = |profile: Handle| {
            let named = name_of(driver, all, profile);
            tracing::info!("PC renderer: the driver's profile for this program is {named:?}, with {} MiB for its programs", before >> 20);
            crate::advice::driver_profile(named);
            if !crate::panels::on_wine() {
                tracing::info!("PC renderer: the driver's own files of compiled programs: {}", on_disk(driver, all, profile));
            }
            let (said, less) = held_back(value(driver, all, profile, BY_THE_SCREEN), value(driver, all, profile, MOST_FRAMES));
            if less {
                tracing::warn!("PC renderer: the driver holds the frames back, whatever is chosen here: {said}");
            } else {
                tracing::info!("PC renderer: the driver's own hold on the frames: {said}");
            }
        };
        if there {
            tell(profile);
        }
        let now = exactly.unwrap_or_else(|| at_least(before, least));
        // (What was read is known, whatever comes of this.)
        let written = (|| {
            if !there {
                let mut made = empty::<Profile>();
                made.name = ours;
                good(new_profile(all, &mut *made, &mut profile), "NvAPI_DRS_CreateProfile")?;
                tell(profile);
            }
            if new {
                let mut program = empty::<Program>();
                program.name = name;
                good(new_program(all, profile, &mut *program), "NvAPI_DRS_CreateApplication")?;
            }
            if now != before {
                let mut setting = empty::<Setting>();
                (setting.id, setting.value[0]) = (SETTING, now);
                good(write(all, profile, &mut *setting), "NvAPI_DRS_SetSetting")?;
            }
            if new || now != before {
                good(save(all), "NvAPI_DRS_SaveSettings")?;
            }
            Ok(now)
        })();
        Ok((before, written))
    }
}

/// What a profile is called.
///
/// # Safety
/// As [`on_disk`].
unsafe fn name_of(driver: &Driver, all: Handle, profile: Handle) -> String {
    let mut info = empty::<Profile>();
    // SAFETY: as in `set`.
    let answered = unsafe {
        let tell: Result<unsafe extern "C" fn(Handle, Handle, *mut Profile) -> i32, _> = driver.get(0x61cd_6fd6);
        tell.is_ok_and(|tell| tell(all, profile, &mut *info) == 0)
    };
    if !answered {
        return "a profile without a name".to_owned();
    }
    let end = info.name.iter().position(|&c| c == 0).unwrap_or(info.name.len());
    String::from_utf16_lossy(&info.name[..end])
}

/// What a setting is for a profile, or for all programs where the profile says nothing of its own; none: nobody set it.
///
/// # Safety
/// As [`on_disk`].
unsafe fn value(driver: &Driver, all: Handle, profile: Handle, id: u32) -> Option<u32> {
    // SAFETY: as in `set`.
    unsafe {
        let read: unsafe extern "C" fn(Handle, Handle, u32, *mut Setting) -> i32 = driver.get(0x73bf_8338).ok()?;
        let mut setting = empty::<Setting>();
        (read(all, profile, id, &mut *setting) == 0).then_some(setting.value[0])
    }
}

/// How the driver holds frames back by itself, and whether that is less than the screen could show. (With half the screen's rate, generated pictures
/// count: 58 shown on a screen of 120 Hz are 29 of the game's own, with the card half idle, and nothing in our menu changes it.)
fn held_back(screen: Option<u32>, most: Option<u32>) -> (String, bool) {
    let (how, part) = match screen {
        None | Some(0x6092_5292) => ("vertical sync as the game asks".to_owned(), false),
        Some(0x0841_6747) => ("vertical sync off".to_owned(), false),
        Some(0x4781_4940) => ("vertical sync on".to_owned(), false),
        Some(0x3261_0244) => ("vertical sync at HALF the screen's rate".to_owned(), true),
        Some(0x7127_1021) => ("vertical sync at a THIRD of the screen's rate".to_owned(), true),
        Some(0x1324_5256) => ("vertical sync at a QUARTER of the screen's rate".to_owned(), true),
        Some(0x1888_8888) => ("vertical sync \"fast\"".to_owned(), false),
        Some(other) => (format!("vertical sync {other:#010x}"), false),
    };
    match most {
        None | Some(0) => (format!("{how}; no limit of its own"), part),
        Some(most) => (format!("{how}; a limit of its own of {most} frames a second, generated ones too"), true),
    }
}

/// What the driver's settings say about its files, read and never written. (Without them every start compiles everything again, a hundred milliseconds
/// for a program instead of a few, though what Direct3D gave us to keep is there.)
///
/// # Safety
/// `all` is an open session with its settings loaded, `profile` one of its profiles.
unsafe fn on_disk(driver: &Driver, all: Handle, profile: Handle) -> String {
    // SAFETY: the caller's.
    let read = |id| unsafe { value(driver, all, profile, id) };
    let on = match read(ON_DISK) {
        Some(0) => {
            crate::advice::driver_keeps_no_files();
            "switched OFF, so every start compiles everything again".to_owned()
        }
        Some(1) => "on".to_owned(),
        Some(other) => format!("{other:#x}"),
        None => "nothing set (on)".to_owned(),
    };
    let most = match read(ON_DISK_MIB) {
        Some(u32::MAX) => "no limit".to_owned(),
        Some(mib) => format!("{mib} MiB at the most"),
        None => "the driver's usual size".to_owned(),
    };
    format!("{on}; {most}")
}

/// So much from the next start on, as the player asks.
pub(super) fn keep_room(mib: u32) -> Result<(), String> {
    set(Some(mib << 20)).and_then(|(_, written)| written).map(|_| ()).map_err(|Refused(why, _)| why)
}

/// Where the driver keeps its profiles.
fn drs() -> std::path::PathBuf {
    std::env::var_os("ProgramData").map_or_else(|| r"C:\ProgramData".into(), std::path::PathBuf::from).join(r"NVIDIA Corporation\Drs")
}

/// Whether a file is there and Windows does not let this program read it. (Everybody may read the driver's; on some PCs only administrators.)
fn closed(file: &std::path::Path) -> bool {
    std::fs::File::open(file).is_err_and(|e| e.kind() == std::io::ErrorKind::PermissionDenied)
}

/// Before the device is made, for this card with so many bytes: the setting is there from here on, or the game begins again with it. If it cannot be, the
/// game runs all the same, and the log says what to do. (Test programs leave the driver's settings alone.)
pub(super) fn ask_for_room(card: &str, memory: u64) {
    if cfg!(test) {
        return;
    }
    let asked = set(None);
    if let Some(before) = known(&asked) {
        crate::session::room_for_programs(before);
    }
    *NO_PROFILE.lock().unwrap_or_else(PoisonError::into_inner) = is_unsupported(&asked).then(|| card.to_owned());
    let read = match &asked {
        Ok((0, _)) => "nothing is set".to_owned(),
        Ok((before, _)) => format!("{} MiB", before >> 20),
        Err(_) => "not read".to_owned(),
    };
    let on_disk = if crate::panels::on_wine() { "not known: it is the Linux driver's own" } else { "Windows' and the driver's files" };
    tracing::info!("PC renderer: NVIDIA's card: {card}; room for programs in its driver's profile: {read}; what the driver keeps on disk: {on_disk}");
    let (before, written) = match asked {
        Ok((before, written)) => (before, written),
        Err(why) => (0, Err(why)),
    };
    match written {
        Ok(now) if before == now => tracing::info!("PC renderer: the driver keeps {} MiB for this program's programs", if now == 0 { UNSET } else { now } >> 20),
        Ok(now) => {
            tracing::info!("PC renderer: the driver is to keep {} MiB for this program's programs ({} MiB before); from the next start on for certain", now >> 20, before >> 20);
        }
        Err(Refused(why, NOT_SUPPORTED)) => tracing::info!("PC renderer: {card} is there, and its driver's profile cannot be changed here ({why}): there is nothing to do about it"),
        // (Then it finds no profile, though there may be a good one, and what it says of one is not so.)
        Err(Refused(why, ADMINISTRATORS_ONLY)) if closed(&drs().join("nvdrsdb0.bin")) => {
            crate::advice::driver_profiles_closed();
            tracing::warn!(
                "PC renderer: Windows does not let this program read the driver's profiles ({}), so how much room the driver keeps for its programs is not known \
                 ({why}); started as administrator it can read them",
                drs().display()
            );
        }
        Err(Refused(why, ADMINISTRATORS_ONLY)) => {
            if super::driver_room::asked_for(memory, || matches!(set(None), Ok((before, _)) if before >= ENOUGH)) {
                crate::system::again(Vec::new(), Vec::new());
                // (Another thread ends this process, and nothing may be made meanwhile.)
                loop {
                    std::thread::park();
                }
            }
            crate::advice::driver_keeps_little_room();
            tracing::warn!(
            "PC renderer: the driver should keep more room for this program's programs, and only an administrator may say so ({why}): start it as administrator once, or put \
             {ENOUGH:#010x} into setting {SETTING:#010x} of its profile"
            );
        }
        Err(Refused(why, _)) => tracing::warn!("PC renderer: the driver could not be asked to keep more room for this program's programs: {why}"),
    }
}

/// What the profile has, where that says something: that nothing is set in a profile nobody can set says nothing of the driver.
fn known(asked: &Result<Profiled, Refused>) -> Option<u32> {
    asked.as_ref().ok().map(|(before, _)| *before).filter(|before| *before > 0 || !is_unsupported(asked))
}

fn is_unsupported(asked: &Result<Profiled, Refused>) -> bool {
    matches!(asked, Err(Refused(_, NOT_SUPPORTED)) | Ok((_, Err(Refused(_, NOT_SUPPORTED)))))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicI32, AtomicU32, Ordering::Relaxed};

    /// A driver of the tests' own: what its profile has (nought: nothing), what it answers when it is to find the program and when it is to change something.
    static HAS: AtomicU32 = AtomicU32::new(0);
    static FINDS: AtomicI32 = AtomicI32::new(0);
    static CHANGES: AtomicI32 = AtomicI32::new(0);

    unsafe extern "C" fn stand_in(id: u32) -> *const c_void {
        unsafe extern "C" fn one(_: Handle) -> i32 {
            0
        }
        unsafe extern "C" fn save(_: Handle) -> i32 {
            CHANGES.load(Relaxed)
        }
        unsafe extern "C" fn find(_: Handle, _: *mut u16, _: *mut Handle, _: *mut Program) -> i32 {
            FINDS.load(Relaxed)
        }
        unsafe extern "C" fn by_name(_: Handle, _: *mut u16, _: *mut Handle) -> i32 {
            NO_SUCH_PROFILE
        }
        unsafe extern "C" fn new(_: Handle, _: *mut c_void, _: *mut c_void) -> i32 {
            CHANGES.load(Relaxed)
        }
        unsafe extern "C" fn read(_: Handle, _: Handle, _: u32, to: *mut Setting) -> i32 {
            let has = HAS.load(Relaxed);
            if has == 0 {
                return NO_SUCH_SETTING;
            }
            // SAFETY: the caller's structure.
            unsafe { (*to).value[0] = has };
            0
        }
        match id {
            0x375d_bd6b => one as *const c_void,
            0xfcbc_7e14 => save as *const c_void,
            0xeee5_66b2 => find as *const c_void,
            0x7e4a_9a0b => by_name as *const c_void,
            0xcc17_6068 | 0x4347_a9de | 0x577d_d202 => new as *const c_void,
            0x73bf_8338 => read as *const c_void,
            _ => std::ptr::null(),
        }
    }

    #[test]
    fn what_was_read_stays_known_when_the_profile_cannot_be_changed() {
        let of = |has: u32, finds: i32, changes: i32| {
            HAS.store(has << 20, Relaxed);
            FINDS.store(finds, Relaxed);
            CHANGES.store(changes, Relaxed);
            // SAFETY: the driver above, which has no use for a session.
            let asked = unsafe { in_session(&Driver(stand_in), std::ptr::null_mut(), &mut [0; 2048], [0; 2048], None) };
            let written = asked.as_ref().ok().and_then(|(_, written)| written.as_ref().ok()).map(|now| now >> 20);
            (known(&asked).map(|before| before >> 20), written, is_unsupported(&asked))
        };
        assert_eq!(of(256, 0, 0), (Some(256), Some(1024), false));
        assert_eq!(of(2048, 0, NOT_SUPPORTED), (Some(2048), Some(2048), false), "there is nothing to write");
        // Proton: it is read, and not written.
        assert_eq!(of(256, 0, NOT_SUPPORTED), (Some(256), None, true));
        assert_eq!(of(256, 0, ADMINISTRATORS_ONLY), (Some(256), None, false));
        // Nothing is set: 512 MiB where a profile counts, and not known where there is none.
        assert_eq!(of(0, 0, ADMINISTRATORS_ONLY), (Some(0), None, false));
        assert_eq!(of(0, 0, NOT_SUPPORTED), (None, None, true));
        assert_eq!(of(0, NO_SUCH_PROGRAM, NOT_SUPPORTED), (None, None, true));
        assert_eq!(of(0, NO_SUCH_PROGRAM, 0), (Some(0), Some(1024), false));
        assert_eq!(of(256, NOT_SUPPORTED, 0), (None, None, true));
        assert_eq!(of(256, -1, 0), (None, None, false));
    }

    #[test]
    fn a_file_that_may_not_be_read_is_told_from_one_that_is_not_there() {
        let file = std::env::temp_dir().join(format!("fruki profiles {}.bin", std::process::id()));
        assert!(!closed(&file));
        std::fs::write(&file, b"a profile").unwrap();
        assert!(!closed(&file));
        // (S-1-1-0 is everybody, in every language of Windows.)
        let taken = std::process::Command::new("icacls").arg(&file).args(["/deny", "*S-1-1-0:(RD)"]).output().unwrap();
        let shut = closed(&file);
        std::fs::remove_file(&file).unwrap();
        assert!(taken.status.success() && shut);
    }

    #[test]
    fn a_start_raises_the_heap_only_to_what_the_player_wants() {
        let mib = |n: u32| n << 20;
        // Nobody chose: 1 GiB at least, and more is left alone.
        assert_eq!([0, 512, 768, 1024, 2048].map(|n| at_least(mib(n), ENOUGH) >> 20), [1024, 1024, 1024, 1024, 2048]);
        // Chosen: 512, set or not, stays as it is; and 768 is raised to only from less.
        assert_eq!([0, 512, 768, 2048].map(|n| at_least(mib(n), mib(512)) >> 20), [0, 512, 768, 2048]);
        assert_eq!([0, 512, 768, 1024].map(|n| at_least(mib(n), mib(768)) >> 20), [768, 768, 768, 1024]);
    }

    #[test]
    fn the_driver_gets_a_path_as_it_keeps_them() {
        assert_eq!(plain(r"\\?\C:\Games\native\fruki-motor.exe"), r"C:\Games\native\fruki-motor.exe");
        assert_eq!(plain(r"C:\Games\fruki-motor.exe"), r"C:\Games\fruki-motor.exe");
        assert_eq!(plain(r"\\?\UNC\server\share\fruki-motor.exe"), r"\\?\UNC\server\share\fruki-motor.exe");
    }

    #[test]
    fn the_drivers_structures_say_their_size_and_names_end() {
        assert_eq!((empty::<Profile>().version, empty::<Program>().version, empty::<Setting>().version), (0x1_1014, 0x1_3008, 0x1_3020));
        assert_eq!(text("ab").unwrap()[..3], [97, 98, 0]);
        assert_eq!(text(&"x".repeat(2047)).unwrap()[2045..], [120, 120, 0]);
        assert!(text(&"x".repeat(2048)).is_none());
    }

    #[test]
    fn what_the_driver_holds_back_by_itself_is_named() {
        assert_eq!(held_back(None, None), ("vertical sync as the game asks; no limit of its own".to_owned(), false));
        let (said, less) = held_back(Some(0x3261_0244), Some(0));
        assert!(less && said.contains("HALF"), "{said}");
        let (said, less) = held_back(Some(0x4781_4940), Some(58));
        assert!(less && said.contains("vertical sync on") && said.contains("58"), "{said}");
        assert!(!held_back(Some(0x4781_4940), None).1);
    }

    #[test]
    fn a_screen_that_follows_the_pictures_is_told_from_one_that_only_could() {
        for (bits, begins) in [(0b1_0111, "on"), (0b0_0001, "on"), (0b0_0110, "asked"), (0b0_1010, "off"), (0b0_1000, "not"), (0, "not")] {
            assert!(refresh_says(bits).starts_with(begins), "{bits:#b}: {}", refresh_says(bits));
        }
        assert_eq!(follows_the_pictures("no screen"), None);
        // (Whichever this PC has: only asked.)
        println!("{:?}", follows_the_pictures(r"\\.\DISPLAY1"));
    }

    #[test]
    fn the_driver_says_what_it_keeps_on_disk() {
        let Ok(driver) = Driver::load() else { return };
        // SAFETY: as in `set`; everything here only reads.
        let said = unsafe {
            let open: unsafe extern "C" fn(*mut Handle) -> i32 = driver.get(0x0694_d52e).ok().unwrap();
            let close: unsafe extern "C" fn(Handle) -> i32 = driver.get(0xdad9_cff8).ok().unwrap();
            let load: unsafe extern "C" fn(Handle) -> i32 = driver.get(0x375d_bd6b).ok().unwrap();
            let everybodys: unsafe extern "C" fn(Handle, *mut Handle) -> i32 = driver.get(0x617b_ff9f).ok().unwrap();
            let (mut all, mut profile): (Handle, Handle) = (std::ptr::null_mut(), std::ptr::null_mut());
            assert_eq!((open(&mut all), load(all), everybodys(all, &mut profile)), (0, 0, 0));
            let said = on_disk(&driver, all, profile);
            println!("{:?}", held_back(value(&driver, all, profile, BY_THE_SCREEN), value(&driver, all, profile, MOST_FRAMES)));
            let name = name_of(&driver, all, profile);
            println!("everybody's profile: {name}");
            assert!(!name.is_empty() && name != "a profile without a name");
            close(all);
            said
        };
        println!("{said}");
        assert!(said.contains("; ") && !said.starts_with("0x"), "{said}");
    }
}
