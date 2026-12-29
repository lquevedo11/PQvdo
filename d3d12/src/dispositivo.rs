use std::ffi::c_void;
use std::sync::{Arc, Mutex, PoisonError};

use fruki_contrato::{Conta, FrukiClass, NaPlaca, Politica, Protegida};
use windows::Win32::Foundation::{E_INVALIDARG, E_NOINTERFACE, E_NOTIMPL, E_OUTOFMEMORY, HANDLE, LUID};
use windows::Win32::Graphics::Direct3D::{D3D_FEATURE_LEVEL, ID3DBlob};
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory2, DXGI_CREATE_FACTORY_FLAGS, IDXGIAdapter3, IDXGIFactory4};
use windows::Win32::Security::SECURITY_ATTRIBUTES;
use windows::core::{AsImpl, BOOL, ComObjectInterface, Error, GUID, HRESULT, IUnknown, Interface, PCWSTR, Ref, Result, Weak, implement};

use crate::comum::{IFruki, IFruki_Impl, Nucleo, Vivo, como_objeto, criar, entregar, hospedeiro_de};
use crate::lista::Lista;
use crate::recurso::{Alocador, Assinatura, Biblioteca, Bloco, Cerca, Consultas, Indireta, Pipeline, Recurso, bloco, descritores, embrulhar, proprio};
use crate::{dxgi, fila};

#[implement(ID3D12Device10, IFruki)]
pub(crate) struct Dispositivo {
    pub hosp: ID3D12Device,
    /// O mesmo objeto do sistema. Sem ele o dispositivo nem nasce, e assim
    /// quem recebe `ID3D12Device1` recebe os três métodos de verdade.
    hosp1: ID3D12Device1,
    /// Maior interface do sistema acima da 1, se houver.
    pub hosp_nivel: NivelDispositivo,
    pub nucleo: Arc<Nucleo>,
    _vivo: Vivo,
}

/// Em ordem crescente, só se oferecem as interfaces sustentadas pelo host.
const NOVAS: [GUID; 9] = [
    ID3D12Device2::IID,
    ID3D12Device3::IID,
    ID3D12Device4::IID,
    ID3D12Device5::IID,
    ID3D12Device6::IID,
    ID3D12Device7::IID,
    ID3D12Device8::IID,
    ID3D12Device9::IID,
    ID3D12Device10::IID,
];

niveis_hospedeiro!(NivelDispositivo, 1;
    10 => D10(ID3D12Device10),
    9 => D9(ID3D12Device9),
    8 => D8(ID3D12Device8),
    7 => D7(ID3D12Device7),
    6 => D6(ID3D12Device6),
    5 => D5(ID3D12Device5),
    4 => D4(ID3D12Device4),
    3 => D3(ID3D12Device3),
    2 => D2(ID3D12Device2),
);

prefixos_hospedeiro!(NivelDispositivo;
    ID3D12Device2 [D2, D3, D4, D5, D6, D7, D8, D9, D10],
    ID3D12Device3 [D3, D4, D5, D6, D7, D8, D9, D10],
    ID3D12Device4 [D4, D5, D6, D7, D8, D9, D10],
    ID3D12Device5 [D5, D6, D7, D8, D9, D10],
    ID3D12Device6 [D6, D7, D8, D9, D10],
    ID3D12Device8 [D8, D9, D10],
    ID3D12Device9 [D9, D10],
    ID3D12Device10 [D10],
);

