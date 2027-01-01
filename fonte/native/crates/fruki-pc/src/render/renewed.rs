//! Programs of ours that were put right after packs with them were made.
//!
//! A pack is made once on the player's PC, which takes minutes, and has our own programs (`shaders/replace`) as they were then. A newer one of these
//! runs in the place of the pack's without a new pack: it binds what the pack's own binds ([`declared`]), so the pack's binding data holds for it.
//! Where the pack's code declares anything else, the pack's runs. A pack made later has them itself.
//!
//! What was put right:
//! * the sorting of tiles for projected decals, translated: with waves of 32 a tile of two objects, one in its upper and one in its lower half,
//!   was taken for one, and whole squares of 8 by 8 pixels lost their stains. Ours; its source is beside it in `shaders/programs`;
//!
//! and these, from `shaders/replace` (all from VODKA 0.9.0 and 0.9.1, GPL-3.0-or-later; `NOTICE.md` names who found what):
//! * the shadows of local lights, five programs: a tile's entry in the atlas and its flags reached half of the tile's pixels by luck; and
//!   (ours, not VODKA's) they count the rays a light asks for through the typed view the title made of that list, where they did so raw;
//!   and two of them, 0e64f14fae060d04 and 96ccb14ef981fd85, read a tile's sums in group memory with nothing that waited for the lanes that
//!   write them (the places are Coroq's); and (this code is ours, not VODKA's) the same two left squares of 8 by 8 pixels out of their filter: the lines
//!   of its list were reserved by one vote of the lanes and shared out by another. One vote does both now, there and in 002e93a6cc2aa355 and
//!   dbdbf36298727135, where a wave has one tile at most and nothing was lost;
//! * their two filters: the sum of nine values, where their mean was meant, does not fit the atlas's byte;
//! * the masks of materials: the surface's specular colour by the game's own curve; and the noise by which half-rough ground takes the light probes in
//!   place of a ray goes by the whole number of the frame, where eight patterns in turn left a grain that stands still (after Bionov, larp-more-better).
//!
//! and from there too, but the change is ours: the shadow rays of distant lights, b0f711280e298008. The lanes shared a tile's list of lights through group
//! memory with nothing that waited for those that write it. Each lane writes the whole list now, by the votes the lanes take anyway, and reads its own.
//!
//! Not the sun's ray traced shadows (3.1.0 had them here): they go through the lists of tiles, whose word another program of the pack writes. Older
//! code than the pack's reads every row as twice its number there, and the sun was missing in every other row of tiles.
//!
//! And one that a single kind of PC runs ([`ROUNDS_ON_RADV`]): the program that works out animation graphs in rounds. On AMD cards under
//! vkd3d-proton RADV can read old values between two rounds, which deforms faces; ours keeps the first 4096 words in group memory. Nobody
//! has seen the fault on another PC, and the pack's stays there. Its source is beside it in `shaders/programs`.
//!
//! And one that puts nothing right but takes a third of the time ([`SUN_ON_NVIDIA`]): the sun's shadow where casters let light through in a colour, from
//! Tequila 0.7.2 (GPL-3.0-or-later). On NVIDIA's cards alone: packs for others bind otherwise. Its source is beside it too.
//! And one the player can turn on (`steady_light`, off by default, at the next start, on NVIDIA's cards under Windows alone; [`ask`]):
//! * the temporal resolve of the indirect light, with the steady and hold rules that keep it from flickering in the dark while the view rests
//!   (`shaders/replace/gi_steady.hlsli`, after Beer; GPL-3.0-or-later). Off, the pack's own program runs.
//!
//! And some that do what the pack's do in fewer steps ([`SHORT`]; from Tequila and Coroq, GPL-3.0-or-later): on NVIDIA's cards under Windows alone, and off
//! until each has been measured and its picture compared. `FRUKI_MOTOR_SHORT_PROGRAMS` turns them on. Their sources are beside them.
//!
//! And the four of the distant shadows of the sun with the leaves cut out of their cards ([`FAR_LEAVES`]), where a pack's take every card as solid: off until
//! it was seen in the game. `FRUKI_MOTOR_FAR_LEAVES=1` turns them on, on any card that traces rays. They read the lists of tiles too, so each stands in for
//! the one code it was compared with, byte for byte, and for nothing else.
//!
//! And the temporal resolve of the indirect light once more, as the pack has it but for how it reads ([`LIGHT_ONCE`]): the points round a point are read
//! once for a group of points, not by each for itself. On NVIDIA's cards under Windows, and off until it was measured. `FRUKI_MOTOR_LIGHT_ROUND_ONCE=1`
//! turns it on.
//!
//! And seven of the shadows of local lights once more ([`LAMPS_DARK`]), in whose tiles full shadow lets nothing by: off until it was seen in motion.
//! `FRUKI_MOTOR_LAMPS_DARK=1` turns them on, all seven or none.
//!
//! They are made with `dxc -T cs_6_6 -E main -HV 2021 -O3 -Qstrip_reflect -Qstrip_debug -DFRUKI_MOTOR_VIEW_HEAP_SIZE=1000000u -I shaders/replace`
//! from `shaders/replace/<hash>.compute.hlsl`, those with `.tabled` with `-DFRUKI_MOTOR_PACK_TABLES` too, as `crates/fruki-pack/build.rs` makes them.
//! The resolve's two have `-DFRUKI_MOTOR_STEADY` as well, the four of the distant shadows `-DFRUKI_MOTOR_FAR_LEAVES`, and `34fb51b8a0312e82.once.tabled.dxil` has
//! `-DFRUKI_MOTOR_LIGHT_ONCE` with the tables. Those with `.dark` have `-DFRUKI_MOTOR_LAMPS_DARK`.
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{OnceLock, atomic::AtomicU64};

use super::desc::Stage;
use super::driver_profile::NVIDIA;
use super::mfg::{Arch, classify_adapter_description};
use super::pack::Pack;

const AMD: u32 = 0x1002;

/// The temporal resolve of the indirect light.
const RESOLVE: u64 = 0x34fb_51b8_a031_2e82;

/// The shadow rays of distant lights.
const LIGHT_LISTS: u64 = 0xb0f7_1128_0e29_8008;

/// Whether the player wants [`RESOLVE`] to be ours with the steady rules, as the settings said at the start.
static STEADY: OnceLock<bool> = OnceLock::new();

/// The player's `steady_light`. The first word counts: the pipelines are made with it.
pub(crate) fn ask(steady: bool) {
    let _ = STEADY.set(steady);
}

