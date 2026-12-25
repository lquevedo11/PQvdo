//! Beddie: half-size host copies of the title's 4K interface targets, on a
//! small card whose output is no larger than 1080p.
//!
//! The title draws its interface into 3840x2160 targets whatever the output,
//! and the present samples them by normalised coordinates
//! (`crate::planes`). On a 1080p output every second row and column is
//! thrown away. Here those copies are made at 1920x1080, and what the title
//! sets for the 4K target (viewports, scissors, clear rectangles) is halved
//! on its way to the host list. Two colour targets and one depth target come
//! down from about 133 MB to 33 MB.
//!
//! Enabled with LARP_UI_HALF=1 where the card shares the alias pool to save memory
//! (`crate::cardmem::share_pool`, a budget under 10 GB) and the launch asked
//! for an output of 1080p or less. `LARP_UI_HALF=0` keeps them at 4K.
//!
//! After `ui_half.rs` of MorizBrasco/amer (LarpCity, GPL-3.0-or-later),
//! which halves at each direct draw. Here the list's state is halved, so
//! indirect draws follow too.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;

use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct3D12::{D3D12_VIEWPORT, ID3D12Resource};
use windows::core::GUID;

const FULL: (u64, u32) = (3840, 2160);
pub(crate) const HALF: (u64, u32) = (1920, 1080);
/// RGBA8 UNORM, a render target with unordered access.
const COLOUR: (u32, u32) = (28, 5);
/// R32G8X24 typeless, a depth target only.
const DEPTH: (u32, u32) = (19, 2);

/// The launch's output fits in 1080p.
static SMALL_OUTPUT: AtomicBool = AtomicBool::new(false);
static ANY: AtomicBool = AtomicBool::new(false);
// A resource can reuse another texture's address. Keep the tag on the object.
const HALF_TAG: GUID = GUID::from_u128(0xd0372f39_827c_433a_b091_54ce95e1cd39);

/// The output this run was launched with. Not called where the title keeps
/// its own saved size: the targets then stay as they are.
pub fn set_output(width: u32, height: u32) {
    SMALL_OUTPUT.store(small(width, height), Ordering::Release);
}

fn small(width: u32, height: u32) -> bool {
    width != 0 && height != 0 && u64::from(width) <= HALF.0 && height <= HALF.1
}

fn on() -> bool {
    static ASKED: OnceLock<bool> = OnceLock::new();
    SMALL_OUTPUT.load(Ordering::Acquire)
        && *ASKED.get_or_init(|| {
            std::env::var("LARP_UI_HALF").is_ok_and(|v| v.trim() == "1")
        })
        && crate::cardmem::share_pool()
}

/// An interface target by its description, one at no address of its own.
fn is_interface(size: (u64, u32), format: u32, flags: u32, mips: u16, at: usize) -> bool {
    at == 0 && size == FULL && mips == 1 && ((format, flags & 7) == COLOUR || (format, flags & 7) == DEPTH)
}

/// Whether the host copy of a title texture is made half size.
pub(crate) fn wanted(size: (u64, u32), format: u32, flags: u32, mips: u16, at: usize) -> bool {
    is_interface(size, format, flags, mips, at) && on()
}

pub(crate) fn halved(texture: &ID3D12Resource) {
    let tag = 1u8;
    // SAFETY: D3D copies the byte during the call.
    if unsafe { texture.SetPrivateData(&HALF_TAG, 1, Some((&raw const tag).cast())) }.is_err() {
        tracing::warn!("Falha ao marcar a textura da interface");
        return;
    }
    if !ANY.swap(true, Ordering::AcqRel) {
        tracing::info!("interface targets: made 1920x1080 for a small card and a 1080p output (LARP_UI_HALF)");
    }
}

pub(crate) fn is_halved(texture: &ID3D12Resource) -> bool {
    if !ANY.load(Ordering::Acquire) {
        return false;
    }
    let mut tag = 0u8;
    let mut bytes = 1;
    // SAFETY: the size describes the writable byte supplied.
    unsafe { texture.GetPrivateData(&HALF_TAG, &mut bytes, Some((&raw mut tag).cast())) }.is_ok() && tag == 1
}

/// Whether the title's viewports were set for the 4K target.
pub(crate) fn exceeds(viewports: &[D3D12_VIEWPORT]) -> bool {
    viewports.iter().any(|v| v.TopLeftX + v.Width > HALF.0 as f32 || v.TopLeftY + v.Height > HALF.1 as f32)
}

pub(crate) fn viewport(v: &D3D12_VIEWPORT) -> D3D12_VIEWPORT {
    D3D12_VIEWPORT {
        TopLeftX: v.TopLeftX * 0.5,
        TopLeftY: v.TopLeftY * 0.5,
        Width: v.Width * 0.5,
        Height: v.Height * 0.5,
        ..*v
    }
}

/// Rounded out: every pixel the rectangle touched is still touched.
pub(crate) fn rectangle(r: &RECT) -> RECT {
    let up = |v: i32| v.div_euclid(2) + v.rem_euclid(2);
    RECT { left: r.left.div_euclid(2), top: r.top.div_euclid(2), right: up(r.right), bottom: up(r.bottom) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_interface_targets_are_halved() {
        assert!(is_interface(FULL, 28, 5, 1, 0));
        assert!(is_interface(FULL, 19, 2, 1, 0));
        // At an address (the alias pool), other sizes, formats, uses, mips.
        assert!(!is_interface(FULL, 28, 5, 1, 0x15_1800_0000));
        assert!(!is_interface((1920, 1080), 28, 5, 1, 0));
        assert!(!is_interface(FULL, 29, 1, 1, 0));
        assert!(!is_interface(FULL, 28, 1, 1, 0));
        assert!(!is_interface(FULL, 19, 6, 1, 0));
        assert!(!is_interface(FULL, 28, 5, 2, 0));
    }

    #[test]
    fn only_outputs_up_to_1080p_count() {
        assert!(small(1920, 1080));
        assert!(small(1280, 720));
        assert!(!small(1920, 1200));
        assert!(!small(2560, 1080));
        assert!(!small(0, 0));
    }

    #[test]
    fn the_4k_state_lands_on_the_half_copy() {
        let full = D3D12_VIEWPORT { Width: 3840.0, Height: 2160.0, MaxDepth: 1.0, ..Default::default() };
        assert!(exceeds(&[full]));
        let half = viewport(&full);
        assert_eq!((half.Width, half.Height, half.MaxDepth), (1920.0, 1080.0, 1.0));
        assert!(!exceeds(&[half]));
        let r = rectangle(&RECT { left: 101, top: 7, right: 3001, bottom: 2160 });
        assert_eq!((r.left, r.top, r.right, r.bottom), (50, 3, 1501, 1080));
        // The whole range some titles use for "no scissor" must not overflow.
        assert_eq!(rectangle(&RECT { left: 0, top: 0, right: i32::MAX, bottom: i32::MAX }).right, 1 << 30);
    }
}
