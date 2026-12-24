//! Oclusão por software do jogo (`CPreScanGraph`, título 1.0.2.1) em Rust AVX2+FMA.
//!
//! As quatro funções mais pesadas do `T_Update` que decidem o que está escondido atrás
//! dos prédios, trocadas inteiras. Vêm do larp-more-better 0.8.1
//! (`crates/larp-recomp/src/occlusion.rs`, GPL-3.0-or-later), que as compara bit a bit com
//! as do jogo e as entrega ligadas. O caminho AVX-512 ficou de fora: nem o Zen 3 nem o
//! Raptor Lake têm essas instruções. `LARP_OCCLUSION=0` desliga.

use std::arch::x86_64::*;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

/// Image RVA of `OCC_TransformAndBinMesh` (`0x144de9760 - 0x140000000`).
const OCC_TRANSFORM_AND_BIN_MESH_RVA: usize = 0x4de_9760;
/// Image RVA of `OCC_SetupAndBinTriangle` (`0x144de98b0 - 0x140000000`).
const OCC_SETUP_AND_BIN_TRIANGLE_RVA: usize = 0x4de_98b0;
/// Image RVA of `OCC_RasterizeSmallTriangles` (`0x1452836e0 - 0x140000000`).
const OCC_RASTERIZE_SMALL_RVA: usize = 0x528_36e0;
/// Image RVA of `OCC_RasterizeLargeTriangles` (`0x145283bf0 - 0x140000000`).
const OCC_RASTERIZE_LARGE_RVA: usize = 0x528_3bf0;

/// Guest RVA of the near-plane clipped mesh path invoked by `+0x4de9760` when `clip_flag != 0`.
const OCC_CLIP_AND_BIN_MESH_RVA: usize = 0x4de_a190;

static IMAGE_BASE: AtomicUsize = AtomicUsize::new(0);

/// Verified 24-byte prologue of `OCC_TransformAndBinMesh` (`+0x4de9760`).
const OCC_TRANSFORM_AND_BIN_MESH_PROLOGUE: &[u8] = &[
    0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53,
    0xb8, 0x78, 0x10, 0x00, 0x00, 0xe8, 0xca, 0xd9, 0x85, 0x00, 0x48, 0x29,
];

/// Verified 24-byte prologue of `OCC_SetupAndBinTriangle` (`+0x4de98b0`).
const OCC_SETUP_AND_BIN_TRIANGLE_PROLOGUE: &[u8] = &[
    0x56, 0x57, 0x48, 0x81, 0xec, 0x38, 0x01, 0x00, 0x00, 0xc5, 0x78, 0x29,
    0xbc, 0x24, 0x20, 0x01, 0x00, 0x00, 0xc5, 0x78, 0x29, 0xb4, 0x24, 0x10,
];

/// Verified 24-byte prologue of `OCC_RasterizeSmallTriangles` (`+0x52836e0`).
const OCC_RASTERIZE_SMALL_PROLOGUE: &[u8] = &[
    0x56, 0x48, 0x81, 0xec, 0xd0, 0x01, 0x00, 0x00, 0xc5, 0x78, 0x29, 0xbc,
    0x24, 0xc0, 0x01, 0x00, 0x00, 0xc5, 0x78, 0x29, 0xb4, 0x24, 0xb0, 0x01,
];

/// Verified 24-byte prologue of `OCC_RasterizeLargeTriangles` (`+0x5283bf0`).
const OCC_RASTERIZE_LARGE_PROLOGUE: &[u8] = &[
    0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53,
    0x48, 0x81, 0xec, 0x18, 0x07, 0x00, 0x00, 0xc5, 0x78, 0x29, 0xbc, 0x24,
];

type ClipAndBinMeshFn = unsafe extern "win64" fn(
    *mut u8,
    *const [f32; 4],
    *const u8,
    i32,
    i32,
    *mut u8,
    i32,
) -> i32;

/// 16-byte aligned 4-float vector for transformed vertex staging.
#[repr(C, align(16))]
#[derive(Clone, Copy, Default)]
struct AlignedVec4([f32; 4]);

/// `CPreScanGraph` byte offsets verified from `+0x4de9760` and `+0x4de98b0`.
const GRAPH_COUNTS_LARGE_OFF: usize = 0x00;
const GRAPH_COUNTS_SMALL_OFF: usize = 0x30;
const GRAPH_MATRIX_OFF: usize = 0x60;
#[cfg(test)]
const GRAPH_Z_SCALE_OFF: usize = 0xcc; // matrix + 0x6c
const GRAPH_Z_THRESH_OFF: usize = 0xf0;
const GRAPH_FLAGS_OFF: usize = 0xf4;
const GRAPH_TRI_COUNT_OFF: usize = 0xf8;
const GRAPH_TILE_LISTS_OFF: usize = 0xfc;
const GRAPH_TILE_STRIDE: usize = 0xe00;
const GRAPH_TRI_BUFFER_OFF: usize = 0xa900;
const MAX_BATCH_TRIS: i32 = 0x700;

/// Exact 2-step Newton-Raphson reciprocal matching retail `vrcpps` + `vfmsub` + `vfnmadd`:
/// ```text
/// r0 = vrcpps(x)
/// e0 = r0 * x - 1.0
/// r1 = -(e0 * r0) + r0
/// e1 = x * r1 - 1.0
/// r2 = -(e1 * r1) + r1
/// ```
#[target_feature(enable = "avx2,fma")]
#[inline]
unsafe fn rcp_nr2_ps(x: __m128, one: __m128) -> __m128 {
    let r0 = _mm_rcp_ps(x);
    let e0 = _mm_fmsub_ps(r0, x, one);
    let r1 = _mm_fnmadd_ps(e0, r0, r0);
    let e1 = _mm_fmsub_ps(x, r1, one);
    _mm_fnmadd_ps(e1, r1, r1)
}

/// 4-wide batched vertex transform (`+0x4dea0f0` clean-room equivalent).
/// Uses a single 128-bit `vrcpps` + 2-step NR across 4 `w` values at a time so
/// every output lane is 0-ULP bit-identical to the scalar-loop retail `0x4dea0f0`.
#[target_feature(enable = "avx2,fma")]
#[inline]
unsafe fn transform_vertices_avx2(
    mat_ptr: *const u8,
    verts_in: *const [f32; 4],
    verts_out: *mut AlignedVec4,
    vert_count: i32,
) {
    if vert_count <= 0 {
        return;
    }
    let count = vert_count as usize;
    let r0 = unsafe { _mm_loadu_ps(mat_ptr.cast()) };
    let r1 = unsafe { _mm_loadu_ps(mat_ptr.add(0x10).cast()) };
    let r2 = unsafe { _mm_loadu_ps(mat_ptr.add(0x20).cast()) };
    let r3 = unsafe { _mm_loadu_ps(mat_ptr.add(0x30).cast()) };
    let z_scale = unsafe { _mm_broadcast_ss(&*(mat_ptr.add(0x6c) as *const f32)) };
    let one = _mm_set1_ps(1.0);

    let mut i = 0usize;
    while i + 4 <= count {
        let p0 = unsafe {
            let vp = verts_in.add(i) as *const f32;
            let x = _mm_broadcast_ss(&*vp);
            let y = _mm_broadcast_ss(&*vp.add(1));
            let z = _mm_broadcast_ss(&*vp.add(2));
            _mm_fmadd_ps(z, r2, _mm_fmadd_ps(y, r1, _mm_fmadd_ps(x, r0, r3)))
        };
        let p1 = unsafe {
            let vp = verts_in.add(i + 1) as *const f32;
            let x = _mm_broadcast_ss(&*vp);
            let y = _mm_broadcast_ss(&*vp.add(1));
            let z = _mm_broadcast_ss(&*vp.add(2));
            _mm_fmadd_ps(z, r2, _mm_fmadd_ps(y, r1, _mm_fmadd_ps(x, r0, r3)))
        };
        let p2 = unsafe {
            let vp = verts_in.add(i + 2) as *const f32;
            let x = _mm_broadcast_ss(&*vp);
            let y = _mm_broadcast_ss(&*vp.add(1));
            let z = _mm_broadcast_ss(&*vp.add(2));
            _mm_fmadd_ps(z, r2, _mm_fmadd_ps(y, r1, _mm_fmadd_ps(x, r0, r3)))
        };
        let p3 = unsafe {
            let vp = verts_in.add(i + 3) as *const f32;
            let x = _mm_broadcast_ss(&*vp);
            let y = _mm_broadcast_ss(&*vp.add(1));
            let z = _mm_broadcast_ss(&*vp.add(2));
            _mm_fmadd_ps(z, r2, _mm_fmadd_ps(y, r1, _mm_fmadd_ps(x, r0, r3)))
        };

        // Pack [p0.w, p1.w, p2.w, p3.w] into one XMM for a single 4-lane vrcpps + 2x NR.
        let w01 = _mm_unpackhi_ps(p0, p1); // [p0.z, p1.z, p0.w, p1.w]
        let w23 = _mm_unpackhi_ps(p2, p3); // [p2.z, p3.z, p2.w, p3.w]
        let ws = _mm_movehl_ps(w23, w01);  // [p0.w, p1.w, p2.w, p3.w]
        let inv_ws = unsafe { rcp_nr2_ps(ws, one) };

        let iw0 = _mm_shuffle_ps::<0x00>(inv_ws, inv_ws);
        let iw1 = _mm_shuffle_ps::<0x55>(inv_ws, inv_ws);
        let iw2 = _mm_shuffle_ps::<0xaa>(inv_ws, inv_ws);
        let iw3 = _mm_shuffle_ps::<0xff>(inv_ws, inv_ws);

        let o0 = _mm_blend_ps::<0x04>(_mm_mul_ps(iw0, p0), _mm_mul_ps(p0, z_scale));
        let o1 = _mm_blend_ps::<0x04>(_mm_mul_ps(iw1, p1), _mm_mul_ps(p1, z_scale));
        let o2 = _mm_blend_ps::<0x04>(_mm_mul_ps(iw2, p2), _mm_mul_ps(p2, z_scale));
        let o3 = _mm_blend_ps::<0x04>(_mm_mul_ps(iw3, p3), _mm_mul_ps(p3, z_scale));

        unsafe {
            _mm_store_ps(verts_out.add(i).cast(), o0);
            _mm_store_ps(verts_out.add(i + 1).cast(), o1);
            _mm_store_ps(verts_out.add(i + 2).cast(), o2);
            _mm_store_ps(verts_out.add(i + 3).cast(), o3);
        }
        i += 4;
    }

    while i < count {
        unsafe {
            let vp = verts_in.add(i) as *const f32;
            let x = _mm_broadcast_ss(&*vp);
            let y = _mm_broadcast_ss(&*vp.add(1));
            let z = _mm_broadcast_ss(&*vp.add(2));
            let p = _mm_fmadd_ps(z, r2, _mm_fmadd_ps(y, r1, _mm_fmadd_ps(x, r0, r3)));
            let w = _mm_shuffle_ps::<0xff>(p, p);
            let inv_w = rcp_nr2_ps(w, one);
            let out = _mm_blend_ps::<0x04>(_mm_mul_ps(inv_w, p), _mm_mul_ps(p, z_scale));
            _mm_store_ps(verts_out.add(i).cast(), out);
        }
        i += 1;
    }
}

