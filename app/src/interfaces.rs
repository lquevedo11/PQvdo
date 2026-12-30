//! Exercita o `ID3D12Device1` no D3D12 do sistema e na Fruki, com a mesma
//! função: os códigos e os bytes têm de sair iguais nos dois.

use std::ffi::c_void;
use std::mem::ManuallyDrop;
use std::path::Path;
use std::process::ExitCode;
use std::time::{Duration, Instant};

use fruki_carregador::Nome;
use fruki_d3d12::{executar, nomes, vivos};
use windows::Win32::Foundation::{CloseHandle, E_INVALIDARG, E_NOINTERFACE, HANDLE, S_FALSE, WAIT_OBJECT_0, WAIT_TIMEOUT};
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::DXGI_ERROR_UNSUPPORTED;
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
use windows::core::{GUID, HRESULT, HSTRING, IUnknown, Interface, h, w};

use crate::cache::{self, Cache, Chave, Origem, montar};
use crate::enviar::{desc, ler};
use crate::{conferir, placa};

pub static CS: &[u8] = include_bytes!("../../gerado/interfaces_cs.dxil");
static VS: &[u8] = include_bytes!("../../gerado/interfaces_vs.dxil");
static PS: &[u8] = include_bytes!("../../gerado/interfaces_ps.dxil");
const LADO: u32 = 64;
const N: u32 = 4096;

pub type Criar = extern "system" fn(*mut c_void, D3D_FEATURE_LEVEL, *const GUID, *mut *mut c_void) -> HRESULT;
type Obter = extern "system" fn(*const GUID, *mut *mut c_void) -> HRESULT;
pub type R<T> = Result<T, String>;

