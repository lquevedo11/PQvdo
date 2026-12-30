//! The NVIDIA driver's shader heap setting for this program, written by
//! the program itself.
//!
//! NVIDIA's Windows driver keeps settings per application in profiles (its
//! driver settings database, by the program's file name) and applies a
//! process's profile to it. Setting [`SETTING`] is not in NVAPI's header;
//! with bit [`BIT`] the driver's heap for shaders is larger, and without it
//! the title under the layer is reported to crash on that driver. Until now
//! each user set it by hand with NVIDIA Profile Inspector (a profile, the
//! setting, the program added to it). Those steps are made here through
//! NVAPI's driver settings calls, before the host device is made:
//!
//! - The profile is the one the driver has for this program's path
//!   (`NvAPI_DRS_FindApplicationByName`): one a user made by hand is kept
//!   and used. With none, the program's file name is put into a profile of
//!   our own ([`PROFILE`]), made if it is not there, so a renamed program
//!   gets its own entry in the same profile.
//! - The bit is added to the value the profile has, and the database is
//!   saved only when the profile or the value changed: every start after
//!   the first reads and writes nothing more.
//! - The change is the user's driver configuration: it stays when the
//!   program is gone, and is undone by deleting the profile (Profile
//!   Inspector, or the driver's own settings program).
//!
//! - Writing the database needs administrator rights: NVAPI refuses
//!   `NvAPI_DRS_SetSetting` to a user without them with
//!   `NVAPI_INVALID_USER_PRIVILEGE` (-137, `nvapi_lite_common.h`), and the
//!   game is not started as administrator. So the steps are also the
//!   command `vodka.exe nvprofile` ([`command`]). If it exits with code 2,
//!   run it once as administrator. At each start the game checks the same
//!   setting ([`apply`]) and only writes it if needed.
//!
//! Polar 0.3.7 also gives the program a folder of its own for the driver's
//! shader disk cache ([`CACHE_PATH`], [`own_cache`]), with a size limit. In the
//! folder every program shares, one player's held 22.5 GB on a PC with 16 GB
//! of memory. A folder somebody else named in the profile stays. Adapted from
//! Tequila v0.6.0 (GPL-3.0-or-later), which has it from larp-more-better v0.8.0.
//!
//! Not known: whether a write takes effect in the process that made it
//! (the driver may have read the profile already), so the line of a write
//! says that the next start has it for certain. Nothing is done under Wine,
//! whose driver has no such database, nor where the driver is not NVIDIA's.

use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// NVAPI's driver settings functions, by their numbers for
/// `nvapi_QueryInterface` (`nvapi_interface.h`).
const CREATE_SESSION: u32 = 0x0694_D52E;
const DESTROY_SESSION: u32 = 0xDAD9_CFF8;
const LOAD_SETTINGS: u32 = 0x375D_BD6B;
const SAVE_SETTINGS: u32 = 0xFCBC_7E14;
const CREATE_PROFILE: u32 = 0xCC17_6068;
const FIND_PROFILE_BY_NAME: u32 = 0x7E4A_9A0B;
const CREATE_APPLICATION: u32 = 0x4347_A9DE;
const FIND_APPLICATION_BY_NAME: u32 = 0xEEE5_66B2;
const SET_SETTING: u32 = 0x577D_D202;
const GET_SETTING: u32 = 0x73BF_8338;

/// The setting and the bit of its value that is set.
const SETTING: u32 = 0x001A_BC0F;
const BIT: u32 = 0x4000_0000;

/// The driver settings of its shader disk cache: the folder (a string) and
/// the most it keeps, in MB (a DWORD).
const CACHE_PATH: u32 = 0x0019_9FFF;
const CACHE_MOST_MB: u32 = 0x00AC_8497;
/// The limit without `LARP_DXCACHE_MB`: one of the sizes NVIDIA's own
/// settings program offers.
const CACHE_DEFAULT_MB: u32 = 10_240;
/// The longest folder, in UTF-16 units, whose files' names still fit the driver's buffer.
const CACHE_PATH_MOST: usize = 230;
/// `NVDRS_SETTING_TYPE`: a string (0 is a DWORD).
const WSTRING: u32 = 3;

/// The profile a program with none is put into.
const PROFILE: &str = "larp";

