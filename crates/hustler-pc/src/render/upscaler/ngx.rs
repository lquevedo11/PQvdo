//! NVIDIA's NGX, which DLSS comes through: called by address from the driver's own library, not linked (nothing of NVIDIA's is part of this
//! program). Its parameter maps are a C++ interface, called through its table of functions; which of the two layouts that table has is found
//! at the start. (From LarpSandwich's `larp-gpu/src/dlss.rs`, which is larp's and VODKA's.)
use std::ffi::{CStr, c_void};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};

use windows::Win32::Graphics::Direct3D12::{ID3D12Device, ID3D12Resource};
use windows::core::Interface;

mod opennr;

/// `nvsdk_ngx_defs.h`.
const VERSION_API: u32 = 0x15;
const ENGINE_CUSTOM: i32 = 0;
const SUPER_SAMPLING: i32 = 1;
const FRAME_GENERATION: i32 = 11;
/// DLSS 5's neural rendering. (`NVSDK_NGX_Feature_Reserved18` in the public header.)
const NEURAL_RENDERING: i32 = 18;
const RAY_RECONSTRUCTION: i32 = 13;
/// The transformer model's default for DLAA, Quality and Balanced.
const PRESET_K: u32 = 11;

/// `NVSDK_NGX_SUCCEED`.
fn succeeded(result: u32) -> bool {
    result & 0xFFF0_0000 != 0xBAD0_0000
}

type InitProjectId = unsafe extern "C" fn(*const u8, i32, *const u8, *const u16, *mut c_void, u32, *const CommonInfo) -> u32;
type GetParams = unsafe extern "C" fn(*mut *mut Params) -> u32;
type DestroyParams = unsafe extern "C" fn(*mut Params) -> u32;
type CreateFeature = unsafe extern "C" fn(*mut c_void, i32, *mut Params, *mut *mut c_void) -> u32;
type EvaluateFeature = unsafe extern "C" fn(*mut c_void, *const c_void, *const Params, *const c_void) -> u32;
type ReleaseFeature = unsafe extern "C" fn(*mut c_void) -> u32;
type LogCallback = unsafe extern "C" fn(*const u8, u32, i32);

/// `NVSDK_NGX_FeatureCommonInfo`.
#[repr(C)]
struct CommonInfo {
    paths: *const *const u16,
    path_count: u32,
    internal: *mut c_void,
    log: Option<LogCallback>,
    log_level: u32,
    other_sinks_off: bool,
}

/// `NVSDK_NGX_Parameter`: its table of functions first.
#[repr(C)]
struct Params {
    table: *const usize,
}

/// Where the functions for a kind of value are in that table.
#[derive(Clone, Copy, Debug)]
struct Layout {
    set_u32: usize,
    set_i32: usize,
    set_f32: usize,
    set_d3d12: usize,
    set_pointer: usize,
    get_u32: usize,
    get_i32: usize,
    get_f32: usize,
}

/// Overloads of one name in reverse order (the compiler's usual way), and in the order they are declared in.
const LAYOUTS: [Layout; 2] = [
    Layout { set_u32: 4, set_i32: 3, set_f32: 6, set_d3d12: 1, set_pointer: 0, get_u32: 12, get_i32: 11, get_f32: 14 },
    Layout { set_u32: 3, set_i32: 4, set_f32: 1, set_d3d12: 6, set_pointer: 7, get_u32: 11, get_i32: 12, get_f32: 9 },
];

#[derive(Clone, Copy)]
struct Map {
    params: *mut Params,
    layout: Layout,
}

impl Map {
    fn at(&self, index: usize) -> usize {
        // SAFETY: a live map of the library's; its table has 17 functions, and every index here is below that.
        unsafe { (*self.params).table.add(index).read() }
    }
    fn u32(&self, name: &CStr, value: u32) {
        // SAFETY: the function for this kind of value, a live map, a name with its end.
        unsafe { std::mem::transmute::<usize, unsafe extern "C" fn(*mut Params, *const u8, u32)>(self.at(self.layout.set_u32))(self.params, name.as_ptr().cast(), value) };
    }
    fn i32(&self, name: &CStr, value: i32) {
        // SAFETY: as above.
        unsafe { std::mem::transmute::<usize, unsafe extern "C" fn(*mut Params, *const u8, i32)>(self.at(self.layout.set_i32))(self.params, name.as_ptr().cast(), value) };
    }
    fn f32(&self, name: &CStr, value: f32) {
        // SAFETY: as above.
        unsafe { std::mem::transmute::<usize, unsafe extern "C" fn(*mut Params, *const u8, f32)>(self.at(self.layout.set_f32))(self.params, name.as_ptr().cast(), value) };
    }
    fn resource(&self, name: &CStr, value: *mut c_void) {
        // SAFETY: as above; nobody counts the resource.
        unsafe { std::mem::transmute::<usize, unsafe extern "C" fn(*mut Params, *const u8, *mut c_void)>(self.at(self.layout.set_d3d12))(self.params, name.as_ptr().cast(), value) };
    }
    fn pointer(&self, name: &CStr, value: *const c_void) {
        // SAFETY: as above; what it points to is read by the call the map is made for.
        unsafe { std::mem::transmute::<usize, unsafe extern "C" fn(*mut Params, *const u8, *const c_void)>(self.at(self.layout.set_pointer))(self.params, name.as_ptr().cast(), value) };
    }
    fn get(&self, index: usize, name: &CStr) -> Option<u32> {
        let mut out = 0u64;
        // SAFETY: as above; no kind of value has more than these eight bytes.
        let result = unsafe { std::mem::transmute::<usize, unsafe extern "C" fn(*const Params, *const u8, *mut u64) -> u32>(self.at(index))(self.params, name.as_ptr().cast(), &mut out) };
        succeeded(result).then_some(out as u32)
    }
}

pub(super) struct Ngx {
    capability: GetParams,
    allocate: GetParams,
    destroy: DestroyParams,
    create: CreateFeature,
    evaluate: EvaluateFeature,
    release: ReleaseFeature,
    layout: Layout,
    preset: u32,
    device: ID3D12Device,
}

static NGX: OnceLock<Ngx> = OnceLock::new();
/// DLSS 5 comes from openNR, because NGX has none for this card.
static BY_OPENNR: AtomicBool = AtomicBool::new(false);
/// Its functions are for one thread at a time.
static LOCK: Mutex<()> = Mutex::new(());

fn lock() -> MutexGuard<'static, ()> {
    LOCK.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(super) fn get() -> Option<&'static Ngx> {
    NGX.get()
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

// (By hand: one more feature of `windows-sys` makes every crate above it another one, whose functions the recording of
// `system/profile.rs` does not know.)
#[link(name = "advapi32")]
unsafe extern "system" {
    fn RegGetValueW(key: usize, sub_key: *const u16, value: *const u16, flags: u32, kind: *mut u32, data: *mut c_void, bytes: *mut u32) -> u32;
}

/// A text under `HKEY_LOCAL_MACHINE`.
fn registry_text(key: &str, value: &str) -> Option<String> {
    const HKEY_LOCAL_MACHINE: usize = 0x8000_0002u32 as i32 as isize as usize;
    const RRF_RT_REG_SZ: u32 = 2;
    let (key, value) = (wide(key), wide(value));
    let mut text = vec![0u16; 1024];
    let mut bytes = (text.len() * 2) as u32;
    // SAFETY: texts with their ends, and room for so many bytes.
    let status = unsafe {
        RegGetValueW(HKEY_LOCAL_MACHINE, key.as_ptr(), value.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), text.as_mut_ptr().cast(), &mut bytes)
    };
    let len = text.iter().position(|&c| c == 0).unwrap_or(text.len());
    (status == 0).then(|| String::from_utf16_lossy(&text[..len]))
}

