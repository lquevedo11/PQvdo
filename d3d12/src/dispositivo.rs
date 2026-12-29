use std::ffi::c_void;
use std::sync::{Arc, Mutex, PoisonError};

use fruki_contrato::{Conta, FrukiClass, NaPlaca, Politica, Protegida};
use windows::Win32::Foundation::{E_NOINTERFACE, E_NOTIMPL, E_OUTOFMEMORY, HANDLE, LUID};
use windows::Win32::Graphics::Direct3D::{D3D_FEATURE_LEVEL, ID3DBlob};
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory2, DXGI_CREATE_FACTORY_FLAGS, IDXGIAdapter3, IDXGIFactory4};
use windows::Win32::Security::SECURITY_ATTRIBUTES;
use windows::core::{AsImpl, BOOL, ComObjectInterface, Error, GUID, HRESULT, IUnknown, Interface, PCWSTR, Ref, Result, implement};

use crate::comum::{IFruki, IFruki_Impl, Nucleo, Vivo, como_objeto, criar, emprestar, entregar, hospedeiro_de};
use crate::lista::Lista;
use crate::recurso::{Alocador, Assinatura, Bloco, Cerca, Consultas, Indireta, Pipeline, Recurso, bloco, descritores, embrulhar, proprio};
use crate::fila;

#[implement(ID3D12Device, IFruki)]
pub(crate) struct Dispositivo {
    pub hosp: ID3D12Device,
    pub nucleo: Arc<Nucleo>,
    _vivo: Vivo,
}

/// Um dispositivo nosso por cima de `hosp`.
///
/// shortcut: cada chamada dá um objeto novo, e a documentação promete um por
/// placa; guardar o já feito quando um programa comparar os dois.
pub fn envolver(hosp: ID3D12Device, politica: Box<dyn Politica>) -> ID3D12Device {
    let mut arq = D3D12_FEATURE_DATA_ARCHITECTURE::default();
    // SAFETY: consultas com estruturas nossas.
    let (placa, soube) = unsafe {
        let luid = hosp.GetAdapterLuid();
        let placa = CreateDXGIFactory2::<IDXGIFactory4>(DXGI_CREATE_FACTORY_FLAGS(0))
            .and_then(|f| f.EnumAdapterByLuid::<IDXGIAdapter3>(luid))
            .ok();
        let n = size_of_val(&arq) as u32;
        (placa, hosp.CheckFeatureSupport(D3D12_FEATURE_ARCHITECTURE, (&raw mut arq).cast(), n).is_ok())
    };
    let nucleo = Arc::new(Nucleo {
        hosp: hosp.clone(),
        placa,
        unificada: !soube || arq.UMA.as_bool(),
        politica: Protegida::nova(politica),
        relogios: Mutex::default(),
    });
    com_retorno!(
        Dispositivo { hosp, nucleo, _vivo: Vivo::novo() }.into(),
        ID3D12Device,
        ID3D12Device_Vtbl,
        GetResourceAllocationInfo(m: u32, n: u32, d: *const D3D12_RESOURCE_DESC) -> D3D12_RESOURCE_ALLOCATION_INFO,
        GetCustomHeapProperties(m: u32, t: D3D12_HEAP_TYPE) -> D3D12_HEAP_PROPERTIES,
        GetAdapterLuid() -> LUID
    )
}

/// A memória agora, como a política a recebe, e o LUID da placa que respondeu.
/// `None` se o dispositivo não é nosso ou a placa não se deixa consultar.
pub fn medir(disp: &ID3D12Device) -> Option<(Conta, LUID)> {
    if hospedeiro_de(&disp.cast().ok()?).is_null() {
        return None;
    }
    // SAFETY: conferido acima que é nosso.
    let nosso: &Dispositivo = unsafe { disp.as_impl() };
    // SAFETY: consulta.
    let d = unsafe { nosso.nucleo.placa.as_ref()?.GetDesc() }.ok()?;
    Some((nosso.nucleo.conta(), d.AdapterLuid))
}

impl IFruki_Impl for Dispositivo_Impl {
    unsafe fn Hospedeiro(&self) -> *mut c_void {
        self.hosp.as_raw()
    }
}

