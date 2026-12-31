//! The far corners of the area in which the title draws nearby things at full detail, worked out again in double
//! precision. Each of the cull view build's calls of the title's corner function calls [`corner`], which lets the title
//! work out both points and then puts its own far one over the title's. `FRUKI_MOTOR_CULL_AREA=0` leaves the title its own.
//!
//! The title finds each far corner by multiplying the view slot's camera, projection and viewport (row-vector 4x4
//! matrices of f32) and inverting the product in f32, with reciprocal estimates. The far plane is some 10,000 units out
//! and the near plane at 0.05, so the product is ill-conditioned: at depth 1 a point's `w` is about 1e-4 before the
//! divide, and its rounding moves each far corner by a median of 200 units (up to 850) from one frame to the next with
//! the camera still. The title's test of which nearby objects take their most detailed level reads that area, so objects
//! at its edge, flowers beside the player, drop out for single frames. Here the far point is worked out from the same
//! three matrices in f64.
//!
//! Ported from PengVIn (`crates/pengvin-game/src/cull_area.rs`, unstable `ca1766e`, GPL-3.0-or-later), which found it,
//! as 808squigg brought it to Fidelity (`9785735`, GPL-3.0-or-later).
//! From Fruki Classic (`crates/fruki-game/src/cull_area.rs` and `apps/fruki/src/hooks/cull_area.rs`) on 2026-12-28.
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use crate::engine::title_code::{self, Site};

/// The title's `view_corner(slot, x, y, near, far)`.
type Corner = unsafe extern "system" fn(*const u8, f32, f32, *mut [f32; 4], *mut [f32; 4]);

/// `sub rsp, 88h`; eight registers put away; and the reads of the three matrices begin.
const CORNER: Site = Site {
    at: 0x55C_A220,
    bytes: &[
        0x48, 0x81, 0xEC, 0x88, 0x00, 0x00, 0x00, 0xC5, 0x78, 0x29, 0x6C, 0x24, 0x70, 0xC5, 0x78, 0x29, 0x64, 0x24, 0x60, 0xC5,
        0x78, 0x29, 0x5C, 0x24, 0x50, 0xC5, 0x78, 0x29, 0x54, 0x24, 0x40, 0xC5, 0x78, 0x29, 0x4C, 0x24, 0x30, 0xC5, 0x78, 0x29,
        0x44, 0x24, 0x20, 0xC5, 0xF8, 0x29, 0x7C, 0x24, 0x10, 0xC5, 0xF8, 0x29, 0x34, 0x24, 0xC5, 0xF8, 0x28, 0xA9, 0x90, 0x00,
        0x00, 0x00, 0xC4, 0xE2, 0x79, 0x18, 0x41, 0x44, 0xC5, 0x78, 0x28, 0x81, 0xB0, 0x00, 0x00, 0x00, 0xC4, 0x62, 0x79, 0x18,
        0x49, 0x4C, 0xC5, 0xF8, 0x28, 0xB1, 0x80, 0x00, 0x00, 0x00, 0xC4, 0xE2, 0x79, 0x18, 0x59, 0x40, 0xC5, 0xF8, 0x28, 0xB9,
        0xA0, 0x00, 0x00, 0x00,
    ],
};
static CALLS: [Site; 8] = [
    Site { at: 0xA1_C6C9, bytes: &[0xE8, 0x52, 0xDB, 0xBA, 0x04] },
    Site { at: 0xA1_C6E6, bytes: &[0xE8, 0x35, 0xDB, 0xBA, 0x04] },
    Site { at: 0xA1_C703, bytes: &[0xE8, 0x18, 0xDB, 0xBA, 0x04] },
    Site { at: 0xA1_C720, bytes: &[0xE8, 0xFB, 0xDA, 0xBA, 0x04] },
    Site { at: 0xA1_C8AB, bytes: &[0xE8, 0x70, 0xD9, 0xBA, 0x04] },
    Site { at: 0xA1_C8CD, bytes: &[0xE8, 0x4E, 0xD9, 0xBA, 0x04] },
    Site { at: 0xA1_C8EF, bytes: &[0xE8, 0x2C, 0xD9, 0xBA, 0x04] },
    Site { at: 0xA1_C914, bytes: &[0xE8, 0x07, 0xD9, 0xBA, 0x04] },
];
/// Where the slot has its camera, its projection and its viewport.
const MATRICES: [usize; 3] = [0x40, 0x80, 0x200];