/// Compute programs by hash, each in the forms a pack may have it in.
static RENEWED: [(u64, &[&[u8]]); 11] = [
    (0x002e_93a6_cc2a_a355, &[include_bytes!("../../shaders/programs/002e93a6cc2aa355.dxil")]),
    (0x07c9_3bfb_77fe_cebb, &[include_bytes!("../../shaders/programs/07c93bfb77fecebb.dxil")]),
    (0x0e64_f14f_ae06_0d04, &[include_bytes!("../../shaders/programs/0e64f14fae060d04.dxil")]),
    (0x0e90_505e_ff27_4aa4, &[include_bytes!("../../shaders/programs/0e90505eff274aa4.dxil")]),
    (RESOLVE, &[include_bytes!("../../shaders/programs/34fb51b8a0312e82.tabled.dxil"), include_bytes!("../../shaders/programs/34fb51b8a0312e82.dxil")]),
    (0x96cc_b14e_f981_fd85, &[include_bytes!("../../shaders/programs/96ccb14ef981fd85.dxil")]),
    (0xdbdb_f362_9872_7135, &[include_bytes!("../../shaders/programs/dbdbf36298727135.dxil")]),
    (LIGHT_LISTS, &[include_bytes!("../../shaders/programs/b0f711280e298008.dxil")]),
    (0xb1eb_5db3_61c1_0621, &[include_bytes!("../../shaders/programs/b1eb5db361c10621.tabled.dxil"), include_bytes!("../../shaders/programs/b1eb5db361c10621.dxil")]),
    (0xc078_2359_1d4c_66c0, &[include_bytes!("../../shaders/programs/c07823591d4c66c0.tabled.dxil"), include_bytes!("../../shaders/programs/c07823591d4c66c0.dxil")]),
    (0xf0c9_1b4d_2578_f5bf, &[include_bytes!("../../shaders/programs/f0c91b4d2578f5bf.tabled.dxil"), include_bytes!("../../shaders/programs/f0c91b4d2578f5bf.dxil")]),
];

/// For AMD cards under Wine alone. (Of the size of a wave it asks nothing: it goes by the group's own numbers, and has no operation on waves.)
static ROUNDS_ON_RADV: (u64, &[&[u8]]) = (0x0aa7_9340_9479_4dbf, &[include_bytes!("../../shaders/programs/0aa7934094794dbf.dxil")]);

/// For NVIDIA's cards on Windows alone, and not where the driver makes it wrong ([`sun_holds`]).
static SUN_ON_NVIDIA: (u64, &[&[u8]]) = (0xab54_55fc_6abb_804f, &[include_bytes!("../../shaders/programs/ab5455fc6abb804f.dxil")]);

/// Short programs for passes of the title that take a tenth of a millisecond or more on an RTX 3070 (`docs/PC_RENDER.md`). What each register shows
/// was compared with the pack's: that two programs declare the same does not say that they mean the same by it, and one that did not was left out.
static SHORT: [(u64, &[u8]); 7] = [
    (0x4fb4_1636_9fc5_0b6e, include_bytes!("../../shaders/programs/4fb416369fc50b6e.dxil")),
    (0x3b47_1c12_2be7_9b3e, include_bytes!("../../shaders/programs/3b471c122be79b3e.dxil")),
    (0x488b_12f5_81b3_7bfc, include_bytes!("../../shaders/programs/488b12f581b37bfc.dxil")),
    (0x1171_43a2_78e9_a631, include_bytes!("../../shaders/programs/117143a278e9a631.dxil")),
    (0x93cb_d0fb_e56c_13e3, include_bytes!("../../shaders/programs/93cbd0fbe56c13e3.dxil")),
    (0x84ca_b312_955c_0693, include_bytes!("../../shaders/programs/84cab312955c0693.dxil")),
    (0x2f03_a2df_1050_3cef, include_bytes!("../../shaders/programs/2f03a2df10503cef.dxil")),
];

/// Which of [`SHORT`] are wanted: `1` for all of them, or their hashes with commas between. Nothing, or `0`: none.
fn wanted() -> &'static str {
    static WANTED: OnceLock<String> = OnceLock::new();
    WANTED.get_or_init(|| std::env::var("FRUKI_MOTOR_SHORT_PROGRAMS").unwrap_or_default().trim().to_ascii_lowercase())
}

/// The distant shadows of the sun with their leaves cut out (`shaders/replace/sun_uv_alpha.hlsli`): the digest in the container of the pack's code, and ours.
/// After CarpetHead (the base), GPL-3.0-or-later, whose test for the near shadows this is; that the far ones lack it, after Leila.
/// An older pack (of 26 December) binds the same but has another word in its lists of tiles: the digest tells them apart, [`declared`] does not.
static FAR_LEAVES: [(u64, u128, &[u8]); 4] = [
    (0xa1b2_0bc4_7e3c_9597, 0x430e_48d1_5f21_8b97_30be_90f1_2b30_a0b8, include_bytes!("../../shaders/programs/a1b20bc47e3c9597.dxil")),
    (0x1782_9ac7_1aab_4e8d, 0xff6e_4736_9de8_b3e4_5381_53ac_07dc_005a, include_bytes!("../../shaders/programs/17829ac71aab4e8d.dxil")),
    (0xafee_a48b_bb99_13ad, 0x3a76_2722_3ecf_8c79_dddf_bf37_79d7_1999, include_bytes!("../../shaders/programs/afeea48bbb9913ad.dxil")),
    (0xe8c9_6235_8d86_2e3f, 0x0254_455b_cd24_dd37_aadf_82c2_e346_1239, include_bytes!("../../shaders/programs/e8c962358d862e3f.dxil")),
];

/// How often each of [`FAR_LEAVES`] was recorded, but those in whose place the pack's stays. Nothing: they are off, or no rays bring the sun's far shadows.
static FAR_RAN: OnceLock<[Option<AtomicU64>; 4]> = OnceLock::new();

/// Whether [`FAR_LEAVES`] run where nobody says. (`true` once they were seen in motion and measured in woods; with another `Ready::TAG` in `prepare.rs`, or
/// whoever has everything ready has them compiled in play.) Only where [`HOLDS`] even then: RX 7000 cards are lost in the sun's near shadows by rays, whose
/// programs open views by what a ray met (`shaders/replace/one_view.hlsli`), and these open three more like that. Nobody has run them on such a card.
const FAR_LEAVES_USUAL: bool = false;

/// Whether [`FAR_LEAVES`] are wanted, by what `FRUKI_MOTOR_FAR_LEAVES` says, and by `holds` ([`HOLDS`]) where it says nothing.
fn far_leaves_wanted(said: Option<&str>, holds: bool) -> bool {
    match said.map(str::trim) {
        Some("0") => false,
        Some("1") => true,
        _ => FAR_LEAVES_USUAL && holds,
    }
}

/// The same for this run. Behind [`drawn_with`].
fn far_leaves() -> bool {
    static WANTED: OnceLock<bool> = OnceLock::new();
    *WANTED.get_or_init(|| far_leaves_wanted(std::env::var("FRUKI_MOTOR_FAR_LEAVES").ok().as_deref(), HOLDS.load(Relaxed)))
}

/// [`RESOLVE`] without the steady rules, with its views at registers as packs for NVIDIA's cards have it, where a group of 8 by 4 points reads those round it
/// once for all of them (`light_round_once` in `shaders/replace/light_nearby.hlsli`). What it says is the same. (An empty file is one that is still to be
/// made: it is no program, and the pack's runs.)
static LIGHT_ONCE: &[u8] = include_bytes!("../../shaders/programs/34fb51b8a0312e82.once.tabled.dxil");
/// Whether it runs where nobody says. (`true` once it is the faster one, measured alone against 3.2.2.)
const LIGHT_ONCE_USUAL: bool = false;