/// The driver's library, from the folders NVIDIA's own loader reads (`nvsdk_ngx_loader.h`).
fn load_core() -> Result<(usize, String), String> {
    use windows_sys::Win32::System::LibraryLoader::LoadLibraryW;
    let folders = [
        (r"SYSTEM\CurrentControlSet\Services\nvlddmkm\Parameters\NGXCore", "NGXPath"),
        (r"SYSTEM\CurrentControlSet\Services\nvlddmkm\NGXCore", "NGXPath"),
        (r"SOFTWARE\NVIDIA Corporation\Global\NGXCore", "FullPath"),
    ];
    for path in folders.iter().filter_map(|(key, value)| registry_text(key, value)).map(|folder| format!(r"{}\_nvngx.dll", folder.trim_end_matches('\\'))) {
        let name = wide(&path);
        // SAFETY: a path with its end.
        let module = unsafe { LoadLibraryW(name.as_ptr()) };
        if !module.is_null() {
            return Ok((module as usize, path));
        }
    }
    Err("the driver has no NGX (no NVIDIA card, or a driver without DLSS)".into())
}

/// NGX's own words (`LARP_DLSS_LOG=1`).
unsafe extern "C" fn says(message: *const u8, _: u32, _: i32) {
    if !message.is_null() {
        // SAFETY: a text with its end, there for the call.
        let text = unsafe { CStr::from_ptr(message.cast()) };
        tracing::info!("NGX: {}", text.to_string_lossy().trim_end());
    }
}

/// The layout with which a number and a fraction come back as they were put in.
fn probe(allocate: GetParams, destroy: DestroyParams) -> Option<Layout> {
    LAYOUTS.into_iter().find(|&layout| {
        let mut params = std::ptr::null_mut();
        // SAFETY: the library's function; it writes the map's address.
        if !succeeded(unsafe { allocate(&mut params) }) || params.is_null() {
            return false;
        }
        let map = Map { params, layout };
        map.u32(c"larp.probe.u32", 0x1234_5678);
        map.f32(c"larp.probe.f32", 2.5);
        let whole = map.get(layout.get_u32, c"larp.probe.u32") == Some(0x1234_5678) && map.get(layout.get_f32, c"larp.probe.f32") == Some(2.5f32.to_bits());
        // SAFETY: that map.
        unsafe { destroy(params) };
        whole
    })
}

/// `LARP_DLSS_PRESET`: a letter or its number.
fn preset(said: Option<&str>) -> u32 {
    let said = said.unwrap_or_default().trim().to_ascii_uppercase();
    match (said.parse(), said.as_bytes()) {
        (Ok(n), _) => n,
        (_, [c @ b'A'..=b'O']) => u32::from(c - b'A') + 1,
        _ => PRESET_K,
    }
}

/// `LARP_DLSS_RR_PRESET`, as [`preset`]; else the newest of ray reconstruction's models the driver runs: F from 580.00 on, E before it.
fn denoiser_preset(said: Option<&str>, driver: u32) -> u32 {
    let said = said.unwrap_or_default().trim().to_ascii_uppercase();
    match (said.parse(), said.as_bytes()) {
        (Ok(n), _) => n,
        (_, [c @ b'A'..=b'O']) => u32::from(c - b'A') + 1,
        _ if driver >= 580_00 => 6,
        _ => 5,
    }
}

/// Makes DLSS ready on the device. What to say of it, or why there is none.
pub(super) fn prepare(device: &ID3D12Device) -> Result<String, String> {
    use windows_sys::Win32::System::LibraryLoader::GetProcAddress;
    let (module, core) = load_core()?;
    let export = |name: &CStr| {
        // SAFETY: a loaded library and a name with its end.
        let f = unsafe { GetProcAddress(module as _, name.as_ptr().cast()) };
        f.map(|f| f as usize).ok_or_else(|| format!("the driver's NGX has no {}", name.to_string_lossy()))
    };
    // SAFETY: the library's functions, as `nvsdk_ngx.h` declares them.
    let (init, capability, allocate, destroy, create, evaluate, release) = unsafe {
        (
            std::mem::transmute::<usize, InitProjectId>(export(c"NVSDK_NGX_D3D12_Init_ProjectID")?),
            std::mem::transmute::<usize, GetParams>(export(c"NVSDK_NGX_D3D12_GetCapabilityParameters")?),
            std::mem::transmute::<usize, GetParams>(export(c"NVSDK_NGX_D3D12_AllocateParameters")?),
            std::mem::transmute::<usize, DestroyParams>(export(c"NVSDK_NGX_D3D12_DestroyParameters")?),
            std::mem::transmute::<usize, CreateFeature>(export(c"NVSDK_NGX_D3D12_CreateFeature")?),
            std::mem::transmute::<usize, EvaluateFeature>(export(c"NVSDK_NGX_D3D12_EvaluateFeature")?),
            std::mem::transmute::<usize, ReleaseFeature>(export(c"NVSDK_NGX_D3D12_ReleaseFeature")?),
        )
    };
    // The folder with `nvngx_dlss.dll`: `dlss` beside the program, or the one `LARP_DLSS_PATH` names.
    let named = std::env::var("LARP_DLSS_PATH").ok().filter(|p| !p.trim().is_empty());
    let beside = || std::env::current_exe().ok().map(|exe| exe.with_file_name("dlss").to_string_lossy().into_owned());
    let folder = named.or_else(beside).ok_or("the program's folder is not known")?;
    // (All for good: NGX looks there again later.)
    let paths: &'static [*const u16; 1] = Box::leak(Box::new([Box::leak(wide(&folder).into_boxed_slice()).as_ptr()]));
    let log = std::env::var("LARP_DLSS_LOG").is_ok_and(|v| v.trim() == "1");
    let info: &'static CommonInfo = Box::leak(Box::new(CommonInfo {
        paths: paths.as_ptr(),
        path_count: 1,
        internal: std::ptr::null_mut(),
        log: log.then_some(says as LogCallback),
        log_level: u32::from(log),
        other_sinks_off: false,
    }));
    let data = wide(&std::env::temp_dir().to_string_lossy());
    let held = lock();
    // SAFETY: texts with their ends, the live device, and what outlives the call.
    let result = unsafe {
        init(c"6e0c1f52-5b0a-4c1e-9d63-2f1a7c9b4d10".as_ptr().cast(), ENGINE_CUSTOM, c"1.0".as_ptr().cast(), data.as_ptr(), device.as_raw(), VERSION_API, info)
    };
    if !succeeded(result) {
        return Err(format!("NGX does not begin ({result:#x}; {core})"));
    }
    let layout = probe(allocate, destroy).ok_or("NGX's parameters have neither known layout")?;
    let mut params = std::ptr::null_mut();
    // SAFETY: the library's function; it writes the map's address.
    let result = unsafe { capability(&mut params) };
    if !succeeded(result) || params.is_null() {
        return Err(format!("NGX does not say what it can do ({result:#x})"));
    }
    let map = Map { params, layout };
    let [there, old, first] = [c"SuperSampling.Available", c"SuperSampling.NeedsUpdatedDriver", c"SuperSampling.FeatureInitResult"].map(|name| map.get(layout.get_i32, name));
    // SAFETY: that map.
    unsafe { destroy(params) };
    drop(held);
    if old.is_some_and(|old| old != 0) {
        return Err("DLSS needs a newer driver".into());
    }
    if there != Some(1) {
        return Err(format!("NGX has no DLSS here ({there:?}, {first:x?}); nvngx_dlss.dll belongs into {folder}"));
    }
    let preset = preset(std::env::var("LARP_DLSS_PRESET").ok().as_deref());
    let _ = NGX.set(Ngx { capability, allocate, destroy, create, evaluate, release, layout, preset, device: device.clone() });
    Ok(format!("{core}, models in {folder}, preset {preset}"))
}

