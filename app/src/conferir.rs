//! A mesma cena, no mesmo módulo, por caminhos diferentes: tem de dar a mesma
//! imagem, byte a byte.

use std::ffi::{CString, c_void};
use std::path::Path;
use std::process::ExitCode;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, PoisonError};

use fruki_carregador::{Modulo, Nome};
use fruki_contrato::{Admissao, Conta, Epocas, Onde, Pedido, Politica};
use crate::janela;
use windows::Win32::Foundation::HMODULE;
use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_11_0;
use windows::Win32::Graphics::Direct3D12::{D3D12CreateDevice, ID3D12Device};
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory2, DXGI_CREATE_FACTORY_FLAGS, IDXGIAdapter1, IDXGIFactory4};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_DEFAULT_DIRS, LoadLibraryExW};
use windows::core::{HSTRING, PCSTR};

static PROVA: &[u8] = include_bytes!("../../gerado/prova.bin");
static IMAGENS: Mutex<Vec<Vec<u8>>> = Mutex::new(Vec::new());
const QUADROS: usize = 2;

extern "system" fn relato(largura: u32, altura: u32, passo: u32, pontos: *const u8) {
    let linha = largura as usize * 4;
    let mut im = format!("P7\nWIDTH {largura}\nHEIGHT {altura}\nDEPTH 4\nMAXVAL 255\nTUPLTYPE RGB_ALPHA\nENDHDR\n").into_bytes();
    for y in 0..altura as usize {
        // SAFETY: o módulo entrega `altura` linhas mapeadas, a cada `passo` bytes.
        im.extend_from_slice(unsafe { std::slice::from_raw_parts(pontos.add(y * passo as usize), linha) });
    }
    IMAGENS.lock().unwrap_or_else(PoisonError::into_inner).push(im);
}

fn do_sistema(dll: &str, nome: Nome) -> Option<u64> {
    let texto;
    let nome = match nome {
        Nome::Texto(n) => {
            texto = CString::new(n).ok()?;
            PCSTR(texto.as_ptr().cast())
        }
        Nome::Ordinal(n) => PCSTR(usize::from(n) as *const u8),
    };
    // SAFETY: bibliotecas do sistema, que ficam carregadas até o fim.
    unsafe {
        let m: HMODULE = LoadLibraryExW(&HSTRING::from(dll), None, LOAD_LIBRARY_SEARCH_DEFAULT_DIRS).ok()?;
        GetProcAddress(m, nome).map(|f| f as *const c_void as u64)
    }
}

/// Responde sempre o mesmo lugar e confere o ciclo que o contrato promete.
#[derive(Default)]
struct Contas {
    pedidos: AtomicU64,
    no_pc: AtomicU64,
    criados: AtomicU64,
    desfeitos: AtomicU64,
    liberados: AtomicU64,
    envios: AtomicU64,
    fora_de_ordem: AtomicU64,
}

struct Fixa {
    onde: Onde,
    contas: Arc<Contas>,
    ultimo: Mutex<(Epocas, Epocas)>,
}

impl Politica for Fixa {
    fn colocar(&self, _: &Pedido, _: &dyn Fn() -> Conta) -> Onde {
        self.contas.pedidos.fetch_add(1, Relaxed);
        self.onde
    }
    fn criado(&self, p: &Pedido, onde: Onde) {
        self.contas.criados.fetch_add(1, Relaxed);
        let deslocado = onde == Onde::Pc && matches!(p.uso, fruki_contrato::Uso::Textura);
        self.contas.no_pc.fetch_add(u64::from(deslocado), Relaxed);
    }
    fn desfeito(&self, _: u64) {
        self.contas.desfeitos.fetch_add(1, Relaxed);
    }
    fn liberado(&self, _: u64) {
        self.contas.liberados.fetch_add(1, Relaxed);
    }
    fn enviado(&self, enviado: &Epocas, concluido: &Epocas) {
        self.contas.envios.fetch_add(1, Relaxed);
        let mut u = self.ultimo.lock().unwrap_or_else(PoisonError::into_inner);
        let certo = enviado.alcancou(&u.0) && concluido.alcancou(&u.1) && enviado.alcancou(concluido);
        self.contas.fora_de_ordem.fetch_add(u64::from(!certo), Relaxed);
        *u = (*enviado, *concluido);
    }
}

pub fn rodar(nome: &str, runtime: bool) -> Result<Vec<Vec<u8>>, String> {
    let modulo = Modulo::carregar(PROVA, |dll, f| match (dll, f) {
        ("fruki.dll", Nome::Texto("fruki_relato")) => Some(relato as *const c_void as u64),
        ("fruki.dll", Nome::Texto("fruki_tamanho")) => Some(janela::tamanho as *const c_void as u64),
        ("fruki.dll", Nome::Texto("fruki_apresentar")) => Some(janela::apresentar as *const c_void as u64),
        ("d3d12.dll", Nome::Texto(f)) if runtime => fruki_d3d12::nomes(f),
        ("d3d12.dll", Nome::Ordinal(n)) if runtime => fruki_d3d12::ordinal(n).and_then(fruki_d3d12::nomes),
        ("d3d12.dll" | "kernel32.dll", f) => do_sistema(dll, f),
        _ => None,
    })
    .map_err(|e| format!("{nome}: {e}"))?;
    // SAFETY: o módulo é o nosso, embutido neste programa.
    let r = unsafe { modulo.executar() };
    let imagens = std::mem::take(&mut *IMAGENS.lock().unwrap_or_else(PoisonError::into_inner));
    if r != 0 {
        return Err(format!("{nome}: a prova falhou na linha {r} de prova.cpp"));
    }
    if imagens.len() != QUADROS {
        return Err(format!("{nome}: {} imagens no lugar de {QUADROS}", imagens.len()));
    }
    Ok(imagens)
}

