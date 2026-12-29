//! O que o driver compilou dos pipelines da própria Fruki, guardado em disco.
//! Desligado se ninguém der uma pasta.
//!
//! Só entra o que é criado por aqui, com shader nosso. O runtime não passa por
//! este arquivo: pipeline de programa carregado nunca é guardado.

use std::fs;
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};

use fruki_d3d12::biblioteca;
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
    /// Este sistema não dá biblioteca nenhuma. Tudo funciona, criado toda vez.
    Sem(String),
}

pub struct Cache {
    bib: Option<ID3D12PipelineLibrary>,
    chave: Chave,
    caminho: PathBuf,
    pub origem: Origem,
    pub lidos: u32,
    pub novos: u32,
}

impl Cache {
    /// Nada aqui é erro: com arquivo ruim começa vazio, e sem biblioteca no
    /// sistema segue sem cache. Quem usa pede os pipelines do mesmo jeito.
    pub fn abrir(disp: &ID3D12Device1, chave: Chave, pasta: &Path) -> Self {
        let caminho = chave.arquivo(pasta);
        let lido = match ler(&caminho) {
            Ok(a) => abrir(&chave, &a).map(<[u8]>::to_vec).map_err(|e| Origem::Recusado(e.to_owned())),
            Err(e) if e.kind() == ErrorKind::NotFound => Err(Origem::Novo),
            Err(e) => Err(Origem::Recusado(e.to_string())),
        };
        let codigo = |e: windows::core::Error| format!("{:#010x}", e.code().0);
        let feito = lido.and_then(|d| biblioteca(disp, d).map_err(|e| Origem::Recusado(format!("o sistema recusou: {}", codigo(e)))));
        let (bib, origem) = match feito {
            Ok(b) => (Some(b), Origem::Lido),
            Err(o) => match biblioteca(disp, Vec::new()) {
                Ok(b) => (Some(b), o),
                Err(e) => (None, Origem::Sem(codigo(e))),
            },
        };
        Self { bib, chave, caminho, origem, lidos: 0, novos: 0 }
    }

    /// O pipeline guardado com este nome ou, na falta, o que `criar` fizer.
    ///
    /// shortcut: um nome já usado para outra descrição não é trocado, e aquele
    /// pipeline é criado toda vez; pôr a soma do shader no nome se um dia ele
    /// mudar sem mudar a versão.
    fn pegar(
        &mut self, nome: &str, ler: impl FnOnce(&ID3D12PipelineLibrary, &HSTRING) -> Result<ID3D12PipelineState>, criar: impl FnOnce() -> Result<ID3D12PipelineState>,
    ) -> Result<ID3D12PipelineState> {
        let Some(bib) = &self.bib else { return criar() };
        let nome = HSTRING::from(nome);
        // Falta, outra descrição ou driver que mudou de ideia: dá no mesmo.
        if let Ok(p) = ler(bib, &nome) {
            self.lidos += 1;
            return Ok(p);
        }
        let p = criar()?;
        // SAFETY: objetos vivos do mesmo dispositivo. Não caber não é erro.
        self.novos += u32::from(unsafe { bib.StorePipeline(&nome, &p) }.is_ok());
        Ok(p)
    }

    pub fn grafico(&mut self, disp: &ID3D12Device1, nome: &str, d: &D3D12_GRAPHICS_PIPELINE_STATE_DESC) -> Result<ID3D12PipelineState> {
        // SAFETY: descrição viva durante as chamadas.
        unsafe { self.pegar(nome, |b, n| b.LoadGraphicsPipeline(n, d), || disp.CreateGraphicsPipelineState(d)) }
    }

    pub fn computacao(&mut self, disp: &ID3D12Device1, nome: &str, d: &D3D12_COMPUTE_PIPELINE_STATE_DESC) -> Result<ID3D12PipelineState> {
        // SAFETY: descrição viva durante as chamadas.
        unsafe { self.pegar(nome, |b, n| b.LoadComputePipeline(n, d), || disp.CreateComputePipelineState(d)) }
    }

