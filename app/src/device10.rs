//! Exercita o `ID3D12Device10` e a `ID3D12GraphicsCommandList8` no D3D12 do
//! sistema e na Fruki, com a mesma função: os códigos, os números e os bytes
//! têm de sair iguais nos dois. O que a Fruki recusa é conferido só nela.

use std::ffi::c_void;
use std::mem::ManuallyDrop;
use std::process::ExitCode;
use std::time::Duration;

use fruki_carregador::Nome;
use fruki_d3d12::{executar, nomes, vivos};
use windows::Win32::Foundation::{E_INVALIDARG, E_NOINTERFACE, E_NOTIMPL, HANDLE, RECT};
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::{GUID, HRESULT, IUnknown, Interface};

use crate::enviar::{desc, ler};
use crate::interfaces::{CS, Criar, OK, Placar, R, certo, codigo, desc_g, no};
use crate::{conferir, placa};

const LADO: u32 = 64;
const BYTES: u64 = 16384;

fn novo(criar: Criar) -> R<Option<ID3D12Device10>> {
    let mut p = std::ptr::null_mut();
    match criar(placa::para_o_modulo(), D3D_FEATURE_LEVEL_11_0, &ID3D12Device10::IID, &mut p) {
        // SAFETY: uma referência nova desse tipo.
        OK => Ok(Some(unsafe { ID3D12Device10::from_raw(p) })),
        E_NOINTERFACE => Ok(None),
        r => Err(format!("ID3D12Device10: {:#010x}", r.0)),
    }
}

fn desc1(d: D3D12_RESOURCE_DESC, f: D3D12_RESOURCE_FLAGS, amostras: u32) -> D3D12_RESOURCE_DESC1 {
    D3D12_RESOURCE_DESC1 {
        Dimension: d.Dimension,
        Width: d.Width,
        Height: d.Height,
        DepthOrArraySize: d.DepthOrArraySize,
        MipLevels: d.MipLevels,
        Format: d.Format,
        SampleDesc: DXGI_SAMPLE_DESC { Count: amostras, Quality: 0 },
        Layout: d.Layout,
        Flags: f,
        ..Default::default()
    }
}

/// Emprestado: quem chama garante que `r` vive mais que a estrutura.
fn emprestado<T: Interface>(r: &T) -> ManuallyDrop<Option<T>> {
    // SAFETY: mesma disposição; `ManuallyDrop` não solta.
    unsafe { std::mem::transmute_copy(r) }
}

fn barreira_b(r: &ID3D12Resource, de: (D3D12_BARRIER_SYNC, D3D12_BARRIER_ACCESS), para: (D3D12_BARRIER_SYNC, D3D12_BARRIER_ACCESS)) -> D3D12_BUFFER_BARRIER {
    D3D12_BUFFER_BARRIER {
        SyncBefore: de.0,
        SyncAfter: para.0,
        AccessBefore: de.1,
        AccessAfter: para.1,
        pResource: emprestado(r),
        Offset: 0,
        Size: u64::MAX,
    }
}

fn grupo_b(b: &[D3D12_BUFFER_BARRIER]) -> D3D12_BARRIER_GROUP {
    D3D12_BARRIER_GROUP { Type: D3D12_BARRIER_TYPE_BUFFER, NumBarriers: b.len() as u32, Anonymous: D3D12_BARRIER_GROUP_0 { pBufferBarriers: b.as_ptr() } }
}

fn grupo_t(b: &[D3D12_TEXTURE_BARRIER]) -> D3D12_BARRIER_GROUP {
    D3D12_BARRIER_GROUP { Type: D3D12_BARRIER_TYPE_TEXTURE, NumBarriers: b.len() as u32, Anonymous: D3D12_BARRIER_GROUP_0 { pTextureBarriers: b.as_ptr() } }
}

/// Uma descrição de pipeline em fluxo, montada como o `d3d12.h` a define: cada
/// pedaço começa em oito, com o tipo e depois o dado no alinhamento dele.
#[derive(Default)]
struct Fluxo(Vec<u64>);

