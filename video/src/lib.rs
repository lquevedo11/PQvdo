//! Experimental, source-controlled PC video decoder adapter.
//! Does not implement the Bink Xbox ABI, playback, audio or guest DLL exports.
#![forbid(unsafe_code)]
use bink2::{Container, Decoder, DecoderOptions, VideoFrame};

#[derive(Debug)]
pub enum ErroVideo {
    Limite(&'static str),
    Formato(&'static str),
    Codec(bink2::Error),
    EstadoInvalido,
}

impl std::fmt::Display for ErroVideo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Limite(s) => write!(f, "limite de vídeo: {s}"),
            Self::Formato(s) => write!(f, "formato de vídeo: {s}"),
            Self::Codec(e) => write!(f, "decodificador: {e}"),
            Self::EstadoInvalido => f.write_str("decodificador invalidado; reabra a entrada"),
        }
    }
}
impl std::error::Error for ErroVideo {}
impl From<bink2::Error> for ErroVideo {
    fn from(v: bink2::Error) -> Self {
        Self::Codec(v)
    }
}

pub type Resultado<T> = std::result::Result<T, ErroVideo>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LimitesVideo {
    pub bytes_arquivo: usize,
    pub largura: u32,
    pub altura: u32,
    pub quadros: u32,
    pub trilhas_audio: u32,
    pub bytes_pacote: u32,
    pub threads: usize,
}

