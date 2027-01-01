//! The card this renderer draws with (`docs/PC_RENDER.md`, "The card"): which one, what it has to be able to do, its device.
//!
//! A console has one chip, and the game was built for it. A PC has any card or several, so what the game takes for granted is asked here, once and
//! before anything is made: a card that is not enough is named together with all it lacks.
use std::collections::BTreeMap;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_12_0;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::core::{Interface, PCSTR};

use super::{crash, crawl, cvv, driver_profile, limit, renewed, sampler_places, streamline};
use crate::d3d::err;

/// What this renderer cannot do without, as far as a device says it can.
#[derive(Clone, Copy, Debug, Default)]
struct Can {
    /// Shader models, 0x66 and so on; the tiers of the rest.
    model: i32,
    binding: i32,
    tiles: i32,
    mesh: i32,
    rays: i32,
    barriers: bool,
    in_place: bool,
    /// Where a pixel lies in its triangle. (Programs for cards that may lack it are made without: `fruki_pack::set_card`.)
    barycentrics: bool,
}

/// What the device says about one group of what it can; noughts if it does not know the group.
///
/// # Safety
/// `T` is the structure for `group`.
unsafe fn asked<T: Default>(device: &ID3D12Device, group: D3D12_FEATURE) -> T {
    let mut said = T::default();
    // SAFETY: the caller's: a structure of the size the query writes.
    let known = unsafe { device.CheckFeatureSupport(group, (&raw mut said).cast(), size_of::<T>() as u32) }.is_ok();
    if known { said } else { T::default() }
}

/// AMD's cards by their kind: what their driver is spared goes by that ([`radeon`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Radeon {
    /// The RX 6000 cards, and those inside a processor of that time.
    Rdna2,
    /// The RX 7000 cards for sure.
    Rdna3,
    /// Every other.
    Later,
}

impl Radeon {
    /// By a card's maker and number. (`fruki_pack`'s `is_rdna2` has the same numbers.)
    fn of(vendor: u32, device: u32) -> Option<Radeon> {
        (vendor == 0x1002).then_some(match device {
            0x744c | 0x747e | 0x73f0 | 0x7480 | 0x7483 | 0x7499 | 0x749f => Radeon::Rdna3,
            0x73a0..=0x73ff | 0x7420..=0x743f | 0x163f | 0x1435 | 0x1681 | 0x164e | 0x13c0 | 0x1506 => Radeon::Rdna2,
            _ => Radeon::Later,
        })
    }
}

/// Intel's cards by what their driver has to be spared. (After OreoFR (Mandy), GPL-3.0-or-later.)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Intel {
    /// The Arc A series, and the graphics of a Core Ultra 100, 200H or 200S on the same driver.
    First,
    /// The Arc B series, and the graphics of a Core Ultra 200V or 300.
    Second,
    /// Every other. (That is a later one: those before the first kind have no mesh shaders, and nothing is drawn with them.)
    Other,
}

impl Intel {
    fn of(vendor: u32, device: u32) -> Option<Intel> {
        (vendor == 0x8086).then_some(match device & 0xff00 {
            0x5600 | 0x7d00 | 0xb600 => Intel::First,
            0xe200 | 0x6400 | 0xb000 => Intel::Second,
            _ => Intel::Other,
        })
    }
}

static RADEON: OnceLock<Option<Radeon>> = OnceLock::new();
static RDNA3: OnceLock<bool> = OnceLock::new();
static RDNA4: OnceLock<bool> = OnceLock::new();
static INTEL: OnceLock<Option<Intel>> = OnceLock::new();
static BLACKWELL: OnceLock<bool> = OnceLock::new();

/// Whether a card's maker and number are those of an RX 7000 card, or of one inside a processor of that time. (More than [`Radeon::Rdna3`] has: that one
/// runs a program the others stop in, and nobody has seen it run on these. The numbers are Xiaohu Native's, GPL-3.0-or-later; `fruki_pack`'s
/// `is_rdna3` has the same.)
fn rdna3(vendor: u32, device: u32) -> bool {
    vendor == 0x1002 && matches!(device, 0x73f0 | 0x7440..=0x749f | 0x1114 | 0x150e | 0x1586 | 0x15bf | 0x15c8 | 0x164f | 0x1900..=0x1902)
}

/// Whether the renderer's card is one of those. (None is until there is one.)
pub(super) fn is_rdna3() -> bool {
    RDNA3.get().copied().unwrap_or(false)
}

/// Whether a card's maker and number are those of an RX 9000 card.
fn rdna4(vendor: u32, device: u32) -> bool {
    vendor == 0x1002 && (0x7550..=0x759f).contains(&device)
}

/// Whether the renderer's card is one of the RX 9000 series. (None is until there is one.)
pub(super) fn is_rdna4() -> bool {
    RDNA4.get().copied().unwrap_or(false)
}

/// Whether the renderer's card is Intel's. (None is until there is one.)
pub(super) fn is_intel() -> bool {
    intel().is_some()
}