/// `NvAPI_Status` values with a meaning here.
const SETTING_NOT_FOUND: i32 = -160;
const PROFILE_NOT_FOUND: i32 = -163;
const EXECUTABLE_NOT_FOUND: i32 = -166;
const INVALID_USER_PRIVILEGE: i32 = -137;

/// `NvAPI_UnicodeString`.
type Text = [u16; 2048];

/// `NVDRS_PROFILE_V1`.
#[repr(C)]
struct Profile {
    version: u32,
    name: Text,
    gpu_support: u32,
    is_predefined: u32,
    applications: u32,
    settings: u32,
}

/// `NVDRS_APPLICATION_V1`.
#[repr(C)]
struct Application {
    version: u32,
    is_predefined: u32,
    name: Text,
    friendly_name: Text,
    launcher: Text,
}

/// A value of `NVDRS_SETTING_V1`: a union whose largest member is the
/// binary one (a length and 4096 bytes), packed to 4; a DWORD is its first
/// four bytes.
#[repr(C)]
struct Value {
    dword: u32,
    rest: [u8; 4096],
}

impl Value {
    /// The value as a string: up to the first zero unit.
    fn text(&self) -> String {
        let first = [self.dword as u16, (self.dword >> 16) as u16];
        let rest = self.rest.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]]));
        let units: Vec<u16> = first.into_iter().chain(rest).take(2048).take_while(|&unit| unit != 0).collect();
        String::from_utf16_lossy(&units)
    }

    fn set_text(&mut self, units: &Text) {
        self.dword = u32::from(units[0]) | u32::from(units[1]) << 16;
        for (out, unit) in self.rest.chunks_exact_mut(2).zip(&units[2..]) {
            out.copy_from_slice(&unit.to_le_bytes());
        }
    }
}

/// `NVDRS_SETTING_V1` (packed to 4, which these fields are without it).
#[repr(C)]
struct Setting {
    version: u32,
    name: Text,
    id: u32,
    /// `NVDRS_SETTING_TYPE`: 0 is a DWORD.
    kind: u32,
    location: u32,
    is_current_predefined: u32,
    is_predefined_valid: u32,
    predefined: Value,
    current: Value,
}

const _: () = assert!(
    size_of::<Profile>() == 4116 && size_of::<Application>() == 12296 && size_of::<Setting>() == 12320
);

type Handle = *mut c_void;

/// The functions, each with its signature from NVAPI's header.
struct Api {
    create_session: unsafe extern "C" fn(*mut Handle) -> i32,
    destroy_session: unsafe extern "C" fn(Handle) -> i32,
    load_settings: unsafe extern "C" fn(Handle) -> i32,
    save_settings: unsafe extern "C" fn(Handle) -> i32,
    create_profile: unsafe extern "C" fn(Handle, *mut Profile, *mut Handle) -> i32,
    find_profile_by_name: unsafe extern "C" fn(Handle, *mut u16, *mut Handle) -> i32,
    create_application: unsafe extern "C" fn(Handle, Handle, *mut Application) -> i32,
    find_application_by_name: unsafe extern "C" fn(Handle, *mut u16, *mut Handle, *mut Application) -> i32,
    set_setting: unsafe extern "C" fn(Handle, Handle, *mut Setting) -> i32,
    get_setting: unsafe extern "C" fn(Handle, Handle, u32, *mut Setting) -> i32,
}

/// A session of the settings database, ended when dropped.
struct Session<'a> {
    api: &'a Api,
    handle: Handle,
}

impl Drop for Session<'_> {
    fn drop(&mut self) {
        // SAFETY: the session this made.
        unsafe { (self.api.destroy_session)(self.handle) };
    }
}

/// What [`write`] found or did.
pub struct Done {
    /// The program was in no profile and was put into [`PROFILE`].
    pub added: bool,
    /// The setting's value in the profile before, and now.
    pub before: u32,
    pub now: u32,
    /// The folder of the driver's shader disk cache. A failure there does not
    /// undo the setting above.
    cache: Result<Cache, Refused>,
}

/// What [`own_cache`] found or did.
#[derive(Debug, PartialEq, Eq)]
pub enum Cache {
    /// `LARP_DXCACHE_MB=0`: the profile is left as it is.
    Off,
    /// The profile names a folder that is not ours: kept.
    Other(PathBuf),
    /// Our folder and limit were there already.
    Own(PathBuf),
    /// They were written; the next start has them for certain.
    Written(PathBuf),
}

