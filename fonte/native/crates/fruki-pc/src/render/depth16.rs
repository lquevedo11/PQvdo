//! The title's 16-bit depth textures made in 32 bits, on Intel's cards of the Arc B series (`FRUKI_MOTOR_DEPTH16_AS_32`: `0` or `1`).
//!
//! An Arc B580 stopped on reads of the title's arrays of 16-bit shadow maps, and not on the same maps in 32-bit float. So such a texture is made in the
//! 32-bit family, and what names its format follows: its views, what shaders write in its place, the pipelines that draw into it. Every 16-bit depth is
//! a 32-bit float to within a rounding; the memory of these textures doubles.
//!
//! Two things do not follow by a change of name. A pipeline's depth bias counts steps of the depth format ([`bias`]). And no copy goes between such a
//! texture and 16-bit texels: it is refused as any between texels of different sizes (`transfer.rs`).
//!
//! After OreoFR (Mandy), GPL-3.0-or-later.
use super::card::{self, Intel};

/// Whether 16-bit depth is made in 32 bits. (Asked once there is a device.)
pub(super) fn wide() -> bool {
    static SAID: std::sync::Once = std::sync::Once::new();
    let on = card::spares_intel("FRUKI_MOTOR_DEPTH16_AS_32", |kind| kind == Intel::Second);
    if on {
        SAID.call_once(|| tracing::info!("PC renderer: the title's 16-bit depth textures are 32-bit ones (FRUKI_MOTOR_DEPTH16_AS_32=0: as they are)"));
    }
    on
}

/// The typeless format a depth texture is made in, for the usual one.
pub(super) fn made_in(typeless: u32) -> u32 {
    if typeless == 53 && wide() { 39 } else { typeless }
}

/// The format of a view the title asks for in `asked`, of a texture that was 16-bit depth and is 32-bit: the same kind of number.
pub(super) fn viewed_as(asked: u32) -> u32 {
    match asked {
        53 => 39,
        54 | 56 => 41,
        55 => 40,
        57 => 42,
        other => other,
    }
}

/// Whether the title's depth format `format` is another one here.
pub(super) fn changes(format: u32) -> bool {
    format == 55 && wide()
}

/// The depth bias that is the same with 32 bits: a step of 16-bit depth is 2^-16, one of 32-bit float 2^-24 for depths from a half to one (less nearer to
/// nought).
pub(super) fn bias(bias: i32) -> i32 {
    bias.saturating_mul(1 << 8)
}

#[cfg(test)]
mod tests {
    use super::super::card::TEST_INTEL;
    use super::*;

    #[test]
    fn the_b_series_alone_has_it() {
        let on = |kind| {
            TEST_INTEL.set(kind);
            let all = (wide(), made_in(53), made_in(39), changes(55), changes(40));
            TEST_INTEL.set(None);
            all
        };
        assert_eq!(on(Some(Intel::Second)), (true, 39, 39, true, false));
        for kind in [None, Some(Intel::First), Some(Intel::Other)] {
            assert_eq!(on(kind), (false, 53, 39, false, false), "{kind:?}");
        }
        assert_eq!([53, 54, 55, 56, 57, 41, 0].map(viewed_as), [39, 41, 40, 41, 42, 41, 0]);
        assert_eq!([0, 3, -3, i32::MAX].map(bias), [0, 768, -768, i32::MAX]);
    }
}
