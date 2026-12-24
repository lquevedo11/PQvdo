// The entries of `by_hash::RAW_REFLECTIONS`: data only, as `by_hash::CODE`'s. The title's own smoothing of its ray-traced reflections, left out
// while DLSS Ray Reconstruction makes the picture (it wants the rays as they came). Each program reads a word of the renderer's
// (`hustler-pc`'s `render/upscaler/rays.rs`): 31 then, else 0, and by 0 each computes what the title has it compute.
//
// From LarpSandwich, after Foxhound's beer 0.13.0 and Fidelity's `rr/raw.rs` (GPL-3.0-or-later). Two of LarpSandwich's programs are not here:
// the material mask (f0c91b4d2578f5bf) is written by hand in `shaders/replace`, and the water's ray pre-passes keep the title's sampling.
&[
    // Raw reflections: SpatialFilter_Std (63381c3250b287fa), SpatialFilter (ff6fdf23ce0b9048),
    // and CS_TemporalResolve2_Opaque_FrameStatistics (71883e40620a567a) while DLSS-RR takes the frames.
    // Must stay after the tiles rules above because they overlap the tiles' head s_nop padding.
    Code {
        len: 5504,
        fnv: 0x5760_82ff_a6c8_171c,
        from: 0x1c,
        to: 0x20,
        every_host: true,
        words: &[
            0xBEE1_0306, // 1c s_mov_b32 s97, s6: the word (s_nop, the tiles' rule's)
        ],
    },
    Code {
        len: 5504,
        fnv: 0x5760_82ff_a6c8_171c,
        from: 0x728,
        to: 0x738,
        every_host: true,
        words: &[
            0x2C40_4061, // 728 v_lshrrev_b32 v32, s97, v32: no neighbour's sample
            0xBE98_047E, // 72c s_mov_b64 s[24:25], exec (the title's 0x728)
            0x7DA4_4080, // 730 v_cmpx_eq_u32 exec, 0, v32 (0x72c)
            0xBF88_0009, // 734 s_cbranch_execz 0x75c (0x730; s_waitcnt lgkmcnt(0))
        ],
    },
    Code {
        len: 14336,
        fnv: 0x0af3_8db4_05c5_9ec3,
        from: 0x1c,
        to: 0x20,
        every_host: true,
        words: &[
            0xBEE1_0306, // 1c s_mov_b32 s97, s6: the word (s_nop, the tiles' rule's)
        ],
    },
    Code {
        len: 14336,
        fnv: 0x0af3_8db4_05c5_9ec3,
        from: 0x2864,
        to: 0x2874,
        every_host: true,
        words: &[
            0x2C22_2261, // 2864 v_lshrrev_b32 v17, s97, v17: no neighbour's sample
            0xBEAA_047E, // 2868 s_mov_b64 s[42:43], exec (the title's 0x2864)
            0x7DA4_2280, // 286c v_cmpx_eq_u32 exec, 0, v17 (0x2868)
            0xBF88_0009, // 2870 s_cbranch_execz 0x2898 (0x286c; s_waitcnt lgkmcnt(0))
        ],
    },
    Code {
        len: 5504,
        fnv: 0x5760_82ff_a6c8_171c,
        from: 0x20,
        to: 0x28,
        every_host: true,
        words: &[
            0xBF06_8006, // 20 s_cmp_eq_u32 s6, 0: the word (s_nop, the tiles' rule's)
            0x85E4_80C1, // 24 s_cselect_b64 s[100:101], -1, 0 (s_nop)
        ],
    },
    Code {
        len: 5504,
        fnv: 0x5760_82ff_a6c8_171c,
        from: 0x694,
        to: 0x698,
        every_host: true,
        words: &[
            0x7E70_0264, // 694 v_mov_b32 v56, s100: the mark (v_nop)
        ],
    },
    Code {
        len: 5504,
        fnv: 0x5760_82ff_a6c8_171c,
        from: 0x738,
        to: 0x73c,
        every_host: true,
        words: &[
            0x7E70_02C1, // 738 v_mov_b32 v56, -1: a ray of its own (s_nop)
        ],
    },
    Code {
        len: 5504,
        fnv: 0x5760_82ff_a6c8_171c,
        from: 0x10fc,
        to: 0x1100,
        every_host: true,
        words: &[
            0x7E0E_0338, // 10fc v_mov_b32 v7, v56 (v_mov_b32 v7, 1)
        ],
    },
    Code {
        len: 5504,
        fnv: 0x5760_82ff_a6c8_171c,
        from: 0x1294,
        to: 0x1298,
        every_host: true,
        words: &[
            0x360E_0E64, // 1294 v_and_b32 v7, s100, v7: a neighbour's distance (s_nop)
        ],
    },
    Code {
        len: 14336,
        fnv: 0x0af3_8db4_05c5_9ec3,
        from: 0x20,
        to: 0x28,
        every_host: true,
        words: &[
            0xBF06_8006, // 20 s_cmp_eq_u32 s6, 0: the word (s_nop, the tiles' rule's)
            0x85E4_80C1, // 24 s_cselect_b64 s[100:101], -1, 0 (s_nop)
        ],
    },
    Code {
        len: 14336,
        fnv: 0x0af3_8db4_05c5_9ec3,
        from: 0x2810,
        to: 0x2814,
        every_host: true,
        words: &[
            0x7E84_0264, // 2810 v_mov_b32 v66, s100: the mark (v_nop)
        ],
    },
    Code {
        len: 14336,
        fnv: 0x0af3_8db4_05c5_9ec3,
        from: 0x2874,
        to: 0x2878,
        every_host: true,
        words: &[
            0x7E84_02C1, // 2874 v_mov_b32 v66, -1: a ray of its own (s_nop)
        ],
    },
    Code {
        len: 14336,
        fnv: 0x0af3_8db4_05c5_9ec3,
        from: 0x338c,
        to: 0x3390,
        every_host: true,
        words: &[
            0x7E14_0342, // 338c v_mov_b32 v10, v66 (v_mov_b32 v10, 1)
        ],
    },
    Code {
        len: 14336,
        fnv: 0x0af3_8db4_05c5_9ec3,
        from: 0x3524,
        to: 0x3528,
        every_host: true,
        words: &[
            0x3614_1464, // 3524 v_and_b32 v10, s100, v10: a neighbour's distance (s_nop)
        ],
    },
    // Raw reflections at GI Ultra. Resolved directly (`apps/larp`'s `ultra_reflections`), the
    // reflections traced at the screen's resolution go through neither the two filters above nor
    // the resolve below (71883e40620a567a): the title runs
    // CS_TemporalResolveOpaque_FrameStatistics (4031c6c05fa7ec48) in its place, then
    // BilateralBlur (dce085c07b9414b6), the log of a run of December 19 at tier 3 shows, the
    // resolve first. Each has a rule here that reads the same word as the three above, kept in
    // `s97` (which neither program names) as it is entered.
    //
    // 4031c6c05fa7ec48, the resolve. A group is 8 x 8 pixels, and a pixel reads a signed number,
    // `v10`, at its own position (0x328: table 1's dword 40, t397). At 0 the pixel has no
    // reflection (0x334). Otherwise `|v10|` is a view depth: the history is looked up where the
    // point at that depth on the pixel's view ray falls in the last frame (0x10e4-0x1110), the
    // reflected point's mirror image. Below 0 it marks a pixel with a ray this frame (0x364,
    // `s[20:21]`). The pixel stores `current + (history - current) * w` for each of its colour's
    // three numbers (0x1ea0-0x1eb4), where `w`, `v13` (0x1e98), is `1 - 1 / n` for `n` frames
    // kept (0x1e7c-0x1e94, `v11`) at a pixel with a ray this frame, and 1.0 or 0.9 at one without
    // (0x1e48-0x1e70: the history alone, or nearly).
    //
    // The rule: `1 - 1 / n` is shifted right by `s97` where it is made (0x1e94). It is a positive
    // float, so by 31 it is 0.0 and a pixel with a ray this frame stores that ray's colour. The
    // 0.9 becomes `s98` (which neither program names) in place of the literal, so the seven
    // instructions after it move up a word and the shift takes the last. A pixel without a ray
    // this frame keeps the history, as the title has it: it has nothing else. The word is at
    // dword 7, `s7` as the program is entered: this program reads dword 6 (`s6` at 0x1080, the
    // title's argument), and writes `s7` at 0x38 before anything reads it. The two moves stand in
    // the first of the two `v_nop` of three words the program starts with.
    //
    // dce085c07b9414b6, the blur. A pixel whose packed word (table 1's dword 24, `.y`) is not 0
    // (0x100) reads a colour (0x11c: t389, the register the resolve reads its colour from) and
    // stores it, or a weighted mean of it and its neighbours' (0x24c-0x724), to u31 or u36, the
    // registers the resolve stores to (0x848, 0x864). It takes the mean where bit 2 of the word
    // is clear (0x110-0x124), a 7-bit value read at table 1's dword 8 is above the title's
    // threshold (0x144-0x164) and the fourth number read at dword 32 is above about 0.03
    // (0x17c-0x194); otherwise it branches to the store (0x788) with the colour as it read it.
    //
    // The rule: the bit is `or`ed with `s97` where it is tested (0x110), so by 31 no pixel takes
    // the mean and each stores the colour it read; by 0 the test is the title's. The
    // `s_waitcnt` at 0x118, a no-op in translation, makes room: the `s_mov_b64` before it moves
    // down a word. The word is at dword 6, as for the three above: the program writes `s6` at
    // 0x1c before anything reads it. `s97` is made in the first of the program's two `v_nop` of
    // three words.
    //
    // 4031c6c05fa7ec48.
    Code {
        len: 8768,
        fnv: 0xe827_beb1_db4e_c962,
        from: 0x0,
        to: 0xc,
        every_host: true,
        words: &[
            0xBEE1_0307, // 0 s_mov_b32 s97, s7: the word (v_nop, three words)
            0xBEE2_03FF, // 4 s_mov_b32 s98, 0.9
            0x3F66_6666,
        ],
    },
    Code {
        len: 8768,
        fnv: 0xe827_beb1_db4e_c962,
        from: 0x1e70,
        to: 0x1e98,
        every_host: true,
        words: &[
            0xD501_0004, // 1e70 v_cndmask_b32 v4, 1.0, s98, s[4:5] (lit(0x3f666666))
            0x0010_C4F2,
            0x0E12_1909, // 1e78 v_mul_legacy_f32 v9, v9, v12 (0x1e7c)
            0x0818_0F10, // 1e7c v_sub_f32 v12, v16, v7 (0x1e80)
            0x2012_12F2, // 1e80 v_max_f32 v9, 1.0, v9 (0x1e84)
            0x7E12_1109, // 1e84 v_cvt_i32_f32 v9, v9 (0x1e88)
            0x7E16_0B09, // 1e88 v_cvt_f32_i32 v11, v9 (0x1e8c)
            0x7E16_570B, // 1e8c v_rcp_iflag_f32 v11, v11 (0x1e90)
            0x0816_16F2, // 1e90 v_sub_f32 v11, 1.0, v11 (0x1e94)
            0x2C16_1661, // 1e94 v_lshrrev_b32 v11, s97, v11: no earlier frame mixed in
        ],
    },
    // dce085c07b9414b6.
    Code {
        len: 2304,
        fnv: 0x6721_298c_9635_0f88,
        from: 0x0,
        to: 0xc,
        every_host: true,
        words: &[
            0xBEE1_0306, // 0 s_mov_b32 s97, s6: the word (v_nop, three words)
            0xBF80_0000, // 4 s_nop 0
            0xBF80_0000, // 8 s_nop 0
        ],
    },
    Code {
        len: 2304,
        fnv: 0x6721_298c_9635_0f88,
        from: 0x110,
        to: 0x11c,
        every_host: true,
        words: &[
            0xD771_0002, // 110 v_and_or_b32 v2, v2, 4, s97 (v_and_b32 v2, 4, v2): no mean taken
            0x0185_0902,
            0xBEB4_047E, // 118 s_mov_b64 s[52:53], exec (0x114; s_waitcnt lgkmcnt(0))
        ],
    },
    // Raw reflections at GI Ultra, from the rays on: six programs before and beside the resolve,
    // where Foxhound's beer 0.13.0 changes them for its raw reflections (`beer-shader`'s
    // `emit::raw_program`), here as rules of the title's code. Each is given the word the other
    // five raw programs are given (`larp_gpu`'s `rr_raw`) only where each pixel's reflection is
    // its own (GI Ultra, resolved directly): 31 while Ray Reconstruction takes the frames, else 0,
    // and 0 at every other tier, where each computes what the title has it compute. None reads
    // user-data dword 7, so the word is there: `s7` as a program is entered, kept in `s97` (which
    // none of them names) in the first of the two `v_nop` of three words each starts with, before
    // anything writes `s7`. The log of a run of December 19 names four of them at tier 3 (the cull
    // and the SSR pre-pass at tier 2 too, where they are given 0); it does not watch the material
    // mask or the opaque pre-pass.
    //
    // 03e3e26783a5799b, CS_RayBudgeting_Cull_RayBinning (once a layer, opaque, glass and water:
    // the layer in `s6`, beer's notes). A pixel with a reflection to trace (`v21`, set at
    // 0xa08) stays in EXEC at 0xa3c, and is given a ray this frame where `v20` is not 0
    // (0xa4c): the title's pick, by the pixel's class in `v12`, of all four pixels of each 2x2
    // block, three, two or one, turning with the frame (0x990-0xa00). The others are filled
    // from their neighbours' rays. Nothing else reads `v20`.
    //
    // The rule: `v20` is `or`ed with `s97` in the `s_waitcnt` before the two tests (0xa38, a
    // no-op in translation). By 31 every such pixel is given a ray, as beer's host mask 0x444
    // has it for the three layers; by 0 the pick is the title's.
    //
    // 03e3e26783a5799b.
    Code {
        len: 3456,
        fnv: 0xeb2a_d04b_8505_73f6,
        from: 0x0,
        to: 0xc,
        every_host: true,
        words: &[
            0xBEE1_0307, // 0 s_mov_b32 s97, s7: the word (v_nop, three words)
        ],
    },
    Code {
        len: 3456,
        fnv: 0xeb2a_d04b_8505_73f6,
        from: 0xa38,
        to: 0xa3c,
        every_host: true,
        words: &[
            0x3828_2861, // a38 v_or_b32 v20, s97, v20: a ray for every pixel (s_waitcnt lgkmcnt(0))
        ],
    },
    // 7168dd781ca7efb9, CS_RayPrePass_Opaque_SSR, and fd8393c7f4e0e3da, the opaque ray
    // pre-pass (beer's name): the sample cycle. Offsets 7168dd781ca7efb9's, fd8393c7f4e0e3da's
    // in brackets. A pixel reads its ray's numbers from a table of 128 x 128 at the texel
    // `(x & 127) | (y & 127) << 7` of its position (0x195c-0x1980 [0x1914-0x1930]), and the
    // frame picks only which of them, `frame mod n` (from 0x1a3c [0x19dc]), so a
    // pixel's rays come round again every `n` frames in a pattern fixed to the screen, which
    // Ray Reconstruction cannot tell from the scene.
    //
    // The rule: the texel is moved by `(37k, 89k)` on its two axes, each mod 128, with
    // `k = (frame >> 3) & s97` (the frame is `s64` [`s56`], the constants' 0x180, loaded at
    // 0x370 [0x360]). By 31 it moves every 8 frames, to 32 places before it comes back (37 and
    // 89 are odd; beer takes 8 of them); by 0 it is the title's. `s100` and `s101`, which the
    // program does not name, hold `89k` and `37k`, made in four words of its head that are
    // no-ops in translation (`v_nop`, `s_waitcnt`) after the frame is loaded and on every path:
    // the first is where the branch at 0x43c [0x420] goes, and the code before it comes on to
    // it; nothing between them branches, and SCC is next written at 0x4b4 [0x490] with nothing
    // reading it before. At the texel, `x + 37k` takes the `and`'s place and `(y + 89k) << 7`
    // the shift's, and `v_bfi_b32` with the mask 0x3f80 the `v_and_or_b32`'s: bits 7 to 13 of
    // the shifted `y`, and the rest of `x + 37k`, whose bits from 14 up are 0 below a width of
    // 16384 - 37 * 31. `x + 37k` is in `v25` [`v17`], which nothing reads before the next
    // instruction writes it.
    //
    // 7168dd781ca7efb9.
    Code {
        len: 12544,
        fnv: 0xaae9_fff3_0468_3566,
        from: 0x0,
        to: 0xc,
        every_host: true,
        words: &[
            0xBEE1_0307, // 0 s_mov_b32 s97, s7: the word (v_nop, three words)
        ],
    },
    Code {
        len: 12544,
        fnv: 0xaae9_fff3_0468_3566,
        from: 0x458,
        to: 0x45c,
        every_host: true,
        words: &[
            0x9064_8340, // 458 s_lshr_b32 s100, s64, 3 (v_nop)
        ],
    },
    Code {
        len: 12544,
        fnv: 0xaae9_fff3_0468_3566,
        from: 0x47c,
        to: 0x480,
        every_host: true,
        words: &[
            0x8764_6164, // 47c s_and_b32 s100, s100, s97: k (s_waitcnt lgkmcnt(0))
        ],
    },
    Code {
        len: 12544,
        fnv: 0xaae9_fff3_0468_3566,
        from: 0x498,
        to: 0x49c,
        every_host: true,
        words: &[
            0x9365_A564, // 498 s_mul_i32 s101, s100, 37 (v_nop)
        ],
    },
    Code {
        len: 12544,
        fnv: 0xaae9_fff3_0468_3566,
        from: 0x4b0,
        to: 0x4b4,
        every_host: true,
        words: &[
            0xB864_0059, // 4b0 s_mulk_i32 s100, 89 (s_waitcnt lgkmcnt(0))
        ],
    },
    Code {
        len: 12544,
        fnv: 0xaae9_fff3_0468_3566,
        from: 0x195c,
        to: 0x1968,
        every_host: true,
        words: &[
            0x4A32_3265, // 195c v_add_nc_u32 v25, s101, v25 (v_and_b32 v25, lit(0x7f), v25)
            0xD747_001A, // 1960 v_add_lshl_u32 v26, v26, s100, 7 (0x1964 v_lshlrev_b32 v26, 7, v26)
            0x021C_C91A,
        ],
    },
    Code {
        len: 12544,
        fnv: 0xaae9_fff3_0468_3566,
        from: 0x1980,
        to: 0x198c,
        every_host: true,
        words: &[
            0xD54A_001A, // 1980 v_bfi_b32 v26, lit(0x3f80), v26, v25 (v_and_or_b32 v26, v26, lit(0x3f80), v25)
            0x0466_34FF,
            0x0000_3F80,
        ],
    },
    // fd8393c7f4e0e3da: the same.
    Code {
        len: 9472,
        fnv: 0xa722_cd79_7e15_a6b9,
        from: 0x0,
        to: 0xc,
        every_host: true,
        words: &[
            0xBEE1_0307, // 0 s_mov_b32 s97, s7: the word (v_nop, three words)
        ],
    },
    Code {
        len: 9472,
        fnv: 0xa722_cd79_7e15_a6b9,
        from: 0x438,
        to: 0x43c,
        every_host: true,
        words: &[
            0x9064_8338, // 438 s_lshr_b32 s100, s56, 3 (v_nop)
        ],
    },
    Code {
        len: 9472,
        fnv: 0xa722_cd79_7e15_a6b9,
        from: 0x448,
        to: 0x44c,
        every_host: true,
        words: &[
            0x8764_6164, // 448 s_and_b32 s100, s100, s97: k (s_waitcnt lgkmcnt(0))
        ],
    },
    Code {
        len: 9472,
        fnv: 0xa722_cd79_7e15_a6b9,
        from: 0x454,
        to: 0x458,
        every_host: true,
        words: &[
            0x9365_A564, // 454 s_mul_i32 s101, s100, 37 (v_nop)
        ],
    },
    Code {
        len: 9472,
        fnv: 0xa722_cd79_7e15_a6b9,
        from: 0x468,
        to: 0x46c,
        every_host: true,
        words: &[
            0xB864_0059, // 468 s_mulk_i32 s100, 89 (s_waitcnt lgkmcnt(0))
        ],
    },
    Code {
        len: 9472,
        fnv: 0xa722_cd79_7e15_a6b9,
        from: 0x1914,
        to: 0x1920,
        every_host: true,
        words: &[
            0x4A22_2265, // 1914 v_add_nc_u32 v17, s101, v17 (v_and_b32 v17, lit(0x7f), v17)
            0xD747_0012, // 1918 v_add_lshl_u32 v18, v18, s100, 7 (0x191c v_lshlrev_b32 v18, 7, v18)
            0x021C_C912,
        ],
    },
    Code {
        len: 9472,
        fnv: 0xa722_cd79_7e15_a6b9,
        from: 0x1930,
        to: 0x193c,
        every_host: true,
        words: &[
            0xD54A_0012, // 1930 v_bfi_b32 v18, lit(0x3f80), v18, v17 (v_and_or_b32 v18, v18, lit(0x3f80), v17)
            0x0446_24FF,
            0x0000_3F80,
        ],
    },
    // 441c0b3940ddfa2d, CS_TemporalResolveWater, and 1069ceb574bc92ca, CS_TemporalResolveAlpha:
    // the water's and the glass's resolve at GI Ultra, one program. Offsets 441c0b3940ddfa2d's,
    // 1069ceb574bc92ca's in brackets.
    //
    // A group of 8 x 8 pixels first gathers the 10 x 10 texels around it (0x1c8-0x4e4
    // [0x1d0-0x4ec]). A texel takes the ray of its 2x2 block where the block's word (bits 24
    // and 25) names it as the pixel that traced (0x2d4-0x2f8 [0x2dc-0x300]); otherwise, and
    // where the word is -1 or has bit 29 (no ray), a ray at a random texel near it. Each is
    // kept with its sign, + for the texel's own ray. A pixel has a ray of its own where the
    // centre's sign is + (`vcc`, made at 0x730 [0x870]; nothing writes it again before the
    // stores). The pixel then stores (0x1138 [0x1608]), where it has history (`v21` [`v20`] not
    // 0), `current + (history - current) * s58` (0x10fc [0x15cc]) with its own ray as
    // `current`, or the history alone (clipped to the window where the title asks) where it has
    // none; and where it has no history the window's mean. It has none where its point falls
    // outside the last frame (0xd60 [0xea0]), where the title's flag at the constants' 0x274 is
    // 0 (0xd78 [0xeb8]), and where the history's taps have no weight (0x1060 [0x119c]).
    //
    // The rule. By 0 it computes what the title's code does.
    // - Whose ray a texel takes: the test drops its "another pixel of the block traced" term
    //   (`s_andn2_b64 s[2:3], s[2:3], s[98:99]`; `s[98:99]` is all ones by 31 and 0 by 0, made
    //   as the program is entered). At GI Ultra every pixel traces, and each texel takes its own
    //   ray; one with no ray still takes a neighbour's. The water's pre-pass leaves bits 24 and
    //   25 at 0 there, so the title's test sent three of four texels to a random neighbour's ray
    //   each frame: a lamp's one bright ray turned up at several pixels around it, at others the
    //   next frame, and its light on the water came and went in blobs. (Darner notes the same of
    //   the bits in its `reflection_color.rs`.) The four instructions after it move down a word,
    //   over an `s_nop`, and the branch is a word shorter.
    //
    // The mix with the earlier frames stays the title's: without it (up to v0.1.7) the lights
    // jumped from frame to frame.
    //
    // 441c0b3940ddfa2d.
    Code {
        len: 4800,
        fnv: 0x804f_9c3b_337e_69ad,
        from: 0x0,
        to: 0x18,
        every_host: true,
        words: &[
            0xBEE1_0307, // 0 s_mov_b32 s97, s7: the word (v_nop, three words)
            0xBF07_8007, // 4 s_cmp_lg_u32 s7, 0
            0x85E2_80C1, // 8 s_cselect_b64 s[98:99], -1, 0 (v_nop, three words)
        ],
    },
    Code {
        len: 4800,
        fnv: 0x804f_9c3b_337e_69ad,
        from: 0x2ec,
        to: 0x300,
        every_host: true,
        words: &[
            0x8A82_6202, // 2ec s_andn2_b64 s[2:3], s[2:3], s[98:99]: each texel its own ray
            0x8882_0206, // 2f0 s_or_b64 s[2:3], s[6:7], s[2:3] (the title's 0x2ec)
            0x8880_0200, // 2f4 s_or_b64 s[0:1], s[0:1], s[2:3] (0x2f0)
            0xBE82_2400, // 2f8 s_and_saveexec_b64 s[2:3], s[0:1] (0x2f4)
            0xBF88_0040, // 2fc s_cbranch_execz 0x400 (0x2f8; s_nop)
        ],
    },
    // 1069ceb574bc92ca: the same.
    Code {
        len: 6016,
        fnv: 0x5457_de77_af45_e6a7,
        from: 0x0,
        to: 0x18,
        every_host: true,
        words: &[
            0xBEE1_0307, // 0 s_mov_b32 s97, s7: the word (v_nop, three words)
            0xBF07_8007, // 4 s_cmp_lg_u32 s7, 0
            0x85E2_80C1, // 8 s_cselect_b64 s[98:99], -1, 0 (v_nop, three words)
        ],
    },
    Code {
        len: 6016,
        fnv: 0x5457_de77_af45_e6a7,
        from: 0x2f4,
        to: 0x308,
        every_host: true,
        words: &[
            0x8A82_6202, // 2f4 s_andn2_b64 s[2:3], s[2:3], s[98:99]: each texel its own ray
            0x8882_0206, // 2f8 s_or_b64 s[2:3], s[6:7], s[2:3] (the title's 0x2f4)
            0x8880_0200, // 2fc s_or_b64 s[0:1], s[0:1], s[2:3] (0x2f8)
            0xBE82_2400, // 300 s_and_saveexec_b64 s[2:3], s[0:1] (0x2fc)
            0xBF88_0040, // 304 s_cbranch_execz 0x408 (0x300; s_nop)
        ],
    },
    // The resolve, 71883e40620a567a (the raw rules for it are the two entries below).
    Code {
        len: 8512,
        fnv: 0x425f_4f8e_ab8c_7578,
        from: 0x0,
        to: 0xc,
        every_host: true,
        words: &[
            0xBEE1_0306, // 0 s_mov_b32 s97, s6: the word (v_nop, three words)
            0xBEE2_03FF, // 4 s_mov_b32 s98, 0.25
            0x3E80_0000,
        ],
    },
    Code {
        len: 8512,
        fnv: 0x425f_4f8e_ab8c_7578,
        from: 0x1c84,
        to: 0x1c8c,
        every_host: true,
        words: &[
            0x200E_2A62, // 1c84 v_max_f32 v7, s98, v21 (v_max_f32 v7, lit(0x3e800000), v21)
            0x2C0E_0E61, // 1c88 v_lshrrev_b32 v7, s97, v7: no earlier frame mixed in
        ],
    },
]
