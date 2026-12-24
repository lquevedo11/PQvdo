//! One program of the game as it stands in `render.pack`: its code for the PC, and what is bound for it. Made by the translator, or, where
//! `shaders/replace` has a program written by hand, from that one. `tools/pack` makes the file of them.
use larp_shader::emit::sites::{RTAS_VIEWS, SLOT_RT_COUNTS, SLOT_RTAS, USER_RTAS};
use larp_shader::emit::{self, HostShader, Strips};
use larp_shader::{Container, HwStage, RootType};

use crate::{shader_cache, shader_replace};

/// What stands in the pack for one program.
pub struct Piece {
    pub stage: HwStage,
    pub code: Vec<u8>,
    /// The binding data before the code.
    pub face: Vec<u8>,
    /// Written by hand.
    pub ours: bool,
}

/// The sun shadow's tile programs: the depth pass and the classifier. With promoted bindings NVIDIA's RTX 40 cards take whole tiles of
/// 16 x 16 lit pixels for shadowed ones (VODKA 0.7.3; its guard is `pipeline::host`'s, which nothing made from a pack comes through).
pub const SUN_TILES: [u64; 2] = [0x2f03_a2df_1050_3cef, 0x9991_e29f_eaa2_6e3e];

/// The filters of the traced local shadows' atlas. They trace no rays, but what is written by hand for the programs that do fills the atlas
/// with bytes of another layout than the console's (`by_hash/code.rs`, issue #2806), and a translation of these would read them wrongly.
pub const ATLAS_FILTERS: [u64; 2] = [0xb1eb_5db3_61c1_0621, 0xc078_2359_1d4c_66c0];

fn one_of(hash: &str, all: &[u64]) -> bool {
    u64::from_str_radix(hash, 16).is_ok_and(|h| all.contains(&h))
}

/// Whether a program is translated with nothing promoted.
fn lean(hash: &str, nvidia: bool) -> bool {
    nvidia && one_of(hash, &SUN_TILES)
}

fn plain<R>(f: impl FnOnce() -> R) -> R {
    emit::with_postfx_strips(Strips::default(), || emit::with_direct_tables(false, f))
}

/// The program of `container`, called `hash` (16 digits). `quad`: the form of a pixel program that takes the quad mask.
pub fn usual(container: &[u8], hash: &str, quad: bool) -> Result<Piece, String> {
    let translated = || if quad { emit::translate_quad_masked(container) } else { emit::translate(container) };
    let made = plain(|| if lean(hash, emit::host_nvidia()) { emit::with_promote_cbvs_disabled(translated) } else { translated() });
    // (What is written by hand takes everything out of the tables: the interface to give it is that of a translation which does so too.)
    let written = !quad && ["vertex", "pixel", "compute", "mesh"].iter().any(|stage| shader_replace::has(hash, stage));
    let (mut host, untranslated) = match made {
        Ok(host) => (host, None),
        Err(e) if quad => return Err(e.to_string()),
        Err(e) => {
            let c = Container::parse(container).map_err(|e| e.to_string())?;
            let by_hand = c
                .part(larp_shader::FourCC::DXIL)
                .and_then(|part| larp_shader::native_programs(part.data).ok())
                .and_then(|all| all.into_iter().find_map(|n| shader_replace::without_translation(hash, shader_replace::stage_name(n.stage)?, &n)));
            (by_hand.ok_or_else(|| e.to_string())?, Some(e.to_string()))
        }
    };
    // Only those that trace rays, those that share an atlas with them, and those there is no translation of. The others of that folder do what
    // the translation does, for speed, and count on the host they were written for: some draw a rectangle without the geometry stage ours has for it, and nothing is seen of them here.
    let mut by_hand = match written && untranslated.is_none() {
        true => plain(|| emit::with_promote_cbvs_disabled(|| emit::translate(container))).map_err(|e| e.to_string())?,
        false => host.clone(),
    };
    let mut ours = !quad && shader_replace::stage_name(host.stage).is_some_and(|stage| shader_replace::apply(hash, stage, &mut by_hand).is_some());
    ours = ours && (untranslated.is_some() || one_of(hash, &ATLAS_FILTERS) || (SLOT_RTAS..SLOT_RTAS + RTAS_VIEWS).any(|t| by_hand.root_srvs.contains(&t)));
    if ours {
        host = by_hand;
    }
    if let Some(why) = untranslated.filter(|_| !ours) {
        return Err(why);
    }
    finished(container, quad, host, ours)
}

/// The key of the joined form of mesh program `mesh` for pixel program `pixel`, and that form; none: its usual one serves.
pub fn joined_mesh(mesh: &[u8], usual: &[u8], pixel: &[u8]) -> Result<Option<(u64, Piece)>, String> {
    let Some(host) = plain(|| emit::link_mesh(mesh, usual, pixel, false)).map_err(|e| e.to_string())? else { return Ok(None) };
    let key = emit::link_key(mesh, pixel).map_err(|e| e.to_string())?;
    Ok(Some((key, finished(mesh, false, host, false)?)))
}

/// The other half of such a pair.
pub fn joined_pixel(pixel: &[u8], quad: bool) -> Result<Piece, String> {
    let host = plain(|| emit::link_pixel(pixel, quad, false)).map_err(|e| e.to_string())?;
    finished(pixel, quad, host, false)
}

fn finished(container: &[u8], quad: bool, mut host: HostShader, ours: bool) -> Result<Piece, String> {
    if ours {
        // (The rest is the translation's, which the program written by hand does without.)
        let (read, written) = (shader_replace::bound(&host.dxil, 't')?, shader_replace::bound(&host.dxil, 'u')?);
        host.root_srvs.retain(|&t| read.contains(&u32::from(t)));
        host.root_uavs.retain(|&u| written.contains(&u32::from(u)));
    }
    if host.root_uavs.contains(&SLOT_RT_COUNTS) {
        return Err("it counts its rays, for which there is no buffer".to_owned());
    }
    // Structures for rays stand among the raw buffers here: register, table, entry, and whether the triangles' places are looked up.
    for k in 0..RTAS_VIEWS {
        let named = host.user_data.iter().find(|u| u.root == RootType::Other(USER_RTAS + u32::from(k))).copied();
        let register = SLOT_RTAS + k;
        if host.root_srvs.contains(&register) {
            let u = named.ok_or("a structure for rays nobody names")?;
            if u.dword % 8 != 0 {
                return Err(format!("a structure for rays at dword {} of a table", u.dword));
            }
            host.promoted_srvs.push((register, u.slot, u.dword / 8, u32::from(host.root_uavs.contains(&register))));
        }
        host.user_data.retain(|u| u.root != RootType::Other(USER_RTAS + u32::from(k)));
    }
    Ok(Piece { stage: host.stage, face: shader_cache::face(container, quad, &host), code: host.dxil, ours })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_sun_tiles_are_lean_and_only_on_nvidia() {
        for hash in ["2f03a2df10503cef", "9991e29feaa26e3e"] {
            assert!(lean(hash, true) && !lean(hash, false), "{hash}");
        }
        assert!(!lean("191ecaed66eea3b1", true) && !lean("", true));
    }
}