impl Default for LimitesVideo {
    fn default() -> Self {
        Self {
            bytes_arquivo: 256 * 1024 * 1024,
            largura: 4096,
            altura: 2160,
            quadros: 180_000,
            trilhas_audio: 32,
            bytes_pacote: 8 * 1024 * 1024,
            threads: 2,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InfoVideo {
    pub revisao: u8,
    pub largura: u32,
    pub altura: u32,
    pub quadros: usize,
    pub fps_num: u32,
    pub fps_den: u32,
    pub trilhas_audio: usize,
    pub alpha: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuadroVideo {
    pub indice: usize,
    pub pts_ns: u128,
    pub largura: usize,
    pub altura: usize,
    pub luma: Vec<u8>,
    pub cb: Vec<u8>,
    pub cr: Vec<u8>,
    pub alpha: Option<Vec<u8>>,
    pub quadro_chave: bool,
}

pub struct FrukiVideo<'a> {
    container: Container<'a>,
    codec: Decoder,
    info: InfoVideo,
    proximo: usize,
    invalido: bool,
}

// Strict preflight for a bounded, plain, complete KB2 container only.
fn le32(bytes: &[u8], off: usize) -> Resultado<u32> {
    let raw = bytes
        .get(off..off + 4)
        .ok_or(ErroVideo::Formato("cabeçalho truncado"))?;
    Ok(u32::from_le_bytes(
        raw.try_into()
            .map_err(|_| ErroVideo::Formato("cabeçalho"))?,
    ))
}

impl<'a> FrukiVideo<'a> {
    /// Open a bounded in-memory plain KB2 video. No files, network, audio playback or GPU calls.
    pub fn abrir(bytes: &'a [u8], lim: LimitesVideo) -> Resultado<Self> {
        if bytes.len() > lim.bytes_arquivo {
            return Err(ErroVideo::Limite("tamanho do arquivo"));
        }
        if !bytes.starts_with(b"KB2") {
            return Err(ErroVideo::Formato("somente KB2 sem encapsulamento"));
        }
        if (u64::from(le32(bytes, 4)?) + 8) != bytes.len() as u64 {
            return Err(ErroVideo::Formato("tamanho declarado divergente"));
        }
        let n = le32(bytes, 8)?;
        let maior = le32(bytes, 12)?;
        let w = le32(bytes, 20)?;
        let h = le32(bytes, 24)?;
        let fps_num = le32(bytes, 28)?;
        let fps_den = le32(bytes, 32)?;
        let faixas = le32(bytes, 40)?;
        if n == 0 || n > lim.quadros.min(180_000) {
            return Err(ErroVideo::Limite("quantidade de quadros"));
        }
        if w == 0 || h == 0 || w > lim.largura.min(4096) || h > lim.altura.min(2160) {
            return Err(ErroVideo::Limite("dimensões"));
        }
        if faixas > lim.trilhas_audio.min(32) {
            return Err(ErroVideo::Limite("trilhas de áudio"));
        }
        if maior == 0 || maior > lim.bytes_pacote.min(8 * 1024 * 1024) {
            return Err(ErroVideo::Limite("pacote"));
        }
        if fps_num == 0 || fps_den == 0 || u64::from(fps_num) > u64::from(fps_den) * 240 {
            return Err(ErroVideo::Formato("taxa de quadros inválida"));
        }
        if !(1..=4).contains(&lim.threads) {
            return Err(ErroVideo::Limite("threads de vídeo (1 a 4)"));
        }

        let container = Container::parse(bytes)?;
        if !container.header.frames.first().is_some_and(|f| f.keyframe) {
            return Err(ErroVideo::Formato("primeiro quadro não é chave"));
        }
        for f in &container.header.frames {
            if f.size == 0 || f.size > maior || f.size > lim.bytes_pacote {
                return Err(ErroVideo::Formato("índice de quadro inválido"));
            }
            if u64::from(f.offset) + u64::from(f.size) > bytes.len() as u64 {
                return Err(ErroVideo::Formato("quadro fora do arquivo"));
            }
        }
        let mut codec = Decoder::new(&container.header)?;
        codec.set_options(DecoderOptions {
            threads: lim.threads,
            conceal_slice_errors: false,
            disable_loop_filter: false,
            ..Default::default()
        });
        let info = InfoVideo {
            revisao: container.header.revision,
            largura: w,
            altura: h,
            quadros: container.num_frames(),
            fps_num,
            fps_den,
            trilhas_audio: container.header.audio_tracks.len(),
            alpha: container.header.has_alpha(),
        };
        Ok(Self {
            container,
            codec,
            info,
            proximo: 0,
            invalido: false,
        })
    }
    pub fn info(&self) -> InfoVideo {
        self.info
    }

    /// Decode exactly one native video frame. EOS is None, errors invalidate the stream.
    /// Returned planes are CPU-owned, not a DirectX texture; audio is not decoded.
    pub fn proximo_quadro(&mut self) -> Resultado<Option<QuadroVideo>> {
        if self.invalido {
            return Err(ErroVideo::EstadoInvalido);
        }
        if self.proximo == self.info.quadros {
            return Ok(None);
        }
        let indice = self.proximo;
        let frame = match self.decodificar(indice) {
            Ok(frame) => frame,
            Err(e) => {
                self.invalido = true;
                return Err(e);
            }
        };
        self.proximo += 1;
        let pts_ns = indice as u128 * u128::from(self.info.fps_den) * 1_000_000_000u128
            / u128::from(self.info.fps_num);
        Ok(Some(QuadroVideo {
            indice,
            pts_ns,
            largura: frame.width,
            altura: frame.height,
            luma: frame.y,
            cb: frame.u,
            cr: frame.v,
            alpha: frame.alpha,
            quadro_chave: frame.keyframe,
        }))
    }
    fn decodificar(&mut self, i: usize) -> Resultado<VideoFrame> {
        let pacote = self.container.frame(i)?;
        let frame = self.codec.decode(pacote.video, pacote.keyframe)?;
        let w = self.info.largura as usize;
        let h = self.info.altura as usize;
        let lum = w * h;
        let chroma = w.div_ceil(2) * h.div_ceil(2);
        if frame.width != w
            || frame.height != h
            || frame.y.len() != lum
            || frame.u.len() != chroma
            || frame.v.len() != chroma
            || frame.alpha.as_ref().map(Vec::len) != self.info.alpha.then_some(lum)
            || frame.keyframe != pacote.keyframe
        {
            return Err(ErroVideo::Formato("resultado inconsistente"));
        }
        Ok(frame)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // Generated silent flat 32x32 frames from the public clean-room specification.
    // Integer intra MB: LSB-first sequence 11001010 (0x53), all DC/AC residuals zero.
    // Following inter MB: SKIP (000). Each packet has an aligned 32-bit flags + padding.
    fn teste_bk2() -> Vec<u8> {
        let mut a = b"KB2g".to_vec();
        let tabela: u32 = 52;
        let pkt: u32 = 6;
        for v in [
            tabela + 2 * pkt - 8,
            2,
            pkt,
            0,
            32,
            32,
            30,
            1,
            0,
            0,
            tabela | 1,
            tabela + pkt,
        ] {
            a.extend_from_slice(&v.to_le_bytes());
        }
        a.extend_from_slice(&[0, 0, 0, 0, 0x53, 0]);
        a.extend_from_slice(&[0, 0, 0, 0, 0, 0]);
        a
    }
    #[test]
    fn valida_quadro_chave_e_inter() {
        let f = teste_bk2();
        let mut video = FrukiVideo::abrir(&f, LimitesVideo::default()).unwrap();
        assert_eq!(video.info().trilhas_audio, 0);
        let a = video.proximo_quadro().unwrap().unwrap();
        let b = video.proximo_quadro().unwrap().unwrap();
        assert!(a.quadro_chave && !b.quadro_chave);
        assert_eq!((a.largura, a.altura), (32, 32));
        assert!(a.luma.iter().chain(&a.cb).chain(&a.cr).all(|x| *x == 128));
        assert_eq!(a.luma, b.luma);
        assert_eq!(a.cb, b.cb);
        assert_eq!(a.cr, b.cr);
        assert_eq!((a.pts_ns, b.pts_ns), (0, 33_333_333));
        assert!(video.proximo_quadro().unwrap().is_none());
        assert!(video.proximo_quadro().unwrap().is_none());
    }
    #[test]
    fn recusa_largura_e_truncados() {
        let f = teste_bk2();
        assert!(
            FrukiVideo::abrir(
                &f,
                LimitesVideo {
                    largura: 31,
                    ..Default::default()
                }
            )
            .is_err()
        );
        for n in 0..f.len() {
            assert!(FrukiVideo::abrir(&f[..n], LimitesVideo::default()).is_err());
        }
    }
    #[test]
    fn recusa_indice_sem_chave_e_tamanho_errado() {
        let mut f = teste_bk2();
        f[44] &= !1;
        assert!(FrukiVideo::abrir(&f, LimitesVideo::default()).is_err());
        let mut f = teste_bk2();
        f[12] = 5; // frame sizes are 6, exceeding declared packet maximum.
        assert!(FrukiVideo::abrir(&f, LimitesVideo::default()).is_err());
    }
    #[test]
    fn erro_de_codec_nao_vira_quadro_falso() {
        let mut f = teste_bk2();
        // Corrupt flags and packet, retain valid container shape.
        f[52..58].fill(0xFF);
        let mut video = FrukiVideo::abrir(&f, LimitesVideo::default()).unwrap();
        assert!(video.proximo_quadro().is_err());
        assert!(matches!(
            video.proximo_quadro(),
            Err(ErroVideo::EstadoInvalido)
        ));
    }
}