/// Whether [`LIGHT_ONCE`] is wanted.
fn light_once() -> bool {
    static WANTED: OnceLock<bool> = OnceLock::new();
    *WANTED.get_or_init(|| match std::env::var("FRUKI_MOTOR_LIGHT_ROUND_ONCE").as_deref().map(str::trim) {
        Ok("0") => false,
        Ok("1") => true,
        _ => LIGHT_ONCE_USUAL,
    })
}

/// The programs that gather and filter the shadows of local lights, by whose bytes full shadow is nought (`shaders/replace/lamps_dark.hlsli` says why), each
/// in the forms [`RENEWED`] has it in. One reads what another kept the frame before: all of them run, or none.
static LAMPS_DARK: [(u64, &[&[u8]]); 7] = [
    (0x002e_93a6_cc2a_a355, &[include_bytes!("../../shaders/programs/002e93a6cc2aa355.dark.dxil")]),
    (0x07c9_3bfb_77fe_cebb, &[include_bytes!("../../shaders/programs/07c93bfb77fecebb.dark.dxil")]),
    (0x0e64_f14f_ae06_0d04, &[include_bytes!("../../shaders/programs/0e64f14fae060d04.dark.dxil")]),
    (0x96cc_b14e_f981_fd85, &[include_bytes!("../../shaders/programs/96ccb14ef981fd85.dark.dxil")]),
    (0xb1eb_5db3_61c1_0621, &[include_bytes!("../../shaders/programs/b1eb5db361c10621.dark.tabled.dxil"), include_bytes!("../../shaders/programs/b1eb5db361c10621.dark.dxil")]),
    (0xc078_2359_1d4c_66c0, &[include_bytes!("../../shaders/programs/c07823591d4c66c0.dark.tabled.dxil"), include_bytes!("../../shaders/programs/c07823591d4c66c0.dark.dxil")]),
    (0xdbdb_f362_9872_7135, &[include_bytes!("../../shaders/programs/dbdbf36298727135.dark.dxil")]),
];

/// Whether [`LAMPS_DARK`] run ([`say_lamps_dark`]).
static DARK: AtomicBool = AtomicBool::new(false);

/// The one of [`LAMPS_DARK`] for program `hash`, if the pack's `code` binds the same.
fn dark(hash: u64, stage: Stage, code: &[u8]) -> Option<&'static [u8]> {
    let forms = LAMPS_DARK.iter().find(|d| d.0 == hash && stage == Stage::Compute)?.1;
    let there = declared(code)?;
    forms.iter().copied().find(|new| declared(new).as_ref() == Some(&there) && traces(new) == traces(code))
}

/// Whether `pack` has something in the place of which each of [`LAMPS_DARK`] can run.
fn lamps_dark_fit(pack: &Pack) -> bool {
    LAMPS_DARK.iter().all(|&(hash, _)| pack.program(hash, Stage::Compute).is_ok_and(|there| dark(hash, Stage::Compute, &there.code).is_some()))
}

/// Settles whether [`LAMPS_DARK`] run, and says so. Behind [`drawn_with`], and before the first of them is asked for.
pub(super) fn say_lamps_dark(pack: &Pack) {
    let asked = std::env::var("FRUKI_MOTOR_LAMPS_DARK").unwrap_or_default();
    // (It changes the picture, if only where there should be no light: who wants it asks for it.)
    let what = if asked.trim() != "1" {
        "no (off)"
    } else if one_view() {
        "no; the pack's programs open their views once"
    } else if !lamps_dark_fit(pack) {
        "no; this pack has not all seven programs in a form that ours stand in for"
    } else {
        DARK.store(true, Relaxed);
        "yes, in seven programs"
    };
    tracing::info!("PC renderer: full shadow of a local light lets nothing by: {what}");
}

/// Whether the pack is one of an RX 7000 card with its views opened once (`apps/fruki/src/native/card.rs` asks for it by the same). Its programs that trace
/// rays stay then: ours here are the usual form of them. (Such packs are made with all that was put right here.)
fn one_view() -> bool {
    static WANTED: OnceLock<bool> = OnceLock::new();
    super::card::is_rdna3() && *WANTED.get_or_init(|| std::env::var("FRUKI_MOTOR_RADEON_ONE_VIEW").is_ok_and(|v| v.trim() == "1"))
}

/// The renderer's card is AMD's, and this is Wine.
static RADV: AtomicBool = AtomicBool::new(false);
/// The renderer's card and its driver are such that [`SUN_ON_NVIDIA`] runs.
static SUN: AtomicBool = AtomicBool::new(false);
/// The renderer's card is NVIDIA's and this is Windows: nobody has run the steady rules' program anywhere else.
static HOLDS: AtomicBool = AtomicBool::new(false);

/// Says what the renderer draws with: the maker of its card, its name, its driver's version as Windows counts it, and whether this is Wine. Before the
/// first program is asked for.
pub(super) fn drawn_with(vendor: u32, name: &str, driver: u64, wine: bool) {
    RADV.store(is_radv(vendor, wine), Relaxed);
    HOLDS.store(vendor == NVIDIA && !wine, Relaxed);
    SUN.store(sun_holds(vendor, name, driver, wine), Relaxed);
    if is_radv(vendor, wine) {
        tracing::info!("PC renderer: an AMD card under Wine: the animation graphs' program is our own");
    }
}

fn is_radv(vendor: u32, wine: bool) -> bool {
    vendor == AMD && wine
}

/// NVIDIA's compiler of the drivers 616 to 620 makes this program wrong for Blackwell cards (after Tequila, which leaves it out there; not seen here).
/// Under Wine another compiler makes it, and nobody has looked.
fn sun_holds(vendor: u32, name: &str, driver: u64, wine: bool) -> bool {
    // (32.0.16.2147 is NVIDIA's 621.47.)
    let (build, revision) = (driver >> 16 & 0xffff, driver & 0xffff);
    let wrong = driver == 0 || (61600..62100).contains(&(build % 10 * 10_000 + revision));
    vendor == NVIDIA && !wine && !(wrong && classify_adapter_description(name) == Arch::Blackwell)
}

fn word(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at.checked_add(4)?)?.try_into().ok()?))
}

/// A part of a program's container.
fn part<'a>(code: &'a [u8], name: &[u8; 4]) -> Option<&'a [u8]> {
    let parts = word(code, 28)?.min(64) as usize;
    let part = (0..parts).filter_map(|i| word(code, 32 + 4 * i)).map(|at| at as usize).find(|&at| code.get(at..at + 4) == Some(name))?;
    code.get(part + 8..part + 8 + word(code, part + 4)? as usize)
}

/// Whether a program wants a card that traces rays out of it (`D3D_SHADER_REQUIRES_RAYTRACING_TIER_1_1`). A pack for a card without has none.
fn traces(code: &[u8]) -> bool {
    part(code, b"SFI0").and_then(|wants| word(wants, 0)).is_some_and(|wants| wants & 0x10_0000 != 0)
}

