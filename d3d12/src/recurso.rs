use std::ffi::c_void;
use std::sync::Arc;

use fruki_contrato::{FrukiClass, Onde, Pedido, Politica, Uso};
use windows::Win32::Foundation::{E_NOINTERFACE, HANDLE};
use windows::Win32::Graphics::Direct3D::ID3DBlob;
use windows::Win32::Graphics::Direct3D12::*;
use windows::core::{GUID, HRESULT, IUnknown, IUnknown_Vtbl, Interface, PCWSTR, Ref, Result, implement, interface};

use crate::comum::{IFruki, Nucleo, Vivo, como_objeto, criar, entregar, hospedeiro_de, novo_id};

/// O que foi contado à política e tem de ser descontado no fim.
pub(crate) struct Registro {
    nucleo: Arc<Nucleo>,
    pedido: Pedido,
}

impl Registro {
    pub fn novo(nucleo: &Arc<Nucleo>, pedido: Pedido, onde: Onde) -> Self {
        nucleo.politica.criado(&pedido, onde);
        Self { nucleo: nucleo.clone(), pedido }
    }
}

impl Drop for Registro {
    fn drop(&mut self) {
        self.nucleo.politica.liberado(self.pedido.id);
    }
}

#[implement(ID3D12Resource, IFruki)]
pub(crate) struct Recurso {
    pub hosp: ID3D12Resource,
    // Depois de `hosp`: a política só sabe do fim com a memória já devolvida.
    _registro: Option<Registro>,
    disp: ID3D12Device,
    /// Nasceu na memória do PC no lugar da placa.
    deslocado: bool,
    _vivo: Vivo,
}
filho!(Recurso_Impl, ID3D12Pageable_Impl);

impl ID3D12Resource_Impl for Recurso_Impl {
    fn Map(&self, s: u32, le: *const D3D12_RANGE, dados: *mut *mut c_void) -> Result<()> {
        no_hosp!(self.hosp, Map, s, le, dados).ok()
    }
    fn Unmap(&self, s: u32, escrito: *const D3D12_RANGE) {
        no_hosp!(self.hosp, Unmap, s, escrito);
    }
    fn GetDesc(&self) -> D3D12_RESOURCE_DESC {
        // SAFETY: consulta.
        unsafe { self.hosp.GetDesc() }
    }
    fn GetGPUVirtualAddress(&self) -> u64 {
        no_hosp!(self.hosp, GetGPUVirtualAddress)
    }
    fn WriteToSubresource(&self, s: u32, caixa: *const D3D12_BOX, d: *const c_void, linha: u32, fatia: u32) -> Result<()> {
        no_hosp!(self.hosp, WriteToSubresource, s, caixa, d, linha, fatia).ok()
    }
    fn ReadFromSubresource(&self, d: *mut c_void, linha: u32, fatia: u32, s: u32, caixa: *const D3D12_BOX) -> Result<()> {
        no_hosp!(self.hosp, ReadFromSubresource, d, linha, fatia, s, caixa).ok()
    }
    fn GetHeapProperties(&self, p: *mut D3D12_HEAP_PROPERTIES, f: *mut D3D12_HEAP_FLAGS) -> Result<()> {
        no_hosp!(self.hosp, GetHeapProperties, p, f).ok()?;
        if self.deslocado && !p.is_null() {
            // O programa pediu memória da placa e continua vendo isso.
            // SAFETY: o sistema acabou de preencher `p`.
            unsafe {
                (*p).Type = D3D12_HEAP_TYPE_DEFAULT;
                (*p).CPUPageProperty = D3D12_CPU_PAGE_PROPERTY_UNKNOWN;
                (*p).MemoryPoolPreference = D3D12_MEMORY_POOL_UNKNOWN;
            }
        }
        Ok(())
    }
}

pub(crate) fn embrulhar(disp: ID3D12Device, hosp: ID3D12Resource, registro: Option<Registro>, deslocado: bool) -> ID3D12Resource {
    com_retorno!(
        Recurso { _registro: registro, hosp, disp, deslocado, _vivo: Vivo::novo() }.into(),
        ID3D12Resource,
        ID3D12Resource_Vtbl,
        GetDesc() -> D3D12_RESOURCE_DESC
    )
}

const SO_LEITURA_NAO: D3D12_RESOURCE_FLAGS = D3D12_RESOURCE_FLAGS(
    D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET.0
        | D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL.0
        | D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS.0
        | D3D12_RESOURCE_FLAG_RAYTRACING_ACCELERATION_STRUCTURE.0,
);

