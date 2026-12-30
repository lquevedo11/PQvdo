//! Layout de superfícies 2D RDNA2, sem dependência de API gráfica.
//!
//! Reimplementação em Rust, com operações verificadas, de um subconjunto das
//! regras de endereçamento de Holy Interoperability (MIT; copyright 2026 mewiof),
//! revisão 9eca5bc5af03e20a77a98d6c022fa34d61dcb197, core/libs/gpu_layout.cpp.
//! Os padrões e as regras são atribuídos; ver LICENCAS/Holy-Interoperability-MIT.txt
//! e LICENCAS/AMD-addrlib-MIT.txt (origem indireta), TEXTURAS-RDNA2.md. Não é uma ABI do Xbox nem um carregador de jogo.

const MAX_EXTENT: u32 = 16_384;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FrukiSwizzle {
    Linear,
    Standard256,
    Display256,
    Standard4KiB,
    Display4KiB,
    Standard64KiB,
    Display64KiB,
}

impl TryFrom<u32> for FrukiSwizzle {
    type Error = FrukiLayoutError;
    fn try_from(value: u32) -> Result<Self, Self::Error> {
        match value {
            0 => Ok(Self::Linear),
            1 => Ok(Self::Standard256),
            2 => Ok(Self::Display256),
            5 => Ok(Self::Standard4KiB),
            6 => Ok(Self::Display4KiB),
            9 => Ok(Self::Standard64KiB),
            10 => Ok(Self::Display64KiB),
            _ => Err(FrukiLayoutError::UnsupportedSwizzle),
        }
    }
}