impl std::fmt::Display for Cache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Cache::Off => write!(f, "left as it is (LARP_DXCACHE_MB=0)"),
            Cache::Other(dir) => write!(f, "in a folder the profile already named, kept: {}", dir.display()),
            Cache::Own(dir) => write!(f, "in this program's own folder: {}", dir.display()),
            Cache::Written(dir) => write!(f, "moved to this program's own folder, from the next start on: {}", dir.display()),
        }
    }
}

/// Why [`write`] did not finish: the step, and NVAPI's status where a call
/// refused (0 otherwise).
pub struct Refused {
    why: String,
    status: i32,
}

impl From<String> for Refused {
    fn from(why: String) -> Self {
        Self { why, status: 0 }
    }
}

impl From<&str> for Refused {
    fn from(why: &str) -> Self {
        why.to_owned().into()
    }
}

/// `text` as NVAPI takes a string; `None` if it does not fit.
fn text(text: &str) -> Option<Box<Text>> {
    let units: Vec<u16> = text.encode_utf16().collect();
    let mut out: Box<Text> = Box::new([0; 2048]);
    // One unit at least stays the terminator.
    out.get_mut(..units.len()).filter(|_| units.len() < 2048)?.copy_from_slice(&units);
    Some(out)
}

/// A structure of NVAPI's, zeroed.
fn zeroed<T>() -> Box<T> {
    // SAFETY: called for the structures above, plain integers throughout.
    Box::new(unsafe { std::mem::zeroed() })
}

/// The functions; `Err` where NVAPI or its driver is not there.
fn load() -> Result<Api, String> {
    let query = crate::reflex::interface()?;
    let find = |id: u32, name: &str| {
        // SAFETY: NVAPI's one export, which takes a function's number and
        // returns the function or null.
        let f = unsafe { query(id) };
        if f.is_null() { Err(format!("NVAPI has no {name}")) } else { Ok(f) }
    };
    // SAFETY: each is NVAPI's function of that number, with its signature
    // from NVAPI's header.
    let api = unsafe {
        Api {
            create_session: std::mem::transmute::<*mut c_void, unsafe extern "C" fn(*mut Handle) -> i32>(find(
                CREATE_SESSION,
                "NvAPI_DRS_CreateSession",
            )?),
            destroy_session: std::mem::transmute::<*mut c_void, unsafe extern "C" fn(Handle) -> i32>(find(
                DESTROY_SESSION,
                "NvAPI_DRS_DestroySession",
            )?),
            load_settings: std::mem::transmute::<*mut c_void, unsafe extern "C" fn(Handle) -> i32>(find(
                LOAD_SETTINGS,
                "NvAPI_DRS_LoadSettings",
            )?),
            save_settings: std::mem::transmute::<*mut c_void, unsafe extern "C" fn(Handle) -> i32>(find(
                SAVE_SETTINGS,
                "NvAPI_DRS_SaveSettings",
            )?),
            create_profile: std::mem::transmute::<
                *mut c_void,
                unsafe extern "C" fn(Handle, *mut Profile, *mut Handle) -> i32,
            >(find(CREATE_PROFILE, "NvAPI_DRS_CreateProfile")?),
            find_profile_by_name: std::mem::transmute::<
                *mut c_void,
                unsafe extern "C" fn(Handle, *mut u16, *mut Handle) -> i32,
            >(find(FIND_PROFILE_BY_NAME, "NvAPI_DRS_FindProfileByName")?),
            create_application: std::mem::transmute::<
                *mut c_void,
                unsafe extern "C" fn(Handle, Handle, *mut Application) -> i32,
            >(find(CREATE_APPLICATION, "NvAPI_DRS_CreateApplication")?),
            find_application_by_name: std::mem::transmute::<
                *mut c_void,
                unsafe extern "C" fn(Handle, *mut u16, *mut Handle, *mut Application) -> i32,
            >(find(FIND_APPLICATION_BY_NAME, "NvAPI_DRS_FindApplicationByName")?),
            set_setting: std::mem::transmute::<*mut c_void, unsafe extern "C" fn(Handle, Handle, *mut Setting) -> i32>(
                find(SET_SETTING, "NvAPI_DRS_SetSetting")?,
            ),
            get_setting: std::mem::transmute::<
                *mut c_void,
                unsafe extern "C" fn(Handle, Handle, u32, *mut Setting) -> i32,
            >(find(GET_SETTING, "NvAPI_DRS_GetSetting")?),
        }
    };
    Ok(api)
}

