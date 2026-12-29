//! A apresentação pelo DXGI, como um programa de PC comum a faz, no sistema e na
//! Fruki, com a mesma função: os códigos e os pontos têm de sair iguais nos dois.

use std::ffi::c_void;
use std::process::ExitCode;

use fruki_carregador::Nome;
use fruki_d3d12::{Marco, nomes, vivos};
use windows::Win32::Foundation::{HWND, WAIT_OBJECT_0};
use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_11_0;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::System::Threading::WaitForSingleObject;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{GUID, HRESULT, IUnknown, Interface, w};

use crate::conferir;
use crate::enviar::ler;
use crate::interfaces::{Criar, OK, Placar, R, certo, codigo, no, vira};

const TELAS: u32 = 3;
/// Quantas vezes redimensionar, e quantos fios pedem telas ao mesmo tempo.
const CICLOS: u32 = 40;
const FIOS: usize = 4;
const VOLTAS: u32 = 200;
const CORES: [[f32; 4]; 4] = [[1.0, 0.0, 0.0, 1.0], [0.0, 1.0, 0.0, 1.0], [0.0, 0.0, 1.0, 1.0], [1.0, 1.0, 0.0, 1.0]];

type Fabrica = extern "system" fn(*const GUID, *mut *mut c_void) -> HRESULT;
type Fabrica2 = extern "system" fn(DXGI_CREATE_FACTORY_FLAGS, *const GUID, *mut *mut c_void) -> HRESULT;

/// Uma janela só para isto, que some no fim.
struct Janela(HWND);

impl Janela {
    fn nova() -> R<Self> {
        // SAFETY: uma janela da classe pronta do sistema.
        unsafe {
            CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), w!("Fruki"), WS_OVERLAPPEDWINDOW | WS_VISIBLE, 0, 0, 320, 240, None, None, None, None)
        }
        .map(Self)
        .map_err(no("janela"))
    }
}

impl Drop for Janela {
    fn drop(&mut self) {
        // SAFETY: a nossa janela, na thread dela.
        let _ = unsafe { DestroyWindow(self.0) };
    }
}

fn igual<A: Interface, B: Interface>(a: &A, b: &B) -> bool {
    matches!((a.cast::<IUnknown>(), b.cast::<IUnknown>()), (Ok(a), Ok(b)) if a.as_raw() == b.as_raw())
}

struct Cena {
    d: ID3D12Device,
    fila: ID3D12CommandQueue,
    marco: Marco,
    alvo: ID3D12DescriptorHeap,
    nosso: bool,
}

impl Cena {
    /// Pinta a tela da vez com uma cor, lê de volta e apresenta.
    fn quadro(&mut self, c: &IDXGISwapChain3, cor: [f32; 4], pontos: usize) -> windows::core::Result<bool> {
        // SAFETY: tudo criado aqui e solto com a placa parada.
        unsafe {
            let tela: ID3D12Resource = c.GetBuffer(c.GetCurrentBackBufferIndex())?;
            let em = self.alvo.GetCPUDescriptorHandleForHeapStart();
            self.d.CreateRenderTargetView(&tela, None, em);
            let a: ID3D12CommandAllocator = self.d.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT)?;
            let l: ID3D12GraphicsCommandList = self.d.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &a, None)?;
            l.ResourceBarrier(&[vira(&tela, D3D12_RESOURCE_STATE_PRESENT, D3D12_RESOURCE_STATE_RENDER_TARGET)]);
            l.ClearRenderTargetView(em, &cor, None);
            l.ResourceBarrier(&[vira(&tela, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_COMMON)]);
            l.Close()?;
            self.marco.enviar(l.cast()?)?;
            self.marco.esperar(self.marco.enviado)?;
            let lido = ler(&self.d, &tela)?;
            c.Present(0, DXGI_PRESENT(0)).ok()?;
            Ok(lido.len() == pontos * 4 && lido.chunks(4).all(|p| p == cor.map(|x| (x * 255.0) as u8)))
        }
    }
    /// Espera o que o `Present` pôs na fila, para poder soltar as telas.
    fn parar(&mut self) -> windows::core::Result<()> {
        // SAFETY: uma cerca nova na fila viva; sem evento, só volta no fim.
        unsafe {
            let c: ID3D12Fence = self.d.CreateFence(0, D3D12_FENCE_FLAG_NONE)?;
            self.fila.Signal(&c, 1)?;
            c.SetEventOnCompletion(1, Default::default())
        }
    }
}