/// O nome de cada passo e o código que ele deu.
pub struct Placar(pub &'static str, pub Vec<(String, i32)>);

impl Placar {
    pub fn nota(&mut self, nome: &str, r: HRESULT) {
        // Na hora: se um driver travar, a última linha diz depois de onde.
        println!("{}: {nome}: {:#010x}", self.0, r.0);
        self.1.push((nome.to_owned(), r.0));
    }
    pub fn quer(&mut self, nome: &str, r: HRESULT, certo: HRESULT) -> R<()> {
        self.nota(nome, r);
        if r == certo { Ok(()) } else { Err(format!("{nome}: {:#010x} no lugar de {:#010x}", r.0, certo.0)) }
    }
    /// Tem de recusar; o código exato fica no placar.
    pub fn nega(&mut self, nome: &str, r: HRESULT) -> R<()> {
        self.nota(nome, r);
        if r.is_err() { Ok(()) } else { Err(format!("{nome}: aceitou")) }
    }
}

pub const OK: HRESULT = HRESULT(0);

pub fn certo(c: bool, o: &str) -> R<()> {
    if c { Ok(()) } else { Err(o.to_owned()) }
}

pub fn no(o: &'static str) -> impl Fn(windows::core::Error) -> String {
    move |e| format!("{o}: {e}")
}

pub fn codigo<T>(r: &windows::core::Result<T>) -> HRESULT {
    r.as_ref().map_or_else(|e| e.code(), |_| OK)
}

/// Quantas referências o objeto tem.
fn contagem(o: &IUnknown) -> u32 {
    // SAFETY: sobe e desce num objeto vivo.
    unsafe {
        (o.vtable().AddRef)(o.as_raw());
        (o.vtable().Release)(o.as_raw())
    }
}

fn novo(criar: Criar) -> R<ID3D12Device1> {
    let mut p = std::ptr::null_mut();
    criar(placa::para_o_modulo(), D3D_FEATURE_LEVEL_11_0, &ID3D12Device1::IID, &mut p).ok().map_err(no("dispositivo"))?;
    // SAFETY: uma referência nova desse tipo.
    Ok(unsafe { ID3D12Device1::from_raw(p) })
}

fn codigo_de(b: &'static [u8]) -> D3D12_SHADER_BYTECODE {
    D3D12_SHADER_BYTECODE { pShaderBytecode: b.as_ptr().cast(), BytecodeLength: b.len() }
}

/// A assinatura emprestada, como o `d3d12.h` a quer dentro de uma estrutura.
fn emprestada(r: &ID3D12RootSignature) -> ManuallyDrop<Option<ID3D12RootSignature>> {
    // SAFETY: mesma disposição; `ManuallyDrop` não solta, e `r` vive mais.
    unsafe { std::mem::transmute_copy(r) }
}

pub fn desc_c(r: &ID3D12RootSignature) -> D3D12_COMPUTE_PIPELINE_STATE_DESC {
    D3D12_COMPUTE_PIPELINE_STATE_DESC { pRootSignature: emprestada(r), CS: codigo_de(CS), ..Default::default() }
}

pub fn desc_g(r: &ID3D12RootSignature) -> D3D12_GRAPHICS_PIPELINE_STATE_DESC {
    let mut d = D3D12_GRAPHICS_PIPELINE_STATE_DESC {
        pRootSignature: emprestada(r),
        VS: codigo_de(VS),
        PS: codigo_de(PS),
        SampleMask: u32::MAX,
        RasterizerState: D3D12_RASTERIZER_DESC { FillMode: D3D12_FILL_MODE_SOLID, CullMode: D3D12_CULL_MODE_NONE, ..Default::default() },
        PrimitiveTopologyType: D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE,
        NumRenderTargets: 1,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        ..Default::default()
    };
    d.BlendState.RenderTarget[0].RenderTargetWriteMask = D3D12_COLOR_WRITE_ENABLE_ALL.0 as u8;
    d.RTVFormats[0] = DXGI_FORMAT_R8G8B8A8_UNORM;
    d
}

pub fn vira(r: &ID3D12Resource, de: D3D12_RESOURCE_STATES, para: D3D12_RESOURCE_STATES) -> D3D12_RESOURCE_BARRIER {
    D3D12_RESOURCE_BARRIER {
        Type: D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
        Anonymous: D3D12_RESOURCE_BARRIER_0 {
            Transition: ManuallyDrop::new(D3D12_RESOURCE_TRANSITION_BARRIER {
                // SAFETY: emprestado: `r` vive mais que a barreira.
                pResource: unsafe { std::mem::transmute_copy(r) },
                Subresource: D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES,
                StateBefore: de,
                StateAfter: para,
            }),
        },
        ..Default::default()
    }
}

/// Enche um buffer e pinta uma imagem com os dois pipelines; os bytes dos dois.
fn usar(d: &ID3D12Device1, raiz: &ID3D12RootSignature, c: &ID3D12PipelineState, g: &ID3D12PipelineState) -> windows::core::Result<[Vec<u8>; 2]> {
    // SAFETY: tudo criado aqui e solto depois de a placa parar.
    unsafe {
        let em = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
        let recurso = |mut x: D3D12_RESOURCE_DESC, f, e| {
            x.Flags = f;
            let mut r: Option<ID3D12Resource> = None;
            d.CreateCommittedResource(&em, D3D12_HEAP_FLAG_NONE, &x, e, None, &mut r)?;
            r.ok_or_else(windows::core::Error::empty)
        };
        let buffer = recurso(
            desc(D3D12_RESOURCE_DIMENSION_BUFFER, u64::from(N) * 4, 1, 1, 1, DXGI_FORMAT_UNKNOWN),
            D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
            D3D12_RESOURCE_STATE_COMMON,
        )?;
        let imagem = recurso(
            desc(D3D12_RESOURCE_DIMENSION_TEXTURE2D, LADO.into(), LADO, 1, 1, DXGI_FORMAT_R8G8B8A8_UNORM),
            D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET,
            D3D12_RESOURCE_STATE_RENDER_TARGET,
        )?;
        let h: ID3D12DescriptorHeap = d.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC { Type: D3D12_DESCRIPTOR_HEAP_TYPE_RTV, NumDescriptors: 1, ..Default::default() })?;
        let rtv = h.GetCPUDescriptorHandleForHeapStart();
        d.CreateRenderTargetView(&imagem, None, rtv);
        let fila: ID3D12CommandQueue = d.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC::default())?;
        let aloc: ID3D12CommandAllocator = d.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT)?;
        let l: ID3D12GraphicsCommandList = d.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &aloc, c)?;
        l.ResourceBarrier(&[vira(&buffer, D3D12_RESOURCE_STATE_COMMON, D3D12_RESOURCE_STATE_UNORDERED_ACCESS)]);
        l.SetComputeRootSignature(raiz);
        l.SetComputeRoot32BitConstant(0, 77, 0);
        l.SetComputeRootUnorderedAccessView(1, buffer.GetGPUVirtualAddress());
        l.Dispatch(N / 64, 1, 1);
        l.SetPipelineState(g);
        l.SetGraphicsRootSignature(raiz);
        l.SetGraphicsRoot32BitConstant(0, 77, 0);
        l.OMSetRenderTargets(1, Some(&rtv), false, None);
        l.ClearRenderTargetView(rtv, &[0.0, 0.0, 0.5, 1.0], None);
        l.RSSetViewports(&[D3D12_VIEWPORT { Width: LADO as f32, Height: LADO as f32, MaxDepth: 1.0, ..Default::default() }]);
        l.RSSetScissorRects(&[windows::Win32::Foundation::RECT { left: 0, top: 0, right: LADO as i32, bottom: LADO as i32 }]);
        l.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
        l.DrawInstanced(4, 1, 0, 0);
        l.ResourceBarrier(&[
            vira(&buffer, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COMMON),
            vira(&imagem, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_COMMON),
        ]);
        l.Close()?;
        let cerca: ID3D12Fence = d.CreateFence(0, D3D12_FENCE_FLAG_NONE)?;
        let (buffer, imagem, ..) = executar(d, &fila, &l, (buffer, imagem, h, aloc, raiz.clone(), c.clone(), g.clone()))?;
        fila.Signal(&cerca, 1)?;
        // Sem evento: só volta quando a placa acabar.
        d.SetEventOnMultipleFenceCompletion(&Some(cerca), &1, 1, D3D12_MULTIPLE_FENCE_WAIT_FLAG_ALL, HANDLE::default())?;
        Ok([ler(d, &buffer)?, ler(d, &imagem)?])
    }
}

/// O que todo dispositivo tem de responder sobre quem ele é.
fn identidade(d: &ID3D12Device1, criar: Criar, p: &mut Placar) -> R<()> {
    let mesmo = |a: &IUnknown, b: &IUnknown| a.as_raw() == b.as_raw();
    let eu: IUnknown = d.cast().map_err(no("IUnknown"))?;
    let base: ID3D12Device = d.cast().map_err(no("ID3D12Device"))?;
    let objeto: ID3D12Object = base.cast().map_err(no("ID3D12Object"))?;
    let volta: ID3D12Device1 = objeto.cast().map_err(no("de volta ao Device1"))?;
    for o in [base.cast(), objeto.cast(), volta.cast()] {
        certo(mesmo(&eu, &o.map_err(no("IUnknown"))?), "a identidade COM muda conforme a interface")?;
    }
    let antes = contagem(&eu);
    let outro = novo(criar)?;
    certo(outro.as_raw() == d.as_raw(), "a mesma placa deu dois dispositivos")?;
    // O sistema pode segurar referências por conta dele; a Fruki, não.
    let nosso = vivos() > 0;
    certo(!nosso || contagem(&eu) == antes + 1, "criar de novo não contou uma referência")?;
    drop(outro);
    certo(!nosso || contagem(&eu) == antes, "a referência não voltou")?;
    p.quer("D3D12CreateDevice sem saída", criar(placa::para_o_modulo(), D3D_FEATURE_LEVEL_11_0, &ID3D12Device1::IID, std::ptr::null_mut()), S_FALSE)?;
    let nada = GUID::from_u128(0x5d1b_7a0e_2c43_4f86_9a51_0c7e_44d2_b1f3);
    let mut s = d.as_raw();
    // SAFETY: consulta com saída nossa.
    p.quer("interface que não existe", unsafe { d.query(&nada, &mut s) }, E_NOINTERFACE)?;
    certo(s.is_null(), "recusou e deixou um ponteiro")
}

