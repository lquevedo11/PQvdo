//! O que o driver compilou dos pipelines da própria Fruki, guardado em disco.
//! Desligado se ninguém der uma pasta.
//!
//! Só entra o que é criado por aqui, com shader nosso. O runtime não passa por
//! este arquivo: pipeline de programa carregado nunca é guardado.

use std::fs;
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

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
        format!("fruki-pso 2 {} placa {} driver {:016x}\n", env!("CARGO_PKG_VERSION"), self.placa, self.driver)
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

/// O nome no cache leva a soma do que o pipeline é de fato: shader ou descrição
/// que mude vira outro nome, em vez de brigar com o velho. O sistema ainda
/// compara tudo ao ler, então uma soma igual por azar não troca um pelo outro.
fn marcado(nome: &str, partes: &[&[u8]]) -> HSTRING {
    let v: Vec<u8> = partes.iter().flat_map(|p| (p.len() as u64).to_le_bytes().into_iter().chain(p.iter().copied())).collect();
    format!("{nome}-{:016x}", soma(&v)).into()
}

/// `raiz` são os bytes da assinatura: a descrição só tem o objeto pronto.
pub fn nome_c(nome: &str, raiz: &[u8], d: &D3D12_COMPUTE_PIPELINE_STATE_DESC) -> HSTRING {
    marcado(nome, &[raiz, codigo(&d.CS), format!("{:?}", (d.NodeMask, d.Flags)).as_bytes()])
}

pub fn nome_g(nome: &str, raiz: &[u8], d: &D3D12_GRAPHICS_PIPELINE_STATE_DESC) -> HSTRING {
    let estado = (d.BlendState, d.SampleMask, d.RasterizerState, d.DepthStencilState, d.IBStripCutValue, d.PrimitiveTopologyType);
    let saida = (d.NumRenderTargets, d.RTVFormats, d.DSVFormat, d.SampleDesc, d.NodeMask, d.Flags);
    let [vs, ps, ds, hs, gs] = [&d.VS, &d.PS, &d.DS, &d.HS, &d.GS].map(codigo);
    marcado(nome, &[raiz, vs, ps, ds, hs, gs, format!("{estado:?}{saida:?}").as_bytes()])
}

fn codigo(b: &D3D12_SHADER_BYTECODE) -> &[u8] {
    // SAFETY: a descrição está viva, e o D3D12 lê estes mesmos bytes.
    if b.BytecodeLength == 0 { &[] } else { unsafe { std::slice::from_raw_parts(b.pShaderBytecode.cast(), b.BytecodeLength) } }
}

pub fn montar(c: &Chave, dados: &[u8]) -> Vec<u8> {
    [c.linha().as_bytes(), &soma(dados).to_le_bytes(), dados].concat()
}

fn abrir<'a>(c: &Chave, arquivo: &'a [u8]) -> std::result::Result<&'a [u8], &'static str> {
    let resto = arquivo.strip_prefix(c.linha().as_bytes()).ok_or("de outra placa, driver ou versão")?;
    let (s, dados) = resto.split_first_chunk().ok_or("cortado")?;
    if soma(dados) == u64::from_le_bytes(*s) { Ok(dados) } else { Err("estragado") }
}

/// Se `n` bytes do driver, com o cabeçalho de [`montar`], ainda passam em [`ler`].
fn cabe(c: &Chave, n: usize) -> bool {
    (n as u64).checked_add(c.linha().len() as u64 + 8).is_some_and(|t| t <= MAXIMO)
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
    pub etapas: Etapas,
}