    /// Escreve se houver novidade. Diz quantos bytes o driver deu.
    pub fn guardar(&self) -> std::result::Result<usize, String> {
        let Some(bib) = self.bib.as_ref().filter(|_| self.novos > 0) else { return Ok(0) };
        // SAFETY: consulta, e depois um lugar do tamanho que ela disse.
        let dados = unsafe {
            let mut d = vec![0; bib.GetSerializedSize()];
            bib.Serialize(&mut d).map_err(|e| e.to_string())?;
            d
        };
        fruki_entrada::gravar(&self.caminho, &montar(&self.chave, &dados)).map_err(|e| e.to_string())?;
        Ok(dados.len())
    }
}

#[cfg(test)]
mod provas {
    use std::ffi::c_void;
    use std::sync::{Mutex, OnceLock};

    use fruki_contrato::NaPlaca;
    use fruki_d3d12::{envolver, vivos};
    use windows::Win32::Foundation::{D3D12_ERROR_ADAPTER_NOT_FOUND, D3D12_ERROR_DRIVER_VERSION_MISMATCH, E_INVALIDARG};
    use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_11_0;
    use windows::Win32::Graphics::Dxgi::DXGI_ERROR_UNSUPPORTED;
    use windows::core::{GUID, HRESULT, IUnknown, PCWSTR, w};

    use super::*;
    use crate::interfaces::{CS, desc_c, desc_g};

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

    type Criar = unsafe extern "system" fn(*mut c_void, *const c_void, usize, *const GUID, *mut *mut c_void) -> HRESULT;
    /// O método do sistema, e o que o espião responde com bytes, sem eles e ao
    /// ler um pipeline. Zero deixa passar.
    static CERTO: OnceLock<Criar> = OnceLock::new();
    static RESPOSTAS: Mutex<[HRESULT; 3]> = Mutex::new([HRESULT(0); 3]);

    unsafe extern "system" fn criar(d: *mut c_void, b: *const c_void, n: usize, i: *const GUID, s: *mut *mut c_void) -> HRESULT {
        let [com, sem, ler] = *RESPOSTAS.lock().unwrap();
        let r = if n > 0 { com } else { sem };
        if r.is_err() {
            return r;
        }
        // SAFETY: os argumentos do sistema para o sistema; a tabela trocada
        // vaza de propósito, porque vive tanto quanto a biblioteca.
        unsafe {
            let r = CERTO.get().unwrap()(d, b, n, i, s);
            if r.is_ok() && ler.is_err() {
                let lugar = (*s).cast::<*const ID3D12PipelineLibrary_Vtbl>();
                let mut t = lugar.read().read();
                t.LoadComputePipeline = nega_c;
                t.LoadGraphicsPipeline = nega_g;
                *lugar = Box::leak(Box::new(t));
            }
            r
        }
    }
    unsafe extern "system" fn nega_c(_: *mut c_void, _: PCWSTR, _: *const D3D12_COMPUTE_PIPELINE_STATE_DESC, _: *const GUID, _: *mut *mut c_void) -> HRESULT {
        RESPOSTAS.lock().unwrap()[2]
    }
    unsafe extern "system" fn nega_g(_: *mut c_void, _: PCWSTR, _: *const D3D12_GRAPHICS_PIPELINE_STATE_DESC, _: *const GUID, _: *mut *mut c_void) -> HRESULT {
        RESPOSTAS.lock().unwrap()[2]
    }