/// `Ok` for status 0, else the call and its status.
fn ok(status: i32, call: &str) -> Result<(), Refused> {
    if status == 0 { Ok(()) } else { Err(Refused { why: format!("{call}: status {status}"), status }) }
}

/// The folder this program's profile named when this process read it: where
/// the driver keeps its cache, for `crate::drivercache`.
static CACHE_DIR: OnceLock<Option<PathBuf>> = OnceLock::new();

/// The driver's shader cache folder by this program's profile; `None`: the
/// folder every program shares.
pub(crate) fn cache_dir() -> Option<&'static Path> {
    CACHE_DIR.get()?.as_deref()
}

/// The limit asked with `LARP_DXCACHE_MB`; `None`: 0, no folder of our own.
/// The driver keeps next to nothing under 1 GB, so less is not taken.
fn cache_most(asked: Option<&str>) -> Option<u32> {
    match asked.and_then(|v| v.trim().parse::<u32>().ok()) {
        Some(0) => None,
        Some(mb) => Some(mb.max(1024)),
        None => Some(CACHE_DEFAULT_MB),
    }
}

/// What is to be done with the cache's settings in the profile (`now`: folder
/// and limit), where ours are `ours` and `most`: `None` a folder that is not
/// ours, else whether something is to be written.
fn cache_change(now: (Option<&str>, Option<u32>), ours: &str, most: u32) -> Option<bool> {
    match now.0 {
        Some(dir) if !dir.eq_ignore_ascii_case(ours) => None,
        dir => Some(dir.is_none() || now.1 != Some(most)),
    }
}

/// The profile's value of the setting `id`; `None` where it has none.
fn value(api: &Api, session: Handle, profile: Handle, id: u32) -> Result<Option<Box<Setting>>, Refused> {
    let mut setting = zeroed::<Setting>();
    setting.version = crate::reflex::version::<Setting>();
    // SAFETY: the session, the profile and an out structure.
    match unsafe { (api.get_setting)(session, profile, id, &mut *setting) } {
        0 => Ok(Some(setting)),
        SETTING_NOT_FOUND => Ok(None),
        status => Err(Refused { why: format!("NvAPI_DRS_GetSetting({id:#010x}): status {status}"), status }),
    }
}

/// The cache folder the profile names, if it names one.
fn cache_folder(api: &Api, session: Handle, profile: Handle) -> Result<Option<String>, Refused> {
    Ok(value(api, session, profile, CACHE_PATH)?
        .filter(|setting| setting.kind == WSTRING)
        .map(|setting| setting.current.text())
        .filter(|dir| !dir.is_empty()))
}

/// Gives the program a folder of its own for the driver's shader disk cache,
/// with a limit, unless the profile names another folder already.
fn own_cache(api: &Api, session: Handle, profile: Handle, folder: Option<&str>) -> Result<Cache, Refused> {
    let Some(most) = cache_most(std::env::var("LARP_DXCACHE_MB").ok().as_deref()) else { return Ok(Cache::Off) };
    let local = std::env::var_os("LOCALAPPDATA").ok_or("LOCALAPPDATA is not set")?;
    let dir = PathBuf::from(local).join("Polar").join("dxcache");
    let ours = dir.to_str().ok_or("the cache folder's path is not text")?;
    // The driver takes a folder on a local drive only, and a short enough one.
    if ours.as_bytes().get(1) != Some(&b':') || ours.encode_utf16().count() > CACHE_PATH_MOST {
        return Err(format!("the driver cannot keep its cache in {ours}").into());
    }
    let limit = value(api, session, profile, CACHE_MOST_MB)?.filter(|s| s.kind == 0).map(|s| s.current.dword);
    let Some(change) = cache_change((folder, limit), ours, most) else {
        return Ok(Cache::Other(folder.unwrap_or_default().into()));
    };
    std::fs::create_dir_all(&dir).map_err(|e| format!("making {ours}: {e}"))?;
    if !change {
        return Ok(Cache::Own(dir));
    }
    let mut path = zeroed::<Setting>();
    path.version = crate::reflex::version::<Setting>();
    (path.id, path.kind) = (CACHE_PATH, WSTRING);
    path.current.set_text(&*text(ours).ok_or("the cache folder's path does not fit an NVAPI string")?);
    let mut limit = zeroed::<Setting>();
    limit.version = crate::reflex::version::<Setting>();
    (limit.id, limit.current.dword) = (CACHE_MOST_MB, most);
    for setting in [&mut path, &mut limit] {
        // SAFETY: the session, the profile and the setting.
        ok(unsafe { (api.set_setting)(session, profile, &mut **setting) }, "NvAPI_DRS_SetSetting (shader cache)")?;
    }
    // SAFETY: the session.
    ok(unsafe { (api.save_settings)(session) }, "NvAPI_DRS_SaveSettings (shader cache)")?;
    Ok(Cache::Written(dir))
}