/// Se o recurso pode nascer na memória do PC sem o programa notar.
fn deslocavel(p: &D3D12_HEAP_PROPERTIES, f: D3D12_HEAP_FLAGS, d: &D3D12_RESOURCE_DESC) -> bool {
    p.Type == D3D12_HEAP_TYPE_DEFAULT
        && f.0 & !D3D12_HEAP_FLAG_CREATE_NOT_ZEROED.0 == 0
        && (d.Flags & SO_LEITURA_NAO).0 == 0
}

fn uso(d: &D3D12_RESOURCE_DESC) -> Uso {
    if (d.Flags & (D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET | D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL)).0 != 0 {
        Uso::Alvo
    } else if (d.Flags & SO_LEITURA_NAO).0 != 0 {
        Uso::Escrita
    } else if d.Dimension == D3D12_RESOURCE_DIMENSION_BUFFER {
        Uso::Buffer
    } else {
        Uso::Textura
    }
}

/// Domínio lógico solicitado, não residência física. O Windows pode mover
/// páginas (inclusive GPU_UPLOAD pode cair no PC); DXGI mede o real.
fn onde_heap(p: &D3D12_HEAP_PROPERTIES, unificada: bool) -> Onde {
    match p.Type {
        D3D12_HEAP_TYPE_UPLOAD | D3D12_HEAP_TYPE_READBACK => Onde::Pc,
        D3D12_HEAP_TYPE_CUSTOM if !unificada && p.MemoryPoolPreference == D3D12_MEMORY_POOL_L0 => Onde::Pc,
        // GPU_UPLOAD prefere L1 no discreto e L0 local em UMA; não se deve
        // deduzir não-local só porque o CPU pode escrever. Não movemos nada.
        _ => Onde::Placa,
    }
}

/// Um recurso com memória própria. `criar_em` cria com as propriedades dadas.
/// `None` só para o que é adiável, quando a política prefere esperar.
pub(crate) fn proprio(
    nucleo: &Arc<Nucleo>,
    disp: ID3D12Device,
    p: &D3D12_HEAP_PROPERTIES,
    f: D3D12_HEAP_FLAGS,
    d: &D3D12_RESOURCE_DESC,
    (classe, adiavel): (FrukiClass, bool),
    criar_em: impl Fn(&D3D12_HEAP_PROPERTIES, *const GUID, *mut *mut c_void) -> HRESULT,
) -> Result<Option<ID3D12Resource>> {
    // SAFETY: consulta com uma descrição do programa.
    let bytes = unsafe { nucleo.hosp.GetResourceAllocationInfo(0, std::slice::from_ref(d)) }.SizeInBytes;
    let pedido = Pedido { id: novo_id(), bytes, uso: uso(d), classe, adiavel };
    // Tamanho impossível: o sistema recusa logo abaixo, e a política nem vê.
    let pode = bytes != u64::MAX && deslocavel(p, f, d);
    let quer = match pode.then(|| nucleo.politica.colocar(&pedido, &|| nucleo.conta())) {
        Some(Some(onde)) => onde,
        Some(None) if adiavel => return Ok(None),
        _ => Onde::Placa,
    };
    let no_pc = (quer == Onde::Pc).then(|| {
        let fora = D3D12_HEAP_PROPERTIES {
            Type: D3D12_HEAP_TYPE_CUSTOM,
            CPUPageProperty: D3D12_CPU_PAGE_PROPERTY_NOT_AVAILABLE,
            MemoryPoolPreference: D3D12_MEMORY_POOL_L0,
            ..*p
        };
        criar::<ID3D12Resource>(|g, s| criar_em(&fora, g, s)).inspect_err(|e| nucleo.politica.recusado(pedido.id, Onde::Pc, e.code().0)).ok()
    });
    let (hosp, deslocado) = match no_pc.flatten() {
        Some(r) => (r, true),
        None => {
            let feito = criar(|g, s| criar_em(p, g, s));
            if let (Err(e), true) = (&feito, pode) {
                nucleo.politica.recusado(pedido.id, Onde::Placa, e.code().0);
                nucleo.politica.desfeito(pedido.id);
            }
            (feito?, false)
        }
    };
    let onde = if deslocado { Onde::Pc } else { onde_heap(p, nucleo.unificada) };
    let registro = Registro::novo(nucleo, pedido, onde);
    Ok(Some(embrulhar(disp, hosp, Some(registro), deslocado)))
}

/// Onde o sistema diz que o recurso está. Ao programa o `GetHeapProperties`
/// responde o que ele pediu; isto é para conferir. `None` se não é nosso.
pub fn lugar_real(r: &ID3D12Resource) -> Option<D3D12_HEAP_PROPERTIES> {
    let hosp = hospedeiro_de(&r.cast().ok()?);
    // SAFETY: o hospedeiro de um recurso é um recurso, vivo enquanto `r` viver.
    let hosp = unsafe { ID3D12Resource::from_raw_borrowed(&hosp) }?;
    let mut p = D3D12_HEAP_PROPERTIES::default();
    // SAFETY: consulta na nossa estrutura.
    unsafe { hosp.GetHeapProperties(Some(&mut p), None) }.ok()?;
    Some(p)
}