/// Kind, space, first and last register of everything a program declares to bind (the `PSV0` part of its container), in order.
fn declared(code: &[u8]) -> Option<Vec<[u32; 4]>> {
    let data = part(code, b"PSV0")?;
    let list = 4 + word(data, 0)? as usize;
    let count = word(data, list)? as usize;
    if count == 0 {
        return Some(Vec::new());
    }
    let size = word(data, list + 4)? as usize;
    let mut all = (0..count)
        .map(|n| {
            let at = list + 8 + n * size;
            Some([word(data, at)?, word(data, at + 4)?, word(data, at + 8)?, word(data, at + 12)?])
        })
        .collect::<Option<Vec<_>>>()?;
    all.sort_unstable();
    Some(all)
}

/// The hashes `wanted` names. (`0` and `1` name none.)
fn named(wanted: &str) -> impl Iterator<Item = u64> + '_ {
    wanted.split(',').filter_map(|one| u64::from_str_radix(one.trim().trim_start_matches("0x"), 16).ok()).filter(|&hash| hash > 1)
}

/// The short code for program `hash`, of which a pack has `code`, if it is among the `wanted` and binds nothing the pack's does not. (One leaves out a
/// sampler that the pack's declares and never uses.)
fn short(wanted: &str, hash: u64, stage: Stage, code: &[u8]) -> Option<&'static [u8]> {
    let new = SHORT.iter().find(|s| s.0 == hash && stage == Stage::Compute)?.1;
    if wanted != "1" && !named(wanted).any(|n| n == hash) {
        return None;
    }
    let there = declared(code)?;
    declared(new)?.iter().all(|bound| there.contains(bound)).then_some(new)
}

/// Says once which of [`SHORT`] run in the place of `pack`'s, and which do not and why, if any was asked for. Behind [`drawn_with`].
pub(super) fn say_short(pack: &Pack) {
    let wanted = wanted();
    if matches!(wanted, "" | "0") {
        return;
    }
    if !HOLDS.load(Relaxed) {
        tracing::info!("PC renderer: short programs: none; they are for NVIDIA's cards under Windows");
        return;
    }
    let (mut run, mut not) = (Vec::new(), Vec::new());
    let all = SHORT.iter().map(|s| s.0).filter(|_| wanted == "1");
    for hash in all.chain(named(wanted)) {
        match (SHORT.iter().find(|s| s.0 == hash), pack.program(hash, Stage::Compute)) {
            (None, _) => not.push(format!("{hash:016x} (there is none for it)")),
            (_, Err(why)) => not.push(format!("{hash:016x} ({why})")),
            (Some(new), Ok(there)) if *there.code == *new.1 => run.push(format!("{hash:016x}")),
            _ => not.push(format!("{hash:016x} (the pack's stays: it does not bind all that this one reads, or is another form)")),
        }
    }
    let list = |of: &[String]| if of.is_empty() { "none".to_owned() } else { of.join(", ") };
    tracing::info!("PC renderer: short programs in the place of the pack's: {}; refused: {}", list(&run), list(&not));
}

/// The one of [`FAR_LEAVES`] for program `hash`, if the pack's `code` is what it was made from.
fn far(hash: u64, stage: Stage, code: &[u8]) -> Option<&'static [u8]> {
    let &(_, digest, new) = FAR_LEAVES.iter().find(|f| f.0 == hash && stage == Stage::Compute)?;
    (code.get(4..20)? == digest.to_be_bytes()).then_some(new)
}

/// Which of [`FAR_LEAVES`] run in the place of `pack`'s, or would if they were wanted.
fn far_leaves_fit(pack: &Pack) -> [bool; 4] {
    FAR_LEAVES.map(|(hash, _, new)| pack.program(hash, Stage::Compute).is_ok_and(|there| *there.code == *new || far(hash, Stage::Compute, &there.code).is_some()))
}

/// Whether they run, for people. `by_rays`: whether rays bring the sun's far shadows at all, which is what these programs are for.
fn far_leaves_are(by_rays: bool, wanted: bool, fit: [bool; 4]) -> String {
    let (fit, all) = (fit.iter().filter(|fits| **fits).count(), fit.len());
    match (wanted, by_rays) {
        (false, _) => format!("off (ours fit {fit} of {all} programs of this pack)"),
        (true, false) => "no; rays do not bring the sun's far shadows in this run (ray tracing or Distant RT shadows is off)".to_owned(),
        (true, true) => format!("{fit} of {all} programs (the pack's stays where it is another than ours was made from)"),
    }
}

/// A dispatch of the compute program `hash` was recorded.
#[inline]
pub(super) fn recorded(hash: Option<u64>) {
    let Some(ran) = FAR_RAN.get() else { return };
    if let Some(ran) = FAR_LEAVES.iter().zip(ran).find(|(f, _)| hash == Some(f.0)).and_then(|(_, ran)| ran.as_ref()) {
        ran.fetch_add(1, Relaxed);
    }
}

/// How often each of [`FAR_LEAVES`] was recorded since the start, where they run.
pub(super) fn far_leaves_line() -> Option<String> {
    let each = FAR_LEAVES.iter().zip(FAR_RAN.get()?).map(|(f, ran)| match ran {
        Some(ran) => format!("{:016x} {}x", f.0, ran.load(Relaxed)),
        None => format!("{:016x} is the pack's", f.0),
    });
    Some(format!("far trees cast the shadow of their leaves, recorded since the start: {}", each.collect::<Vec<_>>().join(", ")))
}

/// Says once whether [`FAR_LEAVES`] run, and for how many of them `pack` has what ours were made from: a log without the switch tells that too. Behind the
/// engine's changes, for which it was settled what brings the far shadows ([`super::light::far_sun_by_rays`]).
pub(super) fn say_far_leaves(pack: &Pack) {
    let (by_rays, fit) = (super::light::far_sun_by_rays(), far_leaves_fit(pack));
    tracing::info!("PC renderer: far trees cast the shadow of their leaves: {}", far_leaves_are(by_rays, far_leaves(), fit));
    if by_rays && far_leaves() {
        let _ = FAR_RAN.set(fit.map(|ours| ours.then(AtomicU64::default)));
    }
}

/// [`LIGHT_ONCE`], if the pack's `code` of [`RESOLVE`] binds the same.
fn once(stage: Stage, code: &[u8]) -> Option<&'static [u8]> {
    (stage == Stage::Compute && declared(code)? == declared(LIGHT_ONCE)?).then_some(LIGHT_ONCE)
}

/// Whether the steady rules' program runs.
fn steady_runs() -> bool {
    STEADY.get() == Some(&true) && HOLDS.load(Relaxed)
}

/// Whether the clock's line names `program` whatever it takes of the card: [`RESOLVE`] is, where it is ours or somebody compares the two.
pub(super) fn is_compared(program: &str) -> bool {
    static ASKED: OnceLock<bool> = OnceLock::new();
    program == "cs=34fb51b8a0312e82" && *ASKED.get_or_init(|| light_once() || std::env::var_os("FRUKI_MOTOR_LIGHT_ROUND_ONCE").is_some())
}