/// Has the bit in the setting of this program's profile (the module's
/// comment), through `api`.
fn write(api: &Api) -> Result<Done, Refused> {
    let path = std::env::current_exe().map_err(|e| format!("the program's path: {e}"))?;
    let file = path.file_name().and_then(|n| n.to_str()).ok_or("the program's file name is not text")?;
    let mut full = path.to_str().and_then(text).ok_or("the program's path does not fit an NVAPI string")?;
    let name = text(file).ok_or("the program's file name does not fit an NVAPI string")?;

    let mut handle: Handle = std::ptr::null_mut();
    // SAFETY: an out pointer for the session's handle.
    ok(unsafe { (api.create_session)(&mut handle) }, "NvAPI_DRS_CreateSession")?;
    let session = Session { api, handle };
    // SAFETY: the session.
    ok(unsafe { (api.load_settings)(session.handle) }, "NvAPI_DRS_LoadSettings")?;

    // The profile the driver has for this program, else ours with the
    // program put into it.
    let mut profile: Handle = std::ptr::null_mut();
    let mut application = zeroed::<Application>();
    application.version = crate::reflex::version::<Application>();
    // SAFETY: the session, a terminated string of NVAPI's length, and out
    // pointers for the profile and the application's record.
    let found =
        unsafe { (api.find_application_by_name)(session.handle, full.as_mut_ptr(), &mut profile, &mut *application) };
    let added = found == EXECUTABLE_NOT_FOUND;
    if added {
        let mut ours = text(PROFILE).expect("a short name");
        // SAFETY: the session, a terminated string and an out pointer.
        let status = unsafe { (api.find_profile_by_name)(session.handle, ours.as_mut_ptr(), &mut profile) };
        if status == PROFILE_NOT_FOUND {
            let mut made = zeroed::<Profile>();
            made.version = crate::reflex::version::<Profile>();
            made.name = *ours;
            // SAFETY: the session, the profile's description and an out pointer.
            ok(unsafe { (api.create_profile)(session.handle, &mut *made, &mut profile) }, "NvAPI_DRS_CreateProfile")?;
        } else {
            ok(status, "NvAPI_DRS_FindProfileByName")?;
        }
        let mut application = zeroed::<Application>();
        application.version = crate::reflex::version::<Application>();
        application.name = *name;
        // SAFETY: the session, the profile and the application's record.
        ok(
            unsafe { (api.create_application)(session.handle, profile, &mut *application) },
            "NvAPI_DRS_CreateApplication",
        )?;
    } else {
        ok(found, "NvAPI_DRS_FindApplicationByName")?;
    }

    // Before anything is written or refused: the driver of this run has the
    // folder as it is now.
    let folder = cache_folder(api, session.handle, profile);
    let _ = CACHE_DIR.set(folder.as_ref().ok().and_then(|dir| dir.as_ref()).map(PathBuf::from));

    let mut setting = zeroed::<Setting>();
    setting.version = crate::reflex::version::<Setting>();
    // SAFETY: the session, the profile and an out structure.
    let status = unsafe { (api.get_setting)(session.handle, profile, SETTING, &mut *setting) };
    let before = match status {
        0 if setting.kind == 0 => setting.current.dword,
        0 => return Err(format!("the setting is of type {}, not a DWORD", setting.kind).into()),
        SETTING_NOT_FOUND => 0,
        _ => return Err(Refused { why: format!("NvAPI_DRS_GetSetting: status {status}"), status }),
    };
    let now = before | BIT;
    if now != before {
        let mut setting = zeroed::<Setting>();
        setting.version = crate::reflex::version::<Setting>();
        setting.id = SETTING;
        setting.current.dword = now;
        // SAFETY: the session, the profile and the setting.
        ok(unsafe { (api.set_setting)(session.handle, profile, &mut *setting) }, "NvAPI_DRS_SetSetting")?;
    }
    if added || now != before {
        // SAFETY: the session.
        ok(unsafe { (api.save_settings)(session.handle) }, "NvAPI_DRS_SaveSettings")?;
    }
    // Last, and saved apart: where it fails, the setting above is in place.
    let cache = folder.and_then(|dir| own_cache(api, session.handle, profile, dir.as_deref()));
    Ok(Done { added, before, now, cache })
}