impl Fluxo {
    fn por<T>(mut self, t: D3D12_PIPELINE_STATE_SUBOBJECT_TYPE, dado: T) -> Self {
        let em = 4usize.next_multiple_of(align_of::<T>());
        let mut p = vec![0u64; (em + size_of::<T>()).div_ceil(8)];
        // SAFETY: o lugar acabou de ser feito do tamanho dos dois.
        unsafe {
            p.as_mut_ptr().cast::<i32>().write(t.0);
            p.as_mut_ptr().cast::<u8>().add(em).cast::<T>().write(dado);
        }
        self.0.extend(p);
        self
    }
    fn criar(&self, d: &ID3D12Device10) -> windows::core::Result<ID3D12PipelineState> {
        let x = D3D12_PIPELINE_STATE_STREAM_DESC { SizeInBytes: self.0.len() * 8, pPipelineStateSubobjectStream: self.0.as_ptr().cast_mut().cast() };
        // SAFETY: a descrição vive até o fim da chamada.
        unsafe { d.CreatePipelineState(&x) }
    }
}

fn computacao(raiz: &ID3D12RootSignature) -> Fluxo {
    let cs = D3D12_SHADER_BYTECODE { pShaderBytecode: CS.as_ptr().cast(), BytecodeLength: CS.len() };
    // A assinatura no fim: quem não souber andar pelos pedaços não a encontra.
    Fluxo::default()
        .por(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_NODE_MASK, 0u32)
        .por(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_CS, cs)
        .por(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_ROOT_SIGNATURE, emprestado(raiz))
}

fn grafico(raiz: &ID3D12RootSignature) -> Fluxo {
    use windows::Win32::Graphics::Direct3D12::*;
    let g = desc_g(raiz);
    let mut cores = D3D12_RT_FORMAT_ARRAY { NumRenderTargets: 1, ..Default::default() };
    cores.RTFormats[0] = DXGI_FORMAT_R8G8B8A8_UNORM;
    Fluxo::default()
        .por(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_BLEND, g.BlendState)
        .por(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_SAMPLE_MASK, u32::MAX)
        .por(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_RASTERIZER, g.RasterizerState)
        .por(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_DEPTH_STENCIL1, D3D12_DEPTH_STENCIL_DESC1::default())
        .por(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_PRIMITIVE_TOPOLOGY, g.PrimitiveTopologyType)
        .por(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_ROOT_SIGNATURE, emprestado(raiz))
        .por(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_VS, g.VS)
        .por(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_PS, g.PS)
        .por(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_RENDER_TARGET_FORMATS, cores)
        .por(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_SAMPLE_DESC, DXGI_SAMPLE_DESC { Count: 4, Quality: 0 })
}

/// Se a mesma identidade COM responde por todas, da mais velha à mais nova.
fn identidade(d: &ID3D12Device10) -> R<()> {
    let eu = d.cast::<IUnknown>().map_err(no("IUnknown"))?;
    macro_rules! todas {
        ($($i:ident)+) => {
            $({
                let o: $i = eu.cast().map_err(no(stringify!($i)))?;
                certo(o.cast::<IUnknown>().map_err(no("IUnknown"))?.as_raw() == eu.as_raw(), concat!(stringify!($i), ": outra identidade COM"))?;
            })+
        };
    }
    todas!(ID3D12Object ID3D12Device ID3D12Device1 ID3D12Device2 ID3D12Device3 ID3D12Device4 ID3D12Device5 ID3D12Device6 ID3D12Device7 ID3D12Device8 ID3D12Device9 ID3D12Device10);
    Ok(())
}