/// Says once whether [`LIGHT_ONCE`] runs in the place of `pack`'s, and if not, why. Behind [`drawn_with`] and [`ask`]. (What it takes, and how often it runs,
/// is in the clock's lines: [`is_compared`].)
pub(super) fn say_light_once(pack: &Pack) {
    let what = if !light_once() {
        "no (off)"
    } else if declared(LIGHT_ONCE).is_none() {
        "no; its program was not made when this was built"
    } else if !HOLDS.load(Relaxed) {
        "no; that is for NVIDIA's cards under Windows"
    } else if steady_runs() {
        "no; the steady light has a program of its own"
    } else if pack.program(RESOLVE, Stage::Compute).is_ok_and(|there| *there.code == *LIGHT_ONCE) {
        "yes, in 34fb51b8a0312e82"
    } else {
        "no; the pack's 34fb51b8a0312e82 is of another form"
    };
    tracing::info!("PC renderer: the indirect light reads the points round a point once for 32 of them: {what} (its time is that of cs=34fb51b8a0312e82 in the card's time per frame)");
}

/// The newer code for program `hash`, of which a pack has `code`.
pub(super) fn of(hash: u64, stage: Stage, code: &[u8]) -> Option<&'static [u8]> {
    if let Some(new) = short(wanted(), hash, stage, code).filter(|_| HOLDS.load(Relaxed)) {
        return Some(new);
    }
    if let Some(new) = far(hash, stage, code).filter(|_| far_leaves()) {
        return Some(new);
    }
    if hash == RESOLVE && light_once() && HOLDS.load(Relaxed) && !steady_runs() {
        return once(stage, code);
    }
    if let Some(new) = dark(hash, stage, code).filter(|_| DARK.load(Relaxed)) {
        return Some(new);
    }
    with(hash, stage, code, steady_runs())
}

/// [`of`] with the steady rules or without.
fn with(hash: u64, stage: Stage, code: &[u8], steady: bool) -> Option<&'static [u8]> {
    if hash == RESOLVE && !steady || one_view() && traces(code) {
        return None;
    }
    on([RADV.load(Relaxed), SUN.load(Relaxed)], hash, stage, code)
}

/// `apart`: whether [`ROUNDS_ON_RADV`] and [`SUN_ON_NVIDIA`] run.
fn on(apart: [bool; 2], hash: u64, stage: Stage, code: &[u8]) -> Option<&'static [u8]> {
    if stage != Stage::Compute {
        return None;
    }
    let apart = [&ROUNDS_ON_RADV, &SUN_ON_NVIDIA].into_iter().zip(apart).filter_map(|(one, runs)| runs.then_some(one));
    let forms = RENEWED.iter().chain(apart).find(|r| r.0 == hash)?.1;
    let there = declared(code)?;
    forms.iter().copied().find(|new| declared(new).as_ref() == Some(&there) && (traces(code) || !traces(new)))
}

#[cfg(test)]
mod grain;
#[cfg(test)]
mod leaves;
#[cfg(test)]
mod nearby;
#[cfg(test)]
mod rounds;
#[cfg(test)]
mod short;
#[cfg(test)]
mod skin;
#[cfg(test)]
mod steady;
#[cfg(test)]
mod sun;
#[cfg(test)]
mod tiles;

#[cfg(test)]
mod tests {
    use super::super::bindings::tests::{COMPUTE, Data};
    use super::super::pack::tests::pack;
    use super::*;

    // (The version that made what is kept: `DXC` names it, as for the build.)
    const DXC: &str = match option_env!("DXC") { Some(dxc) => dxc, None => r"C:\Program Files (x86)\Windows Kits\10\bin\10.0.26100.0\x64\dxc.exe" };

    #[test]
    fn a_newer_program_takes_the_place_of_one_that_binds_the_same() {
        for (hash, forms) in RENEWED {
            for (n, form) in forms.iter().enumerate() {
                assert!(form.starts_with(b"DXBC") && u32::from_le_bytes(form[24..28].try_into().unwrap()) as usize == form.len(), "{hash:016x}");
                assert!(!declared(form).unwrap().is_empty());
                // Each form for its own kind of pack, whatever else is in the code there.
                assert_eq!(with(hash, Stage::Compute, form, true).unwrap().as_ptr(), forms[n].as_ptr(), "{hash:016x}");
            }
            assert!(of(hash, Stage::Pixel, forms[0]).is_none());
        }
    }

    /// Each stands beside one of the usual ones, form by form, and is another code that binds the same. Nobody asked for them: the usual ones run.
    #[test]
    fn full_shadow_is_nought_in_seven_programs_or_in_none() {
        for (hash, forms) in LAMPS_DARK {
            let usual = RENEWED.iter().find(|r| r.0 == hash).unwrap().1;
            assert_eq!(forms.len(), usual.len(), "{hash:016x}");
            for (new, usual) in forms.iter().zip(usual) {
                assert!(new.starts_with(b"DXBC") && u32::from_le_bytes(new[24..28].try_into().unwrap()) as usize == new.len() && new != usual, "{hash:016x}");
                assert_eq!(dark(hash, Stage::Compute, usual).map(<[u8]>::as_ptr), Some(new.as_ptr()), "{hash:016x}");
                assert_eq!(of(hash, Stage::Compute, usual).map(<[u8]>::as_ptr), Some(usual.as_ptr()), "{hash:016x}");
                assert!(dark(hash, Stage::Pixel, usual).is_none(), "{hash:016x}");
            }
        }
        let mut programs = LAMPS_DARK.map(|(hash, _)| (hash, 3, 0, Data::of(COMPUTE).written(), RENEWED.iter().find(|r| r.0 == hash).unwrap().1[0].to_vec()));
        assert!(lamps_dark_fit(&pack("dark", &programs)));
        assert!(!lamps_dark_fit(&pack("dark-less", &programs[1..])), "one is not there");
        programs[3].4 = programs[4].4.clone();
        assert!(!lamps_dark_fit(&pack("dark-other", &programs)), "one binds otherwise");
    }

    /// The shadows of local lights and of distant ones trace. In a pack for a card without rays that program does not, and stays, though it may bind the same.
    #[test]
    fn a_program_that_traces_takes_no_place_of_one_that_does_not() {
        let tracing: Vec<_> = RENEWED.iter().filter(|(_, forms)| traces(forms[0])).collect();
        assert_eq!(tracing.len(), 6);
        for (hash, forms) in tracing {
            let mut without = forms[0].to_vec();
            let wants = part(&without, b"SFI0").unwrap().as_ptr() as usize - without.as_ptr() as usize;
            without[wants + 2] &= !0x10;
            assert!(!traces(&without) && declared(&without) == declared(forms[0]));
            assert!(of(*hash, Stage::Compute, &without).is_none() && of(*hash, Stage::Compute, forms[0]).is_some(), "{hash:016x}");
        }
    }