/// What a feature is made for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Wish {
    pub(super) render: [u32; 2],
    pub(super) output: [u32; 2],
    pub(super) quality: i32,
    /// `NVSDK_NGX_DLSS_Feature_Flags`.
    pub(super) flags: i32,
}

/// DLSS for one wish. It must live until the card is through with every list it was put into.
pub(super) struct Feature {
    handle: usize,
    params: usize,
    /// Who made it, if it was not NGX.
    by: Option<&'static opennr::Direct>,
}

/// One frame's.
pub(super) struct Frame {
    /// Colour, depth, motion, exposure, and what of the picture to trust less; null: none.
    pub(super) read: [*mut c_void; 5],
    pub(super) out: *mut c_void,
    pub(super) jitter: [f32; 2],
    pub(super) motion_scale: [f32; 2],
    pub(super) render: [u32; 2],
    pub(super) frame_ms: f32,
    pub(super) pre_exposure: f32,
    pub(super) reset: bool,
}

impl Ngx {
    /// # Safety
    /// `list` is an open list, which is not used for anything of ours afterwards without setting all of its state anew.
    pub(super) unsafe fn feature(&self, list: *mut c_void, wish: &Wish) -> Result<Feature, String> {
        // SAFETY: the caller's.
        unsafe { self.made(list, wish, false) }
    }

    /// Ray reconstruction, which makes the larger picture as well.
    ///
    /// # Safety
    /// As [`Self::feature`].
    pub(super) unsafe fn denoiser(&self, list: *mut c_void, wish: &Wish) -> Result<Feature, String> {
        // SAFETY: the caller's.
        unsafe { self.made(list, wish, true) }
    }

    unsafe fn made(&self, list: *mut c_void, wish: &Wish, denoises: bool) -> Result<Feature, String> {
        let _held = lock();
        let mut params = std::ptr::null_mut();
        // SAFETY: the library's function; it writes the map's address.
        let result = unsafe { (self.allocate)(&mut params) };
        if !succeeded(result) || params.is_null() {
            return Err(format!("NGX has no parameters ({result:#x})"));
        }
        let map = Map { params, layout: self.layout };
        map.u32(c"CreationNodeMask", 1);
        map.u32(c"VisibilityNodeMask", 1);
        map.u32(c"Width", wish.render[0]);
        map.u32(c"Height", wish.render[1]);
        map.u32(c"OutWidth", wish.output[0]);
        map.u32(c"OutHeight", wish.output[1]);
        map.i32(c"PerfQualityValue", wish.quality);
        map.i32(c"DLSS.Feature.Create.Flags", wish.flags);
        map.i32(c"DLSS.Enable.Output.Subrects", 0);
        map.i32(c"FreeMemOnReleaseFeature", 1);
        if denoises {
            // One pass for both; the roughness is with the normals; the depth is the card's.
            map.i32(c"DLSS.Denoise.Mode", 1);
            map.u32(c"DLSS.Roughness.Mode", 1);
            map.u32(c"DLSS.Use.HW.Depth", 1);
            let preset = denoiser_preset(std::env::var("LARP_DLSS_RR_PRESET").ok().as_deref(), super::super::card::nvidia_driver());
            for hint in [
                c"RayReconstruction.Hint.Render.Preset.DLAA",
                c"RayReconstruction.Hint.Render.Preset.UltraQuality",
                c"RayReconstruction.Hint.Render.Preset.Quality",
                c"RayReconstruction.Hint.Render.Preset.Balanced",
                c"RayReconstruction.Hint.Render.Preset.Performance",
                c"RayReconstruction.Hint.Render.Preset.UltraPerformance",
            ] {
                map.u32(hint, preset);
            }
        }
        for hint in [
            c"DLSS.Hint.Render.Preset.DLAA",
            c"DLSS.Hint.Render.Preset.Quality",
            c"DLSS.Hint.Render.Preset.Balanced",
            c"DLSS.Hint.Render.Preset.Performance",
            c"DLSS.Hint.Render.Preset.UltraPerformance",
            c"DLSS.Hint.Render.Preset.UltraQuality",
        ] {
            map.u32(hint, self.preset);
        }
        let mut handle = std::ptr::null_mut();
        // SAFETY: the caller's list, that map, and a place for the feature.
        let result = unsafe { (self.create)(list, if denoises { RAY_RECONSTRUCTION } else { SUPER_SAMPLING }, params, &mut handle) };
        if !succeeded(result) || handle.is_null() {
            // SAFETY: that map.
            unsafe { (self.destroy)(params) };
            return Err(format!("{} is not made for {wish:?} ({result:#x})", if denoises { "ray reconstruction" } else { "DLSS" }));
        }
        Ok(Feature { handle: handle as usize, params: params as usize, by: None })
    }

    /// # Safety
    /// As [`Self::feature`]; what is read can be read by dispatches in that list, and the output be written.
    pub(super) unsafe fn evaluate(&self, list: *mut c_void, feature: &Feature, f: &Frame, guides: Option<&super::rays::Guides>) -> Result<(), String> {
        let _held = lock();
        let map = Map { params: feature.params as *mut Params, layout: self.layout };
        let names = [c"Color", c"Depth", c"MotionVectors", c"ExposureTexture", c"DLSS.Input.Bias.Current.Color.Mask"];
        names.iter().zip(f.read).for_each(|(name, of)| map.resource(name, of));
        map.resource(c"Output", f.out);
        let or_one = |v: f32| if v == 0.0 { 1.0 } else { v };
        map.f32(c"Jitter.Offset.X", f.jitter[0]);
        map.f32(c"Jitter.Offset.Y", f.jitter[1]);
        map.f32(c"MV.Scale.X", or_one(f.motion_scale[0]));
        map.f32(c"MV.Scale.Y", or_one(f.motion_scale[1]));
        map.i32(c"Reset", f.reset.into());
        map.f32(c"Sharpness", 0.0);
        map.u32(c"DLSS.Render.Subrect.Dimensions.Width", f.render[0]);
        map.u32(c"DLSS.Render.Subrect.Dimensions.Height", f.render[1]);
        // (No number, or none above nought, would turn the picture black for good.)
        map.f32(c"DLSS.Pre.Exposure", if f.pre_exposure.is_finite() && f.pre_exposure > 0.0 { f.pre_exposure } else { 1.0 });
        map.f32(c"DLSS.Exposure.Scale", 1.0);
        map.f32(c"FrameTimeDeltaInMsec", f.frame_ms);
        if let Some(g) = guides {
            // (All of them every time: the map keeps what it was told.)
            let or_none = |t: &Option<ID3D12Resource>| t.as_ref().map_or(std::ptr::null_mut(), |t| t.as_raw());
            map.resource(c"DLSS.Input.DiffuseAlbedo", g.albedo.as_raw());
            map.resource(c"DLSS.Input.SpecularAlbedo", g.specular.as_raw());
            map.resource(c"GBuffer.Normals", g.normals.as_raw());
            map.resource(c"DLSSD.SpecularHitDistance", or_none(&g.distance));
            map.resource(c"GBuffer.SpecularMvec", or_none(&g.motion));
            map.resource(c"DLSSD.ScreenSpaceSubsurfaceScatteringGuide", std::ptr::null_mut());
            map.resource(c"DLSSD.ResponsivityMask", std::ptr::null_mut());
            map.pointer(c"WorldToViewMatrix", g.camera[0].as_ptr().cast());
            map.pointer(c"ViewToClipMatrix", g.camera[1].as_ptr().cast());
        }
        // SAFETY: the caller's list and textures, a live feature and its map; the guides' matrices live until the call is over.
        let result = unsafe { (self.evaluate)(list, feature.handle as *const c_void, map.params, std::ptr::null()) };
        if succeeded(result) { Ok(()) } else { Err(format!("DLSS fails ({result:#x})")) }
    }
}