/// Quem é cada tela: a mesma pergunta dá sempre o mesmo objeto enquanto alguém o
/// segura, telas diferentes são objetos diferentes, e vários fios concordam.
/// Volta com todas soltas.
fn identidades(c: &IDXGISwapChain3, (l, a): (u32, u32)) -> R<()> {
    // SAFETY: uma cadeia viva, que ninguém redimensiona durante a prova.
    let pega = |i| unsafe { c.GetBuffer::<ID3D12Resource>(i) }.map_err(no("GetBuffer"));
    let telas = (0..TELAS).map(pega).collect::<R<Vec<_>>>()?;
    for (i, t) in telas.iter().enumerate() {
        certo(igual(t, &pega(i as u32)?), "GetBuffer repetido mudou a identidade COM da mesma imagem")?;
        certo(telas[..i].iter().all(|o| !igual(t, o)), "GetBuffer de índices distintos deu a mesma identidade")?;
        // SAFETY: consulta.
        let d = unsafe { t.GetDesc() };
        certo((d.Width, d.Height) == (l.into(), a), "GetBuffer deu uma tela de antes do ResizeBuffers")?;
    }
    drop(telas);
    // Sem ninguém segurando: os fios disputam quem cria, e todos ficam com o que
    // receberam até a comparação. Depois pegam e soltam sem combinar.
    let portao = std::sync::Barrier::new(FIOS);
    let vistas = std::thread::scope(|s| {
        let fios: Vec<_> = (0..FIOS)
            .map(|_| {
                s.spawn(|| {
                    portao.wait();
                    let minha = pega(0);
                    portao.wait();
                    for i in 0..VOLTAS {
                        drop(pega(i % TELAS)?);
                    }
                    minha
                })
            })
            .collect();
        fios.into_iter().map(|f| f.join().unwrap_or(Err("fio".into()))).collect::<R<Vec<_>>>()
    })?;
    certo(vistas.iter().all(|v| igual(v, &vistas[0])), "GetBuffer concorrente mudou a identidade COM")
}