/// Inlined exact pixel-coverage test (`+0x4de9f00`) — AVX2+FMA version.
#[target_feature(enable = "avx2,fma")]
#[inline]
unsafe fn has_pixel_coverage_avx2(c: __m128, a: __m128, b: __m128, bbox: __m128) -> bool {
    let two = _mm_set1_ps(2.0);
    // Exact retail check at +0x4de9f31: vshufps(bbox, bbox, 0xfe) - bbox <= 2.0 on lanes 0..1.
    let diff = _mm_sub_ps(_mm_shuffle_ps::<0xfe>(bbox, bbox), bbox);
    let cmp = _mm_cmp_ps::<_CMP_LE_OS>(diff, two);
    if (!_mm_movemask_ps(cmp) & 3) != 0 {
        return true;
    }

    let sub_y = _mm_set_ps(0.5, 0.5, 0.0, 0.0);
    let sub_x = _mm_set_ps(0.5, 0.0, 0.5, 0.0);
    let sign = _mm_set1_ps(-0.0);
    let sign256 = _mm256_set1_ps(-0.0);

    let a0 = _mm_shuffle_ps::<0x00>(a, a);
    let a1 = _mm_shuffle_ps::<0x55>(a, a);
    let a2 = _mm_shuffle_ps::<0xaa>(a, a);
    let b0 = _mm_shuffle_ps::<0x00>(b, b);
    let b1 = _mm_shuffle_ps::<0x55>(b, b);
    let b2 = _mm_shuffle_ps::<0xaa>(b, b);

    let off0_128 = _mm_fnmadd_ps(sub_x, b0, _mm_mul_ps(a0, sub_y));
    let off1_128 = _mm_fnmadd_ps(sub_x, b1, _mm_mul_ps(a1, sub_y));
    let off2_128 = _mm_fnmadd_ps(sub_x, b2, _mm_mul_ps(a2, sub_y));

    let mut off0 = _mm256_set_m128(off0_128, off0_128);
    let mut off1 = _mm256_set_m128(off1_128, off1_128);
    let mut off2 = _mm256_set_m128(off2_128, off2_128);

    let neg_b_128 = _mm_xor_ps(b, sign);
    let neg_b = _mm256_set_m128(neg_b_128, neg_b_128);

    let bx = _mm_shuffle_ps::<0x00>(bbox, bbox);
    let by = _mm_shuffle_ps::<0xaa>(bbox, bbox);
    let base_128 = _mm_fnmadd_ps(b, bx, _mm_fmadd_ps(by, a, c));
    let base = _mm256_set_m128(base_128, base_128);
    let q01 = _mm256_fmadd_ps(neg_b, _mm256_set_ps(1.0, 1.0, 1.0, 1.0, 0.0, 0.0, 0.0, 0.0), base);

    let e0 = _mm256_shuffle_ps::<0x00>(q01, q01);
    let e1 = _mm256_shuffle_ps::<0x55>(q01, q01);
    let e2 = _mm256_shuffle_ps::<0xaa>(q01, q01);

    // Row 0
    let m0 = _mm256_cmp_ps::<_CMP_LT_OS>(_mm256_xor_ps(off0, sign256), e0);
    let m1 = _mm256_cmp_ps::<_CMP_LT_OS>(_mm256_xor_ps(off1, sign256), e1);
    let m2 = _mm256_cmp_ps::<_CMP_LT_OS>(_mm256_xor_ps(off2, sign256), e2);
    if _mm256_testz_ps(_mm256_and_ps(m1, m2), m0) == 0 {
        return true;
    }

    let neg_a = _mm_xor_ps(a, sign);
    let da0 = _mm256_broadcastss_ps(neg_a);
    let da1 = _mm256_broadcastss_ps(_mm_shuffle_ps::<0x55>(neg_a, neg_a));
    let da2 = _mm256_broadcastss_ps(_mm_shuffle_ps::<0xaa>(neg_a, neg_a));

    // Row 1
    off0 = _mm256_sub_ps(da0, off0);
    off1 = _mm256_sub_ps(da1, off1);
    off2 = _mm256_sub_ps(da2, off2);
    let m0 = _mm256_cmp_ps::<_CMP_LT_OS>(off0, e0);
    let m1 = _mm256_cmp_ps::<_CMP_LT_OS>(off1, e1);
    let m2 = _mm256_cmp_ps::<_CMP_LT_OS>(off2, e2);
    if _mm256_testz_ps(_mm256_and_ps(m1, m2), m0) == 0 {
        return true;
    }

    // Row 2
    off0 = _mm256_add_ps(off0, da0);
    off1 = _mm256_add_ps(off1, da1);
    off2 = _mm256_add_ps(off2, da2);
    let m0 = _mm256_cmp_ps::<_CMP_LT_OS>(off0, e0);
    let m1 = _mm256_cmp_ps::<_CMP_LT_OS>(off1, e1);
    let m2 = _mm256_cmp_ps::<_CMP_LT_OS>(off2, e2);
    if _mm256_testz_ps(_mm256_and_ps(m1, m2), m0) == 0 {
        return true;
    }

    // Row 3
    off0 = _mm256_add_ps(off0, da0);
    off1 = _mm256_add_ps(off1, da1);
    off2 = _mm256_add_ps(off2, da2);
    let m0 = _mm256_cmp_ps::<_CMP_LT_OS>(off0, e0);
    let m1 = _mm256_cmp_ps::<_CMP_LT_OS>(off1, e1);
    let m2 = _mm256_cmp_ps::<_CMP_LT_OS>(off2, e2);
    _mm256_testz_ps(_mm256_and_ps(m1, m2), m0) == 0
}

