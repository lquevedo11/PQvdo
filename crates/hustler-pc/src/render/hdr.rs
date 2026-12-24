//! A screen in HDR: whether there is one, how bright it is, and what the player wishes of the picture on it (docs/PC_RENDER.md, "Present").
//!
//! The engine asks once whether it may draw for such a screen ([`range`]). If it may, its picture comes in PQ and BT.2020, and the programs that
//! make it take the player's tone mapping and grading as words of ours ([`word`]; `shaders/hdr/join.hlsl`: RenoDX's RenoDRT by clshortfuse, MIT).
//! Windows' own HDR is switched on for as long as the game runs (`LARP_HDR_AUTO=0`: it is left as it is), after RHI's HDR Auto-Toggle
//! (RankFTW/RHI, GPL-3.0).
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Dxgi::Common::{DXGI_COLOR_SPACE_TYPE, DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709, DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020};
use windows::Win32::Graphics::Dxgi::*;
use windows::core::{HRESULT, Interface};

use super::submit::lock;

/// `larp_shader::emit::USER_HDR` (`larp-pack` compares them), and the last of them.
pub const FIRST: u32 = 0x140;
pub(super) const LAST: u32 = FIRST + WORDS as u32 - 1;
const WORDS: usize = 26;

// Places among them, as `shaders/hdr/join.hlsl` has them.
const MAPPER: usize = 0;
const PEAK: usize = 1;
const SCENE: usize = 2;
const FLAGS: usize = 15;
/// (Ours alone: how bright the interface is.)
const INTERFACE: usize = 26;

/// What each is if nobody chose it. (The game's own curve and grade; the peak is the screen's.)
const USUAL: [f32; WORDS + 1] = {
    let mut all = [0.0; WORDS + 1];
    let ones = [4, 5, 6, 7, 8, 9, 12, 13, 14, 21, 23];
    let mut i = 0;
    while i < ones.len() {
        all[ones[i]] = 1.0;
        i += 1;
    }
    (all[SCENE], all[16], all[INTERFACE]) = (203.0, 100.0, 150.0);
    all
};
const NONE: u32 = u32::MAX;
static CHOSEN: [AtomicU32; WORDS + 1] = [const { AtomicU32::new(NONE) }; WORDS + 1];
static ON: AtomicBool = AtomicBool::new(false);
/// The frame shown last was made for such a screen.
static SHOWN: AtomicBool = AtomicBool::new(false);
/// What the screen can do, once the engine asked: its darkest, its brightest, and that all over (nits).
static RANGE: OnceLock<Option<[f32; 3]>> = OnceLock::new();

pub(crate) fn ask(on: Option<f64>) {
    ON.store(on == Some(1.0), Relaxed);
}

/// `which`: a place in [`CHOSEN`].
pub(crate) fn ask_word(which: u8, value: Option<f64>) {
    if let Some(slot) = CHOSEN.get(usize::from(which)) {
        slot.store(value.map_or(NONE, |v| (v as f32).to_bits()), Relaxed);
    }
}

fn value(which: usize) -> f32 {
    match CHOSEN[which].load(Relaxed) {
        NONE => USUAL[which],
        bits => f32::from_bits(bits),
    }
}

fn number(name: &str) -> Option<f32> {
    std::env::var(name).ok()?.trim().parse().ok().filter(|v: &f32| v.is_finite() && *v > 0.0)
}

/// How bright the picture may get.
fn peak(screens: f32) -> f32 {
    static MOST: OnceLock<Option<f32>> = OnceLock::new();
    let given = Some(value(PEAK)).filter(|&n| n > 0.0);
    given.or(*MOST.get_or_init(|| number("LARP_HDR_MAX_NITS"))).unwrap_or(screens).clamp(100.0, 10_000.0)
}

/// How bright white is that nobody made for such a screen (nits).
pub(super) fn white() -> f32 {
    value(INTERFACE).clamp(40.0, 1000.0)
}

/// A word a program asks for.
pub(super) fn word(code: u32) -> u32 {
    let there = RANGE.get().copied().flatten();
    let i = (code - FIRST) as usize;
    let v = match i {
        // (-1: the picture is the game's, whatever else is chosen.)
        FLAGS => f32::from(there.is_some() && value(MAPPER) >= 0.0),
        MAPPER => value(MAPPER).max(0.0),
        PEAK => peak(there.map_or(1000.0, |r| r[1])),
        _ => value(i),
    };
    v.to_bits()
}

pub(super) fn shows(bright: bool) {
    SHOWN.store(bright, Relaxed);
}

pub(super) fn shown() -> bool {
    SHOWN.load(Relaxed)
}

