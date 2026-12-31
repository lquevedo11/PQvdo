// The entries of `by_hash::RADEON_CODE`: data only, read by the code there (which says what
// an entry means); not part of the translator's identity (`crate::sources`): each
// program's cache key takes what applies to it (`crate::emit::rules_for`).
&[
    // The program that places the light's probes (39f0e9aeb156a61c): whether one of the eight cells of the light's grid
    // around a point is free (bit 29 of its word). One bit comes of it, but the title's compiler wrote out every order in
    // which a cell can lie outside the grid or be taken, 160 KB of code each of the two times it is asked, and AMD's
    // driver keeps registers in memory over it. Here a loop asks the cells one after another, as the title's code asks each:
    // x and y below the grid's width, z below its depth, none below 0, the word at
    // cascade * w * w * d + x * w * d + y * d + z. Both ways gave the same for all 256 ways the cells can be, inside the
    // grid and over each of its edges, and nothing after them reads what else they leave behind.
    // The point itself: s80, s90, s18 in s92 * s92 * s93, cascade s75; v20 = s27, and 8 more if a cell is free.
    Code {
        len: 333760,
        fnv: 0x8631_d364_a1b0_2e46,
        from: 0x2448,
        to: 0x2510,
        words: &[
            0xF408_0302, 0xFA00_0640, // +0x00 s_load_dwordx4 s[12:15], s[4:5], 0x640
            0x932E_4B5C, // +0x08 s_mul_i32 s46, s92, s75
            0x932E_5C2E, // +0x0c s_mul_i32 s46, s46, s92
            0x932E_5D2E, // +0x10 s_mul_i32 s46, s46, s93
            0xBEAF_0380, // +0x14 s_mov_b32 s47, 0
            0x7E28_021B, // +0x18 v_mov_b32_e32 v20, s27
            0xBF8C_C07F, // +0x1c s_waitcnt lgkmcnt(0)
            0x8707_812F, // +0x20 s_and_b32 s7, s47, 1
            0x8113_0712, // +0x24 s_add_i32 s19, s18, s7
            0x9387_FF2F, 0x0001_0001, // +0x28 s_bfe_u32 s7, s47, 0x10001
            0x814C_075A, // +0x30 s_add_i32 s76, s90, s7
            0x9007_822F, // +0x34 s_lshr_b32 s7, s47, 2
            0x814D_0750, // +0x38 s_add_i32 s77, s80, s7
            0xBF0A_5C4D, // +0x3c s_cmp_lt_u32 s77, s92
            0xBF84_0016, // +0x40 s_cbranch_scc0 next cell
            0xBF0A_5C4C, // +0x44 s_cmp_lt_u32 s76, s92
            0xBF84_0014, // +0x48 s_cbranch_scc0 next cell
            0xBF0A_5D13, // +0x4c s_cmp_lt_u32 s19, s93
            0xBF84_0012, // +0x50 s_cbranch_scc0 next cell
            0x8807_4C4D, // +0x54 s_or_b32 s7, s77, s76
            0x8807_1307, // +0x58 s_or_b32 s7, s7, s19
            0xBF04_8007, // +0x5c s_cmp_lt_i32 s7, 0
            0xBF85_000E, // +0x60 s_cbranch_scc1 next cell
            0x9308_5D4D, // +0x64 s_mul_i32 s8, s77, s93
            0x9308_5C08, // +0x68 s_mul_i32 s8, s8, s92
            0x9307_5D4C, // +0x6c s_mul_i32 s7, s76, s93
            0x8107_0807, // +0x70 s_add_i32 s7, s7, s8
            0x8107_2E07, // +0x74 s_add_i32 s7, s7, s46
            0x8107_1307, // +0x78 s_add_i32 s7, s7, s19
            0x7E1A_0207, // +0x7c v_mov_b32_e32 v13, s7
            0xE000_2000, 0x8003_0D0D, // +0x80 buffer_load_format_x v13, v13, s[12:15], 0 idxen
            0xBF8C_3F70, // +0x88 s_waitcnt vmcnt(0)
            0x7E0E_050D, // +0x8c v_readfirstlane_b32 s7, v13
            0x8707_FF07, 0x2000_0000, // +0x90 s_and_b32 s7, s7, 0x20000000
            0xBF84_0004, // +0x98 s_cbranch_scc0 free
            0x812F_812F, // +0x9c s_add_i32 s47, s47, 1
            0xBF0A_882F, // +0xa0 s_cmp_lt_u32 s47, 8
            0xBF85_FFDE, // +0xa4 s_cbranch_scc1 the loop
            0xBF82_0002, // +0xa8 s_branch out
            0x8807_881B, // +0xac s_or_b32 s7, s27, 8
            0x7E28_0207, // +0xb0 v_mov_b32_e32 v20, s7
            0xBE8C_1F00, // +0xb4 s_getpc_b64 s[12:13]
            0x800C_FF0C, 0x0002_7B68, // +0xb8 s_add_u32 s12, s12, 0x27b68 (to 0x2a068)
            0x820D_800D, // +0xc0 s_addc_u32 s13, s13, 0
            0xBE80_200C, // +0xc4 s_setpc_b64 s[12:13]
        ],
        every_host: true,
    },
    // The points of the loop after it: s75, s26, s18 in s84 * s84 * s85, cascade s27; v17 = s24, and 8 more if a cell is free.
    Code {
        len: 333760,
        fnv: 0x8631_d364_a1b0_2e46,
        from: 0x2b3d4,
        to: 0x2b49c,
        words: &[
            0xF408_0302, 0xFA00_0640, // +0x00 s_load_dwordx4 s[12:15], s[4:5], 0x640
            0x932E_1B54, // +0x08 s_mul_i32 s46, s84, s27
            0x932E_542E, // +0x0c s_mul_i32 s46, s46, s84
            0x932E_552E, // +0x10 s_mul_i32 s46, s46, s85
            0xBEAF_0380, // +0x14 s_mov_b32 s47, 0
            0x7E22_0218, // +0x18 v_mov_b32_e32 v17, s24
            0xBF8C_C07F, // +0x1c s_waitcnt lgkmcnt(0)
            0x8707_812F, // +0x20 s_and_b32 s7, s47, 1
            0x8113_0712, // +0x24 s_add_i32 s19, s18, s7
            0x9387_FF2F, 0x0001_0001, // +0x28 s_bfe_u32 s7, s47, 0x10001
            0x814C_071A, // +0x30 s_add_i32 s76, s26, s7
            0x9007_822F, // +0x34 s_lshr_b32 s7, s47, 2
            0x814D_074B, // +0x38 s_add_i32 s77, s75, s7
            0xBF0A_544D, // +0x3c s_cmp_lt_u32 s77, s84
            0xBF84_0016, // +0x40 s_cbranch_scc0 next cell
            0xBF0A_544C, // +0x44 s_cmp_lt_u32 s76, s84
            0xBF84_0014, // +0x48 s_cbranch_scc0 next cell
            0xBF0A_5513, // +0x4c s_cmp_lt_u32 s19, s85
            0xBF84_0012, // +0x50 s_cbranch_scc0 next cell
            0x8807_4C4D, // +0x54 s_or_b32 s7, s77, s76
            0x8807_1307, // +0x58 s_or_b32 s7, s7, s19
            0xBF04_8007, // +0x5c s_cmp_lt_i32 s7, 0
            0xBF85_000E, // +0x60 s_cbranch_scc1 next cell
            0x9308_554D, // +0x64 s_mul_i32 s8, s77, s85
            0x9308_5408, // +0x68 s_mul_i32 s8, s8, s84
            0x9307_554C, // +0x6c s_mul_i32 s7, s76, s85
            0x8107_0807, // +0x70 s_add_i32 s7, s7, s8
            0x8107_2E07, // +0x74 s_add_i32 s7, s7, s46
            0x8107_1307, // +0x78 s_add_i32 s7, s7, s19
            0x7E24_0207, // +0x7c v_mov_b32_e32 v18, s7
            0xE000_2000, 0x8003_1212, // +0x80 buffer_load_format_x v18, v18, s[12:15], 0 idxen
            0xBF8C_3F70, // +0x88 s_waitcnt vmcnt(0)
            0x7E0E_0512, // +0x8c v_readfirstlane_b32 s7, v18
            0x8707_FF07, 0x2000_0000, // +0x90 s_and_b32 s7, s7, 0x20000000
            0xBF84_0004, // +0x98 s_cbranch_scc0 free
            0x812F_812F, // +0x9c s_add_i32 s47, s47, 1
            0xBF0A_882F, // +0xa0 s_cmp_lt_u32 s47, 8
            0xBF85_FFDE, // +0xa4 s_cbranch_scc1 the loop
            0xBF82_0002, // +0xa8 s_branch out
            0x8807_8818, // +0xac s_or_b32 s7, s24, 8
            0x7E22_0207, // +0xb0 v_mov_b32_e32 v17, s7
            0xBE8C_1F00, // +0xb4 s_getpc_b64 s[12:13]
            0x800C_FF0C, 0x0002_527C, // +0xb8 s_add_u32 s12, s12, 0x2527c (to 0x50708)
            0x820D_800D, // +0xc0 s_addc_u32 s13, s13, 0
            0xBE80_200C, // +0xc4 s_setpc_b64 s[12:13]
        ],
        every_host: true,
    },
]