/// Core triangle setup + 4x3 tile binning (`+0x4de98b0`) — AVX2+FMA version.
macro_rules! setup_and_bin_triangle_avx2 {
    ($graph:expr, $v0:expr, $v1:expr, $v2:expr, $tri_out_base:expr, $local_tri_idx:expr, $base_tri_idx:expr) => {{
        let graph: *mut u8 = $graph;
        let v0: __m128 = $v0;
        let v1: __m128 = $v1;
        let v2: __m128 = $v2;
        let tri_out_base: *mut u8 = $tri_out_base;
        let local_tri_idx: i32 = $local_tri_idx;
        let base_tri_idx: i32 = $base_tri_idx;
        'bin: {
    let zero = _mm_setzero_ps();
    let t0 = _mm_unpacklo_ps(v0, v2);   // [x0, x2, y0, y2]
    let t1 = _mm_unpacklo_ps(v1, zero); // [x1,  0, y1,  0]
    let xs = _mm_unpacklo_ps(t0, t1);   // [x0, x1, x2,  0]
    let ys = _mm_unpackhi_ps(t0, t1);   // [y0, y1, y2,  0]

    let dx = _mm_sub_ps(xs, _mm_shuffle_ps::<0xc9>(xs, xs)); // [x0-x1, x1-x2, x2-x0, 0]
    let dy = _mm_sub_ps(ys, _mm_shuffle_ps::<0xc9>(ys, ys)); // [y0-y1, y1-y2, y2-y0, 0]

    let dy0 = _mm_shuffle_ps::<0x00>(dy, dy);
    let dx2 = _mm_shuffle_ps::<0xaa>(dx, dx);
    let dy2 = _mm_shuffle_ps::<0xaa>(dy, dy);
    let dx0 = _mm_shuffle_ps::<0x00>(dx, dx);
    // area = (x0-x1)*(y2-y0) - (y0-y1)*(x2-x0)
    let area = _mm_fmsub_ps(dx0, dy2, _mm_mul_ps(dy0, dx2));
    let area_nle = _mm_cmp_ps::<_CMP_NLE_US>(area, zero);
    if _mm_testz_ps(area_nle, area_nle) != 0 {
        break 'bin 0u64;
    }

    let flags = unsafe { (graph.add(GRAPH_FLAGS_OFF) as *const u32).read() };
    let vmin = _mm_min_ps(_mm_min_ps(v0, v1), v2);
    let floor_min = _mm_round_ps::<0x01>(vmin);
    let vmax = _mm_max_ps(_mm_max_ps(v0, v1), v2);
    let extent = _mm_sub_ps(vmax, floor_min);
    let size_v = _mm_max_ss(extent, _mm_movehdup_ps(extent));
    let size = _mm_cvtss_f32(size_v);

    // Retail: `vucomiss 4.0, size; adc esi, -1` -> small iff `4.0 >= size` (not NaN).
    let is_small = 4.0_f32 >= size;

    // Retail: `vucomiss 2.0, size; jb setup` -> tiny-cull iff `2.0 >= size` (not NaN).
    let is_tiny = 2.0_f32 >= size;
    if is_tiny {
        if flags & 1 != 0 {
            let z_thresh = unsafe { (graph.add(GRAPH_Z_THRESH_OFF) as *const f32).read() };
            let z0 = _mm_cvtss_f32(_mm_castpd_ps(_mm_shuffle_pd::<1>(_mm_castps_pd(v0), _mm_castps_pd(v0))));
            let z1 = _mm_cvtss_f32(_mm_castpd_ps(_mm_shuffle_pd::<1>(_mm_castps_pd(v1), _mm_castps_pd(v1))));
            let z2 = _mm_cvtss_f32(_mm_castpd_ps(_mm_shuffle_pd::<1>(_mm_castps_pd(v2), _mm_castps_pd(v2))));
            if z0 > z_thresh && z1 > z_thresh && z2 > z_thresh {
                break 'bin 0u64;
            }
        }
        if flags & 2 != 0 {
            let half = _mm_set1_ps(0.5);
            let r0 = _mm_round_ps::<0x03>(_mm_add_ps(half, v0));
            let r1 = _mm_round_ps::<0x03>(_mm_add_ps(v1, half));
            if (!_mm_movemask_ps(_mm_cmp_ps::<_CMP_EQ_OQ>(r0, r1)) & 3) == 0 {
                let r2 = _mm_round_ps::<0x03>(_mm_add_ps(half, v2));
                if (!_mm_movemask_ps(_mm_cmp_ps::<_CMP_EQ_OQ>(r2, r1)) & 3) == 0 {
                    break 'bin 0u64;
                }
            }
        }
    }

    let one = _mm_set1_ps(1.0);
    let sign = _mm_set1_ps(-0.0);

    // Collect [z0, z1, z2, 0] and compute 1/z via exact retail vrcpps + 2x NR.
    let zs = _mm_unpacklo_ps(_mm_unpackhi_ps(v0, v2), _mm_unpackhi_ps(v1, zero));
    let inv_z = unsafe { rcp_nr2_ps(zs, one) };

    let dz = _mm_sub_ps(inv_z, _mm_shuffle_ps::<0xc9>(inv_z, inv_z));
    let dz0 = _mm_shuffle_ps::<0x00>(dz, dz);
    let dz2 = _mm_shuffle_ps::<0xaa>(dz, dz);

    let num_x = _mm_fmsub_ps(dy0, dz2, _mm_mul_ps(dy2, dz0));
    let num_y = _mm_fmsub_ps(dx2, dz0, _mm_mul_ps(dz2, dx0));

    let inv_area = unsafe { rcp_nr2_ps(area, one) };
    let dz_dx = _mm_mul_ps(inv_area, num_x);
    let dz_dy = _mm_mul_ps(inv_area, num_y);

    let v0x = _mm_shuffle_ps::<0x00>(v0, v0);
    let v0y = _mm_shuffle_ps::<0x55>(v0, v0);
    let z_base = _mm_fmadd_ps(
        dz_dy,
        v0y,
        _mm_fmadd_ps(dz_dx, v0x, _mm_shuffle_ps::<0x00>(inv_z, inv_z)),
    );

    let edge_c = _mm_fnmadd_ps(ys, dx, _mm_mul_ps(dy, xs));

    let tri_c = _mm_insert_ps::<0x30>(edge_c, z_base);
    let neg_dz_dy = _mm_xor_ps(sign, _mm_shuffle_ps::<0x00>(dz_dy, dz_dy));
    let tri_a = _mm_blend_ps::<0x08>(dx, neg_dz_dy);
    let tri_b = _mm_insert_ps::<0x30>(dy, dz_dx);
    let tri_bbox = _mm_unpacklo_ps(floor_min, vmax);

    if is_tiny && (flags & 4 != 0) && !unsafe { has_pixel_coverage_avx2(tri_c, tri_a, tri_b, tri_bbox) } {
        break 'bin 0u64;
    }

    // 4x3 tile binning test (+0x4de9bf0..+0x4de9dc0)
    let area_ok = _mm_cmp_ps::<_CMP_LT_OS>(_mm_xor_ps(area, sign), area);
    let step_raw = if is_small {
        _mm_castsi128_ps(_mm_set1_epi32(-1))
    } else {
        _mm_castsi128_ps(_mm_set1_epi32(1))
    };
    let step_vec = _mm_and_ps(area_ok, step_raw);

    let c32 = _mm_set1_ps(32.0);
    let c24 = _mm_set1_ps(24.0);
    let corner_x = _mm_and_ps(_mm_cmp_ps::<_CMP_LT_OS>(tri_b, zero), c32);
    let corner_y = _mm_and_ps(_mm_cmp_ps::<_CMP_NLT_US>(tri_a, zero), c24);
    let step_y24 = _mm_mul_ps(tri_a, c24);
    let base_e = _mm_fmsub_ps(tri_b, corner_x, _mm_mul_ps(tri_a, corner_y));

    let col_x_lo = _mm_set_ps(96.0, 64.0, 32.0, 0.0);
    let col_x_hi = _mm_set_ps(128.0, 96.0, 64.0, 32.0);

    let rhs_e0 = _mm_fnmadd_ps(col_x_lo, _mm_shuffle_ps::<0x00>(tri_b, tri_b), _mm_shuffle_ps::<0x00>(tri_c, tri_c));
    let rhs_e1 = _mm_fnmadd_ps(col_x_lo, _mm_shuffle_ps::<0x55>(tri_b, tri_b), _mm_shuffle_ps::<0x55>(tri_c, tri_c));
    let rhs_e2 = _mm_fnmadd_ps(col_x_lo, _mm_shuffle_ps::<0xaa>(tri_b, tri_b), _mm_shuffle_ps::<0xaa>(tri_c, tri_c));

    let col_ok = _mm_and_ps(
        _mm_cmp_ps::<_CMP_LT_OS>(col_x_lo, _mm_shuffle_ps::<0x00>(vmax, vmax)),
        _mm_cmp_ps::<_CMP_LT_OS>(_mm_shuffle_ps::<0x00>(floor_min, floor_min), col_x_hi),
    );

    let min_y_s = _mm_movehdup_ps(floor_min);
    let max_y_s = _mm_movehdup_ps(vmax);

    // Row 0: y in [0, 24)
    let r0_s = _mm_and_ps(
        _mm_cmp_ps::<_CMP_LT_OS>(min_y_s, _mm_set_ss(24.0)),
        _mm_cmp_ps::<_CMP_LT_OS>(zero, max_y_s),
    );
    let r0_ok = _mm_shuffle_ps::<0x00>(r0_s, r0_s);
    let mask_r0 = _mm_and_ps(
        _mm_and_ps(
            _mm_and_ps(
                _mm_cmp_ps::<_CMP_LT_OS>(_mm_shuffle_ps::<0x00>(base_e, base_e), rhs_e0),
                _mm_cmp_ps::<_CMP_LT_OS>(_mm_shuffle_ps::<0x55>(base_e, base_e), rhs_e1),
            ),
            _mm_and_ps(
                _mm_cmp_ps::<_CMP_LT_OS>(_mm_shuffle_ps::<0xaa>(base_e, base_e), rhs_e2),
                col_ok,
            ),
        ),
        _mm_and_ps(r0_ok, step_vec),
    );

    // Row 1: y in [24, 48)
    let lhs1 = _mm_sub_ps(base_e, step_y24);
    let r1_s = _mm_and_ps(
        _mm_cmp_ps::<_CMP_LT_OS>(min_y_s, _mm_set_ss(48.0)),
        _mm_cmp_ps::<_CMP_LT_OS>(_mm_set_ss(24.0), max_y_s),
    );
    let r1_ok = _mm_shuffle_ps::<0x00>(r1_s, r1_s);
    let mask_r1 = _mm_and_ps(
        _mm_and_ps(
            _mm_and_ps(
                _mm_cmp_ps::<_CMP_LT_OS>(_mm_shuffle_ps::<0x00>(lhs1, lhs1), rhs_e0),
                _mm_cmp_ps::<_CMP_LT_OS>(_mm_shuffle_ps::<0x55>(lhs1, lhs1), rhs_e1),
            ),
            _mm_and_ps(
                _mm_cmp_ps::<_CMP_LT_OS>(_mm_shuffle_ps::<0xaa>(lhs1, lhs1), rhs_e2),
                col_ok,
            ),
        ),
        _mm_and_ps(r1_ok, step_vec),
    );

    // Row 2: y in [48, 72)
    let lhs2 = _mm_sub_ps(lhs1, step_y24);
    let r2_s = _mm_and_ps(
        _mm_cmp_ps::<_CMP_LT_OS>(min_y_s, _mm_set_ss(72.0)),
        _mm_cmp_ps::<_CMP_LT_OS>(_mm_set_ss(48.0), max_y_s),
    );
    let r2_ok = _mm_shuffle_ps::<0x00>(r2_s, r2_s);
    let mask_r2 = _mm_and_ps(
        _mm_and_ps(
            _mm_and_ps(
                _mm_cmp_ps::<_CMP_LT_OS>(_mm_shuffle_ps::<0x00>(lhs2, lhs2), rhs_e0),
                _mm_cmp_ps::<_CMP_LT_OS>(_mm_shuffle_ps::<0x55>(lhs2, lhs2), rhs_e1),
            ),
            _mm_and_ps(
                _mm_cmp_ps::<_CMP_LT_OS>(_mm_shuffle_ps::<0xaa>(lhs2, lhs2), rhs_e2),
                col_ok,
            ),
        ),
        _mm_and_ps(r2_ok, step_vec),
    );

    let any = _mm_or_ps(mask_r2, _mm_or_ps(mask_r1, mask_r0));
    if _mm_testz_si128(_mm_castps_si128(any), _mm_castps_si128(any)) != 0 {
        break 'bin 0u64;
    }

    // Write 64-byte triangle payload and update all 12 tile slots & counters.
    let dst = unsafe { tri_out_base.offset((local_tri_idx as isize) << 6) };
    unsafe {
        _mm_storeu_ps(dst.cast(), tri_c);
        _mm_storeu_ps(dst.add(0x10).cast(), tri_a);
        _mm_storeu_ps(dst.add(0x20).cast(), tri_b);
        _mm_storeu_ps(dst.add(0x30).cast(), tri_bbox);
    }

    let tri_id = local_tri_idx.wrapping_add(base_tri_idx) as u16;
    let counts_off = if is_small {
        GRAPH_COUNTS_SMALL_OFF
    } else {
        GRAPH_COUNTS_LARGE_OFF
    };
    let counts_ptr = unsafe { graph.add(counts_off) as *mut i32 };
    for t in 0..12usize {
        unsafe {
            let slot = counts_ptr.add(t).read() as isize;
            let list_base = graph.add(GRAPH_TILE_LISTS_OFF + t * GRAPH_TILE_STRIDE) as *mut u16;
            list_base.offset(slot).write(tri_id);
        }
    }
    unsafe {
        let c0 = _mm_loadu_si128(counts_ptr.cast());
        let c1 = _mm_loadu_si128(counts_ptr.add(4).cast());
        let c2 = _mm_loadu_si128(counts_ptr.add(8).cast());
        _mm_storeu_si128(counts_ptr.cast(), _mm_add_epi32(_mm_castps_si128(mask_r0), c0));
        _mm_storeu_si128(counts_ptr.add(4).cast(), _mm_add_epi32(_mm_castps_si128(mask_r1), c1));
        _mm_storeu_si128(counts_ptr.add(8).cast(), _mm_add_epi32(_mm_castps_si128(mask_r2), c2));
    }
    1u64
        }
    }};
}