/// The title's own function, set before the first call is changed.
static OWN: AtomicUsize = AtomicUsize::new(0);
type Matrix = [[f64; 4]; 4];

fn widened(m: &[f32; 16]) -> Matrix {
    std::array::from_fn(|r| std::array::from_fn(|c| f64::from(m[r * 4 + c])))
}

fn product(a: &Matrix, b: &Matrix) -> Matrix {
    std::array::from_fn(|r| std::array::from_fn(|c| (0..4).map(|k| a[r][k] * b[k][c]).sum()))
}

/// Gauss-Jordan with partial pivoting; `None` for a matrix with no inverse.
fn inverse(m: &Matrix) -> Option<Matrix> {
    let mut a = *m;
    let mut inv: Matrix = std::array::from_fn(|r| std::array::from_fn(|c| if r == c { 1.0 } else { 0.0 }));
    for col in 0..4 {
        let pivot = (col..4).max_by(|&x, &y| a[x][col].abs().total_cmp(&a[y][col].abs()))?;
        a.swap(pivot, col);
        inv.swap(pivot, col);
        let d = a[col][col];
        if d == 0.0 || !d.is_finite() {
            return None;
        }
        for c in 0..4 {
            a[col][c] /= d;
            inv[col][c] /= d;
        }
        for r in (0..4).filter(|&r| r != col) {
            let k = a[r][col];
            for c in 0..4 {
                a[r][c] -= k * a[col][c];
                inv[r][c] -= k * inv[col][c];
            }
        }
    }
    Some(inv)
}

/// The world point that `camera`, `projection` and `viewport` put at
/// `(x, y)` in the viewport at depth 1, as the title's function gives it
/// (`w` 1), worked out in f64. `None` when the three have no inverse or
/// the point is at infinity: the title's own point then stands.
fn far_point(camera: &[f32; 16], projection: &[f32; 16], viewport: &[f32; 16], x: f32, y: f32) -> Option<[f32; 4]> {
    let to_viewport = product(&product(&widened(camera), &widened(projection)), &widened(viewport));
    let from_viewport = inverse(&to_viewport)?;
    let at = [f64::from(x), f64::from(y), 1.0, 1.0];
    let h: [f64; 4] = std::array::from_fn(|c| (0..4).map(|k| at[k] * from_viewport[k][c]).sum());
    if h[3] == 0.0 || !h.iter().all(|v| v.is_finite()) {
        return None;
    }
    Some([(h[0] / h[3]) as f32, (h[1] / h[3]) as f32, (h[2] / h[3]) as f32, 1.0])
}

/// In place of the title's `view_corner` at the cull view build's calls.
///
/// # Safety
/// Called only from [`CALLS`], with the title function's arguments: `slot` a view slot, `near` and `far` its points.
unsafe extern "system" fn corner(slot: *const u8, x: f32, y: f32, near: *mut [f32; 4], far: *mut [f32; 4]) {
    // SAFETY: the corner function of this program, compared before any call was changed; the arguments are its own, and the slot is the one it has
    // just read its matrices from.
    let [camera, projection, viewport] = unsafe {
        std::mem::transmute::<usize, Corner>(OWN.load(Relaxed))(slot, x, y, near, far);
        MATRICES.map(|at| slot.add(at).cast::<[f32; 16]>().read_unaligned())
    };
    if let Some(point) = far_point(&camera, &projection, &viewport, x, y) {
        // SAFETY: the title's far point, which it has just written.
        unsafe { far.write_unaligned(point) };
    }
}