/// Which of Intel's cards the renderer's is, if it is one. (None is until there is one.)
pub(super) fn intel() -> Option<Intel> {
    #[cfg(test)]
    if let Some(kind) = TEST_INTEL.get() {
        return Some(kind);
    }
    INTEL.get().copied().flatten()
}

/// Whether something Intel's driver is spared is on: what its switch says (`0` or `1`), else whether it is `usual` for the renderer's card.
pub(super) fn spares_intel(switch: &str, usual: impl Fn(Intel) -> bool) -> bool {
    match std::env::var(switch).as_deref().map(str::trim) {
        Ok("0") => false,
        Ok("1") => true,
        _ => intel().is_some_and(usual),
    }
}

/// Memory of commands of our own that the card is through with goes, but not on Intel's cards: an Arc B580 stopped, reading its driver's own memory,
/// once an allocator that other lists had followed was released. (Those of the frames' lists are kept on every card: [`super::submit`].)
pub(super) fn through_with<T>(commands: T) {
    if is_intel() {
        std::mem::forget(commands);
    }
}

/// Whether the renderer's card is one of NVIDIA's RTX 50 series. (None is until there is one.)
pub(super) fn is_blackwell() -> bool {
    BLACKWELL.get().copied().unwrap_or(false)
}

#[cfg(test)]
thread_local! {
    /// What [`radeon`] says on this thread (tests).
    pub(super) static TEST_RADEON: std::cell::Cell<Option<Radeon>> = const { std::cell::Cell::new(None) };
    /// What [`intel`] says on this thread (tests).
    pub(super) static TEST_INTEL: std::cell::Cell<Option<Intel>> = const { std::cell::Cell::new(None) };
}

/// Which of AMD's cards the renderer's is, if it is one. (Nobody's until there is one.)
pub(super) fn radeon() -> Option<Radeon> {
    #[cfg(test)]
    if let Some(kind) = TEST_RADEON.get() {
        return Some(kind);
    }
    RADEON.get().copied().flatten()
}

impl Can {
    fn of(device: &ID3D12Device, vendor: u32) -> Can {
        // (This one says how much of what it is asked for there is.)
        let mut model = D3D12_FEATURE_DATA_SHADER_MODEL { HighestShaderModel: D3D_SHADER_MODEL_6_6 };
        // SAFETY: plain queries, each with the structure it is for.
        unsafe {
            let known = device.CheckFeatureSupport(D3D12_FEATURE_SHADER_MODEL, (&raw mut model).cast(), size_of_val(&model) as u32).is_ok();
            let plain: D3D12_FEATURE_DATA_D3D12_OPTIONS = asked(device, D3D12_FEATURE_D3D12_OPTIONS);
            Can {
                model: if known { model.HighestShaderModel.0 } else { 0 },
                binding: plain.ResourceBindingTier.0,
                tiles: plain.TiledResourcesTier.0,
                mesh: asked::<D3D12_FEATURE_DATA_D3D12_OPTIONS7>(device, D3D12_FEATURE_D3D12_OPTIONS7).MeshShaderTier.0,
                rays: asked::<D3D12_FEATURE_DATA_D3D12_OPTIONS5>(device, D3D12_FEATURE_D3D12_OPTIONS5).RaytracingTier.0,
                barriers: asked::<D3D12_FEATURE_DATA_D3D12_OPTIONS12>(device, D3D12_FEATURE_D3D12_OPTIONS12).EnhancedBarriersSupported.as_bool(),
                in_place: cvv::there(device, vendor),
                barycentrics: asked::<D3D12_FEATURE_DATA_D3D12_OPTIONS3>(device, D3D12_FEATURE_D3D12_OPTIONS3).BarycentricsSupported.as_bool(),
            }
        }
    }

    fn lacks(&self) -> Vec<&'static str> {
        [
            (self.model >= D3D_SHADER_MODEL_6_6.0, "programs of shader model 6.6"),
            (self.binding >= D3D12_RESOURCE_BINDING_TIER_3.0, "room for a million views at once (resource binding tier 3)"),
            (self.tiles >= D3D12_TILED_RESOURCES_TIER_2.0, "memory filled in piece by piece (tiled resources tier 2)"),
            (self.mesh >= D3D12_MESH_SHADER_TIER_1.0, "mesh shaders"),
            (self.barriers, "enhanced barriers"),
        ]
        .into_iter()
        .filter(|(can, _)| !can)
        .map(|(_, what)| what)
        .collect()
    }
}

/// How much of ray tracing a device has (`D3D12_RAYTRACING_TIER_…`): from 1.1 on ordinary programs trace, from 1.0 on it builds structures.
pub(super) fn rays_of(device: &ID3D12Device) -> i32 {
    // SAFETY: a plain query with the structure it is for.
    unsafe { asked::<D3D12_FEATURE_DATA_D3D12_OPTIONS5>(device, D3D12_FEATURE_D3D12_OPTIONS5) }.RaytracingTier.0
}