#[implement(ID3D12Heap, IFruki)]
pub(crate) struct Bloco {
    pub hosp: ID3D12Heap,
    _registro: Registro,
    disp: ID3D12Device,
    _vivo: Vivo,
}
filho!(Bloco_Impl, ID3D12Pageable_Impl);
impl ID3D12Heap_Impl for Bloco_Impl {
    fn GetDesc(&self) -> D3D12_HEAP_DESC {
        // SAFETY: consulta.
        unsafe { self.hosp.GetDesc() }
    }
}

pub(crate) fn bloco(nucleo: &Arc<Nucleo>, disp: ID3D12Device, hosp: ID3D12Heap) -> ID3D12Heap {
    // SAFETY: consulta.
    let d = unsafe { hosp.GetDesc() };
    let onde = onde_heap(&d.Properties, nucleo.unificada);
    let registro = Registro::novo(nucleo, Pedido { id: novo_id(), bytes: d.SizeInBytes, uso: Uso::Bloco, classe: FrukiClass::Visible, adiavel: false }, onde);
    com_retorno!(
        Bloco { _registro: registro, hosp, disp, _vivo: Vivo::novo() }.into(),
        ID3D12Heap,
        ID3D12Heap_Vtbl,
        GetDesc() -> D3D12_HEAP_DESC
    )
}

/// Um filho que só guarda o do sistema. A estrutura fica fora da macro: o
/// `implement` não funciona dentro de uma.
macro_rules! simples {
    ($nome:ident, $imp:ident, $i:ident $(, $pagina:ident)?) => {
        impl $nome {
            pub fn novo(disp: ID3D12Device, hosp: $i) -> $i {
                Self { hosp, disp, _vivo: Vivo::novo() }.into()
            }
        }
        filho!($imp $(, $pagina)?);
    };
}
#[implement(ID3D12RootSignature, IFruki)]
pub(crate) struct Assinatura {
    pub hosp: ID3D12RootSignature,
    disp: ID3D12Device,
    _vivo: Vivo,
}
simples!(Assinatura, Assinatura_Impl, ID3D12RootSignature);
impl ID3D12RootSignature_Impl for Assinatura_Impl {}
#[implement(ID3D12QueryHeap, IFruki)]
pub(crate) struct Consultas {
    pub hosp: ID3D12QueryHeap,
    disp: ID3D12Device,
    _vivo: Vivo,
}
simples!(Consultas, Consultas_Impl, ID3D12QueryHeap, ID3D12Pageable_Impl);
impl ID3D12QueryHeap_Impl for Consultas_Impl {}
#[implement(ID3D12CommandSignature, IFruki)]
pub(crate) struct Indireta {
    pub hosp: ID3D12CommandSignature,
    disp: ID3D12Device,
    _vivo: Vivo,
}
simples!(Indireta, Indireta_Impl, ID3D12CommandSignature, ID3D12Pageable_Impl);
impl ID3D12CommandSignature_Impl for Indireta_Impl {}
#[implement(ID3D12PipelineState, IFruki)]
pub(crate) struct Pipeline {
    pub hosp: ID3D12PipelineState,
    disp: ID3D12Device,
    _vivo: Vivo,
}
simples!(Pipeline, Pipeline_Impl, ID3D12PipelineState, ID3D12Pageable_Impl);
impl ID3D12PipelineState_Impl for Pipeline_Impl {
    fn GetCachedBlob(&self) -> Result<ID3DBlob> {
        // SAFETY: consulta.
        unsafe { self.hosp.GetCachedBlob() }
    }
}
#[implement(ID3D12PipelineLibrary, IFruki)]
pub(crate) struct Biblioteca {
    pub hosp: ID3D12PipelineLibrary,
    disp: ID3D12Device,
    _vivo: Vivo,
}
simples!(Biblioteca, Biblioteca_Impl, ID3D12PipelineLibrary);
impl ID3D12PipelineLibrary_Impl for Biblioteca_Impl {
    fn StorePipeline(&self, nome: &PCWSTR, p: Ref<ID3D12PipelineState>) -> Result<()> {
        no_hosp!(self.hosp, StorePipeline, *nome, cru!(p, Pipeline)).ok()
    }
    fn LoadGraphicsPipeline(&self, nome: &PCWSTR, d: *const D3D12_GRAPHICS_PIPELINE_STATE_DESC, riid: *const GUID, s: *mut *mut c_void) -> Result<()> {
        let d = com_raiz!(d);
        let h = criar(|g, s| no_hosp!(self.hosp, LoadGraphicsPipeline, *nome, &d, g, s))?;
        entregar(Pipeline::novo(self.disp.clone(), h), riid, s)
    }
    fn LoadComputePipeline(&self, nome: &PCWSTR, d: *const D3D12_COMPUTE_PIPELINE_STATE_DESC, riid: *const GUID, s: *mut *mut c_void) -> Result<()> {
        let d = com_raiz!(d);
        let h = criar(|g, s| no_hosp!(self.hosp, LoadComputePipeline, *nome, &d, g, s))?;
        entregar(Pipeline::novo(self.disp.clone(), h), riid, s)
    }
    fn GetSerializedSize(&self) -> usize {
        no_hosp!(self.hosp, GetSerializedSize)
    }
    fn Serialize(&self, d: *mut c_void, n: usize) -> Result<()> {
        no_hosp!(self.hosp, Serialize, d, n).ok()
    }
}
/// Só para ter um objeto COM que carregue bytes.
#[interface("c1f4b0d6-2e8a-4c57-9b13-7a60d9e4f825")]
unsafe trait IPresos: IUnknown {}
#[implement(IPresos)]
struct Presos {
    _dados: Vec<u8>,
    _vivo: Vivo,
}
impl IPresos_Impl for Presos_Impl {}