/// Um dispositivo nosso por cima de `hosp`, sempre novo. O programa passa pelo
/// [`criar_dispositivo`], que devolve o mesmo enquanto ele viver.
///
/// `E_NOINTERFACE` se o sistema não tem `ID3D12Device1` (Windows 10 antes da 1607).
pub fn envolver(hosp: ID3D12Device, politica: Box<dyn Politica>) -> Result<ID3D12Device> {
    let hosp1 = hosp.cast()?;
    let hosp_nivel = NivelDispositivo::negociar(&hosp)?;
    let nivel = hosp_nivel.nivel();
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
    let nosso = com_retorno!(
        Dispositivo { hosp, hosp1, hosp_nivel, nucleo, _vivo: Vivo::novo() }.into(),
        ID3D12Device10,
        ID3D12Device10_Vtbl,
        base__.base__.base__.base__.base__.base__.base__.base__.base__.base__
            .GetResourceAllocationInfo(m: u32, n: u32, d: *const D3D12_RESOURCE_DESC) -> D3D12_RESOURCE_ALLOCATION_INFO,
        base__.base__.base__.base__.base__.base__.base__.base__.base__.base__
            .GetCustomHeapProperties(m: u32, t: D3D12_HEAP_TYPE) -> D3D12_HEAP_PROPERTIES,
        base__.base__.base__.base__.base__.base__.base__.base__.base__.base__.GetAdapterLuid() -> LUID,
        base__.base__.base__.base__.base__.base__
            .GetResourceAllocationInfo1(m: u32, n: u32, d: *const D3D12_RESOURCE_DESC, i: *mut D3D12_RESOURCE_ALLOCATION_INFO1) -> D3D12_RESOURCE_ALLOCATION_INFO,
        base__.base__
            .GetResourceAllocationInfo2(m: u32, n: u32, d: *const D3D12_RESOURCE_DESC1, i: *mut D3D12_RESOURCE_ALLOCATION_INFO1) -> D3D12_RESOURCE_ALLOCATION_INFO
    );
    let nosso = sem_interfaces_acima!(nosso, ID3D12Device10_Vtbl, NOVAS, nivel, 1, 10; 1, 2, 3, 4, 5, 6, 7, 8, 9);
    Ok(ID3D12Device::clone(&nosso))
}

/// O nosso objeto atrás de `disp`; `None` se não é nosso.
pub(crate) fn nosso(disp: &ID3D12Device) -> Option<&Dispositivo> {
    if hospedeiro_de(&disp.cast().ok()?).is_null() {
        return None;
    }
    // SAFETY: conferido acima que é nosso, e o nosso responde `ID3D12Device`
    // no mesmo ponteiro de `ID3D12Device10`.
    Some(unsafe { std::mem::transmute::<&ID3D12Device, &ID3D12Device10>(disp).as_impl() })
}

/// A memória agora, como a política a recebe, e o LUID da placa que respondeu.
/// `None` se o dispositivo não é nosso ou a placa não se deixa consultar.
pub fn medir(disp: &ID3D12Device) -> Option<(Conta, LUID)> {
    let nosso = nosso(disp)?;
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
    pub fn eu(&self) -> ID3D12Device {
        ID3D12Device::clone(&ComObjectInterface::<ID3D12Device10>::as_interface_ref(self))
    }
}

/// Os objetos do sistema de uma lista do programa. Nulo, ou de outro
/// dispositivo que não os nossos, é recusado aqui: o driver não tem de aguentar.
pub(crate) fn hospedeiros<T: Interface>(n: u32, o: *const Option<T>) -> Result<Vec<*mut c_void>> {
    if n == 0 {
        return Ok(Vec::new());
    }
    if o.is_null() {
        return Err(E_INVALIDARG.into());
    }
    // SAFETY: `n` ponteiros do programa, e todo objeto COM é um `IUnknown`.
    unsafe { std::slice::from_raw_parts(o.cast::<Option<IUnknown>>(), n as usize) }
        .iter()
        .map(|o| o.as_ref().map(hospedeiro_de).filter(|h| !h.is_null()).ok_or(E_INVALIDARG.into()))
        .collect()
}