    /// Every lane adds to a tile's sums in group memory and reads them: between the steps the whole group waits, in the source and in what is shipped.
    #[test]
    fn a_tiles_sums_wait_for_every_lane() {
        // The code names what it calls in letters of six bits, at no byte in particular.
        let calls = |code: &[u8], name: &[u8]| {
            let letters = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789._";
            let place = |c: &u8| letters.iter().position(|l| l == c).unwrap();
            let name: Vec<bool> = name.iter().map(place).flat_map(|p| (0..6).map(move |n| p >> n & 1 == 1)).collect();
            let bits: Vec<bool> = code.iter().flat_map(|b| (0..8).map(move |n| b >> n & 1 == 1)).collect();
            bits.windows(name.len()).any(|w| w == name)
        };
        for (hash, source) in [
            (0x0e64_f14f_ae06_0d04, include_str!("../../../../../shaders/replace/0e64f14fae060d04.compute.hlsl")),
            (0x96cc_b14e_f981_fd85, include_str!("../../../../../shaders/replace/96ccb14ef981fd85.compute.hlsl")),
        ] {
            assert_eq!(source.lines().filter(|l| l.trim() == "GroupMemoryBarrierWithGroupSync();").count(), 5, "{hash:016x}");
            let code = RENEWED.iter().find(|r| r.0 == hash).unwrap().1[0];
            assert!(calls(code, b"dx.op.barrier"), "{hash:016x}");
        }
        // (One of the five that has no group memory, and no wait.)
        assert!(!calls(RENEWED[0].1[0], b"dx.op.barrier"));
    }

    /// A wave's tiles are numbered by one vote, and what ships has as many votes as its source: one more, wherever the compiler puts it and whatever it
    /// asks, may count fewer lanes. (That no source asks a thing twice is looked at in `fruki-shader`'s `shadow_atlas.rs`.)
    #[test]
    fn a_tiles_place_goes_by_one_vote() {
        if !std::path::Path::new(DXC).exists() {
            return eprintln!("skipped: no dxc at {DXC}");
        }
        // (One of `true` asks who is there: a trace has it wherever it is put.)
        let votes = |text: &str, call: &str| text.matches(call).count() - text.matches(&format!("{call}true)")).count();
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        for name in ["002e93a6cc2aa355", "0e64f14fae060d04", "96ccb14ef981fd85", "dbdbf36298727135"] {
            let source = std::fs::read_to_string(root.join(format!("../../../shaders/replace/{name}.compute.hlsl"))).unwrap();
            let run = std::process::Command::new(DXC).arg("-dumpbin").arg(root.join(format!("shaders/programs/{name}.dxil"))).output().unwrap();
            assert!(run.status.success(), "{name}: {}", String::from_utf8_lossy(&run.stderr));
            let ships = votes(&String::from_utf8_lossy(&run.stdout), "@dx.op.waveActiveBallot(i32 116, i1 ");
            assert_eq!(ships, votes(&source, "WaveActiveBallot("), "{name}: older than its source (make it again), or its compiler made more of a vote");
        }
    }

    #[test]
    fn the_graphs_program_is_ours_on_an_amd_card_under_wine_alone() {
        let (hash, forms) = ROUNDS_ON_RADV;
        for (vendor, wine, ours) in [(AMD, true, true), (AMD, false, false), (0x10de, true, false), (0x10de, false, false), (0x8086, true, false), (0, true, false)] {
            assert_eq!(is_radv(vendor, wine), ours, "{vendor:#x} {wine}");
            let new = on([is_radv(vendor, wine), false], hash, Stage::Compute, forms[0]);
            assert_eq!(new.map(<[u8]>::as_ptr), ours.then_some(forms[0].as_ptr()), "{vendor:#x} {wine}");
            // The others do not ask for the card.
            assert!(RENEWED.iter().all(|(hash, forms)| on([is_radv(vendor, wine), false], *hash, Stage::Compute, forms[0]).is_some()));
        }
        // Nobody has said which card it is (and none of these tests does): the pack's.
        assert!(of(hash, Stage::Compute, forms[0]).is_none());
        // Not where the pack's binds anything else, and not in another stage.
        assert!(on([true; 2], hash, Stage::Compute, RENEWED[0].1[0]).is_none() && on([true; 2], hash, Stage::Pixel, forms[0]).is_none());
    }

    /// What the converter's own binds in a pack for any card: the words, the constants of its table at a register, the tables' lists.
    #[test]
    fn the_graphs_program_binds_what_the_packs_does() {
        assert_eq!(declared(ROUNDS_ON_RADV.1[0]).unwrap(), [[2, 0, 0, 0], [2, 1, 128, 128], [4, 1, 252, 252]]);
    }

    /// On NVIDIA's Blackwell cards the drivers 616 to 620 are said to make it wrong: there, and wherever nobody has seen it, the pack's runs.
    #[test]
    fn the_suns_program_is_ours_on_nvidias_cards_with_a_driver_that_makes_it_right() {
        let of = |n: u64| 32 << 48 | (10 + n / 10_000) << 16 | n % 10_000;
        for (vendor, name, driver, wine, ours) in [
            (NVIDIA, "NVIDIA GeForce RTX 3060 Ti", of(62147), false, true),
            (NVIDIA, "NVIDIA GeForce RTX 3060 Ti", of(61742), false, true),
            (NVIDIA, "NVIDIA GeForce RTX 4070 Ti", of(61742), false, true),
            (NVIDIA, "NVIDIA RTX 5000 Ada Generation", of(61742), false, true),
            (NVIDIA, "NVIDIA GeForce RTX 5070", of(61599), false, true),
            (NVIDIA, "NVIDIA GeForce RTX 5070", of(61600), false, false),
            (NVIDIA, "NVIDIA GeForce RTX 5090 Laptop GPU", of(61742), false, false),
            (NVIDIA, "NVIDIA RTX PRO 6000 Blackwell Workstation Edition", of(62099), false, false),
            (NVIDIA, "NVIDIA GeForce RTX 5070", of(62100), false, true),
            // (A driver that does not say which it is.)
            (NVIDIA, "NVIDIA GeForce RTX 5070", 0, false, false),
            (NVIDIA, "NVIDIA GeForce RTX 3060 Ti", of(62147), true, false),
            (AMD, "AMD Radeon RX 9070 XT", of(62147), false, false),
            (0x8086, "Intel(R) Arc(TM) B580 Graphics", of(62147), false, false),
        ] {
            assert_eq!(sun_holds(vendor, name, driver, wine), ours, "{name} {driver:#x} {wine}");
        }
        let (hash, forms) = SUN_ON_NVIDIA;
        assert_eq!(on([false, true], hash, Stage::Compute, forms[0]).map(<[u8]>::as_ptr), Some(forms[0].as_ptr()));
        assert!(on([true, false], hash, Stage::Compute, forms[0]).is_none());
        // Nobody has said which card it is (and none of these tests does): the pack's.
        assert!(super::of(hash, Stage::Compute, forms[0]).is_none());
    }