/// Uma biblioteca de pipelines dona dos próprios bytes; vazia se `dados` for.
///
/// O sistema guarda o ponteiro sem copiar. Os bytes ficam presos à biblioteca
/// *dele* e só somem quando ela sumir, não quando a última referência que se
/// vê daqui for solta: ele pode segurar a dele por mais tempo.
pub fn biblioteca(disp: &ID3D12Device1, dados: Vec<u8>) -> Result<ID3D12PipelineLibrary> {
    const PRESOS: GUID = GUID::from_u128(0x6d0f_35b2_a94e_4e21_8c7f_1e52_b3d8_0a96);
    let (p, n) = if dados.is_empty() { (std::ptr::null(), 0) } else { (dados.as_ptr(), dados.len()) };
    // Antes de `b`: se algo falhar abaixo, a biblioteca é solta primeiro.
    let presos: IUnknown = IPresos::from(Presos { _dados: dados, _vivo: Vivo::novo() }).into();
    let b: ID3D12PipelineLibrary = criar(|g, s| no_hosp!(*disp, CreatePipelineLibrary, p.cast(), n, g, s))?;
    if n > 0 {
        // SAFETY: um objeto vivo, que a biblioteca passa a contar.
        unsafe { b.SetPrivateDataInterface(&PRESOS, &presos) }?;
    }
    Ok(b)
}
#[implement(ID3D12Fence1, IFruki)]
pub(crate) struct Cerca {
    pub hosp: ID3D12Fence,
    // Flags de criação são imutáveis. Consultamos o host uma única vez,
    // e não guardamos uma segunda referência COM nem fazemos QI por sinal.
    flags: Option<D3D12_FENCE_FLAGS>,
    disp: ID3D12Device,
    _vivo: Vivo,
}
impl Cerca {
    pub fn novo(disp: ID3D12Device, hosp: ID3D12Fence) -> Result<ID3D12Fence> {
        let flags = match hosp.cast::<ID3D12Fence1>() {
            // SAFETY: consulta das flags da cerca que acabou de nascer.
            Ok(f) => Some(unsafe { f.GetCreationFlags() }),
            Err(e) if e.code() == E_NOINTERFACE => None,
            Err(e) => return Err(e),
        };
        let nivel = usize::from(flags.is_some());
        let nosso: ID3D12Fence1 = Self { hosp, flags, disp, _vivo: Vivo::novo() }.into();
        let nosso = sem_interfaces_acima!(nosso, ID3D12Fence1_Vtbl, [ID3D12Fence1::IID], nivel, 0, 1; 0);
        // O prefixo herdado usa a mesma tabela (inclusive o filtro).
        Ok(nosso.into())
    }
}
// A macro implement fornece AsImpl só para o tipo declarado. A fila e a
// residência recebem o prefixo ID3D12Fence, no mesmo ponteiro da nossa
// tabela Fence1 até quando o QI desta última está recusado. Não fazem QI.
impl windows::core::AsImpl<Cerca> for ID3D12Fence {
    unsafe fn as_impl_ptr(&self) -> std::ptr::NonNull<Cerca> {
        // SAFETY: exigência de AsImpl: o chamador já garante que é Cerca.
        // A hierarquia simples de ID3D12Fence1 começa por ID3D12Fence.
        unsafe {
            let completo = std::mem::transmute::<&ID3D12Fence, &ID3D12Fence1>(self);
            windows::core::AsImpl::as_impl_ptr(completo)
        }
    }
}
filho!(Cerca_Impl, ID3D12Pageable_Impl);
impl ID3D12Fence1_Impl for Cerca_Impl {
    fn GetCreationFlags(&self) -> D3D12_FENCE_FLAGS {
        // Quem recebeu ID3D12Fence1 por QI tem necessariamente flags do host.
        self.flags.expect("ID3D12Fence1 só é exposta com flags reais")
    }
}