impl Drop for Feature {
    fn drop(&mut self) {
        let Some(ngx) = NGX.get() else { return };
        let _held = lock();
        // SAFETY: the library's own two, which nothing that still runs uses (its keeper's promise).
        unsafe {
            match self.by {
                Some(opennr) => opennr.release(self.handle as *mut c_void),
                None => (ngx.release)(self.handle as *mut c_void),
            };
            (ngx.destroy)(self.params as *mut Params);
        }
    }
}

/// Whether NGX has ray reconstruction here. What to say of it, or why not.
pub(super) fn denoises() -> Result<String, String> {
    let ngx = NGX.get().ok_or("there is no DLSS")?;
    let _held = lock();
    let mut params = std::ptr::null_mut();
    // SAFETY: the library's function; it writes the map's address.
    let result = unsafe { (ngx.capability)(&mut params) };
    if !succeeded(result) || params.is_null() {
        return Err(format!("NGX does not say what it can do ({result:#x})"));
    }
    let map = Map { params, layout: ngx.layout };
    let [there, old, first] = [c"SuperSamplingDenoising.Available", c"SuperSamplingDenoising.NeedsUpdatedDriver", c"SuperSamplingDenoising.FeatureInitResult"].map(|name| map.get(ngx.layout.get_i32, name));
    // SAFETY: that map.
    unsafe { (ngx.destroy)(params) };
    if old.is_some_and(|old| old != 0) {
        return Err("it needs a newer driver".into());
    }
    if there != Some(1) {
        return Err(format!("NGX has none here ({there:?}, {first:x?}): it wants an RTX card, and nvngx_dlssd.dll beside nvngx_dlss.dll"));
    }
    Ok(format!("preset {}", denoiser_preset(std::env::var("LARP_DLSS_RR_PRESET").ok().as_deref(), super::super::card::nvidia_driver())))
}

/// Whether NGX generates frames here: how many between two at the most.
pub(in crate::render) fn generates() -> Result<u32, String> {
    let ngx = NGX.get().ok_or("there is no DLSS")?;
    let _held = lock();
    let mut params = std::ptr::null_mut();
    // SAFETY: the library's function; it writes the map's address.
    let result = unsafe { (ngx.capability)(&mut params) };
    if !succeeded(result) || params.is_null() {
        return Err(format!("NGX does not say what it can do ({result:#x})"));
    }
    let map = Map { params, layout: ngx.layout };
    let [there, old, first] = [c"FrameGeneration.Available", c"FrameGeneration.NeedsUpdatedDriver", c"FrameGeneration.FeatureInitResult"].map(|name| map.get(ngx.layout.get_i32, name));
    let most = map.get(ngx.layout.get_u32, c"DLSSG.MultiFrameCountMax");
    // SAFETY: that map.
    unsafe { (ngx.destroy)(params) };
    if old.is_some_and(|old| old != 0) {
        return Err("it needs a newer driver".into());
    }
    if there != Some(1) {
        return Err(format!(
            "NGX has none here ({there:?}, {first:x?}): it wants an RTX 40 or 50, Windows' hardware-accelerated GPU scheduling, and nvngx_dlssg.dll beside nvngx_dlss.dll"
        ));
    }
    Ok(most.unwrap_or(1).clamp(1, 3))
}

/// Whether NGX has DLSS 5's neural rendering here.
pub(in crate::render) fn paints() -> Result<(), String> {
    let ngx = NGX.get().ok_or("there is no DLSS")?;
    let _held = lock();
    let mut params = std::ptr::null_mut();
    // SAFETY: the library's function; it writes the map's address.
    let result = unsafe { (ngx.capability)(&mut params) };
    if !succeeded(result) || params.is_null() {
        return Err(format!("NGX does not say what it can do ({result:#x})"));
    }
    let map = Map { params, layout: ngx.layout };
    let [there, old, first] = [c"DLSSNR.Available", c"DLSSNR.NeedsUpdatedDriver", c"DLSSNR.FeatureInitResult"].map(|name| map.get(ngx.layout.get_i32, name));
    // SAFETY: that map.
    unsafe { (ngx.destroy)(params) };
    if old.is_some_and(|old| old != 0) {
        return Err("it needs a newer driver".into());
    }
    BY_OPENNR.store(there != Some(1), Relaxed);
    if there == Some(1) {
        return Ok(());
    }
    let (card, driver) = (super::super::card::name(), super::super::card::nvidia_driver());
    if card.to_ascii_uppercase().contains("RTX 50") {
        return Err(format!("NGX has none here ({there:?}, {first:x?}): nvngx_dlssnr.dll belongs beside nvngx_dlss.dll"));
    }
    opennr::offered(&card, driver)
}

/// How much DLSS 5 changes, each from nought to one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::render) struct Strengths {
    pub(in crate::render) all: f32,
    pub(in crate::render) surfaces: f32,
    pub(in crate::render) contrast: f32,
    pub(in crate::render) skin: f32,
}

/// DLSS 5 for one size of pictures. It must live until the card is through with every list it was put into.
pub(in crate::render) struct Painter(Feature);

/// What it is told of a frame. The textures can be read by dispatches in the list, and `out` be written.
pub(in crate::render) struct Painted {
    pub(in crate::render) picture: *mut c_void,
    pub(in crate::render) out: *mut c_void,
    pub(in crate::render) depth: *mut c_void,
    pub(in crate::render) motion: *mut c_void,
    pub(in crate::render) size: [u32; 2],
    pub(in crate::render) depth_size: [u32; 2],
    pub(in crate::render) motion_size: [u32; 2],
    pub(in crate::render) motion_scale: [f32; 2],
    pub(in crate::render) inverted: bool,
    pub(in crate::render) reset: bool,
}

