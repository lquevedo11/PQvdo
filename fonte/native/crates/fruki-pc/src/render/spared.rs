//! Draws and passes at which players' Radeons stopped or drew something wrong, and what is done about each. Some of it is on by itself, on the cards it is
//! for and with AMD's own driver, which is to say not under Wine ([`by_itself`]). `FRUKI_MOTOR_RADEON_SPARE`, a list of words, says instead what is done,
//! for AMD's cards alone; `0` does none of it. None of us has such a card.
//!
//! * `thin` (by itself on RX 7000): the power lines are drawn as all else is. They are the engine's one pipeline that touches every pixel its triangles
//!   reach (conservative rasterization); far away they get thinner without, or have gaps.
//! * `plants` (by itself on RX 7000): of the plants a car throws up in the fields each draw waits for the one before. The picture stays as it is.
//! * `gathers` (by itself on all): two programs that gather light along rays wait for what was written before them, and what comes behind waits for them.
//! * `lamps` (by itself on all): the pass that notes how far away the glass of car lamps is, before it is drawn, is left out: with it lamps sparkle. The
//!   glass itself is drawn by other programs and stays.
//! * `empty` (by itself on all): the two of `gathers` are left out while a structure the engine names for their rays was never built or has no memory any
//!   more, or it names none at all: they would send them into an empty one. So it is while a world loads. All other programs trace the empty one as ever.
//! * `ends` (by itself on all): constants in which a compute program works out where to read come by a view, which says where they end: behind that the
//!   card reads noughts. An address alone has no end, and some programs look so far behind one that the card stops.
//! * `wait` (`wait=<n>`): the draws of the power lines wait for each other behind every eighth (`n`th) of them, and those of the plants behind each.
//!
//! And to find out where a card stops, not to play with, for they take something out of the picture:
//!
//! * `ropes`: the ropes boats are moored with, and a carpet.
//! * `dithered`: those and twelve more programs that leave out pixels while a thing goes from one level of detail to the next: trees, log piles, much else.
//! * `seats`: the stadium's seats, and poles, bins and other small things their program draws. (One of the thirteen.)
//! * `explosions`: the mesh program of explosions that Fruki's other engine leaves out on these cards.
//!
//! From Hustler-AMD's `created.rs` by notpyrodonkey, after Sauce's and RYUKI's `meshdrain.rs`, larp-amd's BoogieWoogie23, Triv89, Lgrme and
//! xSimple-Jack, and Victory Bogdy; which of it is on by itself, and where, from Xiaohu Native 4.1.2 by larpxiaohu; the lamps from ButterCream and Clancy;
//! the thirteen programs from Bogdy and quiet_orbit (all GPL-3.0-or-later). A wait behind each draw of the power lines cost 7 % of the frames on an
//! RX 7900 XT, behind every eighth less than 1 %.
use std::cell::Cell;
use std::sync::OnceLock;

use windows::Win32::Graphics::Direct3D12::*;

use super::card;
use super::desc::Pipeline;

/// The mesh programs of the power lines, in the picture and in the shadows of lamps.
const LINES: [u64; 2] = [0x38ad_582f_523f_d7cf, 0x32c5_e0e6_2380_b489];
/// The mesh program of the plants a car throws up in the crop fields.
const PLANTS: u64 = 0xb092_3317_5cb8_6373;
const EXPLOSIONS: u64 = 0x06a8_af4c_9121_76a2;
/// Pixel programs, from here on.
const SEATS: u64 = 0xb564_0b10_7548_3a54;
const ROPES: u64 = 0xa565_0efa_ef27_41c6;
/// `PS_AlphaPrepass` for the glass of car lamps.
const LAMPS: u64 = 0x3f1c_61d9_54b4_6f31;
/// Those that leave out pixels by a pattern while levels of detail change. RX 7000 cards stopped in draws of such programs.
const DITHERED: [u64; 13] = [
    0x04c0_3f1f_bca6_e95a,
    0x1b76_a385_9a22_8436,
    0x2631_9e68_357c_ef57,
    0x271a_87c5_4ac6_48a5,
    0x3562_5827_a266_650a,
    0x6590_393e_d93f_f071,
    0x7941_98ca_2f7c_9b67,
    0x8906_9e13_1eab_ee03,
    ROPES,
    SEATS,
    0xb8df_1385_9358_8098,
    0xd5bd_4e47_430e_3b15,
    0xef11_1e39_488b_7561,
];
/// Compute programs.
pub(super) const GATHERS: [u64; 2] = [0x3592_426e_3e91_42d8, 0xb58e_b3ca_6ee4_6427];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Spared {
    /// Behind how many draws of the power lines one waits; 0: none does.
    every: u32,
    thin: bool,
    plants: bool,
    gathers: bool,
    lamps: bool,
    empty: bool,
    ends: bool,
    ropes: bool,
    dithered: bool,
    seats: bool,
    explosions: bool,
}