/// Responde se esperar por todas sem evento funciona. `pula` esse caso quando o
/// sistema já não voltou dele: o fio ficaria preso segurando o dispositivo.
fn cercas(d: &ID3D12Device1, pula: bool, p: &mut Placar) -> R<bool> {
    let erro = no("cercas");
    // SAFETY: objetos e evento nossos, vivos até o fim.
    unsafe {
        let nova = || d.CreateFence::<ID3D12Fence>(0, D3D12_FENCE_FLAG_NONE).map(Some).map_err(&erro);
        let evento = CreateEventW(None, false, false, None).map_err(&erro)?;
        let tocou = |ms| WaitForSingleObject(evento, ms);
        let sinal = |c: &Option<ID3D12Fence>, v| c.as_ref().map_or(Ok(()), |c| c.Signal(v)).map_err(&erro);
        let duas = [nova()?, nova()?];
        let pede = |v: [u64; 2], f, e| codigo(&d.SetEventOnMultipleFenceCompletion(duas.as_ptr(), v.as_ptr(), 2, f, e));

        p.quer("todas", pede([1, 1], D3D12_MULTIPLE_FENCE_WAIT_FLAG_ALL, evento), OK)?;
        sinal(&duas[0], 1)?;
        certo(tocou(100) == WAIT_TIMEOUT, "todas: tocou com uma só")?;
        sinal(&duas[1], 1)?;
        certo(tocou(5000) == WAIT_OBJECT_0, "todas: não tocou com as duas")?;

        p.quer("qualquer", pede([2, 2], D3D12_MULTIPLE_FENCE_WAIT_FLAG_ANY, evento), OK)?;
        certo(tocou(100) == WAIT_TIMEOUT, "qualquer: tocou sem nenhuma")?;
        sinal(&duas[1], 2)?;
        certo(tocou(5000) == WAIT_OBJECT_0, "qualquer: não tocou com uma")?;
        sinal(&duas[0], 2)?;

        // Sem evento a chamada segura quem chama, até outro fio avisar.
        let segura = |f, limite| -> R<bool> {
            let duas = [nova()?, nova()?];
            let (avisa, disp, comeco) = (duas.clone(), d.clone(), Instant::now());
            let (diz, ouve) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let r = codigo(&disp.SetEventOnMultipleFenceCompletion(duas.as_ptr(), [1u64, 1].as_ptr(), 2, f, HANDLE::default()));
                drop((duas, disp));
                let _ = diz.send((r, comeco.elapsed()));
            });
            std::thread::sleep(Duration::from_millis(150));
            certo(ouve.try_recv().is_err(), "sem evento: voltou antes da hora")?;
            sinal(&avisa[0], 1)?;
            if f == D3D12_MULTIPLE_FENCE_WAIT_FLAG_ALL {
                std::thread::sleep(Duration::from_millis(100));
                certo(ouve.try_recv().is_err(), "sem evento: voltou com uma só")?;
                sinal(&avisa[1], 1)?;
            }
            Ok(ouve.recv_timeout(limite).is_ok_and(|(r, t)| r == OK && t >= Duration::from_millis(150)))
        };
        certo(segura(D3D12_MULTIPLE_FENCE_WAIT_FLAG_ANY, Duration::from_secs(5))?, "sem evento, qualquer: não voltou")?;
        let todas = !pula && segura(D3D12_MULTIPLE_FENCE_WAIT_FLAG_ALL, Duration::from_secs(2))?;
        CloseHandle(evento).map_err(&erro)?;
        Ok(todas)
    }
}

/// Só pede e solta os controladores de diagnóstico: nada é ligado.
fn controladores(obter: Obter, p: &mut Placar) -> R<()> {
    let todos = [
        ("ID3D12Debug", ID3D12Debug::IID),
        ("ID3D12Debug1", ID3D12Debug1::IID),
        ("ID3D12Debug2", ID3D12Debug2::IID),
        ("ID3D12Debug3", ID3D12Debug3::IID),
        ("ID3D12Debug4", ID3D12Debug4::IID),
        ("ID3D12Debug5", ID3D12Debug5::IID),
        ("ID3D12Debug6", ID3D12Debug6::IID),
        ("DRED Settings", ID3D12DeviceRemovedExtendedDataSettings::IID),
        ("DRED Settings1", ID3D12DeviceRemovedExtendedDataSettings1::IID),
        ("DRED Settings2", ID3D12DeviceRemovedExtendedDataSettings2::IID),
    ];
    for (nome, iid) in todos {
        let mut s = std::ptr::null_mut();
        let r = obter(&iid, &mut s);
        p.nota(nome, r);
        // SAFETY: a referência que acabou de vir, se veio.
        let veio = (!s.is_null()).then(|| unsafe { IUnknown::from_raw(s) });
        certo(veio.is_some() == r.is_ok(), &format!("{nome}: o código e a saída não combinam"))?;
    }
    Ok(())
}