impl Painter {
    /// (It takes fractions and numbers without a sign; one with a sign under the same name makes every frame fail.)
    fn tell(map: &Map, scale: f32, s: &Strengths) {
        map.u32(c"DLSSNR.Enabled", 1);
        map.f32(c"DLSSNR.ScalingRatio", scale);
        map.f32(c"DLSSNR.Intensity", s.all);
        map.u32(c"DLSSNR.Style", 2);
        map.f32(c"DLSSNR.LocalStructureStrength", s.surfaces);
        map.f32(c"DLSSNR.LocalToneStrength", s.contrast);
        map.f32(c"DLSSNR.SkinStructureStrength", s.skin);
        map.u32(c"DLSSNR.UseAutoMask", 1);
    }

    /// # Safety
    /// As [`Ngx::feature`].
    pub(in crate::render) unsafe fn new(list: *mut c_void, size: [u32; 2], scale: f32, model: u32, s: &Strengths) -> Result<Painter, String> {
        let ngx = NGX.get().ok_or("there is no DLSS")?;
        let _held = lock();
        let by = if BY_OPENNR.load(Relaxed) { Some(opennr::get(ngx)?) } else { None };
        let mut params = std::ptr::null_mut();
        // SAFETY: the library's function; it writes the map's address. (openNR wants one that says what the card can do.)
        let result = unsafe { if by.is_some() { (ngx.capability)(&mut params) } else { (ngx.allocate)(&mut params) } };
        if !succeeded(result) || params.is_null() {
            return Err(format!("NGX has no parameters ({result:#x})"));
        }
        let map = Map { params, layout: ngx.layout };
        map.u32(c"CreationNodeMask", 1);
        map.u32(c"VisibilityNodeMask", 1);
        map.u32(c"DLSSNR.Width", size[0]);
        map.u32(c"DLSSNR.Height", size[1]);
        map.u32(c"DLSSNR.Hint.Render.Preset", model);
        Self::tell(&map, scale, s);
        // There is no interface in the picture, and nothing it should leave alone.
        map.u32(c"DLSSNR.UICorrection", 1);
        for none in [c"DLSSNR.ControlMask", c"DLSSNR.UI", c"DLSSNR.UIAlpha", c"DLSSNR.Backbuffer"] {
            map.resource(none, std::ptr::null_mut());
        }
        for of in ["UI", "UIAlpha", "Backbuffer"] {
            Self::part(&map, of, [0, 0]);
        }
        let mut handle = std::ptr::null_mut();
        // SAFETY: the caller's list, that map, and a place for the feature.
        let result = unsafe {
            match by {
                Some(opennr) => opennr.create(list, NEURAL_RENDERING, params, &mut handle),
                None => (ngx.create)(list, NEURAL_RENDERING, params, &mut handle),
            }
        };
        if !succeeded(result) || handle.is_null() {
            // SAFETY: that map.
            unsafe { (ngx.destroy)(params) };
            return Err(format!("NGX makes none for {size:?} at {scale} ({result:#x})"));
        }
        Ok(Painter(Feature { handle: handle as usize, params: params as usize, by }))
    }

    /// The part of a texture it uses: this much from the corner.
    fn part(map: &Map, of: &str, [width, height]: [u32; 2]) {
        for (what, value) in [("BaseX", 0), ("BaseY", 0), ("Width", width), ("Height", height)] {
            let name = std::ffi::CString::new(format!("DLSSNR.{of}Subrect{what}")).unwrap_or_default();
            map.u32(&name, value);
        }
    }

    /// Records what paints a frame.
    ///
    /// # Safety
    /// As [`Self::new`]; what `of` names can be read by dispatches in that list, and its `out` be written.
    pub(in crate::render) unsafe fn paint(&self, list: *mut c_void, of: &Painted, scale: f32, s: &Strengths) -> Result<(), String> {
        let ngx = NGX.get().ok_or("there is no DLSS")?;
        let _held = lock();
        let map = Map { params: self.0.params as *mut Params, layout: ngx.layout };
        for (name, texture) in [(c"DLSSNR.Color", of.picture), (c"DLSSNR.Output", of.out), (c"DLSSNR.MVec", of.motion), (c"DLSSNR.Depth", of.depth)] {
            map.resource(name, texture);
        }
        for (name, size) in [("Color", of.size), ("Output", of.size), ("MVec", of.motion_size), ("Depth", of.depth_size)] {
            Self::part(&map, name, size);
        }
        let or_one = |v: f32| if v == 0.0 { 1.0 } else { v };
        map.f32(c"DLSSNR.MVecScaleX", or_one(of.motion_scale[0]));
        map.f32(c"DLSSNR.MVecScaleY", or_one(of.motion_scale[1]));
        map.u32(c"DLSSNR.Width", of.size[0]);
        map.u32(c"DLSSNR.Height", of.size[1]);
        map.u32(c"DLSSNR.DepthInverted", of.inverted.into());
        map.u32(c"DLSSNR.Reset", of.reset.into());
        Self::tell(&map, scale, s);
        // SAFETY: the caller's list and textures, a live feature and its map.
        let result = unsafe {
            match self.0.by {
                Some(opennr) => opennr.evaluate(list, self.0.handle as *const c_void, map.params),
                None => (ngx.evaluate)(list, self.0.handle as *const c_void, map.params, std::ptr::null()),
            }
        };
        if succeeded(result) { Ok(()) } else { Err(format!("NGX paints nothing ({result:#x})")) }
    }
}

/// DLSS's frame generation for one size of pictures. It must live until the card is through with every list it was put into.
pub(in crate::render) struct Generator(Feature);

/// What it is told of a frame. The textures can be read by dispatches in the list.
pub(in crate::render) struct Between {
    /// Finished, without the interface.
    pub(in crate::render) picture: *mut c_void,
    pub(in crate::render) depth: *mut c_void,
    pub(in crate::render) motion: *mut c_void,
    pub(in crate::render) to_clip: [[f32; 4]; 4],
    pub(in crate::render) from_clip: [[f32; 4]; 4],
    /// From where something is shown now to where it was shown in the frame before, and back.
    pub(in crate::render) to_earlier: [[f32; 4]; 4],
    pub(in crate::render) from_earlier: [[f32; 4]; 4],
    pub(in crate::render) jitter: [f32; 2],
    /// Makes parts of the picture out of the motion's numbers.
    pub(in crate::render) motion_scale: [f32; 2],
    pub(in crate::render) motion_size: [u32; 2],
    pub(in crate::render) render: [u32; 2],
    /// Right, up, forward, and where the camera is.
    pub(in crate::render) axes: [[f32; 3]; 4],
    pub(in crate::render) planes: [f32; 2],
    pub(in crate::render) angle: f32,
    pub(in crate::render) aspect: f32,
    pub(in crate::render) inverted: bool,
    pub(in crate::render) jittered: bool,
    pub(in crate::render) reset: bool,
    /// Pictures between two frames.
    pub(in crate::render) many: u32,
}