/// `OCC_TransformAndBinMesh` (`+0x4de9760`) — AVX2+FMA implementation.
#[target_feature(enable = "avx2,fma")]
unsafe fn occ_transform_and_bin_mesh_avx2(
    graph: *mut u8,
    verts_in: *const [f32; 4],
    indices: *const u8,
    index_count: i32,
    vert_count: i32,
    clip_flag: u8,
) {
    let base_tri_idx = unsafe { (graph.add(GRAPH_TRI_COUNT_OFF) as *const i32).read() };
    if base_tri_idx > 0x6fd {
        return;
    }
    let tri_out_base = unsafe { graph.add(GRAPH_TRI_BUFFER_OFF).offset((base_tri_idx as isize) << 6) };
    if clip_flag != 0 {
        let img = IMAGE_BASE.load(Relaxed);
        if img != 0 {
            let clip_fn: ClipAndBinMeshFn = unsafe { std::mem::transmute(img + OCC_CLIP_AND_BIN_MESH_RVA) };
            let added = unsafe {
                clip_fn(graph, verts_in, indices, index_count, vert_count, tri_out_base, base_tri_idx)
            };
            unsafe {
                let p = graph.add(GRAPH_TRI_COUNT_OFF) as *mut i32;
                p.write(p.read().wrapping_add(added));
            }
        }
        return;
    }

    let mut stack_verts = std::mem::MaybeUninit::<[AlignedVec4; 256]>::uninit();
    let mut heap_verts: Vec<AlignedVec4>;
    let verts_out_ptr = if vert_count <= 256 {
        stack_verts.as_mut_ptr().cast::<AlignedVec4>()
    } else {
        heap_verts = vec![AlignedVec4([0.0; 4]); vert_count as usize];
        heap_verts.as_mut_ptr()
    };

    unsafe {
        transform_vertices_avx2(graph.add(GRAPH_MATRIX_OFF), verts_in, verts_out_ptr, vert_count);
    }

    if index_count <= 0 {
        return;
    }

    let limit = (index_count as u32) as usize;
    let mut rbx = 3usize;
    let mut emitted = 0i32;
    loop {
        let v0 = unsafe {
            let idx = indices.add(rbx - 3).read() as usize;
            _mm_load_ps(verts_out_ptr.add(idx).cast())
        };
        let v1 = unsafe {
            let idx = indices.add(rbx - 2).read() as usize;
            _mm_load_ps(verts_out_ptr.add(idx).cast())
        };
        let v2 = unsafe {
            let idx = indices.add(rbx - 1).read() as usize;
            _mm_load_ps(verts_out_ptr.add(idx).cast())
        };
        let added = setup_and_bin_triangle_avx2!(graph, v0, v1, v2, tri_out_base, emitted, base_tri_idx) as i32;
        emitted = emitted.wrapping_add(added);
        if rbx >= limit {
            break;
        }
        rbx += 3;
        if emitted.wrapping_add(base_tri_idx) >= MAX_BATCH_TRIS {
            break;
        }
    }

    unsafe {
        let p = graph.add(GRAPH_TRI_COUNT_OFF) as *mut i32;
        p.write(p.read().wrapping_add(emitted));
    }
}