fn sites() -> [&'static Site; 9] {
    std::array::from_fn(|n| if n == 0 { &CORNER } else { &CALLS[n - 1] })
}

/// # Safety
/// `base` is the mapped program of the build, of which nothing runs yet.
unsafe fn place(base: usize) -> Result<(), String> {
    // SAFETY: by contract.
    unsafe { title_code::compare(base, &sites()) }?;
    OWN.store(base + CORNER.at, Relaxed);
    for call in &CALLS {
        let old: &[u8; 5] = call.bytes.try_into().map_err(|_| "a call has five bytes")?;
        // SAFETY: a direct call of the corner function, compared above; ours takes the same. (One that fails leaves the calls before it right.)
        unsafe { fruki_loader::call_site(base + call.at, old, corner as *const () as usize) }.map_err(|e| format!("+{:#x}: {e}", call.at))?;
    }
    Ok(())
}

/// Call before the game runs.
pub(super) fn install(base: usize) {
    title_code::guard(
        "FRUKI_MOTOR_CULL_AREA",
        "the far corners of the area of full detail",
        "nearby flowers can drop out for single frames",
        // SAFETY: the mapped program of the build, before any thread of the game runs.
        || unsafe { place(base) },
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::title_code::image::Image;

    #[test]
    fn every_call_works_the_far_point_out_again() {
        let image = Image::new(&sites());
        // `sub rsp, 38h`, the fifth argument handed on, the call, and back.
        for call in &CALLS {
            let before = [0x48, 0x83, 0xEC, 0x38, 0x48, 0x8B, 0x44, 0x24, 0x60, 0x48, 0x89, 0x44, 0x24, 0x20];
            image.write(call.at - before.len(), &before);
            image.write(call.at + 5, &[0x48, 0x83, 0xC4, 0x38, 0xC3]);
        }
        // SAFETY: the test's own image.
        unsafe { place(image.base) }.unwrap();
        // The title's function in little: `near[0] = 1; far[0] = -500`.
        image.write(CORNER.at, &[0x41, 0xC7, 0x01, 0x00, 0x00, 0x80, 0x3F, 0x48, 0x8B, 0x44, 0x24, 0x28, 0xC7, 0x00, 0x00, 0x00, 0xFA, 0xC3, 0xC3]);
        let unit: [f32; 16] = std::array::from_fn(|i| if i % 5 == 0 { 1.0 } else { 0.0 });
        let mut viewport = unit;
        // Twice as wide, and 10 to the right.
        (viewport[0], viewport[12]) = (2.0, 10.0);
        for call in &CALLS {
            let points = |camera: [f32; 16]| {
                let mut slot = [0u8; 0x240];
                for (at, matrix) in MATRICES.into_iter().zip([camera, unit, viewport]) {
                    for (i, value) in matrix.into_iter().enumerate() {
                        slot[at + i * 4..at + i * 4 + 4].copy_from_slice(&value.to_le_bytes());
                    }
                }
                let (mut near, mut far) = ([0.0; 4], [0.0; 4]);
                // SAFETY: the code just written, with the function's signature.
                unsafe { std::mem::transmute::<usize, Corner>(image.base + call.at - 14)(slot.as_ptr(), 30.0, 4.0, &mut near, &mut far) };
                (near, far)
            };
            assert_eq!(points(unit), ([1.0, 0.0, 0.0, 0.0], [10.0, 4.0, 1.0, 1.0]));
            assert_eq!(points([0.0; 16]).1, [-500.0, 0.0, 0.0, 0.0], "no inverse: the title's own stands");
        }
    }

    #[test]
    fn other_code_is_left_as_it_is() {
        Image::new(&sites()).refuses_other_code(&sites(), place);
    }

    /// A camera at `c` turned a quarter turn about z (world x is its y,
    /// world y its -x), with the title's projection (no jitter) and its
    /// 416x240 cull viewport.
    fn title_like(c: [f32; 3]) -> ([f32; 16], [f32; 16], [f32; 16]) {
        let camera = [
            0.0, 1.0, 0.0, 0.0, //
            -1.0, 0.0, 0.0, 0.0, //
            0.0, 0.0, 1.0, 0.0, //
            c[1], -c[0], -c[2], 1.0,
        ];
        let projection = [
            1.218_750_1, 0.0, 0.0, 0.0, //
            0.0, 2.166_667, 0.0, 0.0, //
            0.0, 0.0, -1.000_005, -1.0, //
            0.0, 0.0, -0.050_000_25, 0.0,
        ];
        let viewport = [
            208.0, 0.0, 0.0, 0.0, //
            0.0, -120.0, 0.0, 0.0, //
            0.0, 0.0, 1.0, 0.0, //
            208.0, 120.0, 0.0, 1.0,
        ];
        (camera, projection, viewport)
    }

    #[test]
    fn far_corners_lie_on_the_far_plane_through_the_viewport_corners() {
        let c = [-3805.496_f32, -6096.4756, 2592.5566];
        let (camera, projection, viewport) = title_like(c);
        let p = |i: usize| f64::from(projection[i]);
        // Depth 1: (z p10 + p14) / (z p11) = 1, so the far plane is at z = p14 / (p11 - p10).
        let z = p(14) / (p(11) - p(10));
        let cases = [
            ("top left", 0.0, 0.0, -1.0, 1.0),
            ("top right", 416.0, 0.0, 1.0, 1.0),
            ("bottom right", 416.0, 240.0, 1.0, -1.0),
            ("bottom left", 0.0, 240.0, -1.0, -1.0),
        ];
        for (name, x, y, ndc_x, ndc_y) in cases {
            let seen = [ndc_x * -z / p(0), ndc_y * -z / p(5), z];
            let want = [f64::from(c[0]) + seen[1], f64::from(c[1]) - seen[0], f64::from(c[2]) + seen[2]];
            let got = far_point(&camera, &projection, &viewport, x, y).expect("an invertible view");
            for k in 0..3 {
                assert!((f64::from(got[k]) - want[k]).abs() < 0.01, "case {name}: {got:?} against {want:?}");
            }
            assert_eq!(got[3], 1.0, "case {name}");
        }
    }

    /// With the camera still, the projection still changes every frame by
    /// the upscaler's jitter (under a pixel). The far corners then move by
    /// what that jitter moves them at the far plane, a few units, not the
    /// hundreds the title's f32 inverse gives them.
    #[test]
    fn a_still_camera_s_far_corners_move_by_its_jitter_alone() {
        let (camera, projection, viewport) = title_like([-3805.496, -6096.4756, 2592.5566]);
        // Half a pixel of a 3440x1440 render either way, as clip-space offsets.
        let jitters = [(0.5, 0.5), (-0.5, 0.5), (0.5, -0.5), (-0.5, -0.5)];
        for (x, y) in [(0.0, 0.0), (416.0, 0.0), (416.0, 240.0), (0.0, 240.0)] {
            let at = |(jx, jy): (f32, f32)| {
                let mut p = projection;
                p[8] = 2.0 * jx / 3440.0;
                p[9] = 2.0 * jy / 1440.0;
                far_point(&camera, &p, &viewport, x, y).expect("an invertible view")
            };
            let points = jitters.map(at);
            for a in &points {
                for b in &points {
                    let moved = (0..3).map(|k| (f64::from(a[k]) - f64::from(b[k])).powi(2)).sum::<f64>().sqrt();
                    assert!(moved < 40.0, "corner ({x}, {y}) moved {moved} units with the camera still");
                }
            }
        }
    }

    #[test]
    fn a_view_with_no_inverse_leaves_the_title_its_point() {
        let (camera, mut projection, viewport) = title_like([0.0, 0.0, 0.0]);
        projection[0] = 0.0;
        assert_eq!(far_point(&camera, &projection, &viewport, 0.0, 0.0), None);
    }
}