/// A documentação só fala de prioridade de blocos e de recursos ([Residency]).
/// Descritores, consultas e pipelines herdam `ID3D12Pageable`, mas a RTX 4050 os
/// recusou, e no fim o dispositivo estava removido: não se pede para eles.
/// `PRIORITY_MAXIMUM` também não é garantida. Volta com o que foi recusado.
///
/// A prioridade não se lê de volta: quem chega ao driver é conferido em teste.
///
/// [Residency]: https://learn.microsoft.com/en-us/windows/win32/direct3d12/residency
fn prioridade(d: &ID3D12Device1, p: &mut Placar) -> R<Vec<String>> {
    let erro = no("prioridade");
    // SAFETY: objetos nossos.
    unsafe {
        let em = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
        let bloco: ID3D12Heap = {
            let mut b = None;
            let x = D3D12_HEAP_DESC { SizeInBytes: 65536, Properties: em, Flags: D3D12_HEAP_FLAG_ALLOW_ONLY_BUFFERS, ..Default::default() };
            d.CreateHeap(&x, &mut b).map_err(&erro)?;
            b.ok_or("prioridade: sem bloco")?
        };
        let recurso: ID3D12Resource = {
            let mut r = None;
            let x = desc(D3D12_RESOURCE_DIMENSION_BUFFER, 65536, 1, 1, 1, DXGI_FORMAT_UNKNOWN);
            d.CreateCommittedResource(&em, D3D12_HEAP_FLAG_NONE, &x, D3D12_RESOURCE_STATE_COMMON, None, &mut r).map_err(&erro)?;
            r.ok_or("prioridade: sem recurso")?
        };
        let dois: [Option<ID3D12Pageable>; 2] = [Some(bloco.cast().map_err(&erro)?), Some(recurso.cast().map_err(&erro)?)];
        let mut fora = Vec::new();
        let mut pede = |nome: String, o: &[Option<ID3D12Pageable>], v: &[D3D12_RESIDENCY_PRIORITY]| {
            let r = codigo(&d.SetResidencyPriority(o.len() as u32, o.as_ptr(), v.as_ptr()));
            p.nota(&nome, r);
            if r != OK {
                fora.push(format!("{nome} ({:#010x})", r.0));
            }
            // Na hora, e não no fim: o próximo passo num dispositivo removido
            // não prova nada, e assim se sabe qual chamada o derrubou.
            let motivo = codigo(&d.GetDeviceRemovedReason());
            certo(motivo == OK, &format!("{nome}: o dispositivo foi removido ({:#010x})", motivo.0))
        };
        for (o, nome) in dois.iter().zip(["bloco", "recurso próprio"]) {
            for v in [D3D12_RESIDENCY_PRIORITY_MINIMUM, D3D12_RESIDENCY_PRIORITY_LOW, D3D12_RESIDENCY_PRIORITY_HIGH, D3D12_RESIDENCY_PRIORITY_NORMAL] {
                pede(format!("prioridade {:#010x} de {nome}", v.0), std::slice::from_ref(o), &[v])?;
            }
        }
        pede("prioridade dos dois juntos".into(), &dois, &[D3D12_RESIDENCY_PRIORITY_LOW, D3D12_RESIDENCY_PRIORITY_NORMAL])?;
        Ok(fora)
    }
}