/// The card runs programs that trace rays. (`true` while there is none.)
pub(super) fn traces() -> bool {
    static TRACES: OnceLock<bool> = OnceLock::new();
    get().is_none_or(|c| *TRACES.get_or_init(|| rays_of(&c.device) >= D3D12_RAYTRACING_TIER_1_1.0))
}

/// Whether a device has no memory of its own but the PC's (graphics inside a processor).
pub(super) fn is_inside_the_processor(device: &ID3D12Device) -> bool {
    // SAFETY: a plain query with the structure it is for.
    unsafe { asked::<D3D12_FEATURE_DATA_ARCHITECTURE>(device, D3D12_FEATURE_ARCHITECTURE) }.UMA.as_bool()
}

/// The most of the PC's memory that counts as the card's: such graphics are no faster than a card of 8 GB, and count as one of those at the most.
const SHARED_MOST: u64 = 8 << 30;

/// How many bytes count as a card's memory, for all who ask how much it has: its `own`. Graphics inside a processor often have 128 MiB of their own and
/// draw out of the PC's memory. What Windows lets them have of that (`shared`; nothing: any other card) counts as well, up to half of all the PC has
/// (`pc`) and [`SHARED_MOST`].
fn counted(own: u64, shared: Option<u64>, pc: u64) -> u64 {
    shared.map_or(own, |shared| own.max((own + shared).min(pc / 2).min(SHARED_MOST)))
}

/// Bytes of the PC's memory (0: not known).
fn memory_of_the_pc() -> u64 {
    crate::system::trim::memory().map_or(0, |(all, _)| all)
}

/// `threads` that compile, or fewer where the card's memory is the PC's (`shared`), of which there are `pc` bytes: one for every 3 GiB, two at the least. Half
/// of it may be the card's, the game has its part, and AMD's compiler takes some 600 MB for a program. In play three at the least: with two, both may be at
/// what is made ahead, and a draw that waits finds none (`Pipelines::with`).
fn at_once(threads: usize, shared: bool, pc: u64, in_play: bool) -> usize {
    const EACH: u64 = 3 << 30;
    if shared { threads.min((pc / EACH).max(if in_play { 3 } else { 2 }) as usize) } else { threads }
}

/// The same for the renderer's card.
pub(super) fn beside_what_is_shared(threads: usize, in_play: bool) -> usize {
    at_once(threads, get().is_some_and(|card| card.shared), memory_of_the_pc(), in_play)
}

/// The card's device and the queue for graphics, once [`make`] has made them, and the bytes of memory it has ([`counted`]).
pub(super) struct Card {
    pub(super) device: ID3D12Device,
    pub(super) graphics: ID3D12CommandQueue,
    pub(super) memory: u64,
    /// So many of them it calls its own.
    pub(super) own: u64,
    /// The rest is the PC's: graphics inside a processor, with `FRUKI_MOTOR_SHARED_MEMORY=1`. (Nobody has seen that on such a PC yet. Without it they are
    /// taken for a card with what they call their own.)
    pub(super) shared: bool,
    /// (Kept, so that the samplers keep their places.)
    _samplers: Vec<ID3D12RootSignature>,
    /// The same, met by a pipeline each ([`sampler_places::meet`]): kept for the same reason, and never let go.
    _met: Vec<sampler_places::Met>,
}

static CARD: OnceLock<Card> = OnceLock::new();

pub(super) fn get() -> Option<&'static Card> {
    CARD.get()
}

/// The same of the renderer's card. (None is until there is one.)
pub(super) fn is_inside() -> bool {
    static INSIDE: OnceLock<bool> = OnceLock::new();
    get().is_some_and(|c| *INSIDE.get_or_init(|| is_inside_the_processor(&c.device)))
}

/// Whether so many bytes are less than a card of 12 GB has. (Windows does not say 12 GB to the byte, hence eleven and a half. Nought: nobody knows.)
fn small(memory: u64, inside: bool) -> bool {
    !inside && (1..23u64 << 29).contains(&memory)
}

/// Whether the renderer's card has memory of its own, and less than 12 GB: the game fills such a one while it runs, and what Windows puts away first counts
/// there. (None is until there is one.)
pub(super) fn is_small() -> bool {
    get().is_some_and(|c| small(c.memory, is_inside()))
}

/// What this process has of the card's own memory, and how much it may have: what Windows gives it (beyond that, some of it is put
/// away elsewhere), or less if the player says so ([`super::limit`]).
pub(super) fn memory_used() -> Option<[u64; 2]> {
    memory_of(DXGI_MEMORY_SEGMENT_GROUP_LOCAL).map(|[used, room]| [used, limit::of(room)])
}

/// The same without the player's limit: what Windows alone says.
pub(super) fn given() -> Option<[u64; 2]> {
    memory_of(DXGI_MEMORY_SEGMENT_GROUP_LOCAL)
}