/// Quanto levou cada passo, na ordem em que foi dado.
#[derive(Default)]
pub struct Etapas(pub Vec<(&'static str, Duration)>);

impl Etapas {
    pub fn medir<T>(&mut self, nome: &'static str, f: impl FnOnce() -> T) -> T {
        let t = Instant::now();
        let r = f();
        self.0.push((nome, t.elapsed()));
        r
    }
}

impl Cache {
    /// Nada aqui é erro: com arquivo ruim começa vazio, e sem biblioteca no
    /// sistema segue sem cache. Quem usa pede os pipelines do mesmo jeito.
    pub fn abrir(disp: &ID3D12Device1, chave: Chave, pasta: &Path) -> Self {
        let caminho = chave.arquivo(pasta);
        let mut etapas = Etapas::default();
        let lido = match etapas.medir("ler o arquivo", || ler(&caminho)) {
            Ok(a) => etapas.medir("conferir a soma", || abrir(&chave, &a).map(<[u8]>::to_vec)).map_err(|e| Origem::Recusado(e.to_owned())),
            Err(e) if e.kind() == ErrorKind::NotFound => Err(Origem::Novo),
            Err(e) => Err(Origem::Recusado(e.to_string())),
        };
        let codigo = |e: windows::core::Error| format!("{:#010x}", e.code().0);
        let feito = lido.and_then(|d| etapas.medir("abrir a biblioteca", || biblioteca(disp, d)).map_err(|e| Origem::Recusado(format!("o sistema recusou: {}", codigo(e)))));
        let (bib, origem) = match feito {
            Ok(b) => (Some(b), Origem::Lido),
            Err(o) => match etapas.medir("abrir a biblioteca", || biblioteca(disp, Vec::new())) {
                Ok(b) => (Some(b), o),
                Err(e) => (None, Origem::Sem(codigo(e))),
            },
        };
        Self { bib, chave, caminho, origem, lidos: 0, novos: 0, etapas }
    }

    /// O pipeline guardado com este nome ou, na falta, o que `criar` fizer.
    ///
    /// shortcut: o que ficou de um shader antigo só sai quando muda o driver ou a
    /// versão; varrer se algum dia chegar perto do `MAXIMO`.
    fn pegar(
        &mut self, nome: &HSTRING, ler: impl FnOnce(&ID3D12PipelineLibrary, &HSTRING) -> Result<ID3D12PipelineState>, criar: impl FnOnce() -> Result<ID3D12PipelineState>,
    ) -> Result<ID3D12PipelineState> {
        let Some(bib) = &self.bib else { return criar() };
        // Falta, outra descrição ou driver que mudou de ideia: dá no mesmo.
        if let Ok(p) = self.etapas.medir("pedir à biblioteca", || ler(bib, nome)) {
            self.lidos += 1;
            return Ok(p);
        }
        let p = self.etapas.medir("criar", criar)?;
        // SAFETY: objetos vivos do mesmo dispositivo. Não caber não é erro.
        self.novos += u32::from(self.etapas.medir("pôr na biblioteca", || unsafe { bib.StorePipeline(nome, &p) }).is_ok());
        Ok(p)
    }

    pub fn grafico(&mut self, disp: &ID3D12Device1, nome: &str, raiz: &[u8], d: &D3D12_GRAPHICS_PIPELINE_STATE_DESC) -> Result<ID3D12PipelineState> {
        // SAFETY: descrição viva durante as chamadas.
        unsafe {
            // Nada nosso usa estes dois, e `nome_g` não os lê: fora do cache.
            if d.InputLayout.NumElements != 0 || d.StreamOutput.NumEntries != 0 {
                return disp.CreateGraphicsPipelineState(d);
            }
            let nome = self.etapas.medir("fazer o nome", || nome_g(nome, raiz, d));
            self.pegar(&nome, |b, n| b.LoadGraphicsPipeline(n, d), || disp.CreateGraphicsPipelineState(d))
        }
    }

    pub fn computacao(&mut self, disp: &ID3D12Device1, nome: &str, raiz: &[u8], d: &D3D12_COMPUTE_PIPELINE_STATE_DESC) -> Result<ID3D12PipelineState> {
        // SAFETY: descrição viva durante as chamadas.
        unsafe {
            let nome = self.etapas.medir("fazer o nome", || nome_c(nome, raiz, d));
            self.pegar(&nome, |b, n| b.LoadComputePipeline(n, d), || disp.CreateComputePipelineState(d))
        }
    }

    /// Escreve se houver novidade. Diz quantos bytes o driver deu. O que `ler`
    /// recusaria não chega a ser alocado, e o arquivo de antes fica.
    pub fn guardar(&self) -> std::result::Result<usize, String> {
        let Some(bib) = self.bib.as_ref().filter(|_| self.novos > 0) else { return Ok(0) };
        // SAFETY: consulta, e depois um lugar do tamanho que ela disse.
        let dados = unsafe {
            let n = bib.GetSerializedSize();
            if !cabe(&self.chave, n) {
                return Err(format!("o driver deu {n} bytes, e o cache vai até {MAXIMO}"));
            }
            let mut d = vec![0; n];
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
    use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
    use std::sync::{Mutex, OnceLock};

    use fruki_contrato::NaPlaca;
    use fruki_d3d12::{envolver, vivos};
    use windows::Win32::Foundation::{D3D12_ERROR_ADAPTER_NOT_FOUND, D3D12_ERROR_DRIVER_VERSION_MISMATCH, E_INVALIDARG};
    use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_11_0;
    use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
    use windows::Win32::Graphics::Dxgi::DXGI_ERROR_UNSUPPORTED;
    use windows::core::{GUID, HRESULT, IUnknown, PCWSTR};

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

    #[test]
    fn so_escreve_o_que_consegue_ler() {
        let c = Chave { placa: "teste-limite".into(), driver: 7 };
        let cheio = MAXIMO as usize - montar(&c, b"").len();
        assert!(cabe(&c, cheio) && !cabe(&c, cheio + 1) && !cabe(&c, usize::MAX));
        let arquivo = std::env::temp_dir().join(format!("fruki-limite-{}", std::process::id()));
        for (n, certo) in [(cheio, true), (cheio + 1, false)] {
            fs::write(&arquivo, montar(&c, &vec![7; n])).unwrap();
            assert_eq!(ler(&arquivo).is_ok(), certo, "{n}");
        }
        fs::remove_file(&arquivo).unwrap();
    }

    #[test]
    fn o_nome_muda_com_shader_assinatura_e_estado() {
        let (c, g) = (D3D12_COMPUTE_PIPELINE_STATE_DESC::default, D3D12_GRAPHICS_PIPELINE_STATE_DESC::default);
        let com = |b: &'static [u8]| D3D12_SHADER_BYTECODE { pShaderBytecode: b.as_ptr().cast(), BytecodeLength: b.len() };
        let mut nomes = vec![nome_c("a", b"r", &c()), nome_c("b", b"r", &c()), nome_c("a", b"s", &c())];
        nomes.push(nome_c("a", b"r", &D3D12_COMPUTE_PIPELINE_STATE_DESC { CS: com(b"x"), ..c() }));
        nomes.push(nome_c("a", b"r", &D3D12_COMPUTE_PIPELINE_STATE_DESC { CS: com(b"y"), ..c() }));
        nomes.push(nome_c("a", b"r", &D3D12_COMPUTE_PIPELINE_STATE_DESC { NodeMask: 1, ..c() }));
        type G = D3D12_GRAPHICS_PIPELINE_STATE_DESC;
        let muda: [&dyn Fn(&mut G); 18] = [
            &|_| (),
            &|d| d.VS = com(b"x"),
            &|d| d.PS = com(b"x"),
            &|d| d.DS = com(b"x"),
            &|d| d.HS = com(b"x"),
            &|d| d.GS = com(b"x"),
            &|d| d.BlendState.RenderTarget[7].RenderTargetWriteMask = 1,
            &|d| d.SampleMask = 1,
            &|d| d.RasterizerState.DepthBias = 1,
            &|d| d.DepthStencilState.StencilReadMask = 1,
            &|d| d.IBStripCutValue.0 = 1,
            &|d| d.PrimitiveTopologyType.0 = 1,
            &|d| d.RTVFormats[7].0 = 1,
            &|d| d.DSVFormat.0 = 1,
            &|d| d.SampleDesc.Quality = 1,
            &|d| d.NumRenderTargets = 1,
            &|d| d.NodeMask = 1,
            &|d| d.Flags.0 = 1,
        ];
        for m in muda {
            let mut d = g();
            m(&mut d);
            nomes.push(nome_g("g", b"r", &d));
            assert_eq!(nomes.last(), Some(&nome_g("g", b"r", &d)), "não se repete");
        }
        nomes.push(nome_g("g", b"s", &g()));
        let n = nomes.len();
        nomes.sort();
        nomes.dedup();
        assert_eq!(nomes.len(), n);
    }

    type Criar = unsafe extern "system" fn(*mut c_void, *const c_void, usize, *const GUID, *mut *mut c_void) -> HRESULT;
    /// O método do sistema, e o que o espião responde com bytes, sem eles e ao
    /// ler um pipeline. Zero deixa passar.
    static CERTO: OnceLock<Criar> = OnceLock::new();
    static RESPOSTAS: Mutex<[HRESULT; 3]> = Mutex::new([HRESULT(0); 3]);
    /// O tamanho que a biblioteca diz ter. Zero deixa o dela.
    static TAMANHO: AtomicUsize = AtomicUsize::new(0);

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
            if r.is_ok() && (ler.is_err() || TAMANHO.load(Relaxed) > 0) {
                let lugar = (*s).cast::<*const ID3D12PipelineLibrary_Vtbl>();
                let mut t = lugar.read().read();
                if ler.is_err() {
                    t.LoadComputePipeline = nega_c;
                    t.LoadGraphicsPipeline = nega_g;
                }
                if TAMANHO.load(Relaxed) > 0 {
                    t.GetSerializedSize = tamanho;
                }
                *lugar = Box::leak(Box::new(t));
            }
            r
        }
    }
    unsafe extern "system" fn tamanho(_: *mut c_void) -> usize {
        TAMANHO.load(Relaxed)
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
        let _um = crate::interfaces::provas::UM_POR_VEZ.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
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
                c.computacao(&d, "encher", CS, &desc_c(&raiz)).unwrap();
                c.grafico(&d, "pintar", CS, &desc_g(&raiz)).unwrap();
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

            // Um driver que diz um tamanho absurdo: nada é alocado nem escrito.
            assert_eq!(vez(sim, sim, sim), (Origem::Novo, 0, 2, true));
            let antes = fs::read(&arquivo).unwrap();
            TAMANHO.store(usize::MAX, Relaxed);
            let mut c = Cache::abrir(&d, chave.clone(), &pasta);
            // O mesmo nome com outra descrição é outro pipeline.
            let mut outra = desc_g(&raiz);
            outra.RTVFormats[0] = DXGI_FORMAT_B8G8R8A8_UNORM;
            c.grafico(&d, "pintar", CS, &outra).unwrap();
            assert_eq!((c.lidos, c.novos), (0, 1));
            assert!(c.guardar().is_err() && fs::read(&arquivo).unwrap() == antes);
            drop(c);
            TAMANHO.store(0, Relaxed);
            for contas in [(0, 1), (1, 0)] {
                let mut c = Cache::abrir(&d, chave.clone(), &pasta);
                c.grafico(&d, "pintar", CS, &outra).unwrap();
                assert_eq!((c.lidos, c.novos), contas);
                c.guardar().unwrap();
            }
            assert_eq!(vez(sim, sim, sim), (Origem::Lido, 2, 0, false), "a outra tomou o lugar desta");
            fs::remove_file(&arquivo).unwrap();

            // Os bytes contam como um objeto vivo, solto só com a última referência.
            *RESPOSTAS.lock().unwrap() = [sim; 3];
            for (d, nossos) in [(&d, 2), (&hosp, 1)] {
                let raiz: ID3D12RootSignature = d.CreateRootSignature(0, CS).unwrap();
                let antes = vivos();
                let b = biblioteca(d, bons.clone()).unwrap();
                assert_eq!(vivos(), antes + nossos);
                let outra: IUnknown = b.cast().unwrap();
                let p: ID3D12PipelineState = b.LoadComputePipeline(&nome_c("encher", CS, &desc_c(&raiz)), &desc_c(&raiz)).unwrap_or_else(|_| d.CreateComputePipelineState(&desc_c(&raiz)).unwrap());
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