impl ID3D12Object_Impl for Dispositivo_Impl {
    fn GetPrivateData(&self, g: *const GUID, n: *mut u32, d: *mut c_void) -> Result<()> {
        no_hosp!(*como_objeto(&self.hosp), GetPrivateData, g, n, d).ok()
    }
    fn SetPrivateData(&self, g: *const GUID, n: u32, d: *const c_void) -> Result<()> {
        no_hosp!(*como_objeto(&self.hosp), SetPrivateData, g, n, d).ok()
    }
    fn SetPrivateDataInterface(&self, g: *const GUID, d: Ref<IUnknown>) -> Result<()> {
        let d = d.as_ref().map_or(std::ptr::null_mut(), |d| d.as_raw());
        no_hosp!(*como_objeto(&self.hosp), SetPrivateDataInterface, g, d).ok()
    }
    fn SetName(&self, nome: &PCWSTR) -> Result<()> {
        no_hosp!(*como_objeto(&self.hosp), SetName, *nome).ok()
    }
}

impl Dispositivo_Impl {
    fn eu(&self) -> ID3D12Device {
        ComObjectInterface::<ID3D12Device>::as_interface_ref(self).to_owned()
    }
    fn pagaveis(&self, n: u32, o: *const Option<ID3D12Pageable>) -> Vec<*mut c_void> {
        // SAFETY: `n` ponteiros do programa.
        unsafe { std::slice::from_raw_parts(o.cast::<Option<IUnknown>>(), n as usize) }
            .iter()
            .map(|o| o.as_ref().map_or(std::ptr::null_mut(), hospedeiro_de))
            .collect()
    }
}