/// The same for whoever keeps some of the card free: of what Windows gives, only what may be filled ([`limit::room`]).
pub(super) fn memory_to_fill() -> Option<[u64; 2]> {
    memory_of(DXGI_MEMORY_SEGMENT_GROUP_LOCAL).map(|[used, room]| [used, limit::room(room)])
}

static IS_SHORT: AtomicBool = AtomicBool::new(false);

/// A frame ended: whether the card's memory is short is looked at anew.
pub(super) fn look() {
    IS_SHORT.store(memory_to_fill().is_some_and(|[used, room]| used + limit::SHORT > room), Relaxed);
}

/// Whether the card's memory is short: what is only kept for the next one who might want it goes back at once then.
pub(super) fn short() -> bool {
    IS_SHORT.load(Relaxed)
}

/// What is kept for so long with nothing in it is not wanted any more.
const KEPT: Duration = Duration::from_secs(5);

/// Whether memory nothing has been in since then goes back to the card. (By the clock and not by frames alone: those are longest when there is not
/// enough memory.)
pub(super) fn is_done_with(since: Instant) -> bool {
    short() || since.elapsed() >= KEPT
}

/// This memory of the card's is to stay there when there is not enough for everybody. Windows puts away what counts least, and what it put away lies
/// in ordinary memory then, which the card reads fifty times slower, long after there is room again. By itself it holds textures that are drawn to
/// above all the rest; what a frame cannot do without comes to them or above them (`above`), and the textures of the files are the first to go.
pub(super) fn stays(device: &ID3D12Device, heap: &ID3D12Heap, above: bool) {
    let how = if above { D3D12_RESIDENCY_PRIORITY_MAXIMUM } else { D3D12_RESIDENCY_PRIORITY_HIGH };
    // SAFETY: a live heap; both lists live for the call. (If it fails the heap counts as others do.)
    let _ = unsafe { device.cast::<ID3D12Device1>().and_then(|d| d.SetResidencyPriority(1, &heap.cast().ok(), &how)) };
}

/// The bytes in the card's memory, how many there is room for, and how many lie beside it: ordinary memory the card reads, slowly. Some are there on
/// purpose, and what was put away for want of room comes on top.
pub(super) fn memory() -> Option<[u64; 3]> {
    let ([used, room], [beside, _]) = (memory_used()?, memory_of(DXGI_MEMORY_SEGMENT_GROUP_NON_LOCAL)?);
    Some([used, room, beside])
}

/// The same in a few words, for the log.
pub(super) fn memory_line([used, room, beside]: [u64; 3]) -> String {
    let strayed = super::strayed::bytes();
    let moved = if strayed < super::strayed::WORTH_A_WORD { String::new() } else { format!(" ({} MiB of the card's moved out by Windows)", strayed >> 20) };
    format!("{} of {} MiB on the card, {} beside it{moved}", used >> 20, room >> 20, beside >> 20)
}

/// What this process has of one kind of memory, and what Windows gives it.
fn memory_of(kind: DXGI_MEMORY_SEGMENT_GROUP) -> Option<[u64; 2]> {
    static ADAPTER: OnceLock<Option<IDXGIAdapter3>> = OnceLock::new();
    let device = &get()?.device;
    // SAFETY: plain creations and questions.
    let adapter = ADAPTER.get_or_init(|| unsafe {
        let factory: IDXGIFactory4 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)).ok()?;
        factory.EnumAdapterByLuid(device.GetAdapterLuid()).ok()
    });
    let mut said = DXGI_QUERY_VIDEO_MEMORY_INFO::default();
    // SAFETY: as above.
    unsafe { adapter.as_ref()?.QueryVideoMemoryInfo(0, kind, &mut said) }.ok()?;
    Some([said.CurrentUsage, said.Budget])
}

/// The cards of this PC, the one Windows (or the player, in its settings) wants for a game first.
fn cards() -> Result<Vec<(IDXGIAdapter1, DXGI_ADAPTER_DESC1)>, String> {
    // SAFETY: plain creations and queries.
    unsafe {
        let factory: IDXGIFactory6 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)).map_err(err("the list of graphics cards"))?;
        let all = (0..).map_while(|i| factory.EnumAdapterByGpuPreference::<IDXGIAdapter1>(i, DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE).ok());
        Ok(all
            .filter_map(|card| card.GetDesc1().ok().map(|said| (card, said)))
            // (Windows lists a program that draws on the processor among them.)
            .filter(|(_, said)| said.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 == 0)
            .collect())
    }
}

/// The card the player chose, by its number among [`listed`]; nought: none.
static CHOSEN: AtomicUsize = AtomicUsize::new(0);
/// The same for another process that is to use the same one.
pub(super) const CHOSEN_BY: &str = "FRUKI_MOTOR_ADAPTER";

pub(super) fn choose(which: Option<usize>) {
    CHOSEN.store(which.unwrap_or(0), Relaxed);
}