impl FrukiSwizzle {
    const fn block_log2(self) -> u8 {
        match self {
            Self::Linear => 0,
            Self::Standard256 | Self::Display256 => 8,
            Self::Standard4KiB | Self::Display4KiB => 12,
            Self::Standard64KiB | Self::Display64KiB => 16,
        }
    }
    const fn display(self) -> bool {
        matches!(
            self,
            Self::Display256 | Self::Display4KiB | Self::Display64KiB
        )
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FrukiLayoutError {
    InvalidExtent,
    InvalidElementSize,
    InvalidBlockExtent,
    InvalidMipCount,
    UnsupportedSwizzle,
    UnsupportedSamples,
    Overflow,
    OutsideSurface,
    BufferTooSmall,
    InvalidRowPitch,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FrukiSurface2D {
    /// Dimensões do nível zero em texels.
    pub width: u32,
    pub height: u32,
    pub layers: u32,
    pub mip_count: u32,
    /// Bytes de um texel ou de um bloco BC.
    pub element_bytes: u8,
    /// 1 para texels, 4 para blocos 4x4 (sem interpretar o conteúdo).
    pub block_extent: u8,
    pub sample_count: u8,
    pub swizzle: FrukiSwizzle,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FrukiMipLayout {
    pub width_elements: u32,
    pub height_elements: u32,
    pub pitch_elements: u32,
    pub rows: u32,
    /// Início do nível no array slice. Em uma cauda, o bloco compartilhado começa em zero.
    pub block_offset: u64,
    pub in_tail: bool,
    pub tail_x: u32,
    pub tail_y: u32,
}

#[derive(Clone, Debug)]
pub struct FrukiTextureLayout {
    surface: FrukiSurface2D,
    mips: Vec<FrukiMipLayout>,
    alignment: u64,
    layer_bytes: u64,
    total_bytes: u64,
    block_w: u32,
    block_h: u32,
    // Uma posição de bit por eixo (índice = bit da coordenada intra-bloco).
    x_bits: Vec<u8>,
    y_bits: Vec<u8>,
    first_tail: u32,
}

fn add(a: u64, b: u64) -> Result<u64, FrukiLayoutError> {
    a.checked_add(b).ok_or(FrukiLayoutError::Overflow)
}
fn mul(a: u64, b: u64) -> Result<u64, FrukiLayoutError> {
    a.checked_mul(b).ok_or(FrukiLayoutError::Overflow)
}
fn usize_of(n: u64) -> Result<usize, FrukiLayoutError> {
    usize::try_from(n).map_err(|_| FrukiLayoutError::Overflow)
}
fn align(value: u32, unit: u32) -> Result<u32, FrukiLayoutError> {
    let rounded = mul(u64::from(value.div_ceil(unit)), u64::from(unit))?;
    u32::try_from(rounded).map_err(|_| FrukiLayoutError::Overflow)
}

fn actual_extent(value: u32, mip: u32, block: u32) -> u32 {
    (value >> mip).max(1).div_ceil(block)
}
fn placed_extent(value: u32, mip: u32, block: u32) -> u32 {
    value.div_ceil(block).div_ceil(1 << mip)
}

// Padrões de microbloco de 256 B: códigos 0..15 = X, 16..31 = Y.
// Derivados da tabela MIT de Holy, baseada nas regras públicas AMD addrlib.
// Índices por log2(bytes do elemento).
const STANDARD: [&[u8]; 5] = [
    &[0, 1, 2, 3, 16, 17, 18, 19],
    &[0, 1, 2, 16, 17, 18, 3],
    &[0, 1, 16, 17, 18, 2],
    &[0, 16, 17, 1, 2],
    &[16, 17, 0, 1],
];
const DISPLAY: [&[u8]; 5] = [
    &[0, 1, 2, 17, 16, 18, 3, 19],
    &[0, 1, 2, 16, 17, 18, 3],
    &[0, 1, 16, 17, 2, 18],
    &[0, 16, 1, 2, 17],
    &[0, 16, 1, 17],
];

fn intra_block_bits(block_log2: u8, element_log2: u8, display: bool) -> (Vec<u8>, Vec<u8>) {
    let pattern = if display { DISPLAY } else { STANDARD }[usize::from(element_log2)];
    let mut x = Vec::new();
    let mut y = Vec::new();
    for (i, &coordinate) in pattern.iter().enumerate() {
        let (axis, bit) = if coordinate < 16 {
            (&mut x, coordinate)
        } else {
            (&mut y, coordinate - 16)
        };
        axis.resize(axis.len().max(usize::from(bit) + 1), 0);
        axis[usize::from(bit)] = element_log2 + i as u8;
    }
    for address_bit in 8..block_log2 {
        // Os macroblocos 2D espraiam Y, X, Y, X após os oito bits iniciais.
        if address_bit % 2 == 0 {
            y.push(address_bit);
        } else {
            x.push(address_bit);
        }
    }
    (x, y)
}

fn spread(coordinate: u32, bits: &[u8]) -> u64 {
    bits.iter().enumerate().fold(0, |offset, (i, &bit)| {
        offset | (u64::from((coordinate >> i) & 1) << bit)
    })
}

impl FrukiTextureLayout {
    /// Modelo neutro: 2D/arrays sem XOR, sem MSAA, um plano. Formatos BC
    /// são tratados apenas como elementos de 4x4; não há interpretação de pixels.
    pub fn new(surface: FrukiSurface2D) -> Result<Self, FrukiLayoutError> {
        if [surface.width, surface.height, surface.layers]
            .iter()
            .any(|&n| n == 0 || n > MAX_EXTENT)
        {
            return Err(FrukiLayoutError::InvalidExtent);
        }
        if !matches!(surface.element_bytes, 1 | 2 | 4 | 8 | 16) {
            return Err(FrukiLayoutError::InvalidElementSize);
        }
        if !matches!(surface.block_extent, 1 | 4) {
            return Err(FrukiLayoutError::InvalidBlockExtent);
        }
        let natural_mips = u32::BITS - surface.width.max(surface.height).leading_zeros();
        if surface.mip_count == 0 || surface.mip_count > natural_mips {
            return Err(FrukiLayoutError::InvalidMipCount);
        }
        if surface.sample_count != 1 {
            return Err(FrukiLayoutError::UnsupportedSamples);
        }
        let bytes = u32::from(surface.element_bytes);
        let element_log2 = bytes.trailing_zeros() as u8;
        let block = u32::from(surface.block_extent);
        let block_log2 = surface.swizzle.block_log2();
        let (block_w, block_h, alignment, x_bits, y_bits) = if block_log2 == 0 {
            (256 / bytes, 1, 256, Vec::new(), Vec::new())
        } else {
            let (x, y) = intra_block_bits(block_log2, element_log2, surface.swizzle.display());
            (1 << x.len(), 1 << y.len(), 1u64 << block_log2, x, y)
        };

        // A cauda é uma única alocação de 4/64 KiB, compartilhada pelos menores
        // níveis. 256 B não tem cauda; um único mip sempre usa blocos normais.
        let max_tail = match block_log2 {
            12 => 8,
            16 => 12,
            _ => 0,
        };
        let mut first_tail = surface.mip_count;
        if max_tail != 0 && surface.mip_count > 1 {
            for mip in 0..surface.mip_count {
                if placed_extent(surface.width, mip, block) <= block_w / 2
                    && placed_extent(surface.height, mip, block) <= block_h
                    && surface.mip_count - mip <= max_tail
                {
                    first_tail = mip;
                    break;
                }
            }
        }

        let mut mips = Vec::with_capacity(surface.mip_count as usize);
        let mut tail_pitch = block_w / 2;
        let mut tail_rows = block_h;
        let micro_w = 1 << x_bits.iter().filter(|&&bit| bit < 8).count();
        let micro_h = 1 << y_bits.iter().filter(|&&bit| bit < 8).count();
        for mip in 0..surface.mip_count {
            let width_elements = actual_extent(surface.width, mip, block);
            let height_elements = actual_extent(surface.height, mip, block);
            let in_tail = mip >= first_tail;
            let (pitch_elements, rows, tail_x, tail_y) = if in_tail {
                let rank = max_tail - 1 - (mip - first_tail);
                let offset = if rank > 6 { 16u32 << rank } else { rank << 8 };
                // Os bits 8.. do endereço de cauda correspondem aos
                // microblocos Y e X alternados, nas dimensões 2D suportadas.
                let mut mx = 0u32;
                let mut my = 0u32;
                for k in 0..6 {
                    my |= ((offset >> (8 + 2 * k)) & 1) << k;
                    mx |= ((offset >> (9 + 2 * k)) & 1) << k;
                }
                let tx = mx * micro_w;
                let ty = my * micro_h;
                if tx
                    .checked_add(width_elements)
                    .is_none_or(|end| end > block_w)
                    || ty
                        .checked_add(height_elements)
                        .is_none_or(|end| end > block_h)
                {
                    return Err(FrukiLayoutError::OutsideSurface);
                }
                let result = (tail_pitch, tail_rows, tx, ty);
                tail_pitch = (tail_pitch / 2).max(micro_w);
                tail_rows = (tail_rows / 2).max(micro_h);
                result
            } else {
                (
                    align(placed_extent(surface.width, mip, block), block_w)?,
                    align(placed_extent(surface.height, mip, block), block_h)?,
                    0,
                    0,
                )
            };
            mips.push(FrukiMipLayout {
                width_elements,
                height_elements,
                pitch_elements,
                rows,
                block_offset: 0,
                in_tail,
                tail_x,
                tail_y,
            });
        }

        // Os níveis menores vêm primeiro; a cauda, se houver, começa em zero.
        let mut layer_bytes = if first_tail < surface.mip_count {
            alignment
        } else {
            0
        };
        for mip in mips.iter_mut().take(first_tail as usize).rev() {
            mip.block_offset = layer_bytes;
            layer_bytes = add(
                layer_bytes,
                mul(
                    mul(u64::from(mip.pitch_elements), u64::from(mip.rows))?,
                    u64::from(bytes),
                )?,
            )?;
        }
        let total_bytes = mul(layer_bytes, u64::from(surface.layers))?;
        Ok(Self {
            surface,
            mips,
            alignment,
            layer_bytes,
            total_bytes,
            block_w,
            block_h,
            x_bits,
            y_bits,
            first_tail,
        })
    }

    pub const fn surface(&self) -> FrukiSurface2D {
        self.surface
    }
    pub const fn size_bytes(&self) -> u64 {
        self.total_bytes
    }
    pub const fn alignment_bytes(&self) -> u64 {
        self.alignment
    }
    pub const fn bytes_per_layer(&self) -> u64 {
        self.layer_bytes
    }
    pub const fn first_tail_mip(&self) -> u32 {
        self.first_tail
    }
    pub const fn block_dimensions(&self) -> (u32, u32) {
        (self.block_w, self.block_h)
    }
    pub fn mip(&self, level: u32) -> Option<&FrukiMipLayout> {
        self.mips.get(level as usize)
    }

    /// Endereço em bytes de um elemento (não um texel se BC), com limites.
    pub fn element_offset(
        &self,
        mip: u32,
        layer: u32,
        x: u32,
        y: u32,
    ) -> Result<u64, FrukiLayoutError> {
        let level = self.mip(mip).ok_or(FrukiLayoutError::OutsideSurface)?;
        if layer >= self.surface.layers || x >= level.width_elements || y >= level.height_elements {
            return Err(FrukiLayoutError::OutsideSurface);
        }
        let bytes = u64::from(self.surface.element_bytes);
        let base = mul(u64::from(layer), self.layer_bytes)?;
        let inside = if self.surface.swizzle == FrukiSwizzle::Linear {
            mul(
                add(
                    mul(u64::from(y), u64::from(level.pitch_elements))?,
                    u64::from(x),
                )?,
                bytes,
            )?
        } else {
            let tx = x
                .checked_add(level.tail_x)
                .ok_or(FrukiLayoutError::Overflow)?;
            let ty = y
                .checked_add(level.tail_y)
                .ok_or(FrukiLayoutError::Overflow)?;
            let macro_index = add(
                mul(
                    u64::from(ty / self.block_h),
                    u64::from(level.pitch_elements / self.block_w),
                )?,
                u64::from(tx / self.block_w),
            )?;
            let intra =
                spread(tx % self.block_w, &self.x_bits) | spread(ty % self.block_h, &self.y_bits);
            add(mul(macro_index, self.alignment)?, intra)?
        };
        let local = add(level.block_offset, inside)?;
        if add(local, bytes)? > self.layer_bytes
            || (level.in_tail && add(inside, bytes)? > self.alignment)
        {
            return Err(FrukiLayoutError::OutsideSurface);
        }
        let offset = add(base, local)?;
        if add(offset, bytes)? > self.total_bytes {
            return Err(FrukiLayoutError::OutsideSurface);
        }
        Ok(offset)
    }

    fn validate_copy(
        &self,
        mip: u32,
        layer: u32,
        layout_len: usize,
        row_len: usize,
        row_pitch: usize,
    ) -> Result<&FrukiMipLayout, FrukiLayoutError> {
        let level = self.mip(mip).ok_or(FrukiLayoutError::OutsideSurface)?;
        if layer >= self.surface.layers {
            return Err(FrukiLayoutError::OutsideSurface);
        }
        let row_bytes = mul(
            u64::from(level.width_elements),
            u64::from(self.surface.element_bytes),
        )?;
        let pitch = u64::try_from(row_pitch).map_err(|_| FrukiLayoutError::Overflow)?;
        if pitch < row_bytes {
            return Err(FrukiLayoutError::InvalidRowPitch);
        }
        let need = add(mul(u64::from(level.height_elements - 1), pitch)?, row_bytes)?;
        if layout_len < usize_of(self.total_bytes)? || row_len < usize_of(need)? {
            return Err(FrukiLayoutError::BufferTooSmall);
        }
        Ok(level)
    }

    /// Copia um mip/camada de um buffer no layout para linhas, sem tocar o padding.
    pub fn detile_into(
        &self,
        mip: u32,
        layer: u32,
        source: &[u8],
        rows: &mut [u8],
        row_pitch: usize,
    ) -> Result<(), FrukiLayoutError> {
        let level = self.validate_copy(mip, layer, source.len(), rows.len(), row_pitch)?;
        let bytes = usize::from(self.surface.element_bytes);
        for y in 0..level.height_elements {
            for x in 0..level.width_elements {
                let src = usize_of(self.element_offset(mip, layer, x, y)?)?;
                let dst = (y as usize)
                    .checked_mul(row_pitch)
                    .and_then(|v| v.checked_add(x as usize * bytes))
                    .ok_or(FrukiLayoutError::Overflow)?;
                rows[dst..dst + bytes].copy_from_slice(&source[src..src + bytes]);
            }
        }
        Ok(())
    }

    /// Reorganiza linhas no layout; não altera outros mips/camadas ou padding.
    pub fn tile_from(
        &self,
        mip: u32,
        layer: u32,
        rows: &[u8],
        row_pitch: usize,
        destination: &mut [u8],
    ) -> Result<(), FrukiLayoutError> {
        let level = self.validate_copy(mip, layer, destination.len(), rows.len(), row_pitch)?;
        let bytes = usize::from(self.surface.element_bytes);
        for y in 0..level.height_elements {
            for x in 0..level.width_elements {
                let dst = usize_of(self.element_offset(mip, layer, x, y)?)?;
                let src = (y as usize)
                    .checked_mul(row_pitch)
                    .and_then(|v| v.checked_add(x as usize * bytes))
                    .ok_or(FrukiLayoutError::Overflow)?;
                destination[dst..dst + bytes].copy_from_slice(&rows[src..src + bytes]);
            }
        }
        Ok(())
    }
}