    #[test]
    fn the_short_programs_run_where_they_are_asked_for_and_bind_the_same() {
        for (n, (hash, new)) in SHORT.into_iter().enumerate() {
            assert!(new.starts_with(b"DXBC") && u32::from_le_bytes(new[24..28].try_into().unwrap()) as usize == new.len(), "{hash:016x}");
            assert!(!declared(new).unwrap().is_empty() && !traces(new), "{hash:016x}");
            // One program has one of ours.
            assert!(RENEWED.iter().all(|r| r.0 != hash) && SHORT[..n].iter().all(|s| s.0 != hash), "{hash:016x}");
            let run = |wanted: &str| short(wanted, hash, Stage::Compute, new).map(<[u8]>::as_ptr) == Some(new.as_ptr());
            assert!(run("1") && run(&format!("{hash:016x}")) && run(&format!("8bbcbda6008eaa37, 0x{hash:x}")), "{hash:016x}");
            assert!(!run("") && !run("0") && !run("8bbcbda6008eaa37") && !run("no hash"), "{hash:016x}");
            assert!(short("1", hash, Stage::Pixel, new).is_none());
            // Not where the pack's binds one thing elsewhere.
            let mut other = new.to_vec();
            let list = part(new, b"PSV0").unwrap().as_ptr() as usize - new.as_ptr() as usize;
            let list = list + 4 + word(new, list).unwrap() as usize;
            other[list + 8 + 8] ^= 1;
            assert!(short("1", hash, Stage::Compute, &other).is_none() && short("1", hash, Stage::Compute, b"no container").is_none(), "{hash:016x}");
            // Nobody has asked for them, and nobody has said which card it is (none of these tests does): the pack's.
            assert!(of(hash, Stage::Compute, new).is_none(), "{hash:016x}");
        }
        assert_eq!(named("1").count() + named("0").count() + named("").count(), 0);
    }

    #[test]
    fn far_leaves_go_by_their_switch_and_a_log_without_it_says_how_many_fit() {
        let wanted = |holds| [Some("0"), Some(" 1 "), None, Some(""), Some("yes")].map(|said| far_leaves_wanted(said, holds));
        assert_eq!(wanted(true), [false, true, FAR_LEAVES_USUAL, FAR_LEAVES_USUAL, FAR_LEAVES_USUAL]);
        assert_eq!(wanted(false), [false, true, false, false, false], "on a card nobody ran them on they are for who asks for them");
        let mut programs = FAR_LEAVES.map(|(hash, digest, new)| {
            let mut code = new.to_vec();
            code[4..20].copy_from_slice(&digest.to_be_bytes());
            (hash, 3, 0, Data::of(COMPUTE).written(), code)
        });
        assert_eq!(far_leaves_fit(&pack("leaves", &programs)), [true; 4]);
        // One is ours already, one is that of an older pack, and one is not there.
        programs[0].4 = FAR_LEAVES[0].2.to_vec();
        programs[1].4[4] ^= 1;
        let some = far_leaves_fit(&pack("leaves", &programs[..3]));
        assert_eq!(some, [true, false, true, false]);
        assert!(far_leaves_are(true, true, some).starts_with("2 of 4 programs") && far_leaves_are(true, false, some).starts_with("off (ours fit 2 of 4 "));
    }

    #[test]
    fn far_leaves_count_where_rays_bring_the_far_shadows() {
        // However well they fit: with Distant RT shadows off nothing of theirs is recorded.
        assert!(far_leaves_are(false, true, [true; 4]).starts_with("no; "));
        assert!(far_leaves_are(false, false, [true; 4]).starts_with("off "));
        let [first, second, third, _] = FAR_LEAVES.map(|f| f.0);
        recorded(Some(first));
        assert_eq!(far_leaves_line(), None, "they do not run");
        // (No other test sets it, or records one of the four.)
        FAR_RAN.set([true, false, true, true].map(|ours| ours.then(AtomicU64::default))).unwrap();
        for hash in [Some(first), Some(second), None, Some(third), Some(first), Some(1)] {
            recorded(hash);
        }
        let line = far_leaves_line().unwrap();
        assert!(line.ends_with("a1b20bc47e3c9597 2x, 17829ac71aab4e8d is the pack's, afeea48bbb9913ad 1x, e8c962358d862e3f 0x"), "{line}");
    }

    #[test]
    fn far_leaves_stand_in_for_the_one_code_they_were_made_from() {
        for (n, (hash, digest, new)) in FAR_LEAVES.into_iter().enumerate() {
            assert!(new.starts_with(b"DXBC") && u32::from_le_bytes(new[24..28].try_into().unwrap()) as usize == new.len(), "{hash:016x}");
            assert!(traces(new) && !declared(new).unwrap().is_empty(), "{hash:016x}");
            assert!(RENEWED.iter().all(|r| r.0 != hash) && FAR_LEAVES[..n].iter().all(|f| f.0 != hash), "{hash:016x}");
            // (What binds the same is not enough: ours itself, with its own digest, is another code.)
            assert!(far(hash, Stage::Compute, new).is_none() && far(hash, Stage::Compute, b"no container").is_none(), "{hash:016x}");
            let mut there = new.to_vec();
            there[4..20].copy_from_slice(&digest.to_be_bytes());
            assert_eq!(far(hash, Stage::Compute, &there).map(<[u8]>::as_ptr), Some(new.as_ptr()), "{hash:016x}");
            assert!(far(hash, Stage::Pixel, &there).is_none() && far(hash ^ 1, Stage::Compute, &there).is_none(), "{hash:016x}");
            // Nobody has asked for them, and nobody has said which card it is (none of these tests does): the pack's.
            assert!(of(hash, Stage::Compute, &there).is_none(), "{hash:016x}");
        }
    }

    /// A program of `shaders/replace` as the build makes it, with `more` for the compiler.
    fn made(hash: u64, more: &[&str]) -> Vec<u8> {
        let sources = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../shaders/replace");
        let to = std::env::temp_dir().join(format!("fruki-renewed-{}-{hash:016x}.dxil", std::process::id()));
        let run = std::process::Command::new(DXC)
            .args(["-nologo", "-T", "cs_6_6", "-E", "main", "-HV", "2021", "-O3", "-Qstrip_reflect", "-Qstrip_debug", "-DFRUKI_MOTOR_VIEW_HEAP_SIZE=1000000u"])
            .args(more)
            .arg("-I")
            .arg(&sources)
            .arg(sources.join(format!("{hash:016x}.compute.hlsl")))
            .arg("-Fo")
            .arg(&to)
            .output()
            .unwrap();
        assert!(run.status.success(), "{hash:016x}: {}", String::from_utf8_lossy(&run.stderr));
        let code = std::fs::read(&to).unwrap();
        let _ = std::fs::remove_file(to);
        code
    }