/// What another process is told of it.
pub(super) fn chosen() -> Option<String> {
    Some(CHOSEN.load(Relaxed)).filter(|&n| n > 0).map(|n| format!("#{n}"))
}

/// Of cards with these names and this much memory, the places of those a player can choose: each name once, and none that has next to nothing of its
/// own while another has. (From the base's `adapter.rs`, GPL-3.0-or-later.)
fn listed(cards: &[(String, u64)]) -> Vec<usize> {
    const ENOUGH: u64 = 2 << 30;
    let first = |i: usize| cards[..i].iter().all(|(name, _)| *name != cards[i].0);
    let large: Vec<_> = (0..cards.len()).filter(|&i| cards[i].1 >= ENOUGH && first(i)).collect();
    if large.is_empty() { (0..cards.len()).filter(|&i| first(i)).collect() } else { large }
}

fn named(cards: &[(IDXGIAdapter1, DXGI_ADAPTER_DESC1)]) -> Vec<(String, u64)> {
    cards.iter().map(|(_, said)| (name_of(said), said.DedicatedVideoMemory as u64)).collect()
}

fn name_of(said: &DXGI_ADAPTER_DESC1) -> String {
    String::from_utf16_lossy(&said.Description).trim_end_matches('\0').to_owned()
}

pub(super) fn names() -> Vec<String> {
    let all = cards().map(|cards| named(&cards)).unwrap_or_default();
    listed(&all).into_iter().map(|i| all[i].0.clone()).collect()
}

/// The cards in the order they are tried: the chosen one first.
fn in_turn() -> Result<Vec<(IDXGIAdapter1, DXGI_ADAPTER_DESC1)>, String> {
    let mut all = cards()?;
    // (The process that compiles has no settings: it is told.)
    let told = || std::env::var(CHOSEN_BY).ok()?.trim().trim_start_matches('#').parse().ok();
    let which = Some(CHOSEN.load(Relaxed)).filter(|&n| n > 0).or_else(told);
    if let Some(which) = which {
        let place = which.checked_sub(1).and_then(|n| listed(&named(&all)).get(n).copied());
        match place {
            Some(i) => all[..=i].rotate_right(1),
            None => tracing::warn!("PC renderer: there is no card #{which} on this PC: Windows' choice draws"),
        }
    }
    Ok(all)
}

/// The memory of the card that will draw, before it is made (0: nobody says). (Its own alone, for only a device says whether it draws out of the PC's. So
/// graphics inside a processor are a small card to who asks, but not where they say they have none, or where the firmware gave them more than such a card has.)
pub(super) fn memory_of_the_first() -> u64 {
    in_turn().ok().and_then(|all| all.first().map(|(_, said)| said.DedicatedVideoMemory as u64)).unwrap_or(0)
}

/// What is to watch over the device has to be there before it: the debug layer (`FRUKI_MOTOR_D3D12_DEBUG`) and the record of what the card was at when
/// it stopped (`FRUKI_MOTOR_D3D12_DRED`, [`crash`]). Both cost speed.
fn watched() {
    // SAFETY: plain calls, before there is a device.
    unsafe {
        if std::env::var_os("FRUKI_MOTOR_D3D12_DEBUG").is_some() {
            let mut layer: Option<ID3D12Debug> = None;
            match D3D12GetDebugInterface(&mut layer) {
                Ok(()) => layer.iter().for_each(|l| l.EnableDebugLayer()),
                Err(e) => tracing::warn!(error = %e, "PC renderer: there is no debug layer of Direct3D on this PC (FRUKI_MOTOR_D3D12_DEBUG)"),
            }
        }
        if crash::watched() {
            let mut record: Option<ID3D12DeviceRemovedExtendedDataSettings> = None;
            match D3D12GetDebugInterface(&mut record) {
                Ok(()) => record.iter().for_each(|r| {
                    if crash::on() {
                        r.SetAutoBreadcrumbsEnablement(D3D12_DRED_ENABLEMENT_FORCED_ON);
                    }
                    r.SetPageFaultEnablement(D3D12_DRED_ENABLEMENT_FORCED_ON);
                    tracing::info!("PC renderer: Windows writes down what the card does, for a crash of it (FRUKI_MOTOR_D3D12_DRED)");
                }),
                Err(e) => tracing::warn!(error = %e, "PC renderer: there is no record of what the card does (FRUKI_MOTOR_D3D12_DRED)"),
            }
        }
    }
}

/// A message of the debug layer's without its numbers: one says the same of many objects.
fn kind(text: &str) -> String {
    let number = |word: &str| word.starts_with("0x") || word.bytes().all(|c| c.is_ascii_digit());
    text.split(|c: char| !c.is_ascii_alphanumeric()).filter(|word| !number(word)).collect::<Vec<_>>().join(" ")
}