impl ID3D12Device_Impl for Dispositivo_Impl {
    fn GetNodeCount(&self) -> u32 {
        no_hosp!(self.hosp, GetNodeCount)
    }
    fn CreateCommandQueue(&self, d: *const D3D12_COMMAND_QUEUE_DESC, riid: *const GUID, s: *mut *mut c_void) -> Result<()> {
        let h = criar(|g, s| no_hosp!(self.hosp, CreateCommandQueue, d, g, s))?;
        entregar(fila::nova(&self.nucleo, self.eu(), h)?, riid, s)
    }
    fn CreateCommandAllocator(&self, t: D3D12_COMMAND_LIST_TYPE, riid: *const GUID, s: *mut *mut c_void) -> Result<()> {
        let h = criar(|g, s| no_hosp!(self.hosp, CreateCommandAllocator, t, g, s))?;
        entregar(Alocador::novo(self.eu(), h), riid, s)
    }
    fn CreateGraphicsPipelineState(&self, d: *const D3D12_GRAPHICS_PIPELINE_STATE_DESC, riid: *const GUID, s: *mut *mut c_void) -> Result<()> {
        // SAFETY: descrição do programa. Cópia de bits: o `clone` contaria uma
        // referência que ninguém solta.
        let mut d = unsafe { d.read() };
        d.pRootSignature = emprestar(cru!(d.pRootSignature, Assinatura));
        let h = criar(|g, s| no_hosp!(self.hosp, CreateGraphicsPipelineState, &d, g, s))?;
        entregar(Pipeline::novo(self.eu(), h), riid, s)
    }
    fn CreateComputePipelineState(&self, d: *const D3D12_COMPUTE_PIPELINE_STATE_DESC, riid: *const GUID, s: *mut *mut c_void) -> Result<()> {
        // SAFETY: idem.
        let mut d = unsafe { d.read() };
        d.pRootSignature = emprestar(cru!(d.pRootSignature, Assinatura));
        let h = criar(|g, s| no_hosp!(self.hosp, CreateComputePipelineState, &d, g, s))?;
        entregar(Pipeline::novo(self.eu(), h), riid, s)
    }
    fn CreateCommandList(
        &self, no: u32, t: D3D12_COMMAND_LIST_TYPE, a: Ref<ID3D12CommandAllocator>, p: Ref<ID3D12PipelineState>, riid: *const GUID, s: *mut *mut c_void,
    ) -> Result<()> {
        let h = criar(|g, s| no_hosp!(self.hosp, CreateCommandList, no, t, cru!(a, Alocador), cru!(p, Pipeline), g, s))?;
        entregar(Lista::nova(self.eu(), h), riid, s)
    }
    fn CheckFeatureSupport(&self, f: D3D12_FEATURE, d: *mut c_void, n: u32) -> Result<()> {
        no_hosp!(self.hosp, CheckFeatureSupport, f, d, n).ok()
    }
    fn CreateDescriptorHeap(&self, d: *const D3D12_DESCRIPTOR_HEAP_DESC, riid: *const GUID, s: *mut *mut c_void) -> Result<()> {
        let h = criar(|g, s| no_hosp!(self.hosp, CreateDescriptorHeap, d, g, s))?;
        entregar(descritores(self.eu(), h), riid, s)
    }
    fn GetDescriptorHandleIncrementSize(&self, t: D3D12_DESCRIPTOR_HEAP_TYPE) -> u32 {
        no_hosp!(self.hosp, GetDescriptorHandleIncrementSize, t)
    }
    fn CreateRootSignature(&self, no: u32, b: *const c_void, n: usize, riid: *const GUID, s: *mut *mut c_void) -> Result<()> {
        let h = criar(|g, s| no_hosp!(self.hosp, CreateRootSignature, no, b, n, g, s))?;
        entregar(Assinatura::novo(self.eu(), h), riid, s)
    }
    fn CreateConstantBufferView(&self, d: *const D3D12_CONSTANT_BUFFER_VIEW_DESC, em: &D3D12_CPU_DESCRIPTOR_HANDLE) {
        no_hosp!(self.hosp, CreateConstantBufferView, d, *em);
    }
    fn CreateShaderResourceView(&self, r: Ref<ID3D12Resource>, d: *const D3D12_SHADER_RESOURCE_VIEW_DESC, em: &D3D12_CPU_DESCRIPTOR_HANDLE) {
        no_hosp!(self.hosp, CreateShaderResourceView, cru!(r, Recurso), d, *em);
    }
    fn CreateUnorderedAccessView(
        &self, r: Ref<ID3D12Resource>, c: Ref<ID3D12Resource>, d: *const D3D12_UNORDERED_ACCESS_VIEW_DESC, em: &D3D12_CPU_DESCRIPTOR_HANDLE,
    ) {
        no_hosp!(self.hosp, CreateUnorderedAccessView, cru!(r, Recurso), cru!(c, Recurso), d, *em);
    }
    fn CreateRenderTargetView(&self, r: Ref<ID3D12Resource>, d: *const D3D12_RENDER_TARGET_VIEW_DESC, em: &D3D12_CPU_DESCRIPTOR_HANDLE) {
        no_hosp!(self.hosp, CreateRenderTargetView, cru!(r, Recurso), d, *em);
    }
    fn CreateDepthStencilView(&self, r: Ref<ID3D12Resource>, d: *const D3D12_DEPTH_STENCIL_VIEW_DESC, em: &D3D12_CPU_DESCRIPTOR_HANDLE) {
        no_hosp!(self.hosp, CreateDepthStencilView, cru!(r, Recurso), d, *em);
    }
    fn CreateSampler(&self, d: *const D3D12_SAMPLER_DESC, em: &D3D12_CPU_DESCRIPTOR_HANDLE) {
        no_hosp!(self.hosp, CreateSampler, d, *em);
    }
    fn CopyDescriptors(
        &self, nd: u32, d: *const D3D12_CPU_DESCRIPTOR_HANDLE, td: *const u32, no: u32, o: *const D3D12_CPU_DESCRIPTOR_HANDLE, to: *const u32,
        t: D3D12_DESCRIPTOR_HEAP_TYPE,
    ) {
        no_hosp!(self.hosp, CopyDescriptors, nd, d, td, no, o, to, t);
    }
    fn CopyDescriptorsSimple(&self, n: u32, d: &D3D12_CPU_DESCRIPTOR_HANDLE, o: &D3D12_CPU_DESCRIPTOR_HANDLE, t: D3D12_DESCRIPTOR_HEAP_TYPE) {
        no_hosp!(self.hosp, CopyDescriptorsSimple, n, *d, *o, t);
    }
    fn GetResourceAllocationInfo(&self, m: u32, n: u32, d: *const D3D12_RESOURCE_DESC) -> D3D12_RESOURCE_ALLOCATION_INFO {
        let mut i = D3D12_RESOURCE_ALLOCATION_INFO::default();
        no_hosp!(self.hosp, GetResourceAllocationInfo, &mut i, m, n, d);
        i
    }
    fn GetCustomHeapProperties(&self, no: u32, t: D3D12_HEAP_TYPE) -> D3D12_HEAP_PROPERTIES {
        let mut p = D3D12_HEAP_PROPERTIES::default();
        no_hosp!(self.hosp, GetCustomHeapProperties, &mut p, no, t);
        p
    }
    fn CreateCommittedResource(
        &self, p: *const D3D12_HEAP_PROPERTIES, f: D3D12_HEAP_FLAGS, d: *const D3D12_RESOURCE_DESC, e: D3D12_RESOURCE_STATES,
        c: *const D3D12_CLEAR_VALUE, riid: *const GUID, s: *mut *mut c_void,
    ) -> Result<()> {
        // SAFETY: descrições do programa, conforme o contrato.
        let (p, d) = unsafe { (&*p, &*d) };
        let r = proprio(&self.nucleo, self.eu(), p, f, d, (FrukiClass::Visible, false), |p, g, s| no_hosp!(self.hosp, CreateCommittedResource, p, f, d, e, c, g, s))?;
        entregar(r.ok_or(E_OUTOFMEMORY)?, riid, s)
    }
    fn CreateHeap(&self, d: *const D3D12_HEAP_DESC, riid: *const GUID, s: *mut *mut c_void) -> Result<()> {
        let h = criar(|g, s| no_hosp!(self.hosp, CreateHeap, d, g, s))?;
        entregar(bloco(&self.nucleo, self.eu(), h), riid, s)
    }
    fn CreatePlacedResource(
        &self, b: Ref<ID3D12Heap>, em: u64, d: *const D3D12_RESOURCE_DESC, e: D3D12_RESOURCE_STATES, c: *const D3D12_CLEAR_VALUE,
        riid: *const GUID, s: *mut *mut c_void,
    ) -> Result<()> {
        let h = criar(|g, s| no_hosp!(self.hosp, CreatePlacedResource, cru!(b, Bloco), em, d, e, c, g, s))?;
        entregar(embrulhar(self.eu(), h, None, false), riid, s)
    }
    fn CreateReservedResource(
        &self, d: *const D3D12_RESOURCE_DESC, e: D3D12_RESOURCE_STATES, c: *const D3D12_CLEAR_VALUE, riid: *const GUID, s: *mut *mut c_void,
    ) -> Result<()> {
        let h = criar(|g, s| no_hosp!(self.hosp, CreateReservedResource, d, e, c, g, s))?;
        entregar(embrulhar(self.eu(), h, None, false), riid, s)
    }
    // Abrir de volta um objeto dividido daria um do sistema, sem a nossa casca.
    fn CreateSharedHandle(&self, _: Ref<ID3D12DeviceChild>, _: *const SECURITY_ATTRIBUTES, _: u32, _: &PCWSTR) -> Result<HANDLE> {
        Err(E_NOTIMPL.into())
    }
    fn OpenSharedHandle(&self, _: HANDLE, _: *const GUID, _: *mut *mut c_void) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn OpenSharedHandleByName(&self, _: &PCWSTR, _: u32) -> Result<HANDLE> {
        Err(E_NOTIMPL.into())
    }
    fn MakeResident(&self, n: u32, o: *const Option<ID3D12Pageable>) -> Result<()> {
        no_hosp!(self.hosp, MakeResident, n, self.pagaveis(n, o).as_ptr()).ok()
    }
    fn Evict(&self, n: u32, o: *const Option<ID3D12Pageable>) -> Result<()> {
        no_hosp!(self.hosp, Evict, n, self.pagaveis(n, o).as_ptr()).ok()
    }
    fn CreateFence(&self, v: u64, f: D3D12_FENCE_FLAGS, riid: *const GUID, s: *mut *mut c_void) -> Result<()> {
        let h = criar(|g, s| no_hosp!(self.hosp, CreateFence, v, f, g, s))?;
        entregar(Cerca::novo(self.eu(), h), riid, s)
    }
    fn GetDeviceRemovedReason(&self) -> Result<()> {
        no_hosp!(self.hosp, GetDeviceRemovedReason).ok()
    }
    fn GetCopyableFootprints(
        &self, d: *const D3D12_RESOURCE_DESC, p: u32, n: u32, em: u64, l: *mut D3D12_PLACED_SUBRESOURCE_FOOTPRINT, nl: *mut u32, tl: *mut u64,
        t: *mut u64,
    ) {
        no_hosp!(self.hosp, GetCopyableFootprints, d, p, n, em, l, nl, tl, t);
    }
    fn CreateQueryHeap(&self, d: *const D3D12_QUERY_HEAP_DESC, riid: *const GUID, s: *mut *mut c_void) -> Result<()> {
        let h = criar(|g, s| no_hosp!(self.hosp, CreateQueryHeap, d, g, s))?;
        entregar(Consultas::novo(self.eu(), h), riid, s)
    }
    fn SetStablePowerState(&self, liga: BOOL) -> Result<()> {
        no_hosp!(self.hosp, SetStablePowerState, liga).ok()
    }
    fn CreateCommandSignature(
        &self, d: *const D3D12_COMMAND_SIGNATURE_DESC, a: Ref<ID3D12RootSignature>, riid: *const GUID, s: *mut *mut c_void,
    ) -> Result<()> {
        let h = criar(|g, s| no_hosp!(self.hosp, CreateCommandSignature, d, cru!(a, Assinatura), g, s))?;
        entregar(Indireta::novo(self.eu(), h), riid, s)
    }
    fn GetResourceTiling(
        &self, r: Ref<ID3D12Resource>, t: *mut u32, m: *mut D3D12_PACKED_MIP_INFO, f: *mut D3D12_TILE_SHAPE, n: *mut u32, p: u32,
        s: *mut D3D12_SUBRESOURCE_TILING,
    ) {
        no_hosp!(self.hosp, GetResourceTiling, cru!(r, Recurso), t, m, f, n, p, s);
    }
    fn GetAdapterLuid(&self) -> LUID {
        // SAFETY: consulta.
        unsafe { self.hosp.GetAdapterLuid() }
    }
}