/// A mesma sequência nos dois. Devolve os bytes de cada recurso escrito.
fn correr(p: &mut Placar, d: &ID3D12Device10) -> R<Vec<Vec<u8>>> {
    identidade(d)?;
    let erro = no;
    // SAFETY: tudo criado aqui, e solto depois de a placa parar.
    unsafe {
        let mut o = D3D12_FEATURE_DATA_D3D12_OPTIONS12::default();
        d.CheckFeatureSupport(D3D12_FEATURE_D3D12_OPTIONS12, (&raw mut o).cast(), size_of_val(&o) as u32).map_err(erro("OPTIONS12"))?;
        p.nota("barreiras novas", HRESULT(o.EnhancedBarriersSupported.0));
        if !o.EnhancedBarriersSupported.as_bool() {
            return Err("este driver não tem as barreiras novas: nada seria provado".into());
        }

        let em = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
        let db = desc1(desc(D3D12_RESOURCE_DIMENSION_BUFFER, BYTES, 1, 1, 1, DXGI_FORMAT_UNKNOWN), D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, 1);
        let dt = desc(D3D12_RESOURCE_DIMENSION_TEXTURE2D, LADO.into(), LADO, 1, 1, DXGI_FORMAT_R8G8B8A8_UNORM);
        let (d1, d4) = (desc1(dt, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET, 1), desc1(dt, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET, 4));

        // Quanto cada um pede, pelas duas contas novas e pela antiga.
        let mut cada = [D3D12_RESOURCE_ALLOCATION_INFO1::default(); 2];
        let t = d.GetResourceAllocationInfo2(0, 2, [d1, db].as_ptr(), Some(cada.as_mut_ptr()));
        p.nota("tamanho dos dois", HRESULT(t.SizeInBytes as i32));
        p.nota("alinhamento dos dois", HRESULT(t.Alignment as i32));
        p.nota("lugar do segundo", HRESULT(cada[1].Offset as i32));
        p.nota("tamanho do segundo", HRESULT(cada[1].SizeInBytes as i32));
        let um = d.GetResourceAllocationInfo1(0, 1, &dt, Some(cada.as_mut_ptr()));
        let velho = d.GetResourceAllocationInfo(0, &[dt]);
        certo((um.SizeInBytes, um.Alignment) == (velho.SizeInBytes, velho.Alignment) && um.SizeInBytes > 0, "a conta nova e a antiga não batem")?;
        let mut total = 0;
        d.GetCopyableFootprints1(&d1, 0, 1, 0, None, None, None, Some(&mut total));
        p.nota("bytes para copiar", HRESULT(total as i32));

        let mut r: Option<ID3D12Resource> = None;
        let sem = || windows::core::Error::empty();
        // Um de cada jeito de nascer com `D3D12_BARRIER_LAYOUT`.
        let formatos = [DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_FORMAT_R8G8B8A8_UNORM_SRGB];
        d.CreateCommittedResource3(&em, D3D12_HEAP_FLAG_NONE, &d1, D3D12_BARRIER_LAYOUT_RESOLVE_DEST, None, None, Some(&formatos), &mut r).map_err(erro("imagem"))?;
        let imagem = r.take().ok_or_else(sem).map_err(erro("imagem"))?;
        d.CreateCommittedResource3(&em, D3D12_HEAP_FLAG_NONE, &d4, D3D12_BARRIER_LAYOUT_COMMON, None, None, None, &mut r).map_err(erro("amostras"))?;
        let amostras = r.take().ok_or_else(sem).map_err(erro("amostras"))?;
        d.CreateCommittedResource2(&em, D3D12_HEAP_FLAG_NONE, &db, D3D12_RESOURCE_STATE_COMMON, None, None, &mut r).map_err(erro("buffer"))?;
        let buffer = r.take().ok_or_else(sem).map_err(erro("buffer"))?;
        let velha = D3D12_RESOURCE_DESC { Flags: D3D12_RESOURCE_FLAG_NONE, ..desc(D3D12_RESOURCE_DIMENSION_BUFFER, BYTES, 1, 1, 1, DXGI_FORMAT_UNKNOWN) };
        d.CreateCommittedResource1(&em, D3D12_HEAP_FLAG_NONE, &velha, D3D12_RESOURCE_STATE_COMMON, None, None, &mut r).map_err(erro("marcas"))?;
        let marcas = r.take().ok_or_else(sem).map_err(erro("marcas"))?;
        let hd = D3D12_HEAP_DESC { SizeInBytes: 1 << 17, Properties: em, Flags: D3D12_HEAP_FLAG_ALLOW_ONLY_BUFFERS, ..Default::default() };
        let mut b: Option<ID3D12Heap> = None;
        d.CreateHeap1(&hd, None, &mut b).map_err(erro("bloco"))?;
        let bloco = b.ok_or_else(sem).map_err(erro("bloco"))?;
        d.CreatePlacedResource2(&bloco, 1 << 16, &db, D3D12_BARRIER_LAYOUT_UNDEFINED, None, None, &mut r).map_err(erro("no bloco"))?;
        let no_bloco = r.take().ok_or_else(sem).map_err(erro("no bloco"))?;
        d.CreatePlacedResource1(&bloco, 0, &db, D3D12_RESOURCE_STATE_COMMON, None, &mut r).map_err(erro("no bloco, por estado"))?;
        let por_estado = r.take().ok_or_else(sem).map_err(erro("no bloco, por estado"))?;
        p.nota("reservado", codigo(&d.CreateReservedResource1(&velha, D3D12_RESOURCE_STATE_COMMON, None, None, &mut r)));
        drop(r.take());
        p.nota("reservado, por layout", codigo(&d.CreateReservedResource2(&velha, D3D12_BARRIER_LAYOUT_UNDEFINED, None, None, None, &mut r)));
        drop(r.take());

        let cerca: ID3D12Fence = d.CreateFence(0, D3D12_FENCE_FLAG_NONE).map_err(erro("cerca"))?;
        let paginas = [bloco.cast().ok(), imagem.cast().ok()];
        p.quer("EnqueueMakeResident", codigo(&d.EnqueueMakeResident(D3D12_RESIDENCY_FLAG_NONE, &paginas, &cerca, 7)), OK)?;
        cerca.SetEventOnCompletion(7, HANDLE::default()).map_err(erro("espera"))?;
        certo(cerca.GetCompletedValue() == 7, "EnqueueMakeResident não avisou a cerca")?;

        let raiz: ID3D12RootSignature = d.CreateRootSignature(0, CS).map_err(erro("assinatura"))?;
        let c = computacao(&raiz).criar(d).map_err(erro("computação em fluxo"))?;
        let g = grafico(&raiz).criar(d).map_err(erro("gráfico em fluxo"))?;

        let h: ID3D12DescriptorHeap =
            d.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC { Type: D3D12_DESCRIPTOR_HEAP_TYPE_RTV, NumDescriptors: 1, ..Default::default() }).map_err(erro("descritores"))?;
        let rtv = h.GetCPUDescriptorHandleForHeapStart();
        d.CreateRenderTargetView(&amostras, None, rtv);

        let fila: ID3D12CommandQueue = d.CreateCommandQueue1(&D3D12_COMMAND_QUEUE_DESC::default(), &GUID::zeroed()).map_err(erro("fila"))?;
        let aloc: ID3D12CommandAllocator = d.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT).map_err(erro("alocador"))?;
        // Já nasce fechada, sem alocador.
        let l: ID3D12GraphicsCommandList8 = d.CreateCommandList1(0, D3D12_COMMAND_LIST_TYPE_DIRECT, D3D12_COMMAND_LIST_FLAG_NONE).map_err(erro("lista"))?;
        l.Reset(&aloc, &c).map_err(erro("abrir a lista"))?;

        let nada = (D3D12_BARRIER_SYNC_NONE, D3D12_BARRIER_ACCESS_NO_ACCESS);
        let escreve = (D3D12_BARRIER_SYNC_COMPUTE_SHADING, D3D12_BARRIER_ACCESS_UNORDERED_ACCESS);
        let copia = (D3D12_BARRIER_SYNC_COPY, D3D12_BARRIER_ACCESS_COPY_SOURCE);
        let todas = D3D12_BARRIER_SUBRESOURCE_RANGE { IndexOrFirstMipLevel: u32::MAX, ..Default::default() };
        let alvo = D3D12_TEXTURE_BARRIER {
            SyncBefore: nada.0,
            SyncAfter: D3D12_BARRIER_SYNC_RENDER_TARGET,
            AccessBefore: nada.1,
            AccessAfter: D3D12_BARRIER_ACCESS_RENDER_TARGET,
            LayoutBefore: D3D12_BARRIER_LAYOUT_UNDEFINED,
            LayoutAfter: D3D12_BARRIER_LAYOUT_RENDER_TARGET,
            pResource: emprestado(&amostras),
            Flags: D3D12_TEXTURE_BARRIER_FLAG_DISCARD,
            Subresources: todas,
        };
        let geral = [D3D12_GLOBAL_BARRIER { SyncBefore: nada.0, SyncAfter: D3D12_BARRIER_SYNC_ALL, AccessBefore: nada.1, AccessAfter: D3D12_BARRIER_ACCESS_COMMON }];
        let geral = D3D12_BARRIER_GROUP { Type: D3D12_BARRIER_TYPE_GLOBAL, NumBarriers: 1, Anonymous: D3D12_BARRIER_GROUP_0 { pGlobalBarriers: geral.as_ptr() } };
        // Dois grupos de buffers separados por outros: cada um aponta para a parte dele.
        l.Barrier(&[
            grupo_b(&[barreira_b(&buffer, nada, escreve)]),
            geral,
            grupo_t(&[alvo]),
            grupo_b(&[barreira_b(&no_bloco, nada, escreve), barreira_b(&por_estado, nada, escreve)]),
        ]);
        l.SetComputeRootSignature(&raiz);
        for (i, b) in [&buffer, &no_bloco, &por_estado].into_iter().enumerate() {
            l.SetComputeRoot32BitConstant(0, 77 + i as u32, 0);
            l.SetComputeRootUnorderedAccessView(1, b.GetGPUVirtualAddress());
            l.Dispatch(BYTES as u32 / 4 / 64, 1, 1);
        }
        l.Barrier(&[grupo_b(&[barreira_b(&buffer, escreve, copia), barreira_b(&no_bloco, escreve, copia), barreira_b(&por_estado, escreve, copia)])]);
        let marca = |i: u64| D3D12_WRITEBUFFERIMMEDIATE_PARAMETER { Dest: marcas.GetGPUVirtualAddress() + i * 4, Value: 0xf00d + i as u32 };
        l.WriteBufferImmediate(2, [marca(0), marca(1)].as_ptr(), None);

        let partes = [D3D12_RENDER_PASS_ENDING_ACCESS_RESOLVE_SUBRESOURCE_PARAMETERS { SrcRect: RECT { right: LADO as i32, bottom: LADO as i32, ..Default::default() }, ..Default::default() }];
        let passe = D3D12_RENDER_PASS_RENDER_TARGET_DESC {
            cpuDescriptor: rtv,
            BeginningAccess: D3D12_RENDER_PASS_BEGINNING_ACCESS {
                Type: D3D12_RENDER_PASS_BEGINNING_ACCESS_TYPE_CLEAR,
                Anonymous: D3D12_RENDER_PASS_BEGINNING_ACCESS_0 {
                    Clear: D3D12_RENDER_PASS_BEGINNING_ACCESS_CLEAR_PARAMETERS {
                        ClearValue: D3D12_CLEAR_VALUE { Format: DXGI_FORMAT_R8G8B8A8_UNORM, Anonymous: D3D12_CLEAR_VALUE_0 { Color: [0.0, 0.0, 0.5, 1.0] } },
                    },
                },
            },
            EndingAccess: D3D12_RENDER_PASS_ENDING_ACCESS {
                Type: D3D12_RENDER_PASS_ENDING_ACCESS_TYPE_RESOLVE,
                Anonymous: D3D12_RENDER_PASS_ENDING_ACCESS_0 {
                    Resolve: ManuallyDrop::new(D3D12_RENDER_PASS_ENDING_ACCESS_RESOLVE_PARAMETERS {
                        pSrcResource: emprestado(&amostras),
                        pDstResource: emprestado(&imagem),
                        SubresourceCount: 1,
                        pSubresourceParameters: partes.as_ptr(),
                        Format: DXGI_FORMAT_R8G8B8A8_UNORM,
                        ResolveMode: D3D12_RESOLVE_MODE_AVERAGE,
                        PreserveResolveSource: false.into(),
                    }),
                },
            },
        };
        l.SetPipelineState(&g);
        l.SetGraphicsRootSignature(&raiz);
        l.SetGraphicsRoot32BitConstant(0, 77, 0);
        l.RSSetViewports(&[D3D12_VIEWPORT { Width: LADO as f32, Height: LADO as f32, MaxDepth: 1.0, ..Default::default() }]);
        l.RSSetScissorRects(&[RECT { left: 0, top: 0, right: LADO as i32, bottom: LADO as i32 }]);
        l.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
        l.OMSetFrontAndBackStencilRef(1, 2);
        l.BeginRenderPass(Some(&[passe]), None, D3D12_RENDER_PASS_FLAG_NONE);
        l.DrawInstanced(4, 1, 0, 0);
        l.EndRenderPass();
        l.Barrier(&[grupo_t(&[D3D12_TEXTURE_BARRIER {
            SyncBefore: D3D12_BARRIER_SYNC_RESOLVE,
            SyncAfter: D3D12_BARRIER_SYNC_COPY,
            AccessBefore: D3D12_BARRIER_ACCESS_RESOLVE_DEST,
            AccessAfter: D3D12_BARRIER_ACCESS_COPY_SOURCE,
            LayoutBefore: D3D12_BARRIER_LAYOUT_RESOLVE_DEST,
            LayoutAfter: D3D12_BARRIER_LAYOUT_COMMON,
            pResource: emprestado(&imagem),
            Flags: D3D12_TEXTURE_BARRIER_FLAG_NONE,
            Subresources: todas,
        }])]);
        p.quer("fechar", codigo(&l.Close()), OK)?;
        let base: ID3D12GraphicsCommandList = l.cast().map_err(erro("a lista por baixo"))?;
        let uso = (imagem, buffer, no_bloco, por_estado, marcas, (amostras, bloco, h, aloc, raiz, c, g));
        let (imagem, buffer, no_bloco, por_estado, marcas, _) = executar(d, &fila, &base, uso).map_err(erro("executar"))?;
        [&imagem, &buffer, &no_bloco, &por_estado, &marcas].into_iter().map(|r| ler(d, r).map_err(no("ler"))).collect()
    }
}