/// `None` se a placa ou o driver não oferecem a biblioteca.
fn biblioteca(d: &ID3D12Device1, raiz: &ID3D12RootSignature, psos: [&ID3D12PipelineState; 2], certa: &[Vec<u8>; 2], p: &mut Placar) -> R<Option<usize>> {
    let erro = no("biblioteca");
    let (dc, dg) = (desc_c(raiz), desc_g(raiz));
    let eu: IUnknown = d.cast().map_err(&erro)?;
    // SAFETY: objetos nossos; `dados` só some depois da biblioteca que aponta para ele.
    unsafe {
        let crua = |b: &[u8], iid: &GUID, s: *mut *mut c_void| (d.vtable().CreatePipelineLibrary)(d.as_raw(), b.as_ptr().cast(), b.len(), iid, s);
        // Quem segue a documentação solta os bytes por um objeto preso à
        // biblioteca: ele tem de ser solto junto com ela, nem antes nem nunca.
        let marca: ID3D12Fence = d.CreateFence(0, D3D12_FENCE_FLAG_NONE).map_err(&erro)?;
        let marca: IUnknown = marca.cast().map_err(&erro)?;
        let solta = |bib: ID3D12PipelineLibrary, p: &mut Placar| {
            let antes = contagem(&marca);
            bib.SetPrivateDataInterface(&GUID::from_u128(0x91e2_60c4_7f1d_4b39_8d15_3ab0_c6e7_5524), &marca).map_err(&erro)?;
            certo(contagem(&marca) == antes + 1, "a biblioteca não segurou o objeto preso")?;
            drop(bib);
            // Zero é solta na hora. Se o sistema a segurar mais, os dois têm de
            // segurar igual: quem compara é o placar.
            p.nota("referências depois da biblioteca", HRESULT((contagem(&marca) - antes) as i32));
            Ok::<_, String>(())
        };
        let bib = fruki_d3d12::biblioteca(d, Vec::new());
        p.nota("biblioteca vazia", codigo(&bib));
        if codigo(&bib) == DXGI_ERROR_UNSUPPORTED {
            return Ok(None);
        }
        let bib = bib.map_err(&erro)?;
        p.quer("guardar computação", codigo(&bib.StorePipeline(w!("encher"), psos[0])), OK)?;
        p.quer("guardar gráfico", codigo(&bib.StorePipeline(w!("pintar"), psos[1])), OK)?;
        p.quer("nome repetido", codigo(&bib.StorePipeline(w!("encher"), psos[1])), E_INVALIDARG)?;
        p.quer("nome que não existe", codigo(&bib.LoadComputePipeline::<_, ID3D12PipelineState>(w!("nada"), &dc)), E_INVALIDARG)?;
        let mut outra = desc_g(raiz);
        outra.RTVFormats[0] = DXGI_FORMAT_B8G8R8A8_UNORM;
        p.quer("descrição diferente", codigo(&bib.LoadGraphicsPipeline::<_, ID3D12PipelineState>(w!("pintar"), &outra)), E_INVALIDARG)?;
        let tamanho = bib.GetSerializedSize();
        certo(tamanho > 0, "biblioteca: tamanho zero")?;
        let mut dados = vec![0u8; tamanho];
        p.quer("lugar pequeno", codigo(&bib.Serialize(&mut dados[..tamanho - 1])), E_INVALIDARG)?;
        p.quer("escrever", codigo(&bib.Serialize(&mut dados)), OK)?;
        solta(bib, p)?;

        // Dos bytes, sem os pipelines de antes.
        let mut s = std::ptr::null_mut();
        p.quer("abrir", crua(&dados, &ID3D12PipelineLibrary::IID, &mut s), OK)?;
        let bib = ID3D12PipelineLibrary::from_raw(s);
        p.quer("abrir sem saída", crua(&dados, &ID3D12PipelineLibrary::IID, std::ptr::null_mut()), S_FALSE)?;
        let pai: ID3D12Device1 = {
            let mut x: Option<ID3D12Device1> = None;
            bib.GetDevice(&mut x).map_err(&erro)?;
            x.ok_or("biblioteca: sem dispositivo")?
        };
        certo(pai.cast::<IUnknown>().map_err(&erro)?.as_raw() == eu.as_raw(), "a biblioteca é de outro dispositivo")?;
        drop(pai);
        let c: ID3D12PipelineState = bib.LoadComputePipeline(w!("encher"), &dc).map_err(no("ler computação"))?;
        let g: ID3D12PipelineState = bib.LoadGraphicsPipeline(w!("pintar"), &dg).map_err(no("ler gráfico"))?;

        solta(bib, p)?;
        // Os pipelines lidos vivem sem a biblioteca.
        certo(usar(d, raiz, &c, &g).map_err(no("usar os lidos"))? == *certa, "o pipeline lido desenha diferente")?;

        let mut s = std::ptr::null_mut();
        let meio = dados.len() / 2;
        p.nega("bytes cortados", crua(&dados[..meio], &ID3D12PipelineLibrary::IID, &mut s))?;
        p.nega("bytes que não são de biblioteca", crua(&[0x5a; 256], &ID3D12PipelineLibrary::IID, &mut s))?;
        certo(s.is_null(), "biblioteca: recusou e deixou um ponteiro")?;
        Ok(Some(tamanho))
    }
}

struct Corrida {
    placar: Placar,
    imagens: [Vec<u8>; 2],
    /// Bytes da biblioteca; `None` se o driver não a oferece.
    biblioteca: Option<usize>,
    /// Esperar por todas as cercas sem evento voltou.
    sem_evento: bool,
    /// Prioridades documentadas que foram recusadas.
    prioridades: Vec<String>,
}

fn correr(quem: &'static str, criar: Criar, obter: Obter, pula: bool) -> R<Corrida> {
    let mut p = Placar(quem, Vec::new());
    controladores(obter, &mut p)?;
    let d = novo(criar)?;
    let vivo = |depois: &str| {
        // SAFETY: consulta.
        let r = codigo(&unsafe { d.GetDeviceRemovedReason() });
        certo(r == OK, &format!("{depois}: o dispositivo foi removido ({:#010x})", r.0))
    };
    identidade(&d, criar, &mut p)?;
    let mut f = D3D12_FEATURE_DATA_SHADER_CACHE::default();
    // SAFETY: consultas e descrições nossas.
    let (raiz, c, g) = unsafe {
        p.nota("CheckFeatureSupport", codigo(&d.CheckFeatureSupport(D3D12_FEATURE_SHADER_CACHE, (&raw mut f).cast(), size_of_val(&f) as u32)));
        p.nota(FORMAS, HRESULT(f.SupportFlags.0));
        let raiz: ID3D12RootSignature = d.CreateRootSignature(0, CS).map_err(no("assinatura"))?;
        let c: ID3D12PipelineState = d.CreateComputePipelineState(&desc_c(&raiz)).map_err(no("computação"))?;
        let g: ID3D12PipelineState = d.CreateGraphicsPipelineState(&desc_g(&raiz)).map_err(no("gráfico"))?;
        (raiz, c, g)
    };
    let imagens = usar(&d, &raiz, &c, &g).map_err(no("usar"))?;
    certo(imagens.iter().all(|i| i.chunks(4).any(|x| x != &i[..4])), "a imagem saiu lisa: a comparação não provaria nada")?;
    let sem_evento = cercas(&d, pula, &mut p)?;
    vivo("imagens e cercas")?;
    let prioridades = prioridade(&d, &mut p)?;
    let biblioteca = biblioteca(&d, &raiz, [&c, &g], &imagens, &mut p)?;
    vivo("biblioteca")?;
    Ok(Corrida { placar: p, imagens, biblioteca, sem_evento, prioridades })
}