/// `OCC_RasterizeSmallTriangles` (`+0x52836e0`) — AVX2+FMA implementation.
#[target_feature(enable = "avx2,fma")]
unsafe fn occ_rasterize_small_avx2(
    tri_indices: *const u16,
    tri_count: u32,
    tri_data: *const u8,
    depth_tile: *mut f32,
    tile_origin: *const [f32; 4],
) {
    if tri_count == 0 {
        return;
    }
    let orig = unsafe { _mm_loadu_ps(tile_origin.cast()) };
    let tile_xy = _mm_permute_ps::<0x50>(orig); // [tx, tx, ty, ty]
    let tile_xy_max = _mm_add_ps(tile_xy, _mm_set_ps(20.0, 20.0, 28.0, 28.0));

    let sub_y = _mm_set_ps(0.5, 0.5, 0.0, 0.0);
    let sub_x = _mm_set_ps(0.5, 0.0, 0.5, 0.0);
    let sign = _mm_set1_ps(-0.0);
    let sign256 = _mm256_set1_ps(-0.0);
    let q01_mul = _mm256_set_ps(1.0, 1.0, 1.0, 1.0, 0.0, 0.0, 0.0, 0.0);
    let q23_mul = _mm256_set_ps(3.0, 3.0, 3.0, 3.0, 2.0, 2.0, 2.0, 2.0);

    for i in 0..(tri_count as usize) {
        let tri_idx = unsafe { tri_indices.add(i).read() as usize };
        let tp = unsafe { tri_data.add(tri_idx << 6) };

        let c = unsafe { _mm_loadu_ps(tp.cast()) };
        let a = unsafe { _mm_loadu_ps(tp.add(0x10).cast()) };
        let b = unsafe { _mm_loadu_ps(tp.add(0x20).cast()) };
        let bbox = unsafe { _mm_loadu_ps(tp.add(0x30).cast()) };

        let off0_128 = _mm_fnmadd_ps(sub_x, _mm_shuffle_ps::<0x00>(b, b), _mm_mul_ps(sub_y, _mm_shuffle_ps::<0x00>(a, a)));
        let off1_128 = _mm_fnmadd_ps(sub_x, _mm_shuffle_ps::<0x55>(b, b), _mm_mul_ps(sub_y, _mm_shuffle_ps::<0x55>(a, a)));
        let off2_128 = _mm_fnmadd_ps(sub_x, _mm_shuffle_ps::<0xaa>(b, b), _mm_mul_ps(sub_y, _mm_shuffle_ps::<0xaa>(a, a)));
        let offz_128 = _mm_fnmadd_ps(sub_x, _mm_shuffle_ps::<0xff>(b, b), _mm_mul_ps(sub_y, _mm_shuffle_ps::<0xff>(a, a)));

        let off0 = _mm256_set_m128(off0_128, off0_128);
        let off1 = _mm256_set_m128(off1_128, off1_128);
        let off2 = _mm256_set_m128(off2_128, off2_128);
        let offz = _mm256_set_m128(offz_128, offz_128);

        let clamped = _mm_min_ps(_mm_max_ps(bbox, tile_xy), tile_xy_max);
        let offs_i = _mm_cvttps_epi32(_mm_sub_ps(clamped, tile_xy));
        let x_off = _mm_cvtsi128_si32(offs_i) as isize;
        let y_off_shifted = (_mm_extract_epi32::<2>(offs_i).wrapping_shl(5)) as isize;
        let row0_ptr = unsafe { depth_tile.offset((x_off << 2) + (y_off_shifted << 2)) };

        let bx = _mm_shuffle_ps::<0x00>(clamped, clamped);
        let by = _mm_shuffle_ps::<0xaa>(clamped, clamped);
        let base_128 = _mm_fnmadd_ps(b, bx, _mm_fmadd_ps(by, a, c));
        let base = _mm256_set_m128(base_128, base_128);

        let neg_b_128 = _mm_xor_ps(sign, b);
        let neg_b = _mm256_set_m128(neg_b_128, neg_b_128);
        let q01 = _mm256_fmadd_ps(neg_b, q01_mul, base);
        let q23 = _mm256_fmadd_ps(neg_b, q23_mul, base);

        let e0_lo = _mm256_shuffle_ps::<0x00>(q01, q01);
        let e1_lo = _mm256_shuffle_ps::<0x55>(q01, q01);
        let e2_lo = _mm256_shuffle_ps::<0xaa>(q01, q01);
        let zz_lo = _mm256_shuffle_ps::<0xff>(q01, q01);

        let e0_hi = _mm256_shuffle_ps::<0x00>(q23, q23);
        let e1_hi = _mm256_shuffle_ps::<0x55>(q23, q23);
        let e2_hi = _mm256_shuffle_ps::<0xaa>(q23, q23);
        let zz_hi = _mm256_shuffle_ps::<0xff>(q23, q23);

        // Row 0 (+0x000)
        {
            let t0 = _mm256_xor_ps(sign256, off0);
            let t1 = _mm256_xor_ps(off1, sign256);
            let t2 = _mm256_xor_ps(sign256, off2);

            let m_lo = _mm256_and_ps(
                _mm256_and_ps(_mm256_cmp_ps::<_CMP_LT_OS>(t1, e1_lo), _mm256_cmp_ps::<_CMP_LT_OS>(t2, e2_lo)),
                _mm256_cmp_ps::<_CMP_LT_OS>(t0, e0_lo),
            );
            let m_hi = _mm256_and_ps(
                _mm256_and_ps(_mm256_cmp_ps::<_CMP_LT_OS>(t1, e1_hi), _mm256_cmp_ps::<_CMP_LT_OS>(t2, e2_hi)),
                _mm256_cmp_ps::<_CMP_LT_OS>(t0, e0_hi),
            );
            let d_lo = _mm256_and_ps(_mm256_add_ps(zz_lo, offz), m_lo);
            let d_hi = _mm256_and_ps(_mm256_add_ps(zz_hi, offz), m_hi);
            unsafe {
                let o_lo = _mm256_loadu_ps(row0_ptr);
                let o_hi = _mm256_loadu_ps(row0_ptr.add(8));
                _mm256_storeu_ps(row0_ptr, _mm256_max_ps(o_lo, d_lo));
                _mm256_storeu_ps(row0_ptr.add(8), _mm256_max_ps(o_hi, d_hi));
            }
        }

        let neg_a = _mm_xor_ps(sign, a);
        let da0 = _mm256_broadcastss_ps(neg_a);
        let da1 = _mm256_broadcastss_ps(_mm_shuffle_ps::<0x55>(neg_a, neg_a));
        let da2 = _mm256_broadcastss_ps(_mm_shuffle_ps::<0xaa>(neg_a, neg_a));
        let da3 = _mm256_broadcastss_ps(_mm_shuffle_ps::<0xff>(neg_a, neg_a));

        let mut t0 = _mm256_sub_ps(da0, off0);
        let mut t1 = _mm256_sub_ps(da1, off1);
        let mut t2 = _mm256_sub_ps(da2, off2);
        let mut tz = _mm256_sub_ps(da3, offz);

        // Rows 1, 2, 3 (+128, +256, +384 floats)
        for row in 1..4usize {
            let m_lo = _mm256_and_ps(
                _mm256_cmp_ps::<_CMP_LT_OS>(t0, e0_lo),
                _mm256_and_ps(_mm256_cmp_ps::<_CMP_LT_OS>(t1, e1_lo), _mm256_cmp_ps::<_CMP_LT_OS>(t2, e2_lo)),
            );
            let m_hi = _mm256_and_ps(
                _mm256_and_ps(_mm256_cmp_ps::<_CMP_LT_OS>(t1, e1_hi), _mm256_cmp_ps::<_CMP_LT_OS>(t2, e2_hi)),
                _mm256_cmp_ps::<_CMP_LT_OS>(t0, e0_hi),
            );
            let d_lo = _mm256_and_ps(m_lo, _mm256_sub_ps(zz_lo, tz));
            let d_hi = _mm256_and_ps(m_hi, _mm256_sub_ps(zz_hi, tz));
            unsafe {
                let p = row0_ptr.add(row * 128);
                let o_lo = _mm256_loadu_ps(p);
                let o_hi = _mm256_loadu_ps(p.add(8));
                _mm256_storeu_ps(p, _mm256_max_ps(o_lo, d_lo));
                _mm256_storeu_ps(p.add(8), _mm256_max_ps(o_hi, d_hi));
            }
            if row < 3 {
                t0 = _mm256_add_ps(t0, da0);
                t1 = _mm256_add_ps(da1, t1);
                t2 = _mm256_add_ps(t2, da2);
                tz = _mm256_add_ps(tz, da3);
            }
        }
    }
}