/// What a Radeon is spared where nobody asks for anything.
fn by_itself(rdna3: bool, wine: bool) -> Spared {
    Spared { thin: rdna3 && !wine, plants: rdna3 && !wine, gathers: !wine, lamps: !wine, empty: !wine, ends: !wine, ..Spared::default() }
}

impl Spared {
    fn of(asked: &str) -> Spared {
        let mut out = Spared::default();
        for word in asked.split(',').map(str::trim) {
            match word {
                "wait" => out.every = 8,
                "thin" => out.thin = true,
                "plants" => out.plants = true,
                "gathers" => out.gathers = true,
                "lamps" => out.lamps = true,
                "empty" => out.empty = true,
                "ends" => out.ends = true,
                "ropes" => out.ropes = true,
                "dithered" => out.dithered = true,
                "seats" => out.seats = true,
                "explosions" => out.explosions = true,
                _ => out.every = word.strip_prefix("wait=").and_then(|n| n.parse().ok()).unwrap_or(out.every),
            }
        }
        out
    }

    /// Whether the draw with this mesh program waits, of which `drawn` went before.
    fn waits(self, mesh: u64, drawn: u32) -> bool {
        mesh == PLANTS && self.plants || self.every != 0 && (mesh == PLANTS || LINES.contains(&mesh) && drawn.is_multiple_of(self.every))
    }

    fn leaves_out(self, mesh: Option<u64>, pixel: Option<u64>) -> bool {
        let without = |p| self.lamps && p == LAMPS || self.ropes && p == ROPES || self.seats && p == SEATS || self.dithered && DITHERED.contains(&p);
        pixel.is_some_and(without) || self.explosions && mesh == Some(EXPLOSIONS)
    }
}

fn spared() -> Spared {
    static ASKED: OnceLock<Spared> = OnceLock::new();
    if card::radeon().is_none() {
        return Spared::default();
    }
    *ASKED.get_or_init(|| {
        let asked = std::env::var("FRUKI_MOTOR_RADEON_SPARE").ok();
        let out = asked.as_deref().map_or_else(|| by_itself(card::is_rdna3(), crate::panels::on_wine()), Spared::of);
        tracing::info!("PC renderer: this Radeon is spared {out:?}{}", if asked.is_some() { ", as FRUKI_MOTOR_RADEON_SPARE says" } else { "" });
        out
    })
}

/// A pipeline as it is to be made.
pub(super) fn seen_to(pipeline: &mut Pipeline) {
    if let (Some(mesh), Some(g)) = (pipeline.mesh, &mut pipeline.graphics)
        && LINES.contains(&mesh)
        && spared().thin
    {
        g.rasterizer.ConservativeRaster = D3D12_CONSERVATIVE_RASTERIZATION_MODE_OFF;
    }
}

/// Whether a pipeline with these programs is not made.
pub(super) fn left_out(mesh: Option<u64>, pixel: Option<u64>) -> bool {
    spared().leaves_out(mesh, pixel)
}

/// Whether the compute program `hash` waits for what was written before it, and what comes behind for it.
pub(super) fn gathers(hash: Option<u64>) -> bool {
    hash.is_some_and(|h| GATHERS.contains(&h)) && spared().gathers
}

/// Whether the compute program `hash` is left out while its rays have nothing to hit.
pub(super) fn waits_for_structures(hash: Option<u64>) -> bool {
    hash.is_some_and(|h| GATHERS.contains(&h)) && spared().empty
}

/// Whether constants a compute program works out its way in come by a view.
pub(super) fn ends() -> bool {
    spared().ends
}