/// What the screen can do, if the game is to draw for one in HDR. The first question settles it.
pub(crate) fn range() -> Option<[f32; 3]> {
    let screens = (*RANGE.get_or_init(|| {
        if !ON.load(Relaxed) {
            return None;
        }
        switch_on();
        let found = screen().and_then(|d| screens_range(&d));
        match found {
            Some([min, max, all]) => tracing::info!("HDR: on; the screen goes from {min} to {max} nits, {all} all over; highlights go to {}", peak(max)),
            None => tracing::warn!("HDR: Windows shows no screen in HDR, so the picture stays an ordinary one"),
        }
        found
    }))?;
    let most = peak(screens[1]);
    Some([screens[0], most, screens[2].min(most)])
}

/// `DXGI_OUTPUT_DESC1`. (The crate has it only with all of GDI.)
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct ScreenDesc {
    name: [u16; 32],
    /// Left, top, right, bottom.
    place: [i32; 4],
    attached: i32,
    rotation: i32,
    monitor: usize,
    bits: u32,
    colours: DXGI_COLOR_SPACE_TYPE,
    /// Of red, green, blue and white.
    primaries: [[f32; 2]; 4],
    darkest: f32,
    brightest: f32,
    all_over: f32,
}
const _: () = assert!(size_of::<ScreenDesc>() == 152);

fn screens_range(d: &ScreenDesc) -> Option<[f32; 3]> {
    let or = |n: f32, least: f32, else_: f32| if n > least && n.is_finite() { n } else { else_ };
    let max = or(d.brightest, 100.0, 1000.0);
    (d.colours == DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020).then(|| [or(d.darkest, 0.0, 0.001), max, or(d.all_over, 100.0, max)])
}

/// The screen the game comes up on: the first one, which begins at nought.
fn screen() -> Option<ScreenDesc> {
    /// Its place among the functions of an `IDXGIOutput6`.
    const GET_DESC1: usize = 27;
    // SAFETY: plain questions.
    unsafe {
        let factory: IDXGIFactory1 = CreateDXGIFactory1().ok()?;
        let cards = (0..).map_while(|i| factory.EnumAdapters1(i).ok());
        let mut outputs = cards.flat_map(|card| (0..).map_while(move |i| card.EnumOutputs(i).ok()));
        outputs.find_map(|o| {
            let o = o.cast::<IDXGIOutput6>().ok()?;
            let ask: unsafe extern "system" fn(*mut c_void, *mut ScreenDesc) -> HRESULT = std::mem::transmute(*(*o.as_raw().cast::<*const usize>()).add(GET_DESC1));
            let mut d = ScreenDesc::default();
            ask(o.as_raw(), &mut d).ok().ok()?;
            let [left, top, right, bottom] = d.place;
            (left <= 0 && top <= 0 && right > 0 && bottom > 0).then_some(d)
        })
    }
}

/// Tells Windows how the colours of a window's buffers are meant.
pub(super) fn colours(swap: &IDXGISwapChain3, bright: bool) {
    let space = if bright { DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020 } else { DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709 };
    // SAFETY: a live chain; the notes are plain numbers.
    unsafe {
        if let Err(e) = swap.SetColorSpace1(space) {
            tracing::warn!("HDR: Windows does not take the colours of the picture: {e}");
            return;
        }
        let Ok(swap) = swap.cast::<IDXGISwapChain4>() else { return };
        let notes = RANGE.get().copied().flatten().filter(|_| bright).map(notes);
        let bytes = notes.as_ref().map(|n| std::slice::from_raw_parts(std::ptr::from_ref(n).cast::<u8>(), size_of_val(n)));
        let kind = if bytes.is_some() { DXGI_HDR_METADATA_TYPE_HDR10 } else { DXGI_HDR_METADATA_TYPE_NONE };
        // (Only a television looks at them.)
        let _ = swap.SetHDRMetaData(kind, bytes);
    }
    if bright {
        tracing::info!("HDR: the window shows PQ in BT.2020, the interface at {} nits", white());
    }
}

/// What a television is told of the picture: its peak is the screen's own, so that it is not tone mapped once more.
fn notes([min, max, all]: [f32; 3]) -> DXGI_HDR_METADATA_HDR10 {
    let at = |x: f64, y: f64| [(x * 50000.0).round() as u16, (y * 50000.0).round() as u16];
    let max = peak(max);
    DXGI_HDR_METADATA_HDR10 {
        RedPrimary: at(0.708, 0.292),
        GreenPrimary: at(0.170, 0.797),
        BluePrimary: at(0.131, 0.046),
        WhitePoint: at(0.3127, 0.3290),
        MaxMasteringLuminance: max.round() as u32,
        MinMasteringLuminance: (min.clamp(0.0, 1.0) * 10000.0).round() as u32,
        MaxContentLightLevel: max.round() as u16,
        MaxFrameAverageLightLevel: all.min(max).round() as u16,
    }
}

