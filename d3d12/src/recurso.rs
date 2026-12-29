use std::ffi::c_void;
use std::sync::Arc;

use fruki_contrato::{FrukiClass, Onde, Pedido, Politica, Uso};
use windows::Win32::Foundation::HANDLE;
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
    let do_pc = deslocado || !matches!(p.Type, D3D12_HEAP_TYPE_DEFAULT | D3D12_HEAP_TYPE_CUSTOM);
    let registro = Registro::novo(nucleo, pedido, if do_pc { Onde::Pc } else { Onde::Placa });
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
    let onde = if matches!(d.Properties.Type, D3D12_HEAP_TYPE_UPLOAD | D3D12_HEAP_TYPE_READBACK) { Onde::Pc } else { Onde::Placa };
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
#[implement(ID3D12Fence, IFruki)]
pub(crate) struct Cerca {
    pub hosp: ID3D12Fence,
    disp: ID3D12Device,
    _vivo: Vivo,
}
simples!(Cerca, Cerca_Impl, ID3D12Fence, ID3D12Pageable_Impl);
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