/// What the debug layer says goes into the log: what it says of many objects for the first two of them, and so many different things at the most.
fn hear(device: &ID3D12Device) {
    const TIMES: usize = 2;
    const KINDS: usize = 500;
    unsafe extern "system" fn said(_: D3D12_MESSAGE_CATEGORY, severity: D3D12_MESSAGE_SEVERITY, id: D3D12_MESSAGE_ID, text: PCSTR, _: *mut c_void) {
        static HEARD: Mutex<BTreeMap<(i32, String), usize>> = Mutex::new(BTreeMap::new());
        if severity.0 > D3D12_MESSAGE_SEVERITY_WARNING.0 {
            return;
        }
        // SAFETY: the layer's text, there until this returns.
        let text = unsafe { text.to_string() }.unwrap_or_default();
        let mut heard = HEARD.lock().unwrap_or_else(PoisonError::into_inner);
        let kinds = heard.len();
        let times = heard.entry((id.0, kind(&text))).or_default();
        *times += 1;
        if *times <= TIMES && kinds < KINDS {
            drop(heard);
            // (It also has something to say while a thread goes, which can write no log any more.)
            let _ = std::panic::catch_unwind(|| tracing::warn!("PC renderer: Direct3D's debug layer ({}): {text}", id.0));
        }
    }
    if std::env::var_os("FRUKI_MOTOR_D3D12_DEBUG").is_some()
        && let Ok(messages) = device.cast::<ID3D12InfoQueue1>()
    {
        let mut kept = 0;
        // SAFETY: a function that is always there.
        let heard = unsafe { messages.RegisterMessageCallback(Some(said), D3D12_MESSAGE_CALLBACK_FLAG_NONE, std::ptr::null_mut(), &mut kept) };
        tracing::info!("PC renderer: Direct3D's debug layer watches{}", if heard.is_ok() { "; what it says stands here" } else { "" });
    }
}

/// `D3D12_ERROR_INVALID_REDIST`: the runtime that the program names is not where it says.
const NO_RUNTIME: i32 = 0x887E_0003_u32 as i32;

fn device_of(card: &IDXGIAdapter1) -> Result<ID3D12Device, String> {
    let mut device: Option<ID3D12Device> = None;
    // SAFETY: a plain creation.
    unsafe { D3D12CreateDevice(card, D3D_FEATURE_LEVEL_12_0, &mut device) }.map_err(|e| {
        super::prepare::no_device(e.code());
        let why = err("no Direct3D 12 device")(e.clone());
        // (The program names the runtime it wants: `system::program`.)
        if e.code().0 == NO_RUNTIME { format!("{why} (the folder D3D12 with Microsoft's D3D12Core.dll belongs beside the program)") } else { why }
    })?;
    device.ok_or_else(|| "no Direct3D 12 device".into())
}

pub(super) fn version_of(driver: u64) -> String {
    (0..4).rev().map(|i| (driver >> (16 * i) & 0xffff).to_string()).collect::<Vec<_>>().join(".")
}