type Fabrica = Box<dyn Fn() -> Box<dyn Politica> + Send>;
static POLITICA: Mutex<Option<Fabrica>> = Mutex::new(None);

/// Quem decide a memória dos dispositivos criados pelo programa daqui em diante.
pub fn usar_politica(f: impl Fn() -> Box<dyn Politica> + Send + 'static) {
    *POLITICA.lock().unwrap_or_else(PoisonError::into_inner) = Some(Box::new(f));
}

extern "system" fn criar_dispositivo(placa: *mut c_void, nivel: D3D_FEATURE_LEVEL, riid: *const GUID, s: *mut *mut c_void) -> HRESULT {
    let feito = || {
        let mut hosp: Option<ID3D12Device> = None;
        // SAFETY: a placa é um ponteiro do programa, nulo ou de um objeto DXGI vivo.
        unsafe { D3D12CreateDevice(IUnknown::from_raw_borrowed(&placa), nivel, &mut hosp) }?;
        let hosp = hosp.ok_or_else(|| Error::from_hresult(E_NOINTERFACE))?;
        let politica = POLITICA.lock().unwrap_or_else(PoisonError::into_inner).as_ref().map_or_else(|| Box::new(NaPlaca) as _, |f| f());
        entregar(envolver(hosp, politica), riid, s)
    };
    feito().map_or_else(|e| e.code(), |()| HRESULT(0))
}