/// `OCC_RasterizeLargeTriangles` (`+0x5283bf0`) — AVX2+FMA implementation.
/// Eliminates the retail 1.8 KiB stack frame, 60-insn `vpextrd` subtile compaction,
/// and 24-YMM precomputed row spills via `u16::trailing_zeros()` and register row stepping.
#[target_feature(enable = "avx2,fma")]
unsafe fn occ_rasterize_large_avx2(
    tri_indices: *const u16,
    tri_count: i32,
    tri_data: *const u8,
    depth_tile: *mut f32,
    tile_origin: *const [f32; 4],
) {
    if tri_count <= 0 {
        return;
    }
    let orig = unsafe { _mm_loadu_ps(tile_origin.cast()) };
    let tile_x = _mm_shuffle_ps::<0x00>(orig, orig);
    let tile_y = _mm_shuffle_ps::<0x55>(orig, orig);

    let sub_x_base = _mm_add_ps(tile_x, _mm_set_ps(0.5, 0.0, 0.5, 0.0));
    let sub_y_neg = _mm_sub_ps(_mm_set_ps(-0.5, -0.5, -0.0, -0.0), tile_y);

    let sub_x_lo = _mm_add_ps(tile_x, _mm_set_ps(24.0, 16.0, 8.0, 0.0));
    let sub_x_hi = _mm_add_ps(tile_x, _mm_set_ps(32.0, 24.0, 16.0, 8.0));
    let sub_y_lo = _mm_add_ps(tile_y, _mm_set_ps(18.0, 12.0, 6.0, 0.0));
    let sub_y_hi = _mm_add_ps(tile_y, _mm_set_ps(24.0, 18.0, 12.0, 6.0));

    let sign = _mm_set1_ps(-0.0);
    let eight = _mm_set1_ps(8.0);
    let six = _mm_set1_ps(6.0);
    let col_offs256 = _mm256_set_ps(24.0, 16.0, 8.0, 0.0, 24.0, 16.0, 8.0, 0.0);
    let r01_mul = _mm256_set_ps(-1.0, -1.0, -1.0, -1.0, -0.0, -0.0, -0.0, -0.0);
    let r23_mul = _mm256_set_ps(-3.0, -3.0, -3.0, -3.0, -2.0, -2.0, -2.0, -2.0);
    let q01_mul = _mm256_set_ps(1.0, 1.0, 1.0, 1.0, 0.0, 0.0, 0.0, 0.0);
    let q23_mul = _mm256_set_ps(3.0, 3.0, 3.0, 3.0, 2.0, 2.0, 2.0, 2.0);
    let q45_mul = _mm256_set_ps(5.0, 5.0, 5.0, 5.0, 4.0, 4.0, 4.0, 4.0);
    let q67_mul = _mm256_set_ps(7.0, 7.0, 7.0, 7.0, 6.0, 6.0, 6.0, 6.0);

    for i in 0..(tri_count as usize) {
        let tri_idx = unsafe { tri_indices.add(i).read() as usize };
        let tp = unsafe { tri_data.add(tri_idx << 6) };

        let c = unsafe { _mm_loadu_ps(tp.cast()) };
        let a = unsafe { _mm_loadu_ps(tp.add(0x10).cast()) };
        let b = unsafe { _mm_loadu_ps(tp.add(0x20).cast()) };
        let bbox = unsafe { _mm_loadu_ps(tp.add(0x30).cast()) };

        let min_x = _mm_shuffle_ps::<0x00>(bbox, bbox);
        let max_x = _mm_shuffle_ps::<0x55>(bbox, bbox);
        let min_y = _mm_shuffle_ps::<0xaa>(bbox, bbox);
        let max_y = _mm_shuffle_ps::<0xff>(bbox, bbox);

        let col_ok4 = (_mm_movemask_ps(_mm_and_ps(
            _mm_cmp_ps::<_CMP_LT_OS>(min_x, sub_x_hi),
            _mm_cmp_ps::<_CMP_LT_OS>(sub_x_lo, max_x),
        )) & 0x0f) as u16;
        let row_ok4 = _mm_movemask_ps(_mm_and_ps(
            _mm_cmp_ps::<_CMP_LT_OS>(min_y, sub_y_hi),
            _mm_cmp_ps::<_CMP_LT_OS>(sub_y_lo, max_y),
        )) & 0x0f;
        let bbox_mask16 = (col_ok4 | (col_ok4 << 4) | (col_ok4 << 8) | (col_ok4 << 12))
            & ((if row_ok4 & 1 != 0 { 0x000f_u16 } else { 0 })
                | (if row_ok4 & 2 != 0 { 0x00f0_u16 } else { 0 })
                | (if row_ok4 & 4 != 0 { 0x0f00_u16 } else { 0 })
                | (if row_ok4 & 8 != 0 { 0xf000_u16 } else { 0 }));
        if bbox_mask16 == 0 {
            continue;
        }

        let neg_b = _mm_xor_ps(sign, b);
        let neg_a = _mm_xor_ps(sign, a);
        let corner_x = _mm_and_ps(_mm_cmp_ps::<_CMP_LT_OS>(b, neg_b), eight);
        let corner_y = _mm_and_ps(_mm_cmp_ps::<_CMP_NLT_US>(a, neg_a), six);

        let mut corner_e = _mm_mul_ps(b, tile_x);
        corner_e = _mm_fnmadd_ps(a, tile_y, corner_e);
        corner_e = _mm_fnmadd_ps(a, corner_y, corner_e);
        corner_e = _mm_fmadd_ps(b, corner_x, corner_e);

        let step6a = _mm_mul_ps(six, a);
        let step6a256 = _mm256_set_m128(step6a, step6a);
        let ce256 = _mm256_set_m128(corner_e, corner_e);
        let rows01 = _mm256_fmadd_ps(step6a256, r01_mul, ce256);
        let rows23 = _mm256_fmadd_ps(step6a256, r23_mul, ce256);

        let rhs0 = _mm256_fmadd_ps(col_offs256, _mm256_broadcastss_ps(neg_b), _mm256_broadcastss_ps(c));
        let rhs1 = _mm256_fmadd_ps(
            col_offs256,
            _mm256_broadcastss_ps(_mm_shuffle_ps::<0x55>(neg_b, neg_b)),
            _mm256_broadcastss_ps(_mm_shuffle_ps::<0x55>(c, c)),
        );
        let rhs2 = _mm256_fmadd_ps(
            col_offs256,
            _mm256_broadcastss_ps(_mm_shuffle_ps::<0xaa>(neg_b, neg_b)),
            _mm256_broadcastss_ps(_mm_shuffle_ps::<0xaa>(c, c)),
        );

        let hit01 = _mm256_movemask_ps(_mm256_and_ps(
            _mm256_and_ps(
                _mm256_cmp_ps::<_CMP_LT_OS>(_mm256_shuffle_ps::<0x00>(rows01, rows01), rhs0),
                _mm256_cmp_ps::<_CMP_LT_OS>(_mm256_shuffle_ps::<0x55>(rows01, rows01), rhs1),
            ),
            _mm256_cmp_ps::<_CMP_LT_OS>(_mm256_shuffle_ps::<0xaa>(rows01, rows01), rhs2),
        )) as u16;
        let hit23 = _mm256_movemask_ps(_mm256_and_ps(
            _mm256_and_ps(
                _mm256_cmp_ps::<_CMP_LT_OS>(_mm256_shuffle_ps::<0x00>(rows23, rows23), rhs0),
                _mm256_cmp_ps::<_CMP_LT_OS>(_mm256_shuffle_ps::<0x55>(rows23, rows23), rhs1),
            ),
            _mm256_cmp_ps::<_CMP_LT_OS>(_mm256_shuffle_ps::<0xaa>(rows23, rows23), rhs2),
        )) as u16;

        let mut active_mask = (hit01 | (hit23 << 8)) & bbox_mask16;
        if active_mask == 0 {
            continue;
        }

        // Compute row-0 subpixel quad offsets and per-row increments once per triangle.
        let r0_e0 = _mm_fmadd_ps(sub_y_neg, _mm_shuffle_ps::<0x00>(a, a), _mm_mul_ps(sub_x_base, _mm_shuffle_ps::<0x00>(b, b)));
        let r0_e1 = _mm_fmadd_ps(sub_y_neg, _mm_shuffle_ps::<0x55>(a, a), _mm_mul_ps(sub_x_base, _mm_shuffle_ps::<0x55>(b, b)));
        let r0_e2 = _mm_fmadd_ps(sub_y_neg, _mm_shuffle_ps::<0xaa>(a, a), _mm_mul_ps(sub_x_base, _mm_shuffle_ps::<0xaa>(b, b)));
        let r0_zz = _mm_fmadd_ps(sub_y_neg, _mm_shuffle_ps::<0xff>(a, a), _mm_mul_ps(sub_x_base, _mm_shuffle_ps::<0xff>(b, b)));

        let da0 = _mm_shuffle_ps::<0x00>(neg_a, neg_a);
        let da1 = _mm_shuffle_ps::<0x55>(neg_a, neg_a);
        let da2 = _mm_shuffle_ps::<0xaa>(neg_a, neg_a);
        let da3 = _mm_shuffle_ps::<0xff>(neg_a, neg_a);

        let neg_b256 = _mm256_set_m128(neg_b, neg_b);

        while active_mask != 0 {
            let sub = active_mask.trailing_zeros() as usize;
            active_mask &= active_mask - 1;
            let sx = sub & 3;
            let sy = sub >> 2;

            let sub_ox = _mm_set1_ps((sx * 8) as f32);
            let sub_oy = _mm_set1_ps((sy * 6) as f32);
            let sub_base_128 = _mm_fnmadd_ps(sub_ox, b, _mm_fmadd_ps(a, sub_oy, c));
            let sub_base = _mm256_set_m128(sub_base_128, sub_base_128);

            let q01 = _mm256_fmadd_ps(neg_b256, q01_mul, sub_base);
            let q23 = _mm256_fmadd_ps(neg_b256, q23_mul, sub_base);
            let q45 = _mm256_fmadd_ps(neg_b256, q45_mul, sub_base);
            let q67 = _mm256_fmadd_ps(neg_b256, q67_mul, sub_base);

            let e0_0 = _mm256_shuffle_ps::<0x00>(q01, q01);
            let e1_0 = _mm256_shuffle_ps::<0x55>(q01, q01);
            let e2_0 = _mm256_shuffle_ps::<0xaa>(q01, q01);
            let zz_0 = _mm256_shuffle_ps::<0xff>(q01, q01);

            let e0_1 = _mm256_shuffle_ps::<0x00>(q23, q23);
            let e1_1 = _mm256_shuffle_ps::<0x55>(q23, q23);
            let e2_1 = _mm256_shuffle_ps::<0xaa>(q23, q23);
            let zz_1 = _mm256_shuffle_ps::<0xff>(q23, q23);

            let e0_2 = _mm256_shuffle_ps::<0x00>(q45, q45);
            let e1_2 = _mm256_shuffle_ps::<0x55>(q45, q45);
            let e2_2 = _mm256_shuffle_ps::<0xaa>(q45, q45);
            let zz_2 = _mm256_shuffle_ps::<0xff>(q45, q45);

            let e0_3 = _mm256_shuffle_ps::<0x00>(q67, q67);
            let e1_3 = _mm256_shuffle_ps::<0x55>(q67, q67);
            let e2_3 = _mm256_shuffle_ps::<0xaa>(q67, q67);
            let zz_3 = _mm256_shuffle_ps::<0xff>(q67, q67);

            let sub_ptr = unsafe { depth_tile.add(sy * 768 + sx * 32) };
            let mut cur_e0 = r0_e0;
            let mut cur_e1 = r0_e1;
            let mut cur_e2 = r0_e2;
            let mut cur_zz = r0_zz;

            for row in 0..6usize {
                let re0 = _mm256_set_m128(cur_e0, cur_e0);
                let re1 = _mm256_set_m128(cur_e1, cur_e1);
                let re2 = _mm256_set_m128(cur_e2, cur_e2);
                let rzz = _mm256_set_m128(cur_zz, cur_zz);

                let row_ptr = unsafe { sub_ptr.add(row * 128) };

                macro_rules! raster_chunk8 {
                    ($off:expr, $e0:expr, $e1:expr, $e2:expr, $zz:expr) => {{
                        let m = _mm256_and_ps(
                            _mm256_and_ps(
                                _mm256_cmp_ps::<_CMP_LT_OS>(re0, $e0),
                                _mm256_cmp_ps::<_CMP_LT_OS>(re1, $e1),
                            ),
                            _mm256_cmp_ps::<_CMP_LT_OS>(re2, $e2),
                        );
                        let d = _mm256_and_ps(m, _mm256_sub_ps($zz, rzz));
                        let p = unsafe { row_ptr.add($off) };
                        let old = unsafe { _mm256_loadu_ps(p) };
                        unsafe { _mm256_storeu_ps(p, _mm256_max_ps(old, d)) };
                    }};
                }

                raster_chunk8!(0, e0_0, e1_0, e2_0, zz_0);
                raster_chunk8!(8, e0_1, e1_1, e2_1, zz_1);
                raster_chunk8!(16, e0_2, e1_2, e2_2, zz_2);
                raster_chunk8!(24, e0_3, e1_3, e2_3, zz_3);

                if row < 5 {
                    cur_e0 = _mm_add_ps(cur_e0, da0);
                    cur_e1 = _mm_add_ps(cur_e1, da1);
                    cur_e2 = _mm_add_ps(cur_e2, da2);
                    cur_zz = _mm_add_ps(cur_zz, da3);
                }
            }
        }
    }
}

