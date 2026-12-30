// Vetores 2D de tests/unit/test_gpu_layout.cpp, Holy Interoperability
// (Copyright 2026 mewiof, MIT; LICENCAS/Holy-Interoperability-MIT.txt),
// revisão 9eca5bc5af03e20a77a98d6c022fa34d61dcb197.
// O upstream diz serem resultados AMD addrlib Navi 21 sem pipe-bank XOR.
// Não reproduzimos a execução da biblioteca AMD; são vetores publicados.
use fruki_core::fruki_texture_layout::{
    FrukiLayoutError as Error, FrukiSurface2D as Surface, FrukiSwizzle as Mode,
    FrukiTextureLayout as Layout,
};

fn surface(
    mode: u32,
    element: u8,
    block: u8,
    width: u32,
    height: u32,
    layers: u32,
    mips: u32,
) -> Surface {
    Surface {
        width,
        height,
        layers,
        mip_count: mips,
        element_bytes: element,
        block_extent: block,
        sample_count: 1,
        swizzle: Mode::try_from(mode).unwrap(),
    }
}

fn hash_offsets(layout: &Layout) -> u64 {
    let mut hash = 0xcbf29ce484222325u64;
    let s = layout.surface();
    for m in 0..s.mip_count {
        let l = layout.mip(m).unwrap();
        for a in 0..s.layers {
            for y in 0..l.height_elements {
                for x in 0..l.width_elements {
                    for b in layout.element_offset(m, a, x, y).unwrap().to_le_bytes() {
                        hash = (hash ^ u64::from(b)).wrapping_mul(0x100000001b3);
                    }
                }
            }
        }
    }
    hash
}

#[test]
fn public_addrlib_golden_2d_size_tail_address_hashes() {
    // mode, bytes, element-block, width, height, array, mips, bytes, first_tail, fnv
    let cases = [
        (1, 1, 1, 83, 31, 1, 6, 5120, 6, 0x435e9cad96ffdd81),
        (2, 16, 4, 109, 71, 1, 6, 13824, 6, 0xbc2bb84fc5287cb3),
        (5, 8, 1, 250, 175, 1, 8, 495616, 4, 0x1e8772404dcdc56e),
        (5, 16, 1, 70, 70, 3, 4, 479232, 4, 0xf9486d1d511cd75c),
        (6, 1, 1, 33, 17, 1, 6, 8192, 1, 0xaae10e3f15a1892e),
        (9, 2, 1, 40, 9, 1, 3, 65536, 0, 0xf7a37fe641c2d565),
        (9, 4, 1, 100, 60, 6, 7, 786432, 1, 0xe6b750a0b65e09a3),
        (9, 8, 1, 65, 33, 1, 7, 131072, 1, 0xdf0a7ddb9b9341ee),
        (10, 16, 4, 256, 256, 1, 9, 131072, 1, 0xe569763003d83e28),
        (10, 4, 1, 100, 60, 1, 7, 131072, 1, 0xb1db1641adaf77a6),
        (10, 1, 1, 255, 129, 2, 8, 262144, 1, 0xd70642f59a015115),
        (0, 4, 1, 30, 20, 1, 5, 10240, 5, 0x819a9c1281e640f2),
        (0, 2, 1, 17, 9, 3, 5, 15360, 5, 0xbf1a74f17803df62),
    ];
    for (mode, element, block, width, height, layers, mips, size, tail, hash) in cases {
        let s = surface(mode, element, block, width, height, layers, mips);
        let layout = Layout::new(s).unwrap();
        assert_eq!(layout.size_bytes(), size, "{s:?}");
        assert_eq!(layout.first_tail_mip(), tail, "{s:?}");
        assert_eq!(hash_offsets(&layout), hash, "{s:?}");
    }
}

#[test]
fn by_hand_addresses() {
    let l = Layout::new(surface(10, 4, 1, 128, 128, 1, 1)).unwrap();
    assert_eq!(l.block_dimensions(), (128, 128));
    for (x, y, expected) in [
        (1, 0, 4),
        (4, 0, 64),
        (0, 4, 128),
        (0, 8, 256),
        (64, 64, 49_152),
    ] {
        assert_eq!(l.element_offset(0, 0, x, y).unwrap(), expected);
    }
    let l = Layout::new(surface(5, 16, 1, 32, 32, 1, 1)).unwrap();
    assert_eq!(l.block_dimensions(), (16, 16));
    for (x, y, expected) in [(0, 1, 16), (1, 0, 64), (16, 0, 4096), (0, 16, 8192)] {
        assert_eq!(l.element_offset(0, 0, x, y).unwrap(), expected);
    }
}

#[test]
fn roundtrip_multimip_and_array_preserve_padding_and_all_elements() {
    let shapes = [
        surface(5, 8, 4, 300, 200, 2, 7),
        surface(10, 4, 1, 129, 65, 1, 8),
        surface(0, 1, 1, 77, 33, 2, 5),
        surface(2, 16, 4, 109, 71, 2, 6),
    ];
    for s in shapes {
        let l = Layout::new(s).unwrap();
        let size = l.size_bytes() as usize;
        let input: Vec<u8> = (0..size)
            .map(|i| (i.wrapping_mul(131) + (i >> 9)) as u8)
            .collect();
        let mut back = vec![0xCCu8; size];
        let mut marked = vec![false; size];
        let bpe = usize::from(s.element_bytes);
        for m in 0..s.mip_count {
            let mip = l.mip(m).unwrap();
            let tight = mip.width_elements as usize * bpe;
            let pitch = tight + 3;
            let mut rows = vec![0xAAu8; pitch * mip.height_elements as usize];
            for layer in 0..s.layers {
                l.detile_into(m, layer, &input, &mut rows, pitch).unwrap();
                for y in 0..mip.height_elements as usize {
                    assert_eq!(&rows[y * pitch + tight..(y + 1) * pitch], &[0xAA; 3]);
                }
                l.tile_from(m, layer, &rows, pitch, &mut back).unwrap();
                for y in 0..mip.height_elements {
                    for x in 0..mip.width_elements {
                        let offset = l.element_offset(m, layer, x, y).unwrap() as usize;
                        for position in &mut marked[offset..offset + bpe] {
                            assert!(!*position, "alias {s:?} {m} {layer} {x} {y}");
                            *position = true;
                        }
                    }
                }
            }
        }
        for i in 0..size {
            assert_eq!(
                back[i],
                if marked[i] { input[i] } else { 0xCC },
                "{s:?} at {i}"
            );
        }
    }
}