/// O que só a Fruki promete: recusar o que não tem, e o que o driver talvez
/// não aguente.
fn recusas(criar: Criar) -> R<()> {
    let d = novo(criar)?;
    let nega = |o: &str, r: HRESULT, quer: HRESULT| certo(r == quer, &format!("{o}: {:#010x} no lugar de {:#010x}", r.0, quer.0));
    nega("ID3D12Device11", codigo(&d.cast::<ID3D12Device11>()), E_NOINTERFACE)?;
    // SAFETY: argumentos ruins de propósito, que não podem passar daqui.
    unsafe {
        let mut s = std::ptr::null_mut();
        let r = (d.vtable().CreatePipelineLibrary)(d.as_raw(), std::ptr::null(), 0, &ID3D12PipelineLibrary1::IID, &mut s);
        nega("ID3D12PipelineLibrary1", r, E_NOINTERFACE)?;
        certo(s.is_null(), "recusou e deixou um ponteiro")?;
        let c: Option<ID3D12Fence> = Some(d.CreateFence(0, D3D12_FENCE_FLAG_NONE).map_err(no("cerca"))?);
        let (um, vazia, nenhum) = (1u64, None, std::ptr::null::<u64>());
        let espera = |c: *const Option<ID3D12Fence>, v: *const u64| codigo(&d.SetEventOnMultipleFenceCompletion(c, v, 1, D3D12_MULTIPLE_FENCE_WAIT_FLAG_ALL, HANDLE::default()));
        nega("cerca nula", espera(&vazia, &um), E_INVALIDARG)?;
        nega("lista de cercas nula", espera(std::ptr::null(), &um), E_INVALIDARG)?;
        nega("valores nulos", espera(&c, nenhum), E_INVALIDARG)?;
        let o: Option<ID3D12Pageable> = c.as_ref().and_then(|c| c.cast().ok());
        nega("prioridades nulas", codigo(&d.SetResidencyPriority(1, &o, std::ptr::null())), E_INVALIDARG)?;
        nega("objeto nulo", codigo(&d.SetResidencyPriority(1, &None, &D3D12_RESIDENCY_PRIORITY_NORMAL)), E_INVALIDARG)?;
        nega("MakeResident de nulo", codigo(&d.MakeResident(&[None])), E_INVALIDARG)?;
    }
    drop(d);
    certo(vivos() == 0, "recusas: sobrou objeto vivo")?;
    // Oito fios juntos, várias vezes, começando sem nenhum vivo.
    for _ in 0..10 {
        let portao = std::sync::Barrier::new(8);
        let feitos: Vec<R<ID3D12Device1>> = std::thread::scope(|e| {
            let fios: Vec<_> = (0..8).map(|_| e.spawn(|| (portao.wait(), novo(criar)).1)).collect();
            fios.into_iter().map(|f| f.join().unwrap_or(Err("fio".into()))).collect()
        });
        let feitos = feitos.into_iter().collect::<R<Vec<_>>>()?;
        certo(feitos.iter().all(|d| d.as_raw() == feitos[0].as_raw()) && vivos() == 1, "fios juntos receberam dispositivos diferentes")?;
    }
    certo(vivos() == 0, "sobrou dispositivo vivo")
}

fn com_cache(criar: Criar, pasta: &Path, certa: &[Vec<u8>; 2]) -> R<()> {
    let chave = placa::escolhida().and_then(Chave::da_placa).ok_or("a placa não diz a versão do driver: sem cache")?;
    let caminho = chave.arquivo(pasta);
    let d = novo(criar)?;
    // SAFETY: bytes nossos.
    let raiz: ID3D12RootSignature = unsafe { d.CreateRootSignature(0, CS) }.map_err(no("assinatura"))?;
    let vez = |o: &str, quer: &dyn Fn(&Origem) -> bool, contas: (u32, u32)| -> R<Vec<u8>> {
        let mut c = Cache::abrir(&d, chave.clone(), pasta);
        let t = Instant::now();
        let a = c.computacao(&d, "encher", CS, &desc_c(&raiz)).map_err(no("cache"))?;
        let b = c.grafico(&d, "pintar", CS, &desc_g(&raiz)).map_err(no("cache"))?;
        let us = t.elapsed().as_micros();
        let origem = c.origem.clone();
        println!("cache, {o}: {origem:?}; {} lidos, {} criados, {us} us", c.lidos, c.novos);
        certo(quer(&origem) && (c.lidos, c.novos) == contas, &format!("cache, {o}: não era isto"))?;
        c.guardar()?;
        drop(c);
        certo(usar(&d, &raiz, &a, &b).map_err(no("cache"))? == *certa, &format!("cache, {o}: desenha diferente"))?;
        std::fs::read(&caminho).map_err(|e| e.to_string())
    };
    let por = |b: &[u8]| std::fs::write(&caminho, b).map_err(|e| e.to_string());
    let recusado = |parte: &'static str| move |o: &Origem| matches!(o, Origem::Recusado(m) if m.contains(parte));
    if caminho.exists() {
        std::fs::remove_file(&caminho).map_err(|e| e.to_string())?;
    }
    let bom = vez("primeira vez", &|o| *o == Origem::Novo, (0, 2))?;
    certo(vez("segunda vez", &|o| *o == Origem::Lido, (2, 0))? == bom, "cache: regravou sem novidade")?;
    let mut ruim = bom.clone();
    *ruim.last_mut().ok_or("cache vazio")? ^= 1;
    por(&ruim)?;
    vez("um bit trocado", &recusado("estragado"), (0, 2))?;
    por(&bom[..bom.len() / 2])?;
    vez("cortado", &recusado("estragado"), (0, 2))?;
    por(&montar(&Chave { driver: chave.driver ^ 1, ..chave.clone() }, b"x"))?;
    vez("de outro driver", &recusado("driver"), (0, 2))?;
    por(&montar(&chave, &[0x5a; 256]))?;
    vez("inteiro, mas não do driver", &recusado("o sistema recusou"), (0, 2))?;
    // Bibliotecas boas, da mesma placa, mas de outro cache: uma com os nomes
    // trocados entre si, outra com um nome que não é nosso.
    let outra = |nomes: [&HSTRING; 2]| -> windows::core::Result<Vec<u8>> {
        // SAFETY: objetos deste dispositivo, e um lugar do tamanho pedido.
        unsafe {
            let b = fruki_d3d12::biblioteca(&d, Vec::new())?;
            b.StorePipeline(nomes[0], &d.CreateGraphicsPipelineState::<ID3D12PipelineState>(&desc_g(&raiz))?)?;
            b.StorePipeline(nomes[1], &d.CreateComputePipelineState::<ID3D12PipelineState>(&desc_c(&raiz))?)?;
            let mut v = vec![0; b.GetSerializedSize()];
            b.Serialize(&mut v)?;
            Ok(montar(&chave, &v))
        }
    };
    let (nc, ng) = (cache::nome_c("encher", CS, &desc_c(&raiz)), cache::nome_g("pintar", CS, &desc_g(&raiz)));
    por(&outra([&nc, &ng]).map_err(no("cache"))?)?;
    vez("de outro cache, nomes trocados", &|o| *o == Origem::Lido, (0, 0))?;
    por(&outra([h!("nada"), h!("nenhum")]).map_err(no("cache"))?)?;
    vez("de outro cache, outros nomes", &|o| *o == Origem::Lido, (0, 2))?;
    vez("de volta", &|o| *o == Origem::Lido, (2, 0))?;
    drop((raiz, d));
    certo(vivos() == 0, "cache: sobrou objeto vivo")
}