fn percorrer(nome: &'static str, funcao: &dyn Fn(&str) -> R<*const c_void>) -> R<Placar> {
    let mut p = Placar(nome, Vec::new());
    // SAFETY: as assinaturas públicas destas funções, iguais nos dois lados.
    let (criar, f0, f1, f2) = unsafe {
        (
            std::mem::transmute::<*const c_void, Criar>(funcao("D3D12CreateDevice")?),
            std::mem::transmute::<*const c_void, Fabrica>(funcao("CreateDXGIFactory")?),
            std::mem::transmute::<*const c_void, Fabrica>(funcao("CreateDXGIFactory1")?),
            std::mem::transmute::<*const c_void, Fabrica2>(funcao("CreateDXGIFactory2")?),
        )
    };
    // SAFETY: cada função escreve uma referência nova do tipo pedido.
    unsafe {
        let mut s = std::ptr::null_mut();
        p.quer("CreateDXGIFactory", f0(&IDXGIFactory::IID, &mut s), OK)?;
        drop(IDXGIFactory::from_raw(s));
        p.quer("CreateDXGIFactory1", f1(&IDXGIFactory1::IID, &mut s), OK)?;
        drop(IDXGIFactory1::from_raw(s));
        p.nega("fábrica como dispositivo", f2(DXGI_CREATE_FACTORY_FLAGS(0), &ID3D12Device::IID, &mut s))?;
        p.quer("CreateDXGIFactory2", f2(DXGI_CREATE_FACTORY_FLAGS(0), &IDXGIFactory4::IID, &mut s), OK)?;
        let fab = IDXGIFactory4::from_raw(s);
        for (n, r) in [("Factory2", codigo(&fab.cast::<IDXGIFactory2>())), ("Factory5", codigo(&fab.cast::<IDXGIFactory5>())), ("Factory6", codigo(&fab.cast::<IDXGIFactory6>()))] {
            p.quer(n, r, OK)?;
        }
        p.nega("placa que não existe", codigo(&fab.EnumAdapters1(1000)))?;

        // A placa que a fábrica do programa deu, e o dispositivo nela.
        let l = crate::placa::luid().ok_or("sem placa")?;
        let placa: IDXGIAdapter1 = fab.EnumAdapterByLuid(l).map_err(no("placa pelo LUID"))?;
        p.quer("dispositivo na placa da fábrica", criar(placa.as_raw(), D3D_FEATURE_LEVEL_11_0, &ID3D12Device::IID, &mut s), OK)?;
        let d = ID3D12Device::from_raw(s);
        let fila: ID3D12CommandQueue = d.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC::default()).map_err(no("fila"))?;
        let alvo = d
            .CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC { Type: D3D12_DESCRIPTOR_HEAP_TYPE_RTV, NumDescriptors: 1, ..Default::default() })
            .map_err(no("descritores"))?;
        let mut cena = Cena { marco: Marco::novo(&d, fila.clone()).map_err(no("cerca"))?, fila, alvo, nosso: vivos() > 0, d };

        let j = Janela::nova()?;
        let espera = DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT;
        let desc = DXGI_SWAP_CHAIN_DESC1 {
            Width: 160,
            Height: 120,
            Format: DXGI_FORMAT_R8G8B8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: TELAS,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
            Flags: espera.0 as u32,
            ..Default::default()
        };
        p.nega("cadeia sem fila", codigo(&fab.CreateSwapChainForHwnd(None, j.0, &desc, None, None)))?;
        p.nega("cadeia do dispositivo no lugar da fila", codigo(&fab.CreateSwapChainForHwnd(&cena.d, j.0, &desc, None, None)))?;
        let c = fab.CreateSwapChainForHwnd(&cena.fila, j.0, &desc, None, None);
        p.quer("CreateSwapChainForHwnd", codigo(&c), OK)?;
        let c: IDXGISwapChain3 = c.and_then(|c| c.cast()).map_err(no("SwapChain3"))?;
        p.quer("MakeWindowAssociation", codigo(&fab.MakeWindowAssociation(j.0, DXGI_MWA_NO_ALT_ENTER)), OK)?;

        // Quem ela diz que é.
        let dono: ID3D12Device = c.GetDevice().map_err(no("GetDevice"))?;
        certo(igual(&dono, &cena.d), "GetDevice deu outro dispositivo")?;
        let mae: IDXGIFactory4 = c.GetParent().map_err(no("GetParent"))?;
        certo(!cena.nosso || igual(&mae, &fab), "GetParent deu outra fábrica")?;
        certo(c.GetHwnd().map_err(no("GetHwnd"))? == j.0, "GetHwnd deu outra janela")?;
        let lida = c.GetDesc1().map_err(no("GetDesc1"))?;
        certo((lida.Width, lida.Height, lida.BufferCount) == (160, 120, TELAS), "GetDesc1 deu outra descrição")?;
        let tela: ID3D12Resource = c.GetBuffer(0).map_err(no("GetBuffer"))?;
        let mut da_tela: Option<ID3D12Device> = None;
        tela.GetDevice(&mut da_tela).map_err(no("GetDevice da tela"))?;
        certo(da_tela.is_some_and(|x| igual(&x, &cena.d)), "a tela é de outro dispositivo")?;
        drop(tela);
        identidades(&c, (160, 120))?;
        p.nega("tela que não existe", codigo(&c.GetBuffer::<ID3D12Resource>(TELAS)))?;
        p.quer("SetMaximumFrameLatency", codigo(&c.SetMaximumFrameLatency(2)), OK)?;
        let vez = c.GetFrameLatencyWaitableObject();
        certo(!vez.is_invalid() && WaitForSingleObject(vez, 2000) == WAIT_OBJECT_0, "o sinal de quadro não veio")?;

        // Mais quadros que telas, para dar a volta.
        for i in 0..7 {
            certo(cena.quadro(&c, CORES[i % 4], 160 * 120).map_err(no("quadro"))?, "a tela não tem a cor pintada")?;
        }
        cena.parar().map_err(no("parar"))?;

        // Mudar de tamanho só com todas as telas soltas.
        let presa: ID3D12Resource = c.GetBuffer(0).map_err(no("GetBuffer"))?;
        p.nega("ResizeBuffers com uma tela na mão", codigo(&c.ResizeBuffers(0, 64, 48, DXGI_FORMAT_UNKNOWN, espera)))?;
        let ainda: ID3D12Resource = c.GetBuffer(0).map_err(no("GetBuffer depois da recusa"))?;
        certo(igual(&presa, &ainda), "a recusa do ResizeBuffers mudou a identidade da tela")?;
        drop((presa, ainda));
        p.quer("ResizeBuffers", codigo(&c.ResizeBuffers(0, 64, 48, DXGI_FORMAT_UNKNOWN, espera)), OK)?;
        certo(cena.quadro(&c, CORES[1], 64 * 48).map_err(no("quadro menor"))?, "a tela menor não tem a cor pintada")?;
        cena.parar().map_err(no("parar"))?;
        let filas: [Option<IUnknown>; TELAS as usize] = std::array::from_fn(|_| cena.fila.cast().ok());
        let nos = [0u32; TELAS as usize];
        p.quer("ResizeBuffers1", codigo(&c.ResizeBuffers1(TELAS, 96, 32, DXGI_FORMAT_UNKNOWN, espera, nos.as_ptr(), filas.as_ptr())), OK)?;
        for cor in CORES {
            certo(cena.quadro(&c, cor, 96 * 32).map_err(no("quadro da ResizeBuffers1"))?, "a tela da ResizeBuffers1 não tem a cor")?;
        }
        cena.parar().map_err(no("parar"))?;
        // As telas novas podem nascer no endereço das velhas: nenhuma casca
        // antiga pode voltar, e nada pode ficar preso de um ciclo para o outro.
        let antes = vivos();
        for i in 0..CICLOS {
            let (l, a) = (64 + 16 * (i % 5), 48 + 8 * (i % 3));
            if i % 4 == 0 {
                let presa: ID3D12Resource = c.GetBuffer(i % TELAS).map_err(no("GetBuffer no ciclo"))?;
                certo(c.ResizeBuffers(0, l, a, DXGI_FORMAT_UNKNOWN, espera).is_err(), "ciclo: aceitou ResizeBuffers com uma tela na mão")?;
                drop(presa);
            }
            c.ResizeBuffers(0, l, a, DXGI_FORMAT_UNKNOWN, espera).map_err(no("ResizeBuffers no ciclo"))?;
            identidades(&c, (l, a))?;
            certo(cena.quadro(&c, CORES[i as usize % 4], (l * a) as usize).map_err(no("quadro no ciclo"))?, "ciclo: a tela não tem a cor pintada")?;
            cena.parar().map_err(no("parar"))?;
            certo(vivos() == antes, "ciclo: sobrou objeto vivo")?;
        }
        drop((mae, c));

        // A forma antiga, com a descrição de 2007.
        let j2 = Janela::nova()?;
        let antiga = DXGI_SWAP_CHAIN_DESC {
            BufferDesc: DXGI_MODE_DESC { Width: 80, Height: 60, Format: DXGI_FORMAT_R8G8B8A8_UNORM, ..Default::default() },
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 2,
            OutputWindow: j2.0,
            Windowed: true.into(),
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
            Flags: 0,
        };
        let mut c = None;
        p.quer("CreateSwapChain", fab.CreateSwapChain(&cena.fila, &antiga, &mut c), OK)?;
        let c: IDXGISwapChain3 = c.ok_or("CreateSwapChain não deu a cadeia")?.cast().map_err(no("SwapChain3"))?;
        for cor in &CORES[..3] {
            certo(cena.quadro(&c, *cor, 80 * 60).map_err(no("quadro da forma antiga"))?, "a tela da forma antiga não tem a cor")?;
        }
        cena.parar().map_err(no("parar"))?;
    }
    Ok(p)
}