thread_local! {
    /// Draws of the power lines this thread has recorded.
    static DRAWN: Cell<u32> = const { Cell::new(0) };
}

/// Whether [`before_the_draw`] would put a barrier into the list.
pub(super) fn waits(mesh: Option<u64>) -> bool {
    mesh.is_some_and(|m| spared().waits(m, DRAWN.get()))
}

/// Right before a draw with the mesh program `mesh`: what comes behind waits for the shaders of the draws before it, if it is one that has to. No
/// texture changes its layout. (Unordered access on both sides: a write behind a write, which waits whatever a driver makes of reads, and no target's
/// access, whose caches would be written back each time.)
///
/// # Safety
/// An open list.
pub(super) unsafe fn before_the_draw(list: &ID3D12GraphicsCommandList7, mesh: Option<u64>) {
    let Some(mesh) = mesh.filter(|m| *m == PLANTS || LINES.contains(m)) else { return };
    if !spared().waits(mesh, DRAWN.get()) {
        DRAWN.set(DRAWN.get().wrapping_add(1));
        return;
    }
    DRAWN.set(1);
    let shaders = D3D12_BARRIER_SYNC_VERTEX_SHADING | D3D12_BARRIER_SYNC_PIXEL_SHADING;
    let all = D3D12_GLOBAL_BARRIER {
        SyncBefore: shaders,
        SyncAfter: shaders,
        AccessBefore: D3D12_BARRIER_ACCESS_UNORDERED_ACCESS,
        AccessAfter: D3D12_BARRIER_ACCESS_UNORDERED_ACCESS,
    };
    let group = [D3D12_BARRIER_GROUP { Type: D3D12_BARRIER_TYPE_GLOBAL, NumBarriers: 1, Anonymous: D3D12_BARRIER_GROUP_0 { pGlobalBarriers: &all } }];
    // SAFETY: the caller's, and a barrier that is there for the call.
    unsafe { list.Barrier(&group) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_is_asked_for_is_spared() {
        let nothing = Spared::default();
        assert_eq!(["", "0", "1", "waits", "wait=x"].map(Spared::of), [nothing; 5]);
        assert_eq!(Spared::of("wait"), Spared { every: 8, ..nothing });
        assert_eq!(Spared::of("wait=1, thin,seats,explosions"), Spared { every: 1, thin: true, seats: true, explosions: true, ..nothing });
        assert!(!nothing.waits(PLANTS, 0) && !nothing.leaves_out(Some(EXPLOSIONS), Some(SEATS)));
        let of = Spared::of("wait=3,seats");
        assert_eq!([0, 1, 2, 3].map(|drawn| of.waits(LINES[1], drawn)), [true, false, false, true]);
        assert!(of.waits(PLANTS, 1) && !of.waits(SEATS, 0));
        assert!(of.leaves_out(None, Some(SEATS)) && !of.leaves_out(Some(EXPLOSIONS), None));
        let (ropes, dithered) = (Spared::of("ropes"), Spared::of("dithered"));
        assert!(ropes.leaves_out(None, Some(ROPES)) && !ropes.leaves_out(None, Some(SEATS)) && !ropes.leaves_out(None, Some(LAMPS)));
        assert!(DITHERED.iter().all(|p| dithered.leaves_out(None, Some(*p))) && !dithered.leaves_out(Some(ROPES), None));
    }

    #[test]
    fn a_radeon_is_spared_by_itself_only_what_is_for_it() {
        let [rx_7000, other] = [true, false].map(|rdna3| by_itself(rdna3, false));
        assert_eq!((rx_7000, other), (Spared::of("thin,plants,gathers,lamps,empty,ends"), Spared::of("gathers,lamps,empty,ends")));
        assert_eq!([true, false].map(|rdna3| by_itself(rdna3, true)), [Spared::default(); 2], "another driver's troubles");
        // The plants wait each time, the power lines never; nothing but the lamps' pass is missing.
        assert!((0..9).all(|drawn| rx_7000.waits(PLANTS, drawn) && !rx_7000.waits(LINES[0], drawn) && !other.waits(PLANTS, drawn)));
        assert!(other.leaves_out(None, Some(LAMPS)) && !DITHERED.iter().any(|p| rx_7000.leaves_out(Some(EXPLOSIONS), Some(*p))));
    }
}