/// O passo que não é um código: os bits de `D3D12_FEATURE_SHADER_CACHE`.
const FORMAS: &str = "formas de cache que o driver diz ter";

/// Tudo igual, menos um bit: a Fruki não cria sessão de cache de shader, e por
/// isso não pode anunciar que apaga uma. Os outros bits têm de ser os do sistema.
fn comparar(sistema: &Placar, fruki: &Placar) -> R<()> {
    for ((nome, x), (_, y)) in sistema.1.iter().zip(&fruki.1) {
        let quer = if nome == FORMAS { x & !D3D12_SHADER_CACHE_SUPPORT_SHADER_SESSION_DELETE.0 } else { *x };
        certo(*y == quer, &format!("{nome}: o sistema deu {x:#010x} e a Fruki {y:#010x}, no lugar de {quer:#010x}"))?;
        if quer != *x {
            println!("{nome}: o sistema diz {x:#010x} e a Fruki {y:#010x}, de propósito: ela não cria sessão de cache de shader");
        }
    }
    certo(sistema.1.len() == fruki.1.len(), "passos a mais ou a menos")
}

/// Volta com o que esta máquina não deixou provar.
fn tudo(pasta: Option<&Path>) -> R<Vec<String>> {
    // SAFETY: a função tem esta assinatura nos dois.
    let funcao = |f: Option<u64>| f.map(|f| unsafe { std::mem::transmute::<*const c_void, Criar>(f as *const c_void) }).ok_or("sem D3D12CreateDevice");
    let fruki = funcao(nomes("D3D12CreateDevice"))?;
    let sistema = funcao(conferir::do_sistema("d3d12.dll", Nome::Texto("D3D12CreateDevice")))?;
    // SAFETY: idem.
    let funcao = |f: Option<u64>| f.map(|f| unsafe { std::mem::transmute::<*const c_void, Obter>(f as *const c_void) }).ok_or("sem D3D12GetDebugInterface");
    let (diz_f, diz_s) = (funcao(nomes("D3D12GetDebugInterface"))?, funcao(conferir::do_sistema("d3d12.dll", Nome::Texto("D3D12GetDebugInterface")))?);
    let a = correr("sistema", sistema, diz_s, false).map_err(|e| format!("sistema: {e}"))?;
    let b = correr("fruki", fruki, diz_f, !a.sem_evento).map_err(|e| format!("fruki: {e}"))?;
    certo(vivos() == 0, "sobrou objeto vivo")?;
    if a.sem_evento {
        certo(b.sem_evento, "esperar por todas as cercas sem evento volta no sistema e não na Fruki")?;
    } else {
        println!("NÃO EXERCITADO na Fruki: esperar por todas as cercas sem evento, porque o D3D12 desta máquina não volta");
    }
    comparar(&a.placar, &b.placar)?;
    certo(a.imagens == b.imagens, "as imagens não são as mesmas")?;
    println!("sistema e fruki: {} respostas como se espera, computação e desenho idênticos, 0 vivos", a.placar.1.len());
    recusas(fruki)?;
    println!("fruki: recusas certas, e um dispositivo só com 8 fios juntos");
    let mut falta = Vec::new();
    if !a.prioridades.is_empty() {
        falta.push(format!("o sistema recusou prioridade de bloco ou de recurso: {}", a.prioridades.join(", ")));
    }
    let Some(n) = b.biblioteca else {
        falta.push("este driver não oferece biblioteca de pipelines".into());
        return Ok(falta);
    };
    println!("biblioteca: {n} bytes, lida de volta com a mesma imagem");
    match pasta {
        Some(p) => com_cache(fruki, p, &a.imagens)?,
        None => println!("cache: desligado"),
    }
    Ok(falta)
}

pub fn rodar(pasta: Option<&Path>) -> ExitCode {
    conferir::limite(Duration::from_secs(60));
    match tudo(pasta) {
        Ok(falta) if falta.is_empty() => conferir::sair(Ok(())),
        Ok(falta) => {
            println!("NÃO PROVADO: {}; no resto a Fruki respondeu como o sistema", falta.join("; "));
            ExitCode::from(3)
        }
        Err(e) => conferir::sair(Err(e)),
    }
}

#[cfg(test)]
pub mod provas {
    use std::sync::{Mutex, OnceLock, PoisonError};

    use fruki_contrato::NaPlaca;
    use fruki_d3d12::envolver;
    use windows::Win32::Graphics::Dxgi::DXGI_ERROR_INVALID_CALL;