#[target_feature(enable = "avx2,fma")]
unsafe extern "win64" fn entry_transform_and_bin_mesh_avx2(
    graph: *mut u8,
    verts_in: *const [f32; 4],
    indices: *const u8,
    index_count: i32,
    vert_count: i32,
    clip_flag: u8,
) {
    unsafe {
        occ_transform_and_bin_mesh_avx2(graph, verts_in, indices, index_count, vert_count, clip_flag);
    }
}

#[target_feature(enable = "avx2,fma")]
unsafe extern "win64" fn entry_setup_and_bin_triangle_avx2(
    graph: *mut u8,
    v0_ptr: *const [f32; 4],
    v1_ptr: *const [f32; 4],
    v2_ptr: *const [f32; 4],
    tri_out_base: *mut u8,
    local_tri_idx: i32,
    base_tri_idx: i32,
) -> u64 {
    let (v0, v1, v2) = unsafe {
        (
            _mm_loadu_ps(v0_ptr.cast()),
            _mm_loadu_ps(v1_ptr.cast()),
            _mm_loadu_ps(v2_ptr.cast()),
        )
    };
    setup_and_bin_triangle_avx2!(graph, v0, v1, v2, tri_out_base, local_tri_idx, base_tri_idx)
}

#[target_feature(enable = "avx2,fma")]
unsafe extern "win64" fn entry_rasterize_small_avx2(
    tri_indices: *const u16,
    tri_count: u32,
    tri_data: *const u8,
    depth_tile: *mut f32,
    tile_origin: *const [f32; 4],
) {
    unsafe {
        occ_rasterize_small_avx2(tri_indices, tri_count, tri_data, depth_tile, tile_origin);
    }
}

#[target_feature(enable = "avx2,fma")]
unsafe extern "win64" fn entry_rasterize_large_avx2(
    tri_indices: *const u16,
    tri_count: i32,
    tri_data: *const u8,
    depth_tile: *mut f32,
    tile_origin: *const [f32; 4],
) {
    unsafe {
        occ_rasterize_large_avx2(tri_indices, tri_count, tri_data, depth_tile, tile_origin);
    }
}