impl ID3D12Fence_Impl for Cerca_Impl {
    fn GetCompletedValue(&self) -> u64 {
        no_hosp!(self.hosp, GetCompletedValue)
    }
    fn SetEventOnCompletion(&self, v: u64, evento: HANDLE) -> Result<()> {
        no_hosp!(self.hosp, SetEventOnCompletion, v, evento).ok()
    }
    fn Signal(&self, v: u64) -> Result<()> {
        no_hosp!(self.hosp, Signal, v).ok()
    }
}
#[implement(ID3D12CommandAllocator, IFruki)]
pub(crate) struct Alocador {
    pub hosp: ID3D12CommandAllocator,
    disp: ID3D12Device,
    _vivo: Vivo,
}
simples!(Alocador, Alocador_Impl, ID3D12CommandAllocator, ID3D12Pageable_Impl);
impl ID3D12CommandAllocator_Impl for Alocador_Impl {
    fn Reset(&self) -> Result<()> {
        no_hosp!(self.hosp, Reset).ok()
    }
}
#[implement(ID3D12DescriptorHeap, IFruki)]
pub(crate) struct Descritores {
    pub hosp: ID3D12DescriptorHeap,
    disp: ID3D12Device,
    _vivo: Vivo,
}
simples!(Descritores, Descritores_Impl, ID3D12DescriptorHeap, ID3D12Pageable_Impl);
impl ID3D12DescriptorHeap_Impl for Descritores_Impl {
    fn GetDesc(&self) -> D3D12_DESCRIPTOR_HEAP_DESC {
        // SAFETY: consulta.
        unsafe { self.hosp.GetDesc() }
    }
    fn GetCPUDescriptorHandleForHeapStart(&self) -> D3D12_CPU_DESCRIPTOR_HANDLE {
        // SAFETY: consulta.
        unsafe { self.hosp.GetCPUDescriptorHandleForHeapStart() }
    }
    fn GetGPUDescriptorHandleForHeapStart(&self) -> D3D12_GPU_DESCRIPTOR_HANDLE {
        // SAFETY: consulta.
        unsafe { self.hosp.GetGPUDescriptorHandleForHeapStart() }
    }
}
pub(crate) fn descritores(disp: ID3D12Device, hosp: ID3D12DescriptorHeap) -> ID3D12DescriptorHeap {
    com_retorno!(
        Descritores::novo(disp, hosp),
        ID3D12DescriptorHeap,
        ID3D12DescriptorHeap_Vtbl,
        GetDesc() -> D3D12_DESCRIPTOR_HEAP_DESC,
        GetCPUDescriptorHandleForHeapStart() -> D3D12_CPU_DESCRIPTOR_HANDLE,
        GetGPUDescriptorHandleForHeapStart() -> D3D12_GPU_DESCRIPTOR_HANDLE
    )
}

#[cfg(test)]
mod testes_cerca {
    use super::*;
    use crate::{comum::vivos, dispositivo::envolver};
    use fruki_contrato::NaPlaca;
    use std::sync::{PoisonError, OnceLock, atomic::{AtomicUsize, Ordering::Relaxed}};
    use windows::Win32::{Foundation::{E_NOTIMPL, E_OUTOFMEMORY}, Graphics::Direct3D::D3D_FEATURE_LEVEL_11_0};

    fn dispositivo() -> ID3D12Device {
        let mut d = None;
        // SAFETY: cria somente dispositivo PC.
        unsafe { D3D12CreateDevice(None, D3D_FEATURE_LEVEL_11_0, &mut d) }.unwrap();
        d.unwrap()
    }