    /// What ships of the distant lights' shadow rays is what the source gives, and takes the place of what binds the same.
    #[test]
    fn the_distant_lights_list_is_its_source() {
        if !std::path::Path::new(DXC).exists() {
            return eprintln!("skipped: no dxc at {DXC}");
        }
        let ships = include_bytes!("../../shaders/programs/b0f711280e298008.dxil");
        let made = made(LIGHT_LISTS, &[]);
        assert!(made == ships, "`shaders/programs` has another than the source gives");
        assert_eq!(of(LIGHT_LISTS, Stage::Compute, &made).map(<[u8]>::as_ptr), Some(RENEWED.iter().find(|r| r.0 == LIGHT_LISTS).unwrap().1[0].as_ptr()));
        // The words, the heap's two lists, and a structure for each pair of its rays: what it bound when it had its list in group memory.
        assert_eq!(declared(ships).unwrap(), [[1, 0, 0, 0], [2, 0, 0, 0], [4, 1, 248, 248], [4, 1, 249, 249], [4, 1, 252, 252], [4, 1, 253, 253]]);
    }

    /// The source without the switch is the code of the packs, with it ours, and both bind the same.
    #[test]
    fn far_leaves_are_their_sources() {
        if !std::path::Path::new(DXC).exists() {
            return eprintln!("skipped: no dxc at {DXC}");
        }
        for (hash, digest, new) in FAR_LEAVES {
            let packs = made(hash, &[]);
            assert_eq!(packs[4..20], digest.to_be_bytes(), "{hash:016x}: the packs' code is another now");
            assert_eq!(far(hash, Stage::Compute, &packs).map(<[u8]>::as_ptr), Some(new.as_ptr()), "{hash:016x}");
            assert_eq!(declared(&packs), declared(new), "{hash:016x}");
            assert!(made(hash, &["-DFRUKI_MOTOR_FAR_LEAVES"]) == new, "{hash:016x}: `shaders/programs` has another than the source gives");
        }
    }

    /// It stands in for the one form that NVIDIA's packs have, and is what its source gives. (That it says the same is in `nearby.rs`.)
    #[test]
    fn light_once_stands_in_for_the_packs_resolve() {
        assert!(declared(LIGHT_ONCE).is_some(), "`shaders/programs/34fb51b8a0312e82.once.tabled.dxil` is still to be made (how is at the top of `renewed.rs`)");
        let forms = RENEWED.iter().find(|r| r.0 == RESOLVE).unwrap().1;
        assert_eq!(once(Stage::Compute, forms[0]).map(<[u8]>::as_ptr), Some(LIGHT_ONCE.as_ptr()));
        assert!(once(Stage::Compute, forms[1]).is_none() && once(Stage::Pixel, forms[0]).is_none() && once(Stage::Compute, b"no container").is_none());
        // Nobody has said which card it is (none of these tests does): the pack's.
        assert!(of(RESOLVE, Stage::Compute, forms[0]).is_none());
        if !std::path::Path::new(DXC).exists() {
            return eprintln!("skipped: no dxc at {DXC}");
        }
        let packs = made(RESOLVE, &["-DFRUKI_MOTOR_PACK_TABLES"]);
        assert_eq!(once(Stage::Compute, &packs).map(<[u8]>::as_ptr), Some(LIGHT_ONCE.as_ptr()));
        assert!(made(RESOLVE, &["-DFRUKI_MOTOR_PACK_TABLES", "-DFRUKI_MOTOR_LIGHT_ONCE"]) == LIGHT_ONCE, "`shaders/programs` has another than the source gives");
        // How often a point waits for its group goes by two counts of the wave, and one vote ends the group early. A compiler that made more of one of them, behind a
        // branch, would let the points of a group wait for each other for ever.
        let run = std::process::Command::new(DXC).arg("-dumpbin").arg(concat!(env!("CARGO_MANIFEST_DIR"), "/shaders/programs/34fb51b8a0312e82.once.tabled.dxil")).output().unwrap();
        assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
        let text = String::from_utf8_lossy(&run.stdout);
        // (The numbers are those of `WaveActiveCountBits` and `WaveActiveAllTrue`.)
        assert_eq!([135, 114].map(|of| text.lines().filter(|l| l.contains("call ") && l.contains("@dx.op.wave") && l.contains(&format!("(i32 {of},"))).count()), [2, 1]);
    }

    #[test]
    fn one_that_binds_anything_else_stays() {
        let (hash, forms) = RENEWED[0];
        let mut other = forms[0].to_vec();
        let part = other.windows(4).position(|w| w == b"PSV0").unwrap() + 8;
        let list = part + 4 + u32::from_le_bytes(other[part..part + 4].try_into().unwrap()) as usize;
        other[list + 8 + 8] ^= 1;
        assert!(of(hash, Stage::Compute, &other).is_none());
        assert!(of(hash, Stage::Compute, b"no container").is_none());
        assert!(of(hash ^ 1, Stage::Compute, forms[0]).is_none());
        for n in 0..forms[0].len().min(4096) {
            let _ = declared(&forms[0][..n]);
        }
    }

    #[test]
    fn steady_light_off_leaves_the_packs_resolve_and_on_takes_ours() {
        let forms = RENEWED.iter().find(|r| r.0 == RESOLVE).unwrap().1;
        for form in forms {
            assert!(with(RESOLVE, Stage::Compute, form, false).is_none());
            assert_eq!(with(RESOLVE, Stage::Compute, form, true).unwrap().as_ptr(), form.as_ptr());
        }
        // Nobody has asked for them, and nobody has said which card it is (none of these tests does): the pack's.
        assert!(of(RESOLVE, Stage::Compute, forms[0]).is_none());
        // The two forms bind differently: each pack gets the one made for it.
        assert_ne!(declared(forms[0]), declared(forms[1]));
        // Root constants b128 to b131 and textures in space 2 (the form for NVIDIA's cards), and the lists alone.
        let has = |form: &[u8], kind: u32, space: u32, register: u32| declared(form).unwrap().iter().any(|r| r[..3] == [kind, space, register]);
        assert!(has(forms[0], 2, 1, 131) && has(forms[0], 3, 2, 19) && has(forms[0], 6, 2, 7) && !has(forms[0], 4, 1, 253));
        assert!(has(forms[1], 4, 1, 253) && !has(forms[1], 2, 1, 128));
        // The others do not ask.
        let (hash, others) = RENEWED[0];
        assert!(with(hash, Stage::Compute, others[0], false).is_some());
    }

    /// The pack of this PC has every one of them in a form there is a newer one for.
    #[test]
    #[ignore = "needs the pack of the game's programs"]
    fn every_one_has_its_place_in_the_real_pack() {
        let pack = super::super::pack::Pack::open(&super::super::pack::tests::real()).unwrap();
        for (hash, forms) in RENEWED {
            let program = pack.program(hash, Stage::Compute).unwrap();
            // (The steady rules are in no pack: there only what it binds is the same.)
            let same = |f: &[u8]| if hash == RESOLVE { declared(f) == declared(&program.code) } else { *f == program.code[..] };
            assert!(forms.iter().any(|f| same(f)), "{hash:016x}");
        }
        for (hash, new) in SHORT {
            assert_eq!(short("1", hash, Stage::Compute, &pack.program(hash, Stage::Compute).unwrap().code), Some(new), "{hash:016x}");
        }
        // (On or off: on, the pack gives ours already.)
        assert_eq!(far_leaves_fit(&pack), [true; 4]);
    }
}
