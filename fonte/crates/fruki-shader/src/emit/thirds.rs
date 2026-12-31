//! Three numbers to every point of a picture, at the right place in pictures of more than 5,592,405 points.
//!
//! What a ray hit lies in one long list, three numbers to a ray. The title reckons a ray's place there with floats, `u32((x + y * width) * 3.0)`, and
//! those hold every whole number up to 2^24 alone. A ray for each point of a picture of 3840x2160 goes past that from row 1456 on: there the
//! place is rounded, the rays next to each other write over each other's numbers, and the reflections break off along a straight line. The console's
//! rays are fewer, so it never comes that far.
//!
//! Rounded, such a place is at most one beside the right one up to 2^25, and the right one is a multiple of three: so it is the multiple of three
//! next to it. Up to 2^24 nothing changes. All programs that write such a list and all that read it go by this, or none may. Those we wrote
//! ourselves have the same in `shaders/replace/thirds.hlsli`.

use super::{Container, by_hash};

/// The programs, and where each makes a whole number of that place (`v_cvt_u32_f32`).
const PLACES: [(u64, usize); 31] = [
    (0x0494_59e0_c78e_0d50, 0x0ba0), // CS_RayPrePass_Water
    (0x06bb_6e72_8c7c_99bf, 0x03dc), // CS_RayMiss
    (0x0873_f80d_d84a_3c5c, 0x032c), // CS_RaytraceShadows_Mixed
    (0x08e5_0a38_1bf0_a55d, 0x6bd0), // CS_RaytraceVBuffer_RayBinning_ShaderBinning_Shared
    (0x0fa0_a1fc_b90a_8d21, 0x6cb0), // CS_RaytraceVBuffer_ShaderBinning
    (0x1127_6d0c_8bbe_180a, 0x16a4), // CS_RayPrePass_Water_SSR
    (0x130d_3d04_172e_5456, 0x04b4), // CS_ResolveScreenSpace
    (0x381b_0f53_73ee_35d4, 0x0210), // CS_ResolveVBuffer
    (0x381e_f164_94cc_782d, 0xd470), // CS_RaytraceVBuffer_ShaderBinning_WithFar
    (0x3b91_b8b7_fbd3_6f87, 0x0190), // CS_ResolveGBuffer_Water
    (0x41d9_4341_5588_0e8a, 0x5de8), // CS_RaytraceVBuffer_RayBinning_ShaderBinning_Mixed
    (0x47c4_6db3_87f3_0d7e, 0x1f60), // CS_DeferredGather_Shared_Wave32
    (0x4be5_9685_cba3_5bdf, 0x0554), // CS_ResolveScreenSpace_GBufferSSR
    (0x51ad_a146_938b_49a2, 0x032c), // CS_RaytraceShadows_Shared
    (0x526c_8481_8961_beb6, 0x1bf8), // CS_RaytraceVBuffer_Voxels
    (0x6254_3c14_e97e_7ed7, 0x07b8), // CS_DeferredGather_Fallback
    (0x645f_9200_02a6_a43f, 0x1b38), // CS_DeferredGather_Mixed_Wave32
    (0x697f_2629_f7dc_5be0, 0x1b20), // CS_RaytraceVBuffer_Voxels_RayBinning
    (0x6d7f_e774_5ab9_c6d8, 0xb400), // CS_RaytraceVBuffer_RayBinning_ShaderBinning_Mixed_WithFar
    (0x7168_dd78_1ca7_efb9, 0x2d44), // CS_RayPrePass_Opaque_SSR
    (0x89ed_0b98_1f99_573c, 0x0840), // CS_ResolveVolumetrics
    (0x8e5d_070d_8d47_93ea, 0xd378), // CS_RaytraceVBuffer_RayBinning_ShaderBinning_Shared_WithFar
    (0xa647_8bc7_f371_1c07, 0x0190), // CS_ResolveGBuffer_Opaque
    (0xbb85_ae39_b748_72a7, 0x0190), // CS_ResolveGBuffer_Alpha
    (0xbe1e_7049_f0bd_75d0, 0x1b40), // CS_DeferredGather_Shared
    (0xc446_97c4_f620_d86e, 0x1b40), // CS_DeferredGather_Mixed
    (0xd1dd_30f4_25ea_54d4, 0x0388), // CS_ResolveVBuffer
    (0xd2b1_69b8_2f67_ec5b, 0x0f30), // CS_RayPrePass_Alpha
    (0xedb8_e662_37fc_38e6, 0x1680), // CS_RayPrePass_Alpha_SSR
    (0xf8f7_1293_0c60_6707, 0x00ac), // CS_DeferredFallback_BVH
    (0xfd83_93c7_f4e0_e3da, 0x2230), // CS_RayPrePass_Opaque
];

/// Where program `c` reckons such a place.
pub(super) fn place(c: &Container) -> Option<usize> {
    let hash = by_hash::hash(c);
    PLACES.iter().find(|p| p.0 == hash).map(|p| p.1)
}

/// Whether program `hash` is one of them.
pub fn has_thirds(hash: u64) -> bool {
    PLACES.iter().any(|p| p.0 == hash)
}