    #[test]
    fn cerca1_flags_reais_identidade_e_sinal_da_fila() {
        let _um = crate::UM_POR_VEZ.lock().unwrap_or_else(PoisonError::into_inner);
        let antes = vivos();
        {
            let hosp = dispositivo();
            let d = envolver(hosp.clone(), Box::new(NaPlaca)).unwrap();
            // O teste requer Fence1 real no Windows de controle.
            for flags in [D3D12_FENCE_FLAG_NONE, D3D12_FENCE_FLAG_SHARED] {
                let controle = unsafe { hosp.CreateFence::<ID3D12Fence>(3, flags) };
                let nosso = unsafe { d.CreateFence::<ID3D12Fence1>(3, flags) };
                // O erro de criação do host também deve ser encaminhado.
                if let Err(e) = controle {
                    assert_eq!(nosso.unwrap_err().code(), e.code());
                    assert_ne!(flags, D3D12_FENCE_FLAG_NONE);
                    println!("o sistema recusa as flags {:#x} com {:#x}, e a Fruki também", flags.0, e.code().0);
                    continue;
                }
                let controle = controle.unwrap().cast::<ID3D12Fence1>().unwrap();
                let nosso = nosso.unwrap();
                unsafe {
                    assert_eq!(nosso.GetCreationFlags(), controle.GetCreationFlags());
                    assert_eq!(nosso.GetCompletedValue(), 3);
                    assert_eq!(nosso.GetCreationFlags(), controle.GetCreationFlags());
                    let identidade = nosso.cast::<IUnknown>().unwrap();
                    let base = nosso.cast::<ID3D12Fence>().unwrap();
                    let obj = nosso.cast::<ID3D12Object>().unwrap();
                    let filho = nosso.cast::<ID3D12DeviceChild>().unwrap();
                    let pag = nosso.cast::<ID3D12Pageable>().unwrap();
                    let fruki = nosso.cast::<IFruki>().unwrap();
                    for outro in [
                        base.cast::<IUnknown>().unwrap(), obj.cast().unwrap(), filho.cast().unwrap(),
                        pag.cast().unwrap(), fruki.cast().unwrap(),
                    ] {
                        assert_eq!(outro.as_raw(), identidade.as_raw());
                        assert_eq!(outro.cast::<ID3D12Fence1>().unwrap().as_raw(), nosso.as_raw());
                    }
                    assert_eq!(fruki.cast::<ID3D12Fence1>().unwrap().as_raw(), nosso.as_raw());
                    let mut pai: Option<ID3D12Device> = None;
                    filho.GetDevice(&mut pai).unwrap();
                    assert_eq!(pai.unwrap().cast::<IUnknown>().unwrap().as_raw(), d.cast::<IUnknown>().unwrap().as_raw());
                    let fraca = nosso.downgrade().unwrap();
                    assert_eq!(fraca.upgrade().unwrap().as_raw(), nosso.as_raw());
                    base.Signal(4).unwrap();
                    assert_eq!(base.GetCompletedValue(), 4);
                    let fila: ID3D12CommandQueue = d.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC::default()).unwrap();
                    fila.Wait(&base, 4).unwrap();
                    fila.Signal(&base, 5).unwrap();
                    let fim = std::time::Instant::now() + std::time::Duration::from_secs(5);
                    while base.GetCompletedValue() < 5 && std::time::Instant::now() < fim {
                        std::thread::sleep(std::time::Duration::from_millis(1));
                    }
                    assert_eq!(base.GetCompletedValue(), 5);
                    assert_eq!(nosso.GetCreationFlags(), controle.GetCreationFlags());
                    drop((base, obj, filho, pag, fruki, identidade, nosso));
                    assert!(fraca.upgrade().is_none());
                }
            }
        }
        assert_eq!(vivos(), antes);
    }

    // Um host sintético SOMENTE ID3D12Fence, não uma cerca Fruki filtrada.
    // Métodos de sincronização delegam à cerca real de controle.
    #[implement(ID3D12Fence)]
    struct Antiga {
        hosp: ID3D12Fence,
        _vida: Arc<()>,
    }
    impl ID3D12Object_Impl for Antiga_Impl {
        fn GetPrivateData(&self, _: *const GUID, _: *mut u32, _: *mut c_void) -> Result<()> { Err(E_NOTIMPL.into()) }
        fn SetPrivateData(&self, _: *const GUID, _: u32, _: *const c_void) -> Result<()> { Err(E_NOTIMPL.into()) }
        fn SetPrivateDataInterface(&self, _: *const GUID, _: Ref<IUnknown>) -> Result<()> { Err(E_NOTIMPL.into()) }
        fn SetName(&self, _: &PCWSTR) -> Result<()> { Err(E_NOTIMPL.into()) }
    }
    impl ID3D12DeviceChild_Impl for Antiga_Impl {
        fn GetDevice(&self, _: *const GUID, _: *mut *mut c_void) -> Result<()> { Err(E_NOTIMPL.into()) }
    }
    impl ID3D12Pageable_Impl for Antiga_Impl {}
    impl ID3D12Fence_Impl for Antiga_Impl {
        fn GetCompletedValue(&self) -> u64 { no_hosp!(self.hosp, GetCompletedValue) }
        fn SetEventOnCompletion(&self, v: u64, evento: HANDLE) -> Result<()> { no_hosp!(self.hosp, SetEventOnCompletion, v, evento).ok() }
        fn Signal(&self, v: u64) -> Result<()> { no_hosp!(self.hosp, Signal, v).ok() }
    }

    type Consulta = unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT;
    static ORIGINAL: OnceLock<Consulta> = OnceLock::new();
    static CONSULTAS: AtomicUsize = AtomicUsize::new(0);
    static FALHA: AtomicUsize = AtomicUsize::new(0);

    unsafe extern "system" fn consulta(eu: *mut c_void, riid: *const GUID, s: *mut *mut c_void) -> HRESULT {
        // SAFETY: teste usa ponteiros QI válidos; preserva QI original do mock.
        unsafe {
            CONSULTAS.fetch_add(1, Relaxed);
            if *riid == ID3D12Fence1::IID && FALHA.load(Relaxed) != 0 {
                *s = std::ptr::null_mut();
                return E_OUTOFMEMORY;
            }
            ORIGINAL.get().unwrap()(eu, riid, s)
        }
    }

    fn com_contador(o: &ID3D12Fence, f: impl FnOnce()) {
        // SAFETY: a interface base gerada pertence ao mock local. Restaura
        // antes de sair mesmo em panic; a referência o mantém vivo.
        unsafe {
            struct Restaurar(*mut *const ID3D12Fence_Vtbl, *const ID3D12Fence_Vtbl);
            impl Drop for Restaurar {
                fn drop(&mut self) { unsafe { *self.0 = self.1 }; }
            }
            let lugar = o.as_raw().cast::<*const ID3D12Fence_Vtbl>();
            let certa = *lugar;
            let mut outra = std::ptr::read(certa);
            let qi = (&raw mut outra).cast::<IUnknown_Vtbl>();
            ORIGINAL.get_or_init(|| (*qi).QueryInterface);
            (*qi).QueryInterface = consulta;
            let _restaura = Restaurar(lugar, certa);
            *lugar = &outra;
            CONSULTAS.store(0, Relaxed);
            f();
        }
    }

    fn recusa(o: &impl Interface) {
        let mut saida = 1usize as *mut c_void;
        assert_eq!(unsafe { o.query(&ID3D12Fence1::IID, &mut saida) }, E_NOINTERFACE);
        assert!(saida.is_null());
    }

    #[test]
    fn cerca_antiga_recusa_fence1_sem_qi_por_operacao() {
        let _um = crate::UM_POR_VEZ.lock().unwrap_or_else(PoisonError::into_inner);
        let antes = vivos();
        let vida = Arc::new(());
        {
            let hosp = dispositivo();
            let d = envolver(hosp.clone(), Box::new(NaPlaca)).unwrap();
            let original: ID3D12Fence = unsafe { hosp.CreateFence(1, D3D12_FENCE_FLAG_NONE) }.unwrap();
            let antigo: ID3D12Fence = Antiga { hosp: original.clone(), _vida: vida.clone() }.into();
            com_contador(&antigo, || {
                let nosso = Cerca::novo(d.clone(), antigo.clone()).unwrap();
                assert_eq!(CONSULTAS.load(Relaxed), 1);
                let eu = nosso.cast::<IUnknown>().unwrap();
                let filho = nosso.cast::<ID3D12DeviceChild>().unwrap();
                let obj = nosso.cast::<ID3D12Object>().unwrap();
                let pag = nosso.cast::<ID3D12Pageable>().unwrap();
                let privado = nosso.cast::<IFruki>().unwrap();
                recusa(&nosso); recusa(&eu); recusa(&filho); recusa(&obj); recusa(&pag); recusa(&privado);
                for outro in [
                    filho.cast::<IUnknown>().unwrap(), obj.cast().unwrap(), pag.cast().unwrap(), privado.cast().unwrap(),
                ] {
                    assert_eq!(outro.as_raw(), eu.as_raw());
                    assert_eq!(outro.cast::<ID3D12Fence>().unwrap().as_raw(), nosso.as_raw());
                }
                let fraca = nosso.downgrade().unwrap();
                recusa(&fraca.upgrade().unwrap());
                if let Ok(atual) = unsafe { d.CreateFence::<ID3D12Fence1>(1, D3D12_FENCE_FLAG_NONE) } {
                    assert_eq!(unsafe { atual.GetCreationFlags() }, D3D12_FENCE_FLAG_NONE);
                    recusa(&nosso); recusa(&privado);
                }
                unsafe {
                    let mut pai: Option<ID3D12Device> = None;
                    filho.GetDevice(&mut pai).unwrap();
                    assert_eq!(pai.unwrap().cast::<IUnknown>().unwrap().as_raw(), d.cast::<IUnknown>().unwrap().as_raw());
                    for v in 2..10 {
                        nosso.Signal(v).unwrap();
                        nosso.SetEventOnCompletion(v, HANDLE::default()).unwrap();
                        assert_eq!(original.GetCompletedValue(), v);
                        assert_eq!(nosso.GetCompletedValue(), v);
                    }
                }
                // O mesmo AsImpl que a fila usa tem de chegar à cerca do
                // hospedeiro mesmo quando Fence1 não foi anunciada.
                let interna = unsafe { <ID3D12Fence as windows::core::AsImpl<Cerca>>::as_impl(&nosso) };
                assert_eq!(interna.hosp.as_raw(), antigo.as_raw());
                assert_eq!(CONSULTAS.load(Relaxed), 1, "QI no host após criação");
                drop((nosso, eu, filho, obj, pag, privado));
                assert!(fraca.upgrade().is_none());
                // Erro que não significa ausência da interface não é ignorado.
                FALHA.store(1, Relaxed);
                let resultado = Cerca::novo(d.clone(), antigo.clone());
                FALHA.store(0, Relaxed);
                assert_eq!(resultado.unwrap_err().code(), E_OUTOFMEMORY);
                assert_eq!(CONSULTAS.load(Relaxed), 2);
            });
        }
        assert_eq!(Arc::strong_count(&vida), 1);
        assert_eq!(vivos(), antes);
    }
}