    use super::*;

    /// O dispositivo do sistema é um por placa: quem troca a tabela dele espera a vez.
    pub static UM_POR_VEZ: Mutex<()> = Mutex::new(());

    type Prioridade = unsafe extern "system" fn(*mut c_void, u32, *const *mut c_void, *const D3D12_RESIDENCY_PRIORITY) -> HRESULT;
    static CERTA: OnceLock<Prioridade> = OnceLock::new();
    static RECUSA: Mutex<GUID> = Mutex::new(GUID::zeroed());

    static REMOVIDO: Mutex<HRESULT> = Mutex::new(OK);

    /// Um sistema que recusa o tipo de `RECUSA` e, como a RTX 4050, perde o
    /// dispositivo se lhe pedem para o que não é bloco nem recurso.
    unsafe extern "system" fn exigente(d: *mut c_void, n: u32, o: *const *mut c_void, p: *const D3D12_RESIDENCY_PRIORITY) -> HRESULT {
        let recusa = *RECUSA.lock().unwrap();
        // SAFETY: `n` objetos vivos, e os argumentos do sistema para o sistema.
        unsafe {
            let e = |o: &*mut c_void, tipo: &GUID| {
                let mut s = std::ptr::null_mut();
                let e = IUnknown::from_raw_borrowed(o).unwrap().query(tipo, &mut s).is_ok();
                drop((!s.is_null()).then(|| IUnknown::from_raw(s)));
                e
            };
            let o_s = std::slice::from_raw_parts(o, n as usize);
            if o_s.iter().any(|o| !e(o, &ID3D12Heap::IID) && !e(o, &ID3D12Resource::IID)) {
                *REMOVIDO.lock().unwrap() = DXGI_ERROR_INVALID_CALL;
                return E_INVALIDARG;
            }
            if o_s.iter().any(|o| e(o, &recusa)) { E_INVALIDARG } else { CERTA.get().unwrap()(d, n, o, p) }
        }
    }
    unsafe extern "system" fn motivo(_: *mut c_void) -> HRESULT {
        *REMOVIDO.lock().unwrap()
    }

    #[test]
    fn so_o_bit_da_sessao_de_cache_pode_faltar() {
        let da = |nome: &str, sistema: i32, fruki: i32| {
            let p = |v| Placar("teste", vec![("antes".to_owned(), 0), (nome.to_owned(), v)]);
            comparar(&p(sistema), &p(fruki)).is_ok()
        };
        // O que a RTX 4050 disse, e um driver que não tem a sessão.
        assert!(da(FORMAS, 0x7f, 0x3f) && da(FORMAS, 0x3f, 0x3f) && da(FORMAS, 0x40, 0));
        assert!(!da(FORMAS, 0x7f, 0x7f), "anunciou a sessão que não tem");
        for bit in (0..31).map(|b| 1 << b) {
            assert!(!da(FORMAS, 0x7f, 0x3f ^ bit), "bit {bit:#x} a mais ou a menos passou");
            assert!(!da(FORMAS, 0x3f, 0x3f ^ bit), "bit {bit:#x} a mais ou a menos passou");
        }
        assert!(!da("outro passo", 0x7f, 0x3f), "a exceção vale só para este campo");
        let um = |n| Placar("teste", vec![(FORMAS.to_owned(), 0); n]);
        assert!(comparar(&um(2), &um(1)).is_err() && comparar(&um(1), &um(2)).is_err());
    }

    #[test]
    fn prioridade_so_pede_o_documentado_e_para_se_o_dispositivo_cai() {
        let _um = UM_POR_VEZ.lock().unwrap_or_else(PoisonError::into_inner);
        // SAFETY: a tabela do sistema é trocada por uma cópia e devolvida no fim.
        unsafe {
            let mut hosp: Option<ID3D12Device1> = None;
            D3D12CreateDevice(None, D3D_FEATURE_LEVEL_11_0, &mut hosp).unwrap();
            let hosp = hosp.unwrap();
            let nosso: ID3D12Device1 = envolver(hosp.cast().unwrap(), Box::new(NaPlaca)).unwrap().cast().unwrap();
            let lugar = hosp.as_raw().cast::<*const ID3D12Device1_Vtbl>();
            let certa = *lugar;
            CERTA.set((*certa).SetResidencyPriority).unwrap();
            let mut espia = certa.read();
            espia.SetResidencyPriority = exigente;
            espia.base__.GetDeviceRemovedReason = motivo;
            *lugar = &espia;
            let vez = |tipo: GUID, removido: HRESULT| {
                *RECUSA.lock().unwrap() = tipo;
                let lados = [&hosp, &nosso].map(|d| {
                    *REMOVIDO.lock().unwrap() = removido;
                    let mut p = Placar("teste", Vec::new());
                    (prioridade(d, &mut p), p.1)
                });
                assert_eq!(lados[0], lados[1], "a Fruki respondeu diferente do sistema");
                lados.into_iter().next().unwrap()
            };
            let (tudo, bloco, caiu) = (vez(GUID::zeroed(), OK), vez(ID3D12Heap::IID, OK), vez(GUID::zeroed(), DXGI_ERROR_INVALID_CALL));
            *lugar = certa;
            assert_eq!(tudo.0, Ok(vec![]));
            assert!(tudo.1.len() == 9 && tudo.1.iter().all(|(_, r)| *r == 0), "{:?}", tudo.1);
            assert_eq!(bloco.0.unwrap().len(), 5, "os quatro do bloco e o par");
            assert_eq!(caiu.1.len(), 1, "seguiu com o dispositivo removido");
            assert!(caiu.0.unwrap_err().contains("removido (0x887a0001)"));
        }
    }
}