impl Generator {
    /// # Safety
    /// As [`Ngx::feature`].
    pub(in crate::render) unsafe fn new(list: *mut c_void, size: [u32; 2], format: u32, render: [u32; 2]) -> Result<Generator, String> {
        let ngx = NGX.get().ok_or("there is no DLSS")?;
        let _held = lock();
        let mut params = std::ptr::null_mut();
        // SAFETY: the library's function; it writes the map's address.
        let result = unsafe { (ngx.allocate)(&mut params) };
        if !succeeded(result) || params.is_null() {
            return Err(format!("NGX has no parameters ({result:#x})"));
        }
        let map = Map { params, layout: ngx.layout };
        map.u32(c"CreationNodeMask", 1);
        map.u32(c"VisibilityNodeMask", 1);
        map.i32(c"FreeMemOnReleaseFeature", 1);
        map.u32(c"Width", size[0]);
        map.u32(c"Height", size[1]);
        map.u32(c"DLSSG.BackbufferFormat", format);
        map.u32(c"DLSSG.InternalWidth", render[0]);
        map.u32(c"DLSSG.InternalHeight", render[1]);
        map.u32(c"DLSSG.DynamicResolution", 1);
        let mut handle = std::ptr::null_mut();
        // SAFETY: the caller's list, that map, and a place for the feature.
        let result = unsafe { (ngx.create)(list, FRAME_GENERATION, params, &mut handle) };
        if !succeeded(result) || handle.is_null() {
            // SAFETY: that map.
            unsafe { (ngx.destroy)(params) };
            return Err(format!("DLSS makes no generator for {size:?} of format {format} ({result:#x})"));
        }
        Ok(Generator(Feature { handle: handle as usize, params: params as usize, by: None }))
    }