/// What [`ensure`] found or did.
pub enum Outcome {
    /// No NVAPI driver settings here (Wine, another card's driver): why.
    NotHere(String),
    /// The bit was in the profile already: the setting's value, and the cache's folder.
    Set(u32, Result<Cache, Refused>),
    /// The bit was written.
    Written(Done),
    /// A step failed: why, and whether it was refused for want of
    /// administrator rights.
    Refused { why: String, needs_administrator: bool },
}

/// Has the bit in this program's profile (the module's comment), saying
/// what was found or done.
pub fn ensure() -> Outcome {
    // GPU unit tests can create a real host. Keep the test executable out
    // of the driver's settings database (hodenbaer #1496, 15fe5a33).
    if cfg!(test) {
        return Outcome::NotHere("driver profile changes disabled in GPU tests".to_owned());
    }
    if crate::host::on_wine() {
        return Outcome::NotHere("under Wine, whose driver has no settings database".to_owned());
    }
    let api = match load() {
        Ok(api) => api,
        Err(why) => return Outcome::NotHere(why),
    };
    match write(&api) {
        Ok(Done { added: false, before, now, cache }) if before == now => Outcome::Set(now, cache),
        Ok(done) => Outcome::Written(done),
        Err(Refused { why, status }) => Outcome::Refused { why, needs_administrator: status == INVALID_USER_PRIVILEGE },
    }
}

#[test]
fn gpu_tests_leave_the_driver_profile_alone() {
    assert!(matches!(ensure(), Outcome::NotHere(why) if why == "driver profile changes disabled in GPU tests"));
}

/// The drivers whose own crash with frame generation is known: 621.xx, in
/// hundredths ([`crate::dlss::driver_version`]).
fn crashing_driver(version: u32) -> bool {
    version / 100 == 621
}

#[test]
fn only_the_621_drivers_are_named() {
    assert!(crashing_driver(62_147) && crashing_driver(62_101));
    assert!(!crashing_driver(61_742) && !crashing_driver(62_200));
}

#[test]
fn a_cache_folder_goes_through_a_setting_whole() {
    let mut value = zeroed::<Value>();
    for dir in [r"C:\Users\João\AppData\Local\Polar\dxcache", "C", ""] {
        value.set_text(&*text(dir).unwrap());
        assert_eq!(value.text(), dir);
    }
}

#[test]
fn only_a_folder_nobody_else_named_becomes_ours() {
    let ours = r"C:\Users\a\AppData\Local\Polar\dxcache";
    assert_eq!(cache_change((None, None), ours, 10_240), Some(true));
    assert_eq!(cache_change((Some(ours), Some(5_120)), ours, 10_240), Some(true));
    assert_eq!(cache_change((Some(&ours.to_uppercase()), Some(10_240)), ours, 10_240), Some(false));
    assert_eq!(cache_change((Some(r"D:\cache"), None), ours, 10_240), None);
}

#[test]
fn the_cache_limit_can_be_chosen_or_turned_off() {
    assert_eq!(cache_most(None), Some(CACHE_DEFAULT_MB));
    assert_eq!(cache_most(Some("x")), Some(CACHE_DEFAULT_MB));
    assert_eq!(cache_most(Some(" 5120 ")), Some(5_120));
    assert_eq!(cache_most(Some("5")), Some(1_024));
    assert_eq!(cache_most(Some("0")), None);
}