// ---- Windows' switch ---------------------------------------------------------------------------------------------------------------------

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Luid {
    low: u32,
    high: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Header {
    kind: u32,
    size: u32,
    adapter: Luid,
    id: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct PathInfo {
    source_adapter: Luid,
    source_id: u32,
    source_mode: u32,
    source_flags: u32,
    target_adapter: Luid,
    target_id: u32,
    target_rest: [u32; 9],
    flags: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct ModeInfo {
    bytes: [u32; 16],
}

#[repr(C)]
struct ColorInfo {
    header: Header,
    value: u32,
    encoding: u32,
    bits: u32,
}

#[repr(C)]
struct ColorState {
    header: Header,
    value: u32,
}

#[repr(C)]
struct SourceName {
    header: Header,
    name: [u16; 32],
}

const QDC_ONLY_ACTIVE_PATHS: u32 = 2;
const GET_SOURCE_NAME: u32 = 1;
const GET_ADVANCED_COLOR_INFO: u32 = 9;
const SET_ADVANCED_COLOR_STATE: u32 = 10;

#[link(name = "user32")]
unsafe extern "system" {
    fn GetDisplayConfigBufferSizes(flags: u32, paths: *mut u32, modes: *mut u32) -> i32;
    fn QueryDisplayConfig(flags: u32, paths: *mut u32, path: *mut PathInfo, modes: *mut u32, mode: *mut ModeInfo, topology: *mut u32) -> i32;
    fn DisplayConfigGetDeviceInfo(packet: *mut Header) -> i32;
    fn DisplayConfigSetDeviceInfo(packet: *const Header) -> i32;
}

/// The target this run switched HDR on for (to switch it off at the end).
static TURNED_ON: Mutex<Option<(Luid, u32)>> = Mutex::new(None);

/// The active display path whose source is the GDI device `device` (`\\.\DISPLAY1`): its target.
fn target_of(device: &str) -> Option<(Luid, u32)> {
    let (mut np, mut nm) = (0u32, 0u32);
    // SAFETY: Windows' own calls with buffers of the sizes it gives.
    unsafe {
        if GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut np, &mut nm) != 0 {
            return None;
        }
        let mut paths = vec![PathInfo { source_adapter: Luid::default(), source_id: 0, source_mode: 0, source_flags: 0, target_adapter: Luid::default(), target_id: 0, target_rest: [0; 9], flags: 0 }; np as usize];
        let mut modes = vec![ModeInfo { bytes: [0; 16] }; nm as usize];
        if QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &mut np, paths.as_mut_ptr(), &mut nm, modes.as_mut_ptr(), std::ptr::null_mut()) != 0 {
            return None;
        }
        for p in &paths[..np as usize] {
            let mut n = SourceName {
                header: Header { kind: GET_SOURCE_NAME, size: size_of::<SourceName>() as u32, adapter: p.source_adapter, id: p.source_id },
                name: [0; 32],
            };
            if DisplayConfigGetDeviceInfo(&mut n.header) != 0 {
                continue;
            }
            let end = n.name.iter().position(|&c| c == 0).unwrap_or(32);
            if String::from_utf16_lossy(&n.name[..end]).eq_ignore_ascii_case(device) {
                return Some((p.target_adapter, p.target_id));
            }
        }
    }
    None
}

/// Since Windows 11 24H2 (`DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO_2`).
#[repr(C)]
struct ColorInfo2 {
    header: Header,
    value: u32,
    encoding: u32,
    bits: u32,
    /// What is shown now: 0 ordinary, 1 more colours, 2 HDR.
    mode: u32,
}

/// (it can, it is on) of HDR on a target; and whether Windows has the calls for HDR alone. The older ones say "on" for a screen whose colours
/// Windows manages, too.
fn state_of(t: (Luid, u32)) -> Option<(bool, bool, bool)> {
    const GET_ADVANCED_COLOR_INFO_2: u32 = 15;
    const CAN: u32 = 1 << 4;
    let header = |kind, size: usize| Header { kind, size: size as u32, adapter: t.0, id: t.1 };
    let mut new = ColorInfo2 { header: header(GET_ADVANCED_COLOR_INFO_2, size_of::<ColorInfo2>()), value: 0, encoding: 0, bits: 0, mode: 0 };
    let mut old = ColorInfo { header: header(GET_ADVANCED_COLOR_INFO, size_of::<ColorInfo>()), value: 0, encoding: 0, bits: 0 };
    // SAFETY: packets of the size they say.
    unsafe {
        if DisplayConfigGetDeviceInfo(&mut new.header) == 0 {
            return Some((new.value & CAN != 0, new.mode == 2, true));
        }
        (DisplayConfigGetDeviceInfo(&mut old.header) == 0).then_some((old.value & 1 != 0, old.value & 2 != 0, false))
    }
}

fn switch(t: (Luid, u32), on: bool) -> bool {
    const SET_HDR_STATE: u32 = 16;
    let kind = if state_of(t).is_some_and(|s| s.2) { SET_HDR_STATE } else { SET_ADVANCED_COLOR_STATE };
    let s = ColorState { header: Header { kind, size: size_of::<ColorState>() as u32, adapter: t.0, id: t.1 }, value: u32::from(on) };
    // SAFETY: a packet of the size it says.
    unsafe { DisplayConfigSetDeviceInfo(&s.header) == 0 }
}

/// Windows' HDR goes on for the game's screen, if that can and it is off.
fn switch_on() {
    if std::env::var("LARP_HDR_AUTO").is_ok_and(|v| matches!(v.trim(), "0" | "off")) {
        return;
    }
    let Some(d) = screen() else { return };
    let end = d.name.iter().position(|&c| c == 0).unwrap_or(d.name.len());
    let Some(t) = target_of(&String::from_utf16_lossy(&d.name[..end])) else { return };
    match state_of(t) {
        Some((true, false, _)) if switch(t, true) => {
            *lock(&TURNED_ON) = Some(t);
            tracing::info!("HDR: Windows' HDR is switched on for the game; it goes off again with it");
            // (The screen takes a moment.)
            let began = Instant::now();
            while began.elapsed() < Duration::from_secs(5) && screen().is_none_or(|d| screens_range(&d).is_none()) {
                std::thread::sleep(Duration::from_millis(100));
            }
        }
        Some((true, false, _)) => tracing::warn!("HDR: Windows refuses to switch its HDR on"),
        Some((false, ..)) => tracing::warn!("HDR: this screen cannot show it"),
        _ => {}
    }
}

/// At the end of the game: Windows' HDR goes off again if it was switched on here.
pub(crate) fn switch_back() {
    if let Some(t) = lock(&TURNED_ON).take() {
        switch(t, false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_takes_what_is_handed_over() {
        assert_eq!([size_of::<Header>(), size_of::<PathInfo>(), size_of::<ModeInfo>(), size_of::<ColorInfo>(), size_of::<ColorState>(), size_of::<SourceName>(), size_of::<ColorInfo2>()], [20, 72, 64, 32, 24, 84, 36]);
    }

    #[test]
    fn without_a_screen_in_hdr_nothing_of_it_counts() {
        let get = |i: usize| f32::from_bits(word(FIRST + i as u32));
        assert_eq!((get(FLAGS), get(MAPPER), get(PEAK), get(SCENE), get(4), get(10), get(16)), (0.0, 0.0, 1000.0, 203.0, 1.0, 0.0, 100.0));
        ask_word(PEAK as u8, Some(600.0));
        ask_word(MAPPER as u8, Some(5.0));
        assert_eq!((get(PEAK), get(MAPPER), get(FLAGS)), (600.0, 5.0, 0.0));
        ask_word(MAPPER as u8, Some(-1.0));
        assert_eq!(get(MAPPER), 0.0);
        (ask_word(PEAK as u8, None), ask_word(MAPPER as u8, None), ask_word(200, None));
        assert_eq!((get(PEAK), white()), (1000.0, 150.0));
    }

    #[test]
    fn only_a_screen_in_hdr_has_a_range() {
        let mut d = ScreenDesc { brightest: 800.0, ..Default::default() };
        assert_eq!(screens_range(&d), None);
        d.colours = DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020;
        assert_eq!(screens_range(&d), Some([0.001, 800.0, 800.0]));
    }

    /// What Windows says of this PC's screens; nothing is changed.
    #[test]
    #[ignore = "looks at the screen"]
    fn this_screen() {
        let d = screen().unwrap();
        let end = d.name.iter().position(|&c| c == 0).unwrap();
        let name = String::from_utf16_lossy(&d.name[..end]);
        println!("{name}: colours {}, {} to {} nits, {} all over; HDR (can, is on, asked the new way): {:?}", d.colours.0, d.darkest, d.brightest, d.all_over, target_of(&name).and_then(state_of));
    }
}
