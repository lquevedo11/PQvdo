//! "Ray tracing detail: light" (`ray_detail`): shorter rays and
//! fewer reflections on rough surfaces, between the console's Medium and Low.
//! The global illumination itself, its bounces and its update rate stay.
//!
//! The tables and values are "Tier A" of MorizBrasco/amer 5.2.7 (LarpCity,
//! GPL-3.0-or-later), measured there on an RTX 4050 Laptop with 6 GB. Left
//! out: its changes to culling and tree distances, which `draw_scale` already
//! covers, and to the ray tracing distances held in objects made at run time.
//! By way of faernn/beddie-port 2.0 (GPL-3.0).

/// One run of 32-bit words: where it is, what the title ships, what goes in.
struct Words {
    rva: usize,
    shipped: &'static [u32],
    light: &'static [u32],
}

const fn f(v: f32) -> u32 {
    v.to_bits()
}

const TABLES: [Words; 5] = [
    // Medium global illumination: steps of a ray.
    Words { rva: 0x6B4_D8A0, shipped: &[24], light: &[16] },
    // Its roughness range for secondary rays: the console's Low.
    Words {
        rva: 0x6B4_D8B0,
        shipped: &[f(0.3), f(0.4), f(0.3), f(0.3)],
        light: &[f(0.2), f(0.3), f(0.2), f(0.2)],
    },
    // Reflections: the roughness past which no ray is sent.
    Words {
        rva: 0x6B4_D8E0,
        shipped: &[
            f(0.75), f(1.0), f(0.75), f(0.75), f(0.75), f(1.0), f(0.75), f(0.75), f(0.75), f(1.0), f(0.75), f(0.75),
        ],
        light: &[f(0.5), f(1.0), f(0.5), f(0.5), f(0.5), f(1.0), f(0.5), f(0.5), f(0.5), f(1.0), f(0.5), f(0.5)],
    },
    // The longest ray, in metres.
    Words { rva: 0x6B4_D93C, shipped: &[f(50.0); 3], light: &[f(35.0); 3] },
    // Where probes and reflections fade out, in metres.
    Words {
        rva: 0x6B4_E010,
        shipped: &[f(75.0), f(150.0), f(75.0), f(75.0)],
        light: &[f(55.0), f(110.0), f(55.0), f(55.0)],
    },
];

fn bytes(words: &[u32]) -> Vec<u8> {
    words.iter().flat_map(|w| w.to_le_bytes()).collect()
}

/// Puts the light values in the image at `base`, all of them or none. Call
/// before the title runs.
pub fn install(blake3_hex: &str, base: usize) {
    use larp_game::settings::ScreenEffect;
    if larp_hle::settings::screen_effect_kept(ScreenEffect::RayDetail) {
        return;
    }
    if blake3_hex != crate::run::gi_ultra::BUILD {
        tracing::warn!("ray tracing detail: no values for this build; ray_detail does nothing");
        return;
    }
    for t in &TABLES {
        let shipped = bytes(t.shipped);
        // SAFETY: the tables are for this exact image (its hash), mapped at `base`; a read of its data.
        if unsafe { std::slice::from_raw_parts((base + t.rva) as *const u8, shipped.len()) } != shipped {
            tracing::warn!("ray tracing detail: the table at title+{:#x} is not the one known; left as it is", t.rva);
            return;
        }
    }
    for (n, t) in TABLES.iter().enumerate() {
        // SAFETY: as above, compared, and no title code runs yet.
        if let Err(e) = unsafe { larp_loader::patch(base + t.rva, &bytes(t.shipped), &bytes(t.light)) } {
            for t in &TABLES[..n] {
                // SAFETY: as above, putting back what was just written.
                let _ = unsafe { larp_loader::patch(base + t.rva, &bytes(t.light), &bytes(t.shipped)) };
            }
            tracing::warn!("ray tracing detail: title+{:#x} could not be written: {e}; left as it is", t.rva);
            return;
        }
    }
    tracing::info!("ray tracing detail: light (ray_detail)");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_table_keeps_its_size_and_none_overlap() {
        for t in &TABLES {
            assert_eq!(t.shipped.len(), t.light.len(), "{:#x}", t.rva);
            assert_ne!(t.shipped, t.light, "{:#x}", t.rva);
        }
        for pair in TABLES.windows(2) {
            assert!(pair[0].rva + pair[0].shipped.len() * 4 <= pair[1].rva);
        }
    }

    /// `gi_ultra` checks Medium's three ranges (0x80 in its row) before the
    /// title is mapped, and the light reflections change them after.
    #[test]
    fn the_reflection_table_is_the_medium_row_gi_ultra_reads() {
        assert_eq!(TABLES[2].rva, crate::run::gi_ultra::TABLE as usize + 0x100 + 0x80);
    }
}