/// O que a Fruki não faz tem de dizer que não faz, sem deixar um ponteiro.
fn recusas(d: &ID3D12Device10) -> R<()> {
    let nega = |o: &str, r: HRESULT, quer: HRESULT| certo(r == quer, &format!("{o}: {:#010x} no lugar de {:#010x}", r.0, quer.0));
    macro_rules! nao_ha {
        ($de:expr, $($i:ident)+) => { $(nega(stringify!($i), codigo(&$de.cast::<$i>()), E_NOINTERFACE)?;)+ };
    }
    nao_ha!(d, ID3D12Device11 ID3D12Device12 ID3D12Device13 ID3D12Device14);
    // SAFETY: argumentos vazios ou ruins de propósito, que não podem passar daqui.
    unsafe {
        let (x, t) = (d.as_raw(), d.vtable());
        let (v9, v7) = (&t.base__, &t.base__.base__.base__);
        let (v5, v4, v3) = (&v7.base__.base__, &v7.base__.base__.base__, &v7.base__.base__.base__.base__);
        let nulo = std::ptr::null_mut::<c_void>();
        let sai = |o: &str, f: &dyn Fn(*const GUID, *mut *mut c_void) -> HRESULT| {
            let mut s = std::ptr::dangling_mut();
            nega(o, f(&IUnknown::IID, &mut s), E_NOTIMPL)?;
            certo(s.is_null(), &format!("{o}: recusou e deixou um ponteiro"))
        };
        sai("CreateStateObject", &|g, s| (v5.CreateStateObject)(x, std::ptr::null(), g, s))?;
        sai("AddToStateObject", &|g, s| (v7.AddToStateObject)(x, std::ptr::null(), nulo, g, s))?;
        sai("CreateMetaCommand", &|g, s| (v5.CreateMetaCommand)(x, std::ptr::null(), 0, nulo, 0, g, s))?;
        sai("CreateLifetimeTracker", &|g, s| (v5.CreateLifetimeTracker)(x, nulo, g, s))?;
        sai("CreateProtectedResourceSession", &|g, s| (v4.CreateProtectedResourceSession)(x, std::ptr::null(), g, s))?;
        sai("CreateProtectedResourceSession1", &|g, s| (v7.CreateProtectedResourceSession1)(x, std::ptr::null(), g, s))?;
        sai("OpenExistingHeapFromAddress", &|g, s| (v3.OpenExistingHeapFromAddress)(x, nulo, g, s))?;
        sai("OpenExistingHeapFromFileMapping", &|g, s| (v3.OpenExistingHeapFromFileMapping)(x, HANDLE::default(), g, s))?;
        sai("CreateShaderCacheSession", &|g, s| (v9.CreateShaderCacheSession)(x, std::ptr::null(), g, s))?;

        let mut metacomandos = 9;
        d.EnumerateMetaCommands(&mut metacomandos, None).map_err(no("EnumerateMetaCommands"))?;
        certo(metacomandos == 0, "anunciou metacomandos")?;
        let (mut o5, mut o7) = (D3D12_FEATURE_DATA_D3D12_OPTIONS5::default(), D3D12_FEATURE_DATA_D3D12_OPTIONS7::default());
        d.CheckFeatureSupport(D3D12_FEATURE_D3D12_OPTIONS5, (&raw mut o5).cast(), size_of_val(&o5) as u32).map_err(no("OPTIONS5"))?;
        d.CheckFeatureSupport(D3D12_FEATURE_D3D12_OPTIONS7, (&raw mut o7).cast(), size_of_val(&o7) as u32).map_err(no("OPTIONS7"))?;
        certo(o5.RaytracingTier == D3D12_RAYTRACING_TIER_NOT_SUPPORTED, "anunciou ray tracing e não o tem")?;
        certo(o7.SamplerFeedbackTier == D3D12_SAMPLER_FEEDBACK_TIER_NOT_SUPPORTED, "anunciou sampler feedback e não o tem")?;

        let em = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
        let mut com_regiao = desc1(desc(D3D12_RESOURCE_DIMENSION_TEXTURE2D, 64, 64, 1, 1, DXGI_FORMAT_SAMPLER_FEEDBACK_MIN_MIP_OPAQUE), D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, 1);
        com_regiao.SamplerFeedbackMipRegion = D3D12_MIP_REGION { Width: 8, Height: 8, Depth: 1 };
        let mut r: Option<ID3D12Resource> = None;
        let c = d.CreateCommittedResource3(&em, D3D12_HEAP_FLAG_NONE, &com_regiao, D3D12_BARRIER_LAYOUT_COMMON, None, None, None, &mut r);
        nega("recurso de sampler feedback", codigo(&c), E_NOTIMPL)?;

        let raiz: ID3D12RootSignature = d.CreateRootSignature(0, CS).map_err(no("assinatura"))?;
        let desconhecido = computacao(&raiz).por(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE(99), 0u32);
        nega("pedaço que não existe", codigo(&desconhecido.criar(d)), E_NOTIMPL)?;
        let mut cortado = computacao(&raiz);
        cortado.0.pop();
        nega("fluxo cortado", codigo(&cortado.criar(d)), E_INVALIDARG)?;
        nega("fluxo vazio", codigo(&Fluxo::default().criar(d)), E_INVALIDARG)?;

        let aloc: ID3D12CommandAllocator = d.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT).map_err(no("alocador"))?;
        let l: ID3D12GraphicsCommandList8 = d.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &aloc, None).map_err(no("lista"))?;
        nao_ha!(l, ID3D12GraphicsCommandList9 ID3D12GraphicsCommandList10);
        l.SetProtectedResourceSession(None);
        nega("sessão nula", codigo(&l.Close()), OK)?;
        // O comando não devolve código: quem recusa é o `Close`, e `Reset` limpa.
        type Grava<'a> = (&'a str, &'a dyn Fn());
        let barreira = D3D12_BARRIER_GROUP { Type: D3D12_BARRIER_TYPE(9), ..std::mem::zeroed() };
        let grava: [Grava; 5] = [
            ("SetPipelineState1", &|| l.SetPipelineState1(None)),
            ("DispatchRays", &|| l.DispatchRays(&D3D12_DISPATCH_RAYS_DESC::default())),
            ("ExecuteMetaCommand", &|| l.ExecuteMetaCommand(None, None, 0)),
            ("CopyRaytracingAccelerationStructure", &|| l.CopyRaytracingAccelerationStructure(0, 0, D3D12_RAYTRACING_ACCELERATION_STRUCTURE_COPY_MODE_CLONE)),
            ("barreira de tipo que não existe", &|| l.Barrier(&[barreira])),
        ];
        for (o, f) in grava {
            l.Reset(&aloc, None).map_err(no("Reset"))?;
            f();
            nega(o, codigo(&l.Close()), E_NOTIMPL)?;
        }
        l.Reset(&aloc, None).map_err(no("Reset"))?;
        nega("lista limpa de novo", codigo(&l.Close()), OK)
    }
}