#[cfg(test)]
mod dominios_heap_prova {
    use super::*;

    #[test]
    fn dominios_logicos_dos_heaps_publicos() {
        for (tipo, pool, uma, esperado) in [
            (D3D12_HEAP_TYPE_DEFAULT, D3D12_MEMORY_POOL_UNKNOWN, false, Onde::Placa),
            (D3D12_HEAP_TYPE_DEFAULT, D3D12_MEMORY_POOL_UNKNOWN, true, Onde::Placa),
            (D3D12_HEAP_TYPE_UPLOAD, D3D12_MEMORY_POOL_UNKNOWN, false, Onde::Pc),
            (D3D12_HEAP_TYPE_READBACK, D3D12_MEMORY_POOL_UNKNOWN, false, Onde::Pc),
            (D3D12_HEAP_TYPE_UPLOAD, D3D12_MEMORY_POOL_UNKNOWN, true, Onde::Pc),
            (D3D12_HEAP_TYPE_READBACK, D3D12_MEMORY_POOL_UNKNOWN, true, Onde::Pc),
            (D3D12_HEAP_TYPE_GPU_UPLOAD, D3D12_MEMORY_POOL_UNKNOWN, false, Onde::Placa),
            (D3D12_HEAP_TYPE_GPU_UPLOAD, D3D12_MEMORY_POOL_UNKNOWN, true, Onde::Placa),
            (D3D12_HEAP_TYPE_CUSTOM, D3D12_MEMORY_POOL_L0, false, Onde::Pc),
            (D3D12_HEAP_TYPE_CUSTOM, D3D12_MEMORY_POOL_L0, true, Onde::Placa),
            (D3D12_HEAP_TYPE_CUSTOM, D3D12_MEMORY_POOL_L1, false, Onde::Placa),
            (D3D12_HEAP_TYPE_CUSTOM, D3D12_MEMORY_POOL_UNKNOWN, false, Onde::Placa),
        ] {
            let p = D3D12_HEAP_PROPERTIES { Type: tipo, MemoryPoolPreference: pool, ..Default::default() };
            assert_eq!(onde_heap(&p, uma), esperado, "{tipo:?} {pool:?} UMA={uma}");
        }
    }

    #[test]
    fn destino_logico_nao_habilita_deslocar_recursos_essenciais_ou_compartilhados() {
        let p = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
        let d = D3D12_RESOURCE_DESC::default();
        assert!(deslocavel(&p, D3D12_HEAP_FLAG_NONE, &d));
        for flags in [D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET, D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL,
                      D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_FLAG_RAYTRACING_ACCELERATION_STRUCTURE] {
            assert!(!deslocavel(&p, D3D12_HEAP_FLAG_NONE, &D3D12_RESOURCE_DESC { Flags: flags, ..d }));
        }
        for flags in [D3D12_HEAP_FLAG_SHARED, D3D12_HEAP_FLAG_SHARED_CROSS_ADAPTER] {
            assert!(!deslocavel(&p, flags, &d));
        }
        for tipo in [D3D12_HEAP_TYPE_UPLOAD, D3D12_HEAP_TYPE_READBACK, D3D12_HEAP_TYPE_GPU_UPLOAD, D3D12_HEAP_TYPE_CUSTOM] {
            assert!(!deslocavel(&D3D12_HEAP_PROPERTIES { Type: tipo, ..p }, D3D12_HEAP_FLAG_NONE, &d));
        }
    }
}