fn tudo() -> R<()> {
    let a = percorrer("sistema", &|n| {
        let dll = if n.starts_with("D3D12") { "d3d12.dll" } else { "dxgi.dll" };
        conferir::do_sistema(dll, Nome::Texto(n)).map(|f| f as *const c_void).ok_or(format!("sem {n}"))
    })
    .map_err(|e| format!("sistema: {e}"))?;
    certo(vivos() == 0, "o sistema usou objeto nosso")?;
    let b = percorrer("fruki", &|n| nomes(n).map(|f| f as *const c_void).ok_or(format!("sem {n}"))).map_err(|e| format!("fruki: {e}"))?;
    certo(vivos() == 0, "sobrou objeto vivo")?;
    for ((nome, x), (_, y)) in a.1.iter().zip(&b.1) {
        certo(x == y, &format!("{nome}: o sistema deu {x:#010x} e a Fruki {y:#010x}"))?;
    }
    certo(a.1.len() == b.1.len(), "passos a mais ou a menos")?;
    println!("sistema e fruki: {} códigos iguais, {} quadros com a cor certa e {CICLOS} ciclos de ResizeBuffers em cada um, 0 vivos", a.1.len(), 15 + CICLOS);
    Ok(())
}

pub fn rodar() -> ExitCode {
    conferir::limite(std::time::Duration::from_secs(60));
    conferir::sair(tudo())
}