    /// Um teste só: os passos dividem o dispositivo do sistema, que é um por placa.
    #[test]
    fn recusado_pelo_driver_segue_sem_cache_e_os_bytes_duram_o_que_a_biblioteca_dura() {
        let pasta = std::env::temp_dir().join(format!("fruki-cache-{}", std::process::id()));
        let chave = Chave { placa: "teste".into(), driver: 1 };
        // Sobra de uma vez que não chegou ao fim.
        let _ = fs::remove_file(chave.arquivo(&pasta));
        // SAFETY: a tabela do sistema é trocada por uma cópia e devolvida no fim.
        unsafe {
            let mut hosp: Option<ID3D12Device1> = None;
            D3D12CreateDevice(None, D3D_FEATURE_LEVEL_11_0, &mut hosp).unwrap();
            let hosp = hosp.unwrap();
            let d: ID3D12Device1 = envolver(ID3D12Device::clone(&hosp), Box::new(NaPlaca)).unwrap().cast().unwrap();
            let raiz: ID3D12RootSignature = d.CreateRootSignature(0, CS).unwrap();
            let vez = |com: HRESULT, sem: HRESULT, ler: HRESULT| {
                *RESPOSTAS.lock().unwrap() = [com, sem, ler];
                let mut c = Cache::abrir(&d, chave.clone(), &pasta);
                c.computacao(&d, "encher", &desc_c(&raiz)).unwrap();
                c.grafico(&d, "pintar", &desc_g(&raiz)).unwrap();
                let escrito = c.guardar().unwrap() > 0;
                (c.origem.clone(), c.lidos, c.novos, escrito)
            };

            let lugar = hosp.as_raw().cast::<*const ID3D12Device1_Vtbl>();
            let certa = *lugar;
            CERTO.set((*certa).CreatePipelineLibrary).unwrap();
            let mut espia = certa.read();
            espia.CreatePipelineLibrary = criar;
            *lugar = &espia;
            let sim = HRESULT(0);

            assert_eq!(vez(sim, sim, sim), (Origem::Novo, 0, 2, true));
            assert_eq!(vez(sim, sim, sim), (Origem::Lido, 2, 0, false));
            // Arquivo bom que o sistema não quer: por driver, por placa, por estrago.
            for r in [D3D12_ERROR_DRIVER_VERSION_MISMATCH, D3D12_ERROR_ADAPTER_NOT_FOUND, E_INVALIDARG] {
                assert_eq!(vez(r, sim, sim), (Origem::Recusado(format!("o sistema recusou: {:#010x}", r.0)), 0, 2, true));
                assert_eq!(vez(sim, sim, sim), (Origem::Lido, 2, 0, false), "não se refez depois de {r:?}");
            }
            // Abre, e recusa cada pipeline na hora de ler. Os nomes já existem.
            assert_eq!(vez(sim, sim, D3D12_ERROR_DRIVER_VERSION_MISMATCH), (Origem::Lido, 0, 0, false));
            // Sem biblioteca nenhuma, com arquivo e sem ele.
            let nada = DXGI_ERROR_UNSUPPORTED;
            let sem = (Origem::Sem(format!("{:#010x}", nada.0)), 0, 0, false);
            assert_eq!(vez(nada, nada, sim), sem);
            let arquivo = chave.arquivo(&pasta);
            let bons = abrir(&chave, &fs::read(&arquivo).unwrap()).unwrap().to_vec();
            fs::remove_file(&arquivo).unwrap();
            assert_eq!(vez(nada, nada, sim), sem);
            assert!(!arquivo.exists());

            // Os bytes contam como um objeto vivo, solto só com a última referência.
            *RESPOSTAS.lock().unwrap() = [sim; 3];
            for (d, nossos) in [(&d, 2), (&hosp, 1)] {
                let raiz: ID3D12RootSignature = d.CreateRootSignature(0, CS).unwrap();
                let antes = vivos();
                let b = biblioteca(d, bons.clone()).unwrap();
                assert_eq!(vivos(), antes + nossos);
                let outra: IUnknown = b.cast().unwrap();
                let p: ID3D12PipelineState = b.LoadComputePipeline(w!("encher"), &desc_c(&raiz)).unwrap_or_else(|_| d.CreateComputePipelineState(&desc_c(&raiz)).unwrap());
                drop(b);
                assert_eq!(vivos(), antes + nossos + usize::from(nossos == 2), "soltou os bytes com a biblioteca viva");
                drop((outra, p));
                assert_eq!(vivos(), antes, "os bytes sobraram");
                *RESPOSTAS.lock().unwrap() = [E_INVALIDARG, sim, sim];
                assert!(biblioteca(d, bons.clone()).is_err());
                assert_eq!(vivos(), antes, "a recusa deixou os bytes");
                *RESPOSTAS.lock().unwrap() = [sim; 3];
            }
            *lugar = certa;
        }
        let _ = fs::remove_dir(&pasta);
    }
}