#[test]
fn rejects_invalid_and_unsupported_descriptions() {
    for m in [3, 4, 7, 8, 11, 16, 17, 21, 24, 25, 26, 27, u32::MAX] {
        assert_eq!(Mode::try_from(m), Err(Error::UnsupportedSwizzle));
    }
    let s = surface(5, 4, 1, 32, 17, 1, 6);
    for bad in [
        Surface { width: 0, ..s },
        Surface {
            height: 16_385,
            ..s
        },
        Surface {
            layers: u32::MAX,
            ..s
        },
        Surface {
            width: u32::MAX,
            ..s
        },
    ] {
        assert_eq!(Layout::new(bad).unwrap_err(), Error::InvalidExtent);
    }
    assert_eq!(
        Layout::new(Surface {
            element_bytes: 3,
            ..s
        })
        .unwrap_err(),
        Error::InvalidElementSize
    );
    assert_eq!(
        Layout::new(Surface {
            block_extent: 8,
            ..s
        })
        .unwrap_err(),
        Error::InvalidBlockExtent
    );
    assert_eq!(
        Layout::new(Surface { mip_count: 0, ..s }).unwrap_err(),
        Error::InvalidMipCount
    );
    assert_eq!(
        Layout::new(Surface { mip_count: 7, ..s }).unwrap_err(),
        Error::InvalidMipCount
    );
    assert_eq!(
        Layout::new(Surface {
            sample_count: 4,
            ..s
        })
        .unwrap_err(),
        Error::UnsupportedSamples
    );
}

#[test]
fn bounds_and_short_buffers_fail_before_writes() {
    let l = Layout::new(surface(5, 4, 1, 17, 17, 2, 5)).unwrap();
    for (m, layer, x, y) in [(5, 0, 0, 0), (0, 2, 0, 0), (0, 0, 17, 0), (0, 0, 0, 17)] {
        assert_eq!(l.element_offset(m, layer, x, y), Err(Error::OutsideSurface));
    }
    let mut out = vec![0xCD; l.size_bytes() as usize];
    let row_pitch = 68;
    let rows = vec![0; row_pitch * 17];
    assert_eq!(
        l.tile_from(0, 0, &rows, 67, &mut out),
        Err(Error::InvalidRowPitch)
    );
    assert_eq!(
        l.tile_from(0, 0, &rows[..rows.len() - 1], row_pitch, &mut out),
        Err(Error::BufferTooSmall)
    );
    assert_eq!(
        l.tile_from(
            0,
            0,
            &rows,
            row_pitch,
            &mut out[..l.size_bytes() as usize - 1]
        ),
        Err(Error::BufferTooSmall)
    );
    assert_eq!(
        l.tile_from(0, 0, &rows, usize::MAX, &mut out),
        Err(Error::Overflow)
    );
    assert!(out.iter().all(|b| *b == 0xCD));
}

#[test]
fn maximum_extent_is_accounted_without_allocating() {
    let l = Layout::new(surface(9, 16, 1, 16_384, 16_384, 16_384, 15)).unwrap();
    assert!(l.size_bytes() > u64::from(u32::MAX));
    let offset = l.element_offset(0, 16_383, 16_383, 16_383).unwrap();
    assert!(offset + 16 <= l.size_bytes());
}

#[test]
fn no_alias_for_supported_modes_odd_dimensions_and_full_mip_chains() {
    use std::collections::HashSet;
    // Teste próprio, sem renderização: cada elemento de cada mip e camada
    // deve estar no buffer, alinhado e não compartilhar endereço de outro.
    for mode in [0, 1, 2, 5, 6, 9, 10] {
        for element_bytes in [1, 2, 4, 8, 16] {
            for block in [1, 4] {
                for (width, height) in [
                    (1u32, 1u32),
                    (3, 5),
                    (17, 9),
                    (32, 31),
                    (33, 65),
                    (65, 33),
                    (127, 129),
                ] {
                    let mips = u32::BITS - width.max(height).leading_zeros();
                    let s = surface(mode, element_bytes, block, width, height, 2, mips);
                    let l = Layout::new(s).unwrap();
                    let mut seen = HashSet::new();
                    for m in 0..mips {
                        let level = l.mip(m).unwrap();
                        for a in 0..s.layers {
                            for y in 0..level.height_elements {
                                for x in 0..level.width_elements {
                                    let address = l
                                        .element_offset(m, a, x, y)
                                        .unwrap_or_else(|e| panic!("{s:?} {m} {a} {x} {y}: {e:?}"));
                                    assert_eq!(address % u64::from(element_bytes), 0);
                                    assert!(address + u64::from(element_bytes) <= l.size_bytes());
                                    assert!(
                                        seen.insert(address),
                                        "alias {s:?} {m} {a} {x} {y}: {address}"
                                    );
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