extern "system" fn serializar(
    d: *const D3D12_ROOT_SIGNATURE_DESC, v: D3D_ROOT_SIGNATURE_VERSION, b: *mut Option<ID3DBlob>, e: *mut Option<ID3DBlob>,
) -> HRESULT {
    // SAFETY: argumentos do programa, repassados.
    unsafe { D3D12SerializeRootSignature(d, v, b, (!e.is_null()).then_some(e)) }.map_or_else(|e| e.code(), |()| HRESULT(0))
}

extern "system" fn serializar_versao(d: *const D3D12_VERSIONED_ROOT_SIGNATURE_DESC, b: *mut Option<ID3DBlob>, e: *mut Option<ID3DBlob>) -> HRESULT {
    // SAFETY: argumentos do programa, repassados.
    unsafe { D3D12SerializeVersionedRootSignature(d, b, (!e.is_null()).then_some(e)) }.map_or_else(|e| e.code(), |()| HRESULT(0))
}

/// O nome por trás de um ordinal: a `d3d12.lib` do SDK liga estas duas funções
/// pelo número, e não pelo nome.
pub fn ordinal(n: u16) -> Option<&'static str> {
    match n {
        101 => Some("D3D12CreateDevice"),
        102 => Some("D3D12GetDebugInterface"),
        _ => None,
    }
}

/// O endereço de uma função que `d3d12.dll` exporta, na versão da Fruki.
pub fn nomes(nome: &str) -> Option<u64> {
    let f = match nome {
        "D3D12CreateDevice" => criar_dispositivo as *const c_void,
        "D3D12SerializeRootSignature" => serializar as *const c_void,
        "D3D12SerializeVersionedRootSignature" => serializar_versao as *const c_void,
        _ => return None,
    };
    Some(f as u64)
}