fn tudo() -> R<bool> {
    // SAFETY: a função tem esta assinatura nos dois.
    let funcao = |f: Option<u64>| f.map(|f| unsafe { std::mem::transmute::<*const c_void, Criar>(f as *const c_void) }).ok_or("sem D3D12CreateDevice");
    let fruki = funcao(nomes("D3D12CreateDevice"))?;
    let sistema = funcao(conferir::do_sistema("d3d12.dll", Nome::Texto("D3D12CreateDevice")))?;
    let (Some(a), b) = (novo(sistema)?, novo(fruki)?) else {
        certo(novo(fruki)?.is_none(), "a Fruki oferece ID3D12Device10 e o sistema não")?;
        return Ok(false);
    };
    let b = b.ok_or("o sistema tem ID3D12Device10 e a Fruki não")?;
    let (mut pa, mut pb) = (Placar("sistema", Vec::new()), Placar("fruki", Vec::new()));
    let ia = correr(&mut pa, &a).map_err(|e| format!("sistema: {e}"))?;
    let ib = correr(&mut pb, &b).map_err(|e| format!("fruki: {e}"))?;
    certo(pa.1.len() == pb.1.len(), "passos a mais ou a menos")?;
    for ((nome, x), (_, y)) in pa.1.iter().zip(&pb.1) {
        certo(x == y, &format!("{nome}: o sistema deu {x:#010x} e a Fruki {y:#010x}"))?;
    }
    certo(ia.iter().all(|i| i.chunks(4).any(|x| x != &i[..4])), "um dos recursos saiu liso: a comparação não provaria nada")?;
    certo(ia == ib, "os bytes não são os mesmos")?;
    recusas(&b)?;
    drop(b);
    certo(vivos() == 0, "sobrou objeto vivo")?;
    println!("sistema e fruki: {} códigos iguais, {} recursos idênticos, recusas certas, 0 vivos", pa.1.len(), ia.len());
    Ok(true)
}

pub fn rodar() -> ExitCode {
    conferir::limite(Duration::from_secs(60));
    match tudo() {
        Ok(true) => conferir::sair(Ok(())),
        Ok(false) => {
            println!("NÃO PROVADO: o D3D12 desta máquina não tem ID3D12Device10, e a Fruki também o recusa");
            ExitCode::from(3)
        }
        Err(e) => conferir::sair(Err(e)),
    }
}