fn placa() -> Option<(String, bool)> {
    use windows::Win32::Graphics::Direct3D12::{D3D12_FEATURE_ARCHITECTURE, D3D12_FEATURE_DATA_ARCHITECTURE};
    let mut d: Option<ID3D12Device> = None;
    let mut a = D3D12_FEATURE_DATA_ARCHITECTURE::default();
    // SAFETY: consultas.
    unsafe {
        D3D12CreateDevice(None, D3D_FEATURE_LEVEL_11_0, &mut d).ok()?;
        let d = d?;
        d.CheckFeatureSupport(D3D12_FEATURE_ARCHITECTURE, (&raw mut a).cast(), size_of_val(&a) as u32).ok()?;
        let nome = CreateDXGIFactory2::<IDXGIFactory4>(DXGI_CREATE_FACTORY_FLAGS(0))
            .and_then(|f| f.EnumAdapterByLuid::<IDXGIAdapter1>(d.GetAdapterLuid()))
            .and_then(|p| p.GetDesc1())
            .map_or("sem nome no DXGI".to_owned(), |i| String::from_utf16_lossy(&i.Description));
        Some((nome.trim_end_matches('\0').to_owned(), a.UMA.as_bool()))
    }
}

fn conferir(saida: Option<&Path>) -> Result<(), String> {
    let (nome, unificada) = placa().ok_or("nenhuma placa com Direct3D 12 aqui")?;
    println!("placa: {nome}{}", if unificada { " (memória unificada)" } else { "" });
    let certa = rodar("sistema", false)?;
    let varia = certa[0] != certa[1] && certa[0][certa[0].len() / 2..].chunks(4).any(|p| p != &certa[0][certa[0].len() - 4..]);
    if !varia {
        return Err("a cena saiu lisa ou parada: a comparação não provaria nada".to_owned());
    }
    println!("sistema: {} quadros", certa.len());
    if let Some(pasta) = saida {
        std::fs::create_dir_all(pasta).map_err(|e| e.to_string())?;
        for (i, im) in certa.iter().enumerate() {
            std::fs::write(pasta.join(format!("quadro{i}.pam")), im).map_err(|e| e.to_string())?;
        }
    }
    for (nome, onde) in [("fruki, tudo na placa", Onde::Placa), ("fruki, o possível no PC", Onde::Pc)] {
        let contas = Arc::new(Contas::default());
        let c = contas.clone();
        fruki_d3d12::usar_politica(move || Box::new(Fixa { onde, contas: c.clone(), ultimo: Mutex::default() }));
        let imagens = rodar(nome, true)?;
        let n = |a: &AtomicU64| a.load(Relaxed);
        let (criados, liberados, no_pc) = (n(&contas.criados), n(&contas.liberados), n(&contas.no_pc));
        let vivos = fruki_d3d12::vivos();
        for (i, (a, b)) in certa.iter().zip(&imagens).enumerate() {
            let fora = a.iter().zip(b).filter(|(a, b)| a != b).count() + a.len().abs_diff(b.len());
            if fora != 0 {
                return Err(format!("{nome}: o quadro {i} tem {fora} bytes diferentes do sistema"));
            }
        }
        let regras = [
            (vivos == 0, "objetos vivos depois do fim"),
            (criados > 0 && criados == liberados, "criados e liberados não batem"),
            (n(&contas.pedidos) <= criados + n(&contas.desfeitos), "consulta sem desfecho"),
            (n(&contas.envios) == 4 && n(&contas.fora_de_ordem) == 0, "épocas fora de ordem"),
            (n(&contas.pedidos) > 0, "a política não foi consultada"),
            ((no_pc > 0) == (onde == Onde::Pc), "a textura não ficou onde a política mandou"),
        ];
        if let Some((_, o)) = regras.iter().find(|(certo, _)| !certo) {
            return Err(format!("{nome}: {o} (vivos {vivos}, criados {criados}, liberados {liberados})"));
        }
        println!("{nome}: imagem idêntica; {criados} criados e liberados, {} consultas, {no_pc} texturas no PC, {} desfeitos, 0 vivos", n(&contas.pedidos), n(&contas.desfeitos));
    }
    // E com quem decide de verdade.
    let livro = Arc::new(Admissao::nova(256 << 20, 0));
    let l = livro.clone();
    fruki_d3d12::usar_politica(move || Box::new(l.clone()));
    let imagens = rodar("fruki, livro do núcleo", true)?;
    if imagens != certa || livro.vivos() != 0 || fruki_d3d12::vivos() != 0 {
        return Err("fruki, livro do núcleo: imagem ou contas não batem".to_owned());
    }
    println!("fruki, livro do núcleo: imagem idêntica, livro zerado");
    Ok(())
}

pub fn tudo(saida: Option<&Path>) -> ExitCode {
    sair(conferir(saida))
}

pub fn sair(r: Result<(), String>) -> ExitCode {
    match r {
        Ok(()) => {
            println!("CERTO");
            ExitCode::SUCCESS
        }
        Err(e) => {
            println!("ERRO: {e}");
            ExitCode::FAILURE
        }
    }
}