    /// Records what makes picture `index` (the first is 1) between two frames, into `out`.
    ///
    /// # Safety
    /// As [`Self::new`]; what `of` names can be read by dispatches in that list, and `out` be written.
    pub(in crate::render) unsafe fn make(&self, list: *mut c_void, of: &Between, index: u32, out: *mut c_void) -> Result<(), String> {
        let ngx = NGX.get().ok_or("there is no DLSS")?;
        let _held = lock();
        let map = Map { params: self.0.params as *mut Params, layout: ngx.layout };
        let same: [[f32; 4]; 4] = std::array::from_fn(|i| std::array::from_fn(|j| if i == j { 1.0 } else { 0.0 }));
        map.resource(c"DLSSG.Backbuffer", of.picture);
        map.resource(c"DLSSG.MVecs", of.motion);
        map.resource(c"DLSSG.Depth", of.depth);
        map.resource(c"DLSSG.OutputInterpolated", out);
        for none in [c"DLSSG.HUDLess", c"DLSSG.UI", c"DLSSG.UIAlpha", c"DLSSG.BidirectionalDistortionField", c"DLSSG.OutputReal", c"DLSSG.OutputDisableInterpolation"] {
            map.resource(none, std::ptr::null_mut());
        }
        map.u32(c"DLSSG.MultiFrameCount", of.many);
        map.u32(c"DLSSG.MultiFrameIndex", index);
        for (name, matrix) in [
            (c"DLSSG.CameraViewToClip", &of.to_clip),
            (c"DLSSG.ClipToCameraView", &of.from_clip),
            (c"DLSSG.ClipToLensClip", &same),
            (c"DLSSG.ClipToPrevClip", &of.to_earlier),
            (c"DLSSG.PrevClipToClip", &of.from_earlier),
        ] {
            map.pointer(name, matrix.as_ptr().cast());
        }
        let [right, up, forward, at] = of.axes;
        for (name, value) in [
            (c"DLSSG.JitterOffsetX", of.jitter[0]),
            (c"DLSSG.JitterOffsetY", of.jitter[1]),
            (c"DLSSG.MvecScaleX", of.motion_scale[0]),
            (c"DLSSG.MvecScaleY", of.motion_scale[1]),
            (c"DLSSG.CameraPinholeOffsetX", 0.0),
            (c"DLSSG.CameraPinholeOffsetY", 0.0),
            (c"DLSSG.CameraPosX", at[0]),
            (c"DLSSG.CameraPosY", at[1]),
            (c"DLSSG.CameraPosZ", at[2]),
            (c"DLSSG.CameraUpX", up[0]),
            (c"DLSSG.CameraUpY", up[1]),
            (c"DLSSG.CameraUpZ", up[2]),
            (c"DLSSG.CameraRightX", right[0]),
            (c"DLSSG.CameraRightY", right[1]),
            (c"DLSSG.CameraRightZ", right[2]),
            (c"DLSSG.CameraFwdX", forward[0]),
            (c"DLSSG.CameraFwdY", forward[1]),
            (c"DLSSG.CameraFwdZ", forward[2]),
            (c"DLSSG.CameraNear", of.planes[0]),
            (c"DLSSG.CameraFar", of.planes[1]),
            (c"DLSSG.CameraFOV", of.angle),
            (c"DLSSG.CameraAspectRatio", of.aspect),
        ] {
            map.f32(name, value);
        }
        for (name, value) in [
            (c"DLSSG.ColorBuffersHDR", crate::render::hdr::shown().into()),
            (c"DLSSG.DepthInverted", of.inverted.into()),
            (c"DLSSG.CameraMotionIncluded", 1),
            (c"DLSSG.Reset", (of.reset && index == 1).into()),
            (c"DLSSG.NotRenderingGameFrames", 0),
            (c"DLSSG.OrthoProjection", 0),
            (c"DLSSG.MvecDilated", 0),
            (c"DLSSG.MvecJittered", of.jittered.into()),
            (c"DLSSG.MenuDetectionEnabled", 0),
            (c"DLSSG.MVecsSubrectBaseX", 0),
            (c"DLSSG.MVecsSubrectBaseY", 0),
            (c"DLSSG.MVecsSubrectWidth", of.motion_size[0]),
            (c"DLSSG.MVecsSubrectHeight", of.motion_size[1]),
            (c"DLSSG.DepthSubrectBaseX", 0),
            (c"DLSSG.DepthSubrectBaseY", 0),
            (c"DLSSG.DepthSubrectWidth", of.render[0]),
            (c"DLSSG.DepthSubrectHeight", of.render[1]),
        ] {
            map.u32(name, value);
        }
        // SAFETY: the caller's list and textures, a live feature and its map; the matrices live until the call is over.
        let result = unsafe { (ngx.evaluate)(list, self.0.handle as *const c_void, map.params, std::ptr::null()) };
        if succeeded(result) { Ok(()) } else { Err(format!("DLSS generates nothing ({result:#x})")) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_preset_is_a_letter_or_its_number() {
        assert_eq!([None, Some("k"), Some("11"), Some(" E "), Some("best")].map(preset), [11, 11, 11, 5, 11]);
    }

    #[test]
    fn ray_reconstruction_takes_the_newest_model_the_driver_runs() {
        assert_eq!([(None, 621_47), (None, 580_00), (None, 576_80), (Some("d"), 621_47), (Some("0"), 621_47)].map(|(said, driver)| denoiser_preset(said, driver)), [6, 6, 5, 4, 0]);
    }

    /// A few frames of one colour through it, in the formats the engine's pictures have: the colour comes out at the larger size.
    #[test]
    #[ignore = "needs an NVIDIA card, and LARP_DLSS_PATH with nvngx_dlss.dll"]
    fn the_card_makes_a_larger_picture() {
        use crate::render::testgpu::{Gpu, committed};
        use windows::Win32::Graphics::{Direct3D12::*, Dxgi::Common::*};
        // (640 and 1280 pixels of 8 bytes are rows of 256 bytes.) `LARP_DLSS_TIMED=<width>x<height>`: so much is drawn for 2560x1440, and how long it takes is told.
        let timed = std::env::var("LARP_DLSS_TIMED").ok().and_then(|v| v.split_once('x').and_then(|(w, h)| Some([w.parse().ok()?, h.parse().ok()?])));
        let (drawn, shown): ([u32; 2], [u32; 2]) = timed.map_or(([640, 360], [1280, 720]), |drawn| (drawn, [2560, 1440]));
        let Some(gpu) = Gpu::get() else { return };
        println!("{}", prepare(&gpu.device).unwrap());
        let device: ID3D12Device10 = gpu.device.cast().unwrap();
        let texture = |[w, h]: [u32; 2], format, flags| {
            let desc = D3D12_RESOURCE_DESC1 {
                Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
                Width: w.into(),
                Height: h,
                DepthOrArraySize: 1,
                MipLevels: 1,
                Format: format,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Flags: flags,
                ..Default::default()
            };
            let mut made: Option<ID3D12Resource> = None;
            // SAFETY: a plain creation.
            unsafe {
                device.CreateCommittedResource3(&D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() }, D3D12_HEAP_FLAG_NONE, &desc, D3D12_BARRIER_LAYOUT_COMMON, None, None, None, &mut made)
            }
            .unwrap();
            made.unwrap()
        };
        let color = texture(drawn, DXGI_FORMAT_R16G16B16A16_FLOAT, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET);
        let depth = texture(drawn, DXGI_FORMAT_R32G8X24_TYPELESS, D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL);
        let motion = texture(drawn, DXGI_FORMAT_R16G16_FLOAT, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET);
        let out = texture(shown, DXGI_FORMAT_R16G16B16A16_FLOAT, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS);
        let buffer = |[w, h]: [u32; 2]| (committed(&gpu.device, D3D12_HEAP_TYPE_DEFAULT, u64::from((w * 8).next_multiple_of(256) * h), D3D12_RESOURCE_FLAG_NONE), (w * 8).next_multiple_of(256));
        let place = |(buffer, pitch): &(ID3D12Resource, u32), [w, h]: [u32; 2]| D3D12_TEXTURE_COPY_LOCATION {
            // SAFETY: the pointer is only lent.
            pResource: unsafe { std::mem::transmute_copy(buffer) },
            Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                PlacedFootprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
                    Offset: 0,
                    Footprint: D3D12_SUBRESOURCE_FOOTPRINT { Format: DXGI_FORMAT_R16G16B16A16_FLOAT, Width: w, Height: h, Depth: 1, RowPitch: *pitch },
                },
            },
        };
        let whole = |t: &ID3D12Resource| D3D12_TEXTURE_COPY_LOCATION {
            // SAFETY: as above.
            pResource: unsafe { std::mem::transmute_copy(t) },
            Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
        };
        let (from, to) = (buffer(drawn), buffer(shown));
        let pixel: Vec<u8> = [0x3800u16, 0x3400, 0x3000, 0x3C00].iter().flat_map(|v| v.to_le_bytes()).collect();
        gpu.write_buffer(&from.0, 0, &pixel.repeat((from.1 / 8 * drawn[1]) as usize));
        // SAFETY: copies between things of the same size.
        gpu.run(|l| unsafe { l.CopyTextureRegion(&whole(&color), 0, 0, 0, &place(&from, drawn), None) });
        let wish = Wish { render: drawn, output: shown, quality: 0, flags: 1 | 1 << 1 | 1 << 3 | 1 << 6 };
        let mut feature = None;
        let mut stamps: Option<ID3D12QueryHeap> = None;
        // SAFETY: a plain creation and a plain question.
        let rate = unsafe {
            gpu.device.CreateQueryHeap(&D3D12_QUERY_HEAP_DESC { Type: D3D12_QUERY_HEAP_TYPE_TIMESTAMP, Count: 2, NodeMask: 0 }, &mut stamps).unwrap();
            gpu.queue.GetTimestampFrequency().unwrap() as f64 / 1000.0
        };
        let stamps = stamps.unwrap();
        let answers = committed(&gpu.device, D3D12_HEAP_TYPE_DEFAULT, 16, D3D12_RESOURCE_FLAG_NONE);
        let (mut card, mut processor) = (Vec::new(), Vec::new());
        for i in 0..if timed.is_some() { 40 } else { 3 } {
            gpu.run(|l| {
                let turn = |there: bool| {
                    let barriers = [(&color, false), (&depth, false), (&motion, false), (&out, true)].map(|(t, written)| {
                        let home = (D3D12_BARRIER_SYNC_ALL, D3D12_BARRIER_ACCESS_COMMON, D3D12_BARRIER_LAYOUT_COMMON);
                        let used = if written {
                            (D3D12_BARRIER_SYNC_COMPUTE_SHADING, D3D12_BARRIER_ACCESS_UNORDERED_ACCESS, D3D12_BARRIER_LAYOUT_UNORDERED_ACCESS)
                        } else {
                            (D3D12_BARRIER_SYNC_COMPUTE_SHADING, D3D12_BARRIER_ACCESS_SHADER_RESOURCE, D3D12_BARRIER_LAYOUT_SHADER_RESOURCE)
                        };
                        let (a, b) = if there { (home, used) } else { (used, home) };
                        D3D12_TEXTURE_BARRIER {
                            SyncBefore: a.0,
                            SyncAfter: b.0,
                            AccessBefore: a.1,
                            AccessAfter: b.1,
                            LayoutBefore: a.2,
                            LayoutAfter: b.2,
                            // SAFETY: as above.
                            pResource: unsafe { std::mem::transmute_copy(t) },
                            Subresources: D3D12_BARRIER_SUBRESOURCE_RANGE { IndexOrFirstMipLevel: u32::MAX, ..Default::default() },
                            ..Default::default()
                        }
                    });
                    let group = D3D12_BARRIER_GROUP { Type: D3D12_BARRIER_TYPE_TEXTURE, NumBarriers: 4, Anonymous: D3D12_BARRIER_GROUP_0 { pTextureBarriers: barriers.as_ptr() } };
                    // SAFETY: the array lives for the call.
                    unsafe { l.Barrier(&[group]) };
                };
                turn(true);
                let ngx = get().unwrap();
                // SAFETY: this list, and textures as they have to be.
                unsafe {
                    let feature = feature.get_or_insert_with(|| ngx.feature(l.as_raw(), &wish).unwrap());
                    let none = std::ptr::null_mut();
                    let read = [color.as_raw(), depth.as_raw(), motion.as_raw(), none, none];
                    let frame = Frame { read, out: out.as_raw(), jitter: [0.0; 2], motion_scale: [1.0; 2], render: drawn, frame_ms: 16.0, pre_exposure: 1.0, reset: i == 0 };
                    l.EndQuery(&stamps, D3D12_QUERY_TYPE_TIMESTAMP, 0);
                    let since = std::time::Instant::now();
                    ngx.evaluate(l.as_raw(), feature, &frame, None).unwrap();
                    processor.push(since.elapsed().as_secs_f64() * 1000.0);
                    l.EndQuery(&stamps, D3D12_QUERY_TYPE_TIMESTAMP, 1);
                    l.ResolveQueryData(&stamps, D3D12_QUERY_TYPE_TIMESTAMP, 0, 2, &answers, 0);
                }
                turn(false);
            });
            let read = gpu.read_buffer(&answers, 0, 16);
            let at = |i: usize| u64::from_le_bytes(read[i * 8..][..8].try_into().unwrap());
            card.push((at(1) - at(0)) as f64 / rate);
        }
        for all in [&mut card, &mut processor] {
            all.sort_by(f64::total_cmp);
        }
        println!("{drawn:?} for {shown:?}: {:.2} ms of the card (half of the times), {:.3} ms of the processor", card[card.len() / 2], processor[processor.len() / 2]);
        // SAFETY: as above.
        gpu.run(|l| unsafe { l.CopyTextureRegion(&place(&to, shown), 0, 0, 0, &whole(&out), None) });
        let at = u64::from(shown[1] / 2 * to.1 + shown[0] / 2 * 8);
        let seen = gpu.read_buffer(&to.0, at, 8);
        let seen: Vec<u16> = seen.chunks(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect();
        println!("the middle is {seen:x?}; {:?}", gpu.complaints());
        // A half, a quarter, an eighth, within a few hundredths of each.
        for (seen, want) in seen.iter().zip([0x3800i32, 0x3400, 0x3000]) {
            assert!((i32::from(*seen) - want).abs() < 0x60, "{seen:x} {want:x}");
        }
    }