/// Before the host device is made: the setting is in this program's driver
/// profile from here on (the module's comment). What was found or done is
/// said in one line; a failure leaves the steps to the user.
pub(crate) fn apply() {
    if let Some(version) = crate::dlss::driver_version().filter(|&v| crashing_driver(v)) {
        tracing::warn!(
            driver = format_args!("{}.{:02}", version / 100, version % 100),
            "NVIDIA driver: the 621 drivers often end the game inside nvwgf2umx.dll while frames are generated; \
             617.42 does so much less often (VODKA Continued's reports: 340 of 954 PCs against 5 of 75)"
        );
    }
    let log_cache = |cache: Result<Cache, Refused>| match cache {
        Ok(cache) => tracing::info!("NVIDIA driver shader cache: {cache}"),
        Err(Refused { why, status }) => tracing::warn!(
            why,
            "NVIDIA driver shader cache: still in the folder every program shares{}",
            if status == INVALID_USER_PRIVILEGE { "; run `polar.exe nvprofile` as administrator once" } else { "" }
        ),
    };
    let setting = format_args!("{SETTING:#010x}");
    match ensure() {
        Outcome::NotHere(why) => tracing::debug!(why, "NVIDIA driver profile: nothing set, no NVAPI driver settings here"),
        Outcome::Set(now, cache) => {
            tracing::info!(%setting, value = format_args!("{now:#010x}"), "NVIDIA driver profile: the shader heap setting is set");
            log_cache(cache);
        }
        Outcome::Written(Done { added, before, now, cache }) => {
            tracing::info!(
                %setting,
                before = format_args!("{before:#010x}"),
                now = format_args!("{now:#010x}"),
                program_added_to_profile = added.then_some(PROFILE),
                "NVIDIA driver profile: the shader heap setting was written for this program; the driver may have read \
                 the profile before this, the next start has it for certain"
            );
            log_cache(cache);
        }
        Outcome::Refused { why, needs_administrator: true } => tracing::warn!(
            %setting,
            bit = format_args!("{BIT:#010x}"),
            why,
            "NVIDIA driver profile: the shader heap setting is not set, and writing it needs administrator rights: \
             run `polar.exe nvprofile` as administrator once, or set \
             it by hand in this program's profile (NVIDIA Profile Inspector)"
        ),
        Outcome::Refused { why, needs_administrator: false } => tracing::warn!(
            %setting,
            bit = format_args!("{BIT:#010x}"),
            why,
            "NVIDIA driver profile: the shader heap setting could not be written; set it by hand in this program's \
             profile (NVIDIA Profile Inspector)"
        ),
    }
}

/// `vodka.exe nvprofile`: [`ensure`], said in one line on standard output. The
/// exit code: 0 the setting is set (now or before), 1 a step failed, 2 the
/// write needs administrator rights, 3 nothing to do here (no NVIDIA
/// driver settings).
pub fn command() -> i32 {
    let path = std::env::current_exe().map_or_else(|_| "this program".to_owned(), |p| p.display().to_string());
    // The exit code with the cache's part said too.
    let with_cache = |cache: Result<Cache, Refused>| match cache {
        Ok(cache) => {
            println!("NVIDIA driver shader cache: {cache}");
            0
        }
        Err(Refused { why, status }) => {
            println!("NVIDIA driver shader cache: still in the folder every program shares ({why})");
            if status == INVALID_USER_PRIVILEGE { 2 } else { 1 }
        }
    };
    match ensure() {
        Outcome::NotHere(why) => {
            println!("NVIDIA driver profile: nothing to set here ({why})");
            3
        }
        Outcome::Set(now, cache) => {
            println!("NVIDIA driver profile: the shader heap setting is set for {path} ({SETTING:#010x} = {now:#010x})");
            with_cache(cache)
        }
        Outcome::Written(Done { added, before, now, cache }) => {
            let profile = if added { format!(" in profile \"{PROFILE}\", the program added to it") } else { String::new() };
            println!(
                "NVIDIA driver profile: the shader heap setting written for {path}{profile} ({SETTING:#010x}: \
                 {before:#010x} -> {now:#010x})"
            );
            with_cache(cache)
        }
        Outcome::Refused { why, needs_administrator } => {
            if needs_administrator {
                println!("NVIDIA driver profile: writing the shader heap setting needs administrator rights ({why})");
                2
            } else {
                println!("NVIDIA driver profile: the shader heap setting could not be written ({why})");
                1
            }
        }
    }
}