/// Makes the device of the first card that can do all it takes. An error says what each card lacks. Call once.
pub(super) fn make() -> Result<(), String> {
    super::vkd3d::ask();
    watched();
    cvv::ask_windows();
    let mut refused = Vec::new();
    for (card, said) in in_turn()? {
        let name = name_of(&said);
        if said.VendorId == driver_profile::NVIDIA {
            driver_profile::ask_for_room(&name, said.DedicatedVideoMemory as u64);
        }
        // (It has to be there before the device.)
        streamline::before_device(&said, &name);
        let device = match device_of(&card) {
            Ok(device) => device,
            Err(why) => {
                refused.push(format!("{name}: {why}"));
                continue;
            }
        };
        // SAFETY: a plain query.
        let driver = unsafe { card.CheckInterfaceSupport(&IDXGIDevice::IID) }.unwrap_or(0) as u64;
        let version = version_of(driver);
        crawl::before(&name, &version, said.VendorId == driver_profile::NVIDIA);
        let can = Can::of(&device, said.VendorId);
        crawl::chosen(can.in_place);
        let lacks = can.lacks();
        if !lacks.is_empty() {
            refused.push(format!("{name} does not have {}", lacks.join(", ")));
            continue;
        }
        if !can.in_place && !crawl::by_copies() {
            tracing::warn!(
                "PC renderer: the processor cannot write {name}'s memory in place (is Resizable BAR on in the computer's firmware?): what it writes goes there \
                 by copies, and small things are read over the bus, which is slower{}",
                cvv::advice(said.VendorId)
            );
        }
        hear(&device);
        // (What the game's heaps are made of is opened from here on, before the game has it.)
        crate::system::pieces::may_stay(Radeon::of(said.VendorId, said.DeviceId).is_some());
        crate::system::pieces::open_with(&device)?;
        // (Before anything else is made with the device.)
        let samplers = sampler_places::take(&device)?;
        let met = if said.VendorId == driver_profile::NVIDIA && crate::panels::on_wine() {
            let began = std::time::Instant::now();
            let met = sampler_places::meet(&device, &samplers).inspect_err(|e| tracing::warn!("PC renderer: the samplers are not met in their order: {e}"));
            let met = met.unwrap_or_default();
            tracing::info!("PC renderer: {} samplers met first, by a pipeline each, in {} ms (NVIDIA under Wine)", met.len(), began.elapsed().as_millis());
            met
        } else {
            Vec::new()
        };
        // SAFETY: plain creations and queries.
        let graphics: ID3D12CommandQueue = unsafe {
            match streamline::device_made(&device) {
                Some(queue) => queue,
                None => device
                    .CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC { Type: D3D12_COMMAND_LIST_TYPE_DIRECT, ..Default::default() })
                    .map_err(err("the queue for graphics"))?,
            }
        };
        tracing::info!("PC renderer: the card: {name}, {} MiB, driver {version}; {can:x?}", said.DedicatedVideoMemory >> 20);
        renewed::drawn_with(said.VendorId, &name, driver, crate::panels::on_wine());
        RDNA3.get_or_init(|| rdna3(said.VendorId, said.DeviceId));
        RDNA4.get_or_init(|| rdna4(said.VendorId, said.DeviceId));
        if let Some(kind) = *INTEL.get_or_init(|| Intel::of(said.VendorId, said.DeviceId)) {
            tracing::info!("PC renderer: one of Intel's cards ({kind:?}, {:#06x}): made for with the care its driver wants", said.DeviceId);
        }
        if *BLACKWELL.get_or_init(|| said.VendorId == driver_profile::NVIDIA && super::mfg::classify_adapter_description(&name) == super::mfg::Arch::Blackwell) {
            tracing::info!("PC renderer: an RTX 50: without the pass for glass that breaks, which stops such cards: {}", super::pipelines::glass_stays_whole());
        }
        if let Some(kind) = *RADEON.get_or_init(|| Radeon::of(said.VendorId, said.DeviceId)) {
            tracing::info!("PC renderer: one of AMD's cards ({kind:?}, {:#06x}): made for with the care its driver wants", said.DeviceId);
        }
        let own = said.DedicatedVideoMemory as u64;
        let inside = is_inside_the_processor(&device);
        let shared = inside && std::env::var("FRUKI_MOTOR_SHARED_MEMORY").is_ok_and(|v| v.trim() == "1");
        let count = |shared: bool| counted(own, shared.then_some(said.SharedSystemMemory as u64), memory_of_the_pc());
        let memory = count(shared);
        if inside {
            tracing::info!(
                "PC renderer: graphics inside the processor: {} MiB count as its memory (FRUKI_MOTOR_SHARED_MEMORY=1: with what it shares with the PC, {})",
                memory >> 20,
                count(true) >> 20
            );
        }
        let _ = CARD.set(Card { device, graphics, memory, own, shared, _samplers: samplers, _met: met });
        return Ok(());
    }
    Err(if refused.is_empty() { "this PC has no graphics card".into() } else { refused.join("; ") })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn intels_cards_are_told_apart() {
        let of = |device| Intel::of(0x8086, device);
        assert_eq!([0x56a0, 0x56a5, 0x7d55].map(of), [Some(Intel::First); 3], "an A770, an A380, a Core Ultra 7 155H");
        assert_eq!([0x7d67, 0xb640].map(of), [Some(Intel::First); 2], "both numbers of a Core Ultra 200S");
        assert_eq!([0xe20b, 0x64a0].map(of), [Some(Intel::Second); 2], "a B580, a Core Ultra 7 258V");
        assert_eq!([0xb080, 0xb0a0].map(of), [Some(Intel::Second); 2], "a Core Ultra 300");
        assert_eq!([0x9a49, 0xd740].map(of), [Some(Intel::Other); 2], "one from before them all, and one nobody has named yet");
        assert!([0x10de, 0x1002, 0].iter().all(|&maker| Intel::of(maker, 0xe20b).is_none()));
    }

    #[test]
    fn the_pcs_memory_counts_for_graphics_inside_a_processor_alone() {
        let of = |own: u64, shared: Option<u64>, pc: u64| counted(own << 20, shared.map(|mib| mib << 20), pc << 20) >> 20;
        for own in [0, 128, 512, 4096, 8 * 1024 - 235, 12 * 1024, 24 * 1024] {
            assert!([0, 8, 16, 64].iter().all(|&gib| of(own, None, gib << 10) == own), "a card with memory of its own has what it says");
        }
        assert_eq!(of(128, Some(7950), 15_900), 7950, "half of a PC with 16 GB");
        assert_eq!(of(512, Some(3600), 7200), 3600);
        assert_eq!(of(128, Some(2000), 15_900), 2128, "what Windows lets it have");
        assert_eq!(of(512, Some(16_000), 32_000), 8192, "a card of 8 GB at the most");
        assert_eq!(of(16 * 1024, Some(24_000), 48_000), 16 * 1024, "never less than its own");
        assert_eq!(of(128, Some(7950), 0), 128, "nobody knows what the PC has");
    }

    #[test]
    fn fewer_threads_compile_where_the_cards_memory_is_the_pcs_alone() {
        let of = |shared, in_play| [0, 8, 16, 24, 32].map(|gib: u64| at_once(14, shared, gib << 30, in_play));
        assert_eq!([of(false, false), of(false, true)], [[14; 5]; 2]);
        assert_eq!(of(true, false), [2, 2, 5, 8, 10]);
        assert_eq!(of(true, true), [3, 3, 5, 8, 10], "one is left for a draw that waits");
        assert_eq!(at_once(2, true, 16 << 30, true), 2, "never more than there were");
        assert_eq!(beside_what_is_shared(8, true), 8, "there is no such card here");
    }

    #[test]
    fn a_card_that_is_not_enough_is_told_all_it_lacks() {
        assert_eq!(Can::default().lacks().len(), 5);
        let enough = Can { model: 0x66, binding: 3, tiles: 2, mesh: 10, rays: 11, barriers: true, in_place: true, barycentrics: true };
        assert_eq!(enough.lacks(), Vec::<&str>::new());
        assert_eq!(Can { mesh: 0, barriers: false, ..enough }.lacks().iter().map(|l| &l[..6]).collect::<Vec<_>>(), ["mesh s", "enhanc"]);
        assert!([0, 10].iter().all(|&rays| Can { rays, ..enough }.lacks().is_empty()), "with ray tracing off");
        assert!(Can { barycentrics: false, ..enough }.lacks().is_empty(), "programs are made without");
        assert!(Can { in_place: false, ..enough }.lacks().is_empty(), "what the processor writes goes by copies there");
    }

    #[test]
    fn a_player_chooses_among_real_cards() {
        let of = |all: &[(&str, u64)]| listed(&all.iter().map(|&(name, gib)| (name.to_owned(), gib << 30)).collect::<Vec<_>>());
        assert_eq!(of(&[("large", 16), ("in the processor", 0), ("small", 8), ("large", 16)]), [0, 2]);
        assert_eq!(of(&[("in the processor", 0)]), [0]);
        assert!(of(&[]).is_empty());
    }

    #[test]
    fn a_card_with_less_than_12_gb_of_its_own_is_small() {
        // (Windows says a little less than what the box does.)
        let of = |inside| [0, 8 * 1024 - 200, 10 * 1024 - 200, 11 * 1024, 12 * 1024 - 400, 16 * 1024 - 300].map(|mib: u64| small(mib << 20, inside));
        assert_eq!(of(false), [false, true, true, true, false, false]);
        assert_eq!(of(true), [false; 6], "graphics inside a processor have the PC's memory");
    }

    #[test]
    fn amds_cards_are_told_apart() {
        let of = |device| Radeon::of(0x1002, device);
        assert_eq!([0x73df, 0x73ff, 0x73ef].map(of), [Some(Radeon::Rdna2); 3]);
        assert_eq!([0x744c, 0x73f0].map(of), [Some(Radeon::Rdna3); 2]);
        assert_eq!([0x7550, 0x7590, 0x15bf].map(of), [Some(Radeon::Later); 3]);
        assert_eq!(Radeon::of(0x10de, 0x73df), None);
        assert!([0x744c, 0x73f0, 0x7440, 0x749f, 0x15bf, 0x1902].iter().all(|d| rdna3(0x1002, *d)));
        assert!(![0x73df, 0x743f, 0x74a0, 0x7550, 0x1903].iter().any(|d| rdna3(0x1002, *d)) && !rdna3(0x10de, 0x744c));
        assert!((0..0x1_0000).all(|d| of(d) != Some(Radeon::Rdna3) || rdna3(0x1002, d)));
        assert!([0x7550, 0x7551, 0x7590].iter().all(|d| rdna4(0x1002, *d)));
        assert!(![0x73df, 0x744c, 0x15bf].iter().any(|d| rdna4(0x1002, *d)) && !rdna4(0x10de, 0x7550));
    }

    #[test]
    fn what_is_said_of_many_objects_is_one_kind() {
        let said = |object, slot| kind(&format!("ID3D12Device::CreateView: Resource (0x{object:016X}:'window {object:#x}') in slot {slot} is no 2D texture"));
        assert_eq!(said(0x255_B8B8_5D10_u64, 7), said(0x9, 341_573));
        assert_ne!(said(9, 7), kind("ID3D12Device::CreateView: Resource (0x9:'window 0x9') in slot 7 is no 3D texture"));
    }

    #[test]
    fn the_card_the_tests_draw_with_is_enough() {
        if crate::render::testgpu::Gpu::get().is_none() {
            return;
        }
        let all = cards().unwrap();
        let enough = all.iter().any(|(card, _)| device_of(card).is_ok_and(|device| Can::of(&device, 0).lacks().is_empty()));
        assert!(enough, "{:?}", all.iter().map(|(card, _)| device_of(card).map(|d| Can::of(&d, 0))).collect::<Vec<_>>());
    }
}