impl ID3D12Device1_Impl for Dispositivo_Impl {
    fn CreatePipelineLibrary(&self, b: *const c_void, n: usize, riid: *const GUID, s: *mut *mut c_void) -> Result<()> {
        // O sistema guarda o ponteiro `b` sem copiar; ele só tem de durar o que
        // durar a nossa biblioteca, que solta a do sistema junto.
        let h = criar(|g, s| no_hosp!(self.hosp1, CreatePipelineLibrary, b, n, g, s))?;
        entregar(Biblioteca::novo(self.eu(), h), riid, s)
    }
    fn SetEventOnMultipleFenceCompletion(
        &self, c: *const Option<ID3D12Fence>, v: *const u64, n: u32, f: D3D12_MULTIPLE_FENCE_WAIT_FLAGS, evento: HANDLE,
    ) -> Result<()> {
        let c = hospedeiros(n, c)?;
        if n > 0 && v.is_null() {
            return Err(E_INVALIDARG.into());
        }
        no_hosp!(self.hosp1, SetEventOnMultipleFenceCompletion, c.as_ptr(), v, n, f, evento).ok()
    }
    fn SetResidencyPriority(&self, n: u32, o: *const Option<ID3D12Pageable>, p: *const D3D12_RESIDENCY_PRIORITY) -> Result<()> {
        let o = hospedeiros(n, o)?;
        if n > 0 && p.is_null() {
            return Err(E_INVALIDARG.into());
        }
        no_hosp!(self.hosp1, SetResidencyPriority, n, o.as_ptr(), p).ok()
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
        let d = com_raiz!(d);
        let h = criar(|g, s| no_hosp!(self.hosp, CreateGraphicsPipelineState, &d, g, s))?;
        entregar(Pipeline::novo(self.eu(), h), riid, s)
    }
    fn CreateComputePipelineState(&self, d: *const D3D12_COMPUTE_PIPELINE_STATE_DESC, riid: *const GUID, s: *mut *mut c_void) -> Result<()> {
        let d = com_raiz!(d);
        let h = criar(|g, s| no_hosp!(self.hosp, CreateComputePipelineState, &d, g, s))?;
        entregar(Pipeline::novo(self.eu(), h), riid, s)
    }
    fn CreateCommandList(
        &self, no: u32, t: D3D12_COMMAND_LIST_TYPE, a: Ref<ID3D12CommandAllocator>, p: Ref<ID3D12PipelineState>, riid: *const GUID, s: *mut *mut c_void,
    ) -> Result<()> {
        let h = criar(|g, s| no_hosp!(self.hosp, CreateCommandList, no, t, cru!(a, Alocador), cru!(p, Pipeline), g, s))?;
        entregar(Lista::nova(self.eu(), h)?, riid, s)
    }
    fn CheckFeatureSupport(&self, f: D3D12_FEATURE, d: *mut c_void, n: u32) -> Result<()> {
        no_hosp!(self.hosp, CheckFeatureSupport, f, d, n).ok()?;
        // O que o driver tem e nós recusamos não pode ser anunciado.
        // SAFETY: o sistema aceitou o tamanho e preencheu a estrutura deste pedido.
        unsafe {
            match f {
                D3D12_FEATURE_D3D12_OPTIONS5 => (*d.cast::<D3D12_FEATURE_DATA_D3D12_OPTIONS5>()).RaytracingTier = D3D12_RAYTRACING_TIER_NOT_SUPPORTED,
                D3D12_FEATURE_D3D12_OPTIONS7 => {
                    (*d.cast::<D3D12_FEATURE_DATA_D3D12_OPTIONS7>()).SamplerFeedbackTier = D3D12_SAMPLER_FEEDBACK_TIER_NOT_SUPPORTED;
                }
                D3D12_FEATURE_EXISTING_HEAPS => (*d.cast::<D3D12_FEATURE_DATA_EXISTING_HEAPS>()).Supported = false.into(),
                D3D12_FEATURE_PROTECTED_RESOURCE_SESSION_SUPPORT => {
                    (*d.cast::<D3D12_FEATURE_DATA_PROTECTED_RESOURCE_SESSION_SUPPORT>()).Support = D3D12_PROTECTED_RESOURCE_SESSION_SUPPORT_FLAG_NONE;
                }
                D3D12_FEATURE_PROTECTED_RESOURCE_SESSION_TYPE_COUNT => (*d.cast::<D3D12_FEATURE_DATA_PROTECTED_RESOURCE_SESSION_TYPE_COUNT>()).Count = 0,
                D3D12_FEATURE_SHADER_CACHE => {
                    (*d.cast::<D3D12_FEATURE_DATA_SHADER_CACHE>()).SupportFlags.0 &= !D3D12_SHADER_CACHE_SUPPORT_SHADER_SESSION_DELETE.0;
                }
                _ => {}
            }
        }
        Ok(())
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
        no_hosp!(self.hosp, MakeResident, n, hospedeiros(n, o)?.as_ptr()).ok()
    }
    fn Evict(&self, n: u32, o: *const Option<ID3D12Pageable>) -> Result<()> {
        no_hosp!(self.hosp, Evict, n, hospedeiros(n, o)?.as_ptr()).ok()
    }
    fn CreateFence(&self, v: u64, f: D3D12_FENCE_FLAGS, riid: *const GUID, s: *mut *mut c_void) -> Result<()> {
        let h = criar(|g, s| no_hosp!(self.hosp, CreateFence, v, f, g, s))?;
        entregar(Cerca::novo(self.eu(), h)?, riid, s)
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

/// Os dispositivos dados ao programa, pelo objeto do sistema atrás de cada um.
/// Fracos: quem decide quanto vivem é o programa.
static FEITOS: Mutex<Vec<(usize, Weak<ID3D12Device>)>> = Mutex::new(Vec::new());

/// Quem decide a memória dos dispositivos criados pelo programa daqui em diante.
/// Um que já vive fica com a política com que nasceu.
pub fn usar_politica(f: impl Fn() -> Box<dyn Politica> + Send + 'static) {
    *POLITICA.lock().unwrap_or_else(PoisonError::into_inner) = Some(Box::new(f));
}

/// Um dispositivo por placa, como a documentação promete: o sistema já devolve
/// o mesmo objeto, e nós o mesmo por cima dele.
extern "system" fn criar_dispositivo(placa: *mut c_void, nivel: D3D_FEATURE_LEVEL, riid: *const GUID, s: *mut *mut c_void) -> HRESULT {
    let feito = || {
        let mut hosp: Option<ID3D12Device> = None;
        // SAFETY: a placa é um ponteiro do programa, nulo ou de um objeto DXGI vivo.
        unsafe { D3D12CreateDevice(IUnknown::from_raw_borrowed(&placa), nivel, &mut hosp) }?;
        let hosp = hosp.ok_or_else(|| Error::from_hresult(E_NOINTERFACE))?;
        let chave = hosp.cast::<IUnknown>()?.as_raw() as usize;
        // Trancado até o fim: dois fios criando juntos têm de receber o mesmo.
        let mut feitos = FEITOS.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(d) = feitos.iter().find(|(c, _)| *c == chave).and_then(|(_, d)| d.upgrade()) {
            return entregar(d, riid, s);
        }
        let politica = POLITICA.lock().unwrap_or_else(PoisonError::into_inner).as_ref().map_or_else(|| Box::new(NaPlaca) as _, |f| f());
        let nosso = envolver(hosp, politica)?;
        feitos.retain(|(c, _)| *c != chave);
        feitos.push((chave, nosso.downgrade()?));
        entregar(nosso, riid, s)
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

/// O endereço de uma função que `d3d12.dll` ou `dxgi.dll` exporta, na versão da Fruki.
pub fn nomes(nome: &str) -> Option<u64> {
    let f = match nome {
        "D3D12CreateDevice" => criar_dispositivo as *const c_void,
        "D3D12GetDebugInterface" => crate::depuracao::obter as *const c_void,
        "D3D12SerializeRootSignature" => serializar as *const c_void,
        "D3D12SerializeVersionedRootSignature" => serializar_versao as *const c_void,
        "CreateDXGIFactory" => dxgi::criar_fabrica as *const c_void,
        "CreateDXGIFactory1" => dxgi::criar_fabrica1 as *const c_void,
        "CreateDXGIFactory2" => dxgi::criar_fabrica2 as *const c_void,
        "DXGIDeclareAdapterRemovalSupport" => dxgi::placa_pode_sumir as *const c_void,
        _ => return None,
    };
    Some(f as u64)
}

/// Rodam no Windows, com um D3D12 qualquer.
#[cfg(test)]
mod provas {
    use super::*;
    use windows::Win32::Foundation::{D3D12_ERROR_ADAPTER_NOT_FOUND, D3D12_ERROR_DRIVER_VERSION_MISMATCH, E_FAIL};
    use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_11_0;
    use windows::Win32::Graphics::Dxgi::DXGI_ERROR_UNSUPPORTED;

    /// O que chegou ao sistema: objetos, números, e o que mais veio junto.
    type Chegada = (Vec<usize>, Vec<u64>, [usize; 2]);
    static CHEGOU: Mutex<Vec<Chegada>> = Mutex::new(Vec::new());
    static RESPOSTA: Mutex<HRESULT> = Mutex::new(HRESULT(0));

    fn anotar(c: Chegada) -> HRESULT {
        CHEGOU.lock().unwrap().push(c);
        *RESPOSTA.lock().unwrap()
    }
    fn lista<T, U>(p: *const T, n: u32, f: impl Fn(&T) -> U) -> Vec<U> {
        // SAFETY: `n` itens, do teste abaixo.
        unsafe { std::slice::from_raw_parts(p, n as usize) }.iter().map(f).collect()
    }
    unsafe extern "system" fn bib(_: *mut c_void, b: *const c_void, n: usize, _: *const GUID, s: *mut *mut c_void) -> HRESULT {
        // Um driver que recusa e ainda deixa lixo na saída.
        unsafe { *s = std::ptr::dangling_mut() };
        anotar((vec![b as usize], vec![], [n, 0]))
    }
    unsafe extern "system" fn cercas(_: *mut c_void, c: *const *mut c_void, v: *const u64, n: u32, f: D3D12_MULTIPLE_FENCE_WAIT_FLAGS, e: HANDLE) -> HRESULT {
        anotar((lista(c, n, |c| *c as usize), lista(v, n, |v| *v), [f.0 as usize, e.0 as usize]))
    }
    unsafe extern "system" fn prioridade(_: *mut c_void, n: u32, o: *const *mut c_void, p: *const D3D12_RESIDENCY_PRIORITY) -> HRESULT {
        anotar((lista(o, n, |o| *o as usize), lista(p, n, |p| p.0 as u32 as u64), [0, 0]))
    }

    #[test]
    fn chega_ao_sistema_o_objeto_dele_e_volta_o_codigo_dele() {
        let _um = crate::UM_POR_VEZ.lock().unwrap_or_else(PoisonError::into_inner);
        // SAFETY: a tabela do sistema é trocada por uma cópia com três métodos
        // nossos, e devolvida antes de o dispositivo acabar.
        unsafe {
            let mut hosp: Option<ID3D12Device1> = None;
            D3D12CreateDevice(None, D3D_FEATURE_LEVEL_11_0, &mut hosp).unwrap();
            let hosp = hosp.unwrap();
            let disp: ID3D12Device1 = envolver(ID3D12Device::clone(&hosp), Box::new(NaPlaca)).unwrap().cast().unwrap();
            let a: ID3D12Fence = disp.CreateFence(0, D3D12_FENCE_FLAG_NONE).unwrap();
            let b: ID3D12Fence = disp.CreateFence(0, D3D12_FENCE_FLAG_NONE).unwrap();
            let h = D3D12_DESCRIPTOR_HEAP_DESC { Type: D3D12_DESCRIPTOR_HEAP_TYPE_RTV, NumDescriptors: 1, ..Default::default() };
            let h: ID3D12DescriptorHeap = disp.CreateDescriptorHeap(&h).unwrap();
            let atras = |o: &IUnknown| hospedeiro_de(o) as usize;
            let (ha, hb, hh) = (atras(&a.cast().unwrap()), atras(&b.cast().unwrap()), atras(&h.cast().unwrap()));
            assert!(ha != 0 && hb != 0 && hh != 0 && ha != hb && ha != a.as_raw() as usize);

            let lugar = hosp.as_raw().cast::<*const ID3D12Device1_Vtbl>();
            let certa = *lugar;
            let mut espia = certa.read();
            espia.CreatePipelineLibrary = bib;
            espia.SetEventOnMultipleFenceCompletion = cercas;
            espia.SetResidencyPriority = prioridade;
            *lugar = &espia;

            let codigo = |r: Result<()>| r.map_or_else(|e| e.code(), |()| HRESULT(0));
            let mut vistos = Vec::new();
            for resposta in [HRESULT(0), E_FAIL] {
                *RESPOSTA.lock().unwrap() = resposta;
                let c = [Some(b.clone()), Some(a.clone())];
                vistos.push((codigo(disp.SetEventOnMultipleFenceCompletion(c.as_ptr(), [5, 9].as_ptr(), 2, D3D12_MULTIPLE_FENCE_WAIT_FLAG_ANY, HANDLE(0x1234 as _))), resposta));
                let o = [Some(h.cast().unwrap()), Some(a.cast().unwrap())];
                let p = [D3D12_RESIDENCY_PRIORITY_MAXIMUM, D3D12_RESIDENCY_PRIORITY_MINIMUM];
                vistos.push((codigo(disp.SetResidencyPriority(2, o.as_ptr(), p.as_ptr())), resposta));
            }
            let dados = [1u8, 2, 3];
            for resposta in [DXGI_ERROR_UNSUPPORTED, D3D12_ERROR_DRIVER_VERSION_MISMATCH, D3D12_ERROR_ADAPTER_NOT_FOUND] {
                *RESPOSTA.lock().unwrap() = resposta;
                let mut s = std::ptr::null_mut();
                let r = (disp.vtable().CreatePipelineLibrary)(disp.as_raw(), dados.as_ptr().cast(), 3, &ID3D12PipelineLibrary::IID, &mut s);
                vistos.push((r, resposta));
                assert!(s.is_null(), "o lixo do driver passou para o programa");
            }
            *lugar = certa;

            for (veio, quer) in vistos {
                assert_eq!(veio, quer);
            }
            let duas = (vec![hb, ha], vec![5, 9], [1, 0x1234]);
            let par = (vec![hh, ha], vec![0xc800_0000, 0x2800_0000], [0, 0]);
            let b = (vec![dados.as_ptr() as usize], vec![], [3, 0]);
            assert_eq!(*CHEGOU.lock().unwrap(), [duas.clone(), par.clone(), duas, par, b.clone(), b.clone(), b]);
        }
    }

    #[test]
    fn sem_device1_no_sistema_nao_ha_dispositivo() {
        unsafe extern "system" fn consulta(_: *mut c_void, _: *const GUID, s: *mut *mut c_void) -> HRESULT {
            unsafe { *s = std::ptr::null_mut() };
            E_NOINTERFACE
        }
        unsafe extern "system" fn conta(_: *mut c_void) -> u32 {
            1
        }
        let tabela = windows::core::IUnknown_Vtbl { QueryInterface: consulta, AddRef: conta, Release: conta };
        let velho: *const windows::core::IUnknown_Vtbl = &tabela;
        // SAFETY: só `IUnknown` existe neste objeto, e `envolver` tem de parar nele.
        let r = unsafe { envolver(ID3D12Device::from_raw((&raw const velho).cast_mut().cast()), Box::new(NaPlaca)) };
        assert_eq!(r.unwrap_err().code(), E_NOINTERFACE);
    }
}