/// Troca as quatro funções, cada uma só se os bytes do começo forem os esperados.
///
/// # Safety
/// `base` é a imagem de `size` bytes já mapeada e nenhuma thread do jogo roda ainda.
pub unsafe fn install(base: usize, size: usize) {
    if std::env::var("LARP_OCCLUSION").is_ok_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no")) {
        tracing::info!("oclusão: LARP_OCCLUSION=0, as funções do jogo ficam");
        return;
    }
    if !std::arch::is_x86_feature_detected!("avx2") || !std::arch::is_x86_feature_detected!("fma") {
        tracing::warn!("oclusão: processador sem AVX2+FMA, as funções do jogo ficam");
        return;
    }
    IMAGE_BASE.store(base, Relaxed);
    let targets: [(&str, usize, &[u8], usize); 4] = [
        ("TransformAndBinMesh", OCC_TRANSFORM_AND_BIN_MESH_RVA, OCC_TRANSFORM_AND_BIN_MESH_PROLOGUE, entry_transform_and_bin_mesh_avx2 as *const () as usize),
        ("SetupAndBinTriangle", OCC_SETUP_AND_BIN_TRIANGLE_RVA, OCC_SETUP_AND_BIN_TRIANGLE_PROLOGUE, entry_setup_and_bin_triangle_avx2 as *const () as usize),
        ("RasterizeSmallTriangles", OCC_RASTERIZE_SMALL_RVA, OCC_RASTERIZE_SMALL_PROLOGUE, entry_rasterize_small_avx2 as *const () as usize),
        ("RasterizeLargeTriangles", OCC_RASTERIZE_LARGE_RVA, OCC_RASTERIZE_LARGE_PROLOGUE, entry_rasterize_large_avx2 as *const () as usize),
    ];
    let mut replaced = 0;
    for (name, rva, prologue, hook) in targets {
        // SAFETY: dentro da imagem mapeada, conferido na primeira parte da condição.
        if rva + prologue.len() > size || unsafe { std::slice::from_raw_parts((base + rva) as *const u8, prologue.len()) } != prologue {
            tracing::warn!(name, "oclusão: código do jogo diferente em {rva:#x}, função mantida");
            continue;
        }
        // SAFETY: começo da função conferido acima; o substituto tem a mesma assinatura win64.
        match unsafe { larp_loader::replace(base + rva, &prologue[..5], hook) } {
            Ok(()) => replaced += 1,
            Err(e) => tracing::warn!(name, "oclusão: função mantida: {e}"),
        }
    }
    tracing::info!(replaced, "oclusão: funções do jogo trocadas (LARP_OCCLUSION=0 desliga)");
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Total byte size of a `CPreScanGraph` instance covering header + 12 tile lists + 0x700 tris.
    const GRAPH_BYTES: usize = GRAPH_TRI_BUFFER_OFF + (MAX_BATCH_TRIS as usize) * 64 + 0x40;

    struct Rng(u64);
    impl Rng {
        fn new(seed: u64) -> Self {
            Self(seed)
        }
        fn next_u64(&mut self) -> u64 {
            let mut x = self.0;
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            self.0 = x;
            x
        }
        fn next_u32(&mut self) -> u32 {
            (self.next_u64() >> 16) as u32
        }
        fn f32_range(&mut self, lo: f32, hi: f32) -> f32 {
            let u = (self.next_u32() as f32) / (u32::MAX as f32);
            lo + u * (hi - lo)
        }
    }

    fn init_graph(buf: &mut [u8], flags: u32, z_thresh: f32) {
        buf.fill(0);
        // Initialize counts_small[0..12] = 0x6ff (grows down from top of 0x700-entry tile list).
        for t in 0..12usize {
            let off = GRAPH_COUNTS_SMALL_OFF + t * 4;
            buf[off..off + 4].copy_from_slice(&0x6ff_i32.to_le_bytes());
        }
        buf[GRAPH_Z_THRESH_OFF..GRAPH_Z_THRESH_OFF + 4].copy_from_slice(&z_thresh.to_le_bytes());
        buf[GRAPH_FLAGS_OFF..GRAPH_FLAGS_OFF + 4].copy_from_slice(&flags.to_le_bytes());
    }

    fn write_matrix(buf: &mut [u8], mat: [[f32; 4]; 4], z_scale: f32) {
        for r in 0..4 {
            for c in 0..4 {
                let off = GRAPH_MATRIX_OFF + (r * 4 + c) * 4;
                buf[off..off + 4].copy_from_slice(&mat[r][c].to_le_bytes());
            }
        }
        buf[GRAPH_Z_SCALE_OFF..GRAPH_Z_SCALE_OFF + 4].copy_from_slice(&z_scale.to_le_bytes());
    }

    #[test]
    fn synthetic_setup_bin_and_rasterize_smoke() {
        let mut graph = vec![0u8; GRAPH_BYTES];
        init_graph(&mut graph, 0x7, 100.0);

        // Large front-facing triangle in tile (0,0) covering x in [2..20], y in [2..16].
        let v0 = [2.0f32, 2.0, 2.0, 1.0];
        let v1 = [10.0f32, 16.0, 2.0, 1.0];
        let v2 = [20.0f32, 2.0, 2.0, 1.0];
        let tri_buf = unsafe { graph.as_mut_ptr().add(GRAPH_TRI_BUFFER_OFF) };
        let res = unsafe { entry_setup_and_bin_triangle_avx2(
            graph.as_mut_ptr(),
            &v0,
            &v1,
            &v2,
            tri_buf,
            0,
            0,
        ) };
        assert_eq!(res, 1, "front-facing large triangle must be binned");
        let cnt0 = i32::from_le_bytes(graph[0..4].try_into().unwrap());
        assert_eq!(cnt0, 1, "tile 0 large count must increment");

        let mut depth = vec![0.0f32; 3072];
        let tile_origin = [0.0f32, 0.0, 0.0, 0.0];
        let indices = [0u16];
        unsafe { entry_rasterize_large_avx2(
            indices.as_ptr(),
            1,
            unsafe { graph.as_ptr().add(GRAPH_TRI_BUFFER_OFF) },
            depth.as_mut_ptr(),
            &tile_origin,
        ) };
        let written = depth.iter().filter(|&&d| d > 0.0).count();
        assert!(written > 50, "expected rasterized pixels > 50, got {written}");
        // Verify written depth matches ~1/z = 0.5.
        for &d in &depth {
            if d > 0.0 {
                assert!((d - 0.5).abs() < 1e-4, "unexpected depth {d}");
            }
        }

        // Small front-facing triangle (extent <= 4.0) goes to small list (counts_small decrements from 0x6ff).
        let sv0 = [5.0f32, 5.0, 1.25, 1.0];
        let sv1 = [6.5f32, 8.0, 1.25, 1.0];
        let sv2 = [8.0f32, 5.0, 1.25, 1.0];
        let sres = unsafe { entry_setup_and_bin_triangle_avx2(
            graph.as_mut_ptr(),
            &sv0,
            &sv1,
            &sv2,
            tri_buf,
            1,
            0,
        ) };
        assert_eq!(sres, 1, "front-facing small triangle must be binned");
        let scnt0 = i32::from_le_bytes(graph[GRAPH_COUNTS_SMALL_OFF..GRAPH_COUNTS_SMALL_OFF + 4].try_into().unwrap());
        assert_eq!(scnt0, 0x6fe, "tile 0 small count must decrement from 0x6ff to 0x6fe");

        let mut depth_s = vec![0.0f32; 3072];
        let sindices = [1u16];
        unsafe { entry_rasterize_small_avx2(
            sindices.as_ptr(),
            1,
            unsafe { graph.as_ptr().add(GRAPH_TRI_BUFFER_OFF) },
            depth_s.as_mut_ptr(),
            &tile_origin,
        ) };
        let swritten = depth_s.iter().filter(|&&d| d > 0.0).count();
        assert!(swritten > 5, "expected small rasterized pixels > 5, got {swritten}");
        for &d in &depth_s {
            if d > 0.0 {
                assert!((d - 0.8).abs() < 1e-4, "unexpected small depth {d}");
            }
        }
    }

    #[test]
    fn synthetic_transform_and_bin_mesh_cap_and_cull() {
        let mut graph = vec![0u8; GRAPH_BYTES];
        init_graph(&mut graph, 0x7, 50.0);
        // Identity-like projection: x' = x, y' = y, z' = z * 1.0, w' = 1.0.
        write_matrix(
            &mut graph,
            [
                [1.0, 0.0, 0.0, 0.0],
                [0.0, 1.0, 0.0, 0.0],
                [0.0, 0.0, 1.0, 0.0],
                [0.0, 0.0, 0.0, 1.0],
            ],
            1.0,
        );
        let verts = [
            [4.0f32, 4.0, 2.0, 1.0],
            [20.0, 4.0, 2.0, 1.0],
            [12.0, 18.0, 2.0, 1.0],
            // Back-facing / degenerate vertices
            [4.0, 4.0, 2.0, 1.0],
            [12.0, 18.0, 2.0, 1.0],
            [20.0, 4.0, 2.0, 1.0],
        ];
        let indices: [u8; 6] = [0, 1, 2, 3, 4, 5];
        unsafe { entry_transform_and_bin_mesh_avx2(
            graph.as_mut_ptr(),
            verts.as_ptr(),
            indices.as_ptr(),
            6,
            6,
            0,
        ) };
        let emitted = i32::from_le_bytes(graph[GRAPH_TRI_COUNT_OFF..GRAPH_TRI_COUNT_OFF + 4].try_into().unwrap());
        assert_eq!(emitted, 1, "only front-facing triangle should be emitted");

        // Verify base_tri_idx > 0x6fd early-out.
        graph[GRAPH_TRI_COUNT_OFF..GRAPH_TRI_COUNT_OFF + 4].copy_from_slice(&0x6fe_i32.to_le_bytes());
        unsafe { entry_transform_and_bin_mesh_avx2(
            graph.as_mut_ptr(),
            verts.as_ptr(),
            indices.as_ptr(),
            6,
            6,
            0,
        ) };
        let after_cap = i32::from_le_bytes(graph[GRAPH_TRI_COUNT_OFF..GRAPH_TRI_COUNT_OFF + 4].try_into().unwrap());
        assert_eq!(after_cap, 0x6fe, "must early-out when tri_count > 0x6fd");
    }
}
