//! O que o driver compilou dos pipelines da própria Fruki, guardado em disco.
//! Desligado se ninguém der uma pasta.
//!
//! Só entra o que é criado por aqui, com shader nosso. O runtime não passa por
//! este arquivo: pipeline de programa carregado nunca é guardado.

use std::fs;
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::{IDXGIAdapter1, IDXGIDevice};
use windows::core::{HSTRING, Interface, Result};

/// Mais que isto não é nosso: são poucos pipelines.
const MAXIMO: u64 = 64 << 20;

/// De quem é um cache: a placa, o driver e a versão da Fruki. O sistema ainda
/// confere o dele por dentro, e recusa o de outro driver ou de outra placa.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Chave {
    pub placa: String,
    pub driver: i64,
}

impl Chave {
    /// `None` se a placa não diz a versão do driver: sem ela não há cache.
    pub fn da_placa(p: &IDXGIAdapter1) -> Option<Self> {
        // SAFETY: consultas. Para esta interface a resposta é a versão do driver.
        let (d, driver) = unsafe { (p.GetDesc1().ok()?, p.CheckInterfaceSupport(&IDXGIDevice::IID).ok()?) };
        Some(Self { placa: format!("{:04x}-{:04x}-{:08x}-{:02x}", d.VendorId, d.DeviceId, d.SubSysId, d.Revision), driver })
    }
    fn linha(&self) -> String {
        format!("fruki-pso 1 {} placa {} driver {:016x}\n", env!("CARGO_PKG_VERSION"), self.placa, self.driver)
    }
    /// Um arquivo por placa: driver novo escreve por cima do velho.
    pub fn arquivo(&self, pasta: &Path) -> PathBuf {
        pasta.join(format!("pso-{}.bin", self.placa))
    }
}

/// FNV-1a: contra arquivo estragado, não contra quem o estrague de propósito.
fn soma(d: &[u8]) -> u64 {
    d.iter().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x100_0000_01b3))
}

pub fn montar(c: &Chave, dados: &[u8]) -> Vec<u8> {
    [c.linha().as_bytes(), &soma(dados).to_le_bytes(), dados].concat()
}

fn abrir<'a>(c: &Chave, arquivo: &'a [u8]) -> std::result::Result<&'a [u8], &'static str> {
    let resto = arquivo.strip_prefix(c.linha().as_bytes()).ok_or("de outra placa, driver ou versão")?;
    let (s, dados) = resto.split_first_chunk().ok_or("cortado")?;
    if soma(dados) == u64::from_le_bytes(*s) { Ok(dados) } else { Err("estragado") }
}