    /// Three small frames of a few colours through DLSS 5: something comes out.
    #[test]
    #[ignore = "needs an RTX 50, and LARP_DLSS_PATH with nvngx_dlssnr.dll"]
    fn the_card_paints_a_picture() {
        paints_a_picture(false);
    }

    /// The way of [`opennr`], on NVIDIA's own library, which an RTX 50 runs. (Alone: the test above must not run in the same process.)
    #[test]
    #[ignore = "needs an RTX 50, and LARP_DLSS_PATH with nvngx_dlssnr.dll; run it alone"]
    fn the_card_paints_a_picture_without_ngx() {
        paints_a_picture(true);
    }

    fn paints_a_picture(direct: bool) {
        use crate::render::generate::{At, turn};
        use crate::render::testgpu::{Gpu, committed};
        use windows::Win32::Graphics::{Direct3D12::*, Dxgi::Common::*};
        const SIZE: [u32; 2] = [1280, 720];
        const DRAWN: [u32; 2] = [640, 360];
        let Some(gpu) = Gpu::get() else { return };
        println!("{}", prepare(&gpu.device).unwrap());
        paints().unwrap();
        if direct {
            let library = std::path::Path::new(&std::env::var_os("LARP_DLSS_PATH").unwrap()).join("nvngx_dlssnr.dll");
            let _held = lock();
            opennr::instead(&library, NGX.get().unwrap()).unwrap();
            BY_OPENNR.store(true, Relaxed);
        }
        let device: ID3D12Device10 = gpu.device.cast().unwrap();
        let texture = |[w, h]: [u32; 2], format, flags| {
            let desc = D3D12_RESOURCE_DESC1 {
                Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
                Width: w.into(),
                Height: h,
                DepthOrArraySize: 1,
                MipLevels: 1,
                Format: format,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Flags: flags,
                ..Default::default()
            };
            let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
            let mut made: Option<ID3D12Resource> = None;
            // SAFETY: a plain creation.
            unsafe { device.CreateCommittedResource3(&heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_BARRIER_LAYOUT_COMMON, None, None, None, &mut made) }.unwrap();
            made.unwrap()
        };
        let picture = texture(SIZE, DXGI_FORMAT_R8G8B8A8_UNORM, D3D12_RESOURCE_FLAG_NONE);
        let out = texture(SIZE, DXGI_FORMAT_R8G8B8A8_UNORM, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS);
        let depth = texture(DRAWN, DXGI_FORMAT_R32G8X24_TYPELESS, D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL);
        let motion = texture(DRAWN, DXGI_FORMAT_R16G16_FLOAT, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET);
        // (1280 pixels of 4 bytes are rows of 256 bytes.)
        let pitch = SIZE[0] * 4;
        let bytes = committed(&gpu.device, D3D12_HEAP_TYPE_DEFAULT, u64::from(pitch * SIZE[1]), D3D12_RESOURCE_FLAG_NONE);
        let texel = |x: u32, y: u32| [(x / 5) as u8, (y / 3) as u8, if (x / 40 + y / 40) % 2 == 0 { 160 } else { 60 }, 255];
        let all: Vec<u8> = (0..SIZE[1]).flat_map(|y| (0..SIZE[0]).flat_map(move |x| texel(x, y))).collect();
        gpu.write_buffer(&bytes, 0, &all);
        let place = D3D12_TEXTURE_COPY_LOCATION {
            // SAFETY: the pointer is only lent.
            pResource: unsafe { std::mem::transmute_copy(&bytes) },
            Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                PlacedFootprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
                    Offset: 0,
                    Footprint: D3D12_SUBRESOURCE_FOOTPRINT { Format: DXGI_FORMAT_R8G8B8A8_UNORM, Width: SIZE[0], Height: SIZE[1], Depth: 1, RowPitch: pitch },
                },
            },
        };
        let whole = |t: &ID3D12Resource| D3D12_TEXTURE_COPY_LOCATION {
            // SAFETY: as above.
            pResource: unsafe { std::mem::transmute_copy(t) },
            Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
        };
        // SAFETY: copies between things of the same size.
        gpu.run(|l| unsafe { l.CopyTextureRegion(&whole(&picture), 0, 0, 0, &place, None) });
        let strengths = Strengths { all: 0.5, surfaces: 0.26, contrast: 0.16, skin: 0.18 };
        let mut painter = None;
        for i in 0..3 {
            // SAFETY: this list, and textures as they have to be.
            gpu.run(|l| unsafe {
                let painter = painter.get_or_insert_with(|| Painter::new(l.as_raw(), SIZE, 0.85, 2, &strengths).unwrap());
                turn(l, &[(&picture, At::Home, At::Read), (&depth, At::Home, At::Read), (&motion, At::Home, At::Read), (&out, At::Home, At::Written)]);
                let of = Painted {
                    picture: picture.as_raw(),
                    out: out.as_raw(),
                    depth: depth.as_raw(),
                    motion: motion.as_raw(),
                    size: SIZE,
                    depth_size: DRAWN,
                    motion_size: DRAWN,
                    motion_scale: [1.0; 2],
                    inverted: true,
                    reset: i == 0,
                };
                painter.paint(l.as_raw(), &of, 0.85, &strengths).unwrap();
                turn(l, &[(&picture, At::Read, At::Home), (&depth, At::Read, At::Home), (&motion, At::Read, At::Home), (&out, At::Written, At::Home)]);
            });
        }
        // SAFETY: as above.
        gpu.run(|l| unsafe { l.CopyTextureRegion(&place, 0, 0, 0, &whole(&out), None) });
        let seen = gpu.read_buffer(&bytes, 0, u64::from(pitch * SIZE[1]));
        let mean = |of: &[u8]| std::array::from_fn::<f64, 3, _>(|c| of.iter().skip(c).step_by(4).map(|&v| f64::from(v)).sum::<f64>() / (of.len() / 4) as f64);
        let changed = seen.iter().zip(&all).filter(|(a, b)| a != b).count();
        println!("mean {:.1?} of {:.1?}; {changed} of {} bytes are others; {:?}", mean(&seen), mean(&all), all.len(), gpu.complaints());
        // The picture is still that picture, and not the same.
        assert!(mean(&seen).iter().zip(mean(&all)).all(|(a, b)| (a - b).abs() < 40.0) && changed > 1000);
    }

    #[test]
    fn a_result_says_whether_it_went_well() {
        assert!(succeeded(1) && !succeeded(0xBAD0_0010));
    }
}