fn ler(caminho: &Path) -> std::io::Result<Vec<u8>> {
    let mut v = Vec::new();
    fs::File::open(caminho)?.take(MAXIMO + 1).read_to_end(&mut v)?;
    if v.len() as u64 > MAXIMO { Err(ErrorKind::FileTooLarge.into()) } else { Ok(v) }
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Origem {
    Novo,
    Lido,
    /// Havia um, que não serve, e por quê. Começa vazio.
    Recusado(String),
}

/// Vazia se `dados` for vazio: aí o ponteiro tem de ser nulo, e o de uma fatia
/// vazia não é.
///
/// # Safety
/// `dados` tem de viver mais que a biblioteca, que aponta para ele sem copiar.
pub unsafe fn biblioteca(disp: &ID3D12Device1, dados: &[u8]) -> Result<ID3D12PipelineLibrary> {
    let p = if dados.is_empty() { std::ptr::null() } else { dados.as_ptr().cast() };
    let mut b = std::ptr::null_mut();
    // SAFETY: argumentos vivos; a resposta é uma referência nova desse tipo.
    unsafe {
        (disp.vtable().CreatePipelineLibrary)(disp.as_raw(), p, dados.len(), &ID3D12PipelineLibrary::IID, &mut b).ok()?;
        Ok(ID3D12PipelineLibrary::from_raw(b))
    }
}

pub struct Cache {
    bib: ID3D12PipelineLibrary,
    // Depois de `bib`, que aponta para dentro dele sem copiar.
    _dados: Vec<u8>,
    chave: Chave,
    caminho: PathBuf,
    pub origem: Origem,
    pub lidos: u32,
    pub novos: u32,
}

impl Cache {
    /// Um arquivo ruim nunca é erro: o cache começa vazio. Erro é o sistema não
    /// ter biblioteca de pipelines.
    pub fn abrir(disp: &ID3D12Device1, chave: Chave, pasta: &Path) -> Result<Self> {
        let caminho = chave.arquivo(pasta);
        let lido = match ler(&caminho) {
            Ok(a) => abrir(&chave, &a).map(<[u8]>::to_vec).map_err(|e| Origem::Recusado(e.to_owned())),
            Err(e) if e.kind() == ErrorKind::NotFound => Err(Origem::Novo),
            Err(e) => Err(Origem::Recusado(e.to_string())),
        };
        // SAFETY: os dados vão para dentro do cache e vivem mais que a biblioteca.
        let feito = lido.and_then(|d| {
            unsafe { biblioteca(disp, &d) }.map(|b| (b, d)).map_err(|e| Origem::Recusado(format!("o sistema recusou: {:#010x}", e.code().0)))
        });
        let (bib, dados, origem) = match feito {
            Ok((b, d)) => (b, d, Origem::Lido),
            // SAFETY: biblioteca vazia.
            Err(o) => (unsafe { biblioteca(disp, &[]) }?, Vec::new(), o),
        };
        Ok(Self { bib, _dados: dados, chave, caminho, origem, lidos: 0, novos: 0 })
    }

    /// O pipeline guardado com este nome ou, na falta, o que `criar` fizer.
    ///
    /// shortcut: um nome já usado para outra descrição não é trocado, e aquele
    /// pipeline é criado toda vez; pôr a soma do shader no nome se um dia ele
    /// mudar sem mudar a versão.
    fn pegar(&mut self, nome: &str, achado: Result<ID3D12PipelineState>, criar: impl FnOnce() -> Result<ID3D12PipelineState>) -> Result<ID3D12PipelineState> {
        match achado {
            Ok(p) => {
                self.lidos += 1;
                Ok(p)
            }
            // Falta, outra descrição ou driver que mudou de ideia: dá no mesmo.
            Err(_) => {
                let p = criar()?;
                // SAFETY: objetos vivos do mesmo dispositivo. Não caber não é erro.
                self.novos += u32::from(unsafe { self.bib.StorePipeline(&HSTRING::from(nome), &p) }.is_ok());
                Ok(p)
            }
        }
    }

    pub fn grafico(&mut self, disp: &ID3D12Device1, nome: &str, d: &D3D12_GRAPHICS_PIPELINE_STATE_DESC) -> Result<ID3D12PipelineState> {
        // SAFETY: descrição viva durante as chamadas.
        unsafe { self.pegar(nome, self.bib.LoadGraphicsPipeline(&HSTRING::from(nome), d), || disp.CreateGraphicsPipelineState(d)) }
    }

    pub fn computacao(&mut self, disp: &ID3D12Device1, nome: &str, d: &D3D12_COMPUTE_PIPELINE_STATE_DESC) -> Result<ID3D12PipelineState> {
        // SAFETY: descrição viva durante as chamadas.
        unsafe { self.pegar(nome, self.bib.LoadComputePipeline(&HSTRING::from(nome), d), || disp.CreateComputePipelineState(d)) }
    }

    /// Escreve se houver novidade. Diz quantos bytes o driver deu.
    pub fn guardar(&self) -> std::result::Result<usize, String> {
        if self.novos == 0 {
            return Ok(0);
        }
        // SAFETY: consulta, e depois um lugar do tamanho que ela disse.
        let dados = unsafe {
            let mut d = vec![0; self.bib.GetSerializedSize()];
            self.bib.Serialize(&mut d).map_err(|e| e.to_string())?;
            d
        };
        fruki_entrada::gravar(&self.caminho, &montar(&self.chave, &dados)).map_err(|e| e.to_string())?;
        Ok(dados.len())
    }
}

#[cfg(test)]
mod provas {
    use super::*;

    #[test]
    fn so_abre_o_que_e_da_mesma_chave_e_esta_inteiro() {
        let c = Chave { placa: "10de-28a1-00000000-a1".into(), driver: 7 };
        let certo = montar(&c, b"dados");
        assert_eq!(abrir(&c, &certo), Ok(&b"dados"[..]));
        assert_eq!(abrir(&c, &montar(&c, b"")), Ok(&b""[..]));
        assert!(abrir(&Chave { driver: 8, ..c.clone() }, &certo).is_err());
        assert!(abrir(&Chave { placa: "10de-28a1-00000000-a2".into(), ..c.clone() }, &certo).is_err());
        for n in 0..certo.len() {
            assert!(abrir(&c, &certo[..n]).is_err(), "cortado em {n}");
            let mut ruim = certo.clone();
            ruim[n] ^= 1;
            assert!(abrir(&c, &ruim).is_err(), "trocado em {n}");
        }
    }
}
