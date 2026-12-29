//! `ID3D12Device2` a `ID3D12Device10`. Quem oferece uma interface oferece todas
//! as que ela herda: o que não sabemos embrulhar recusa com `E_NOTIMPL`.

use std::ffi::c_void;

use fruki_contrato::FrukiClass;
use windows::Win32::Foundation::{E_INVALIDARG, E_NOINTERFACE, E_NOTIMPL, E_OUTOFMEMORY, HANDLE};
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT, DXGI_SAMPLE_DESC};
use windows::core::{BOOL, GUID, HRESULT, Ref, Result};

use crate::comum::{criar, emprestar, entregar, recusar};
use crate::dispositivo::{Dispositivo_Impl, hospedeiros};
use crate::fila;
use crate::lista::Lista;
use crate::recurso::{Assinatura, Bloco, Cerca, Pipeline, Recurso, bloco, embrulhar, proprio};

impl Dispositivo_Impl {
    /// Só falta se o sistema não o tem, e aí ninguém recebeu estas interfaces.
    fn dez(&self) -> Result<&ID3D12Device10> {
        self.hosp10.as_ref().ok_or(E_NOINTERFACE.into())
    }
    fn com_memoria(
        &self, p: *const D3D12_HEAP_PROPERTIES, f: D3D12_HEAP_FLAGS, d: *const D3D12_RESOURCE_DESC, riid: *const GUID, s: *mut *mut c_void,
        cria: impl Fn(&D3D12_HEAP_PROPERTIES, *const GUID, *mut *mut c_void) -> HRESULT,
    ) -> Result<()> {
        if p.is_null() || d.is_null() {
            return Err(E_INVALIDARG.into());
        }
        // SAFETY: descrições do programa, conforme o contrato.
        let (p, d) = unsafe { (&*p, &*d) };
        let r = proprio(&self.nucleo, self.eu(), p, f, d, (FrukiClass::Visible, false), cria)?;
        entregar(r.ok_or(E_OUTOFMEMORY)?, riid, s)
    }
}

/// Uma sessão protegida só podia vir de nós, e nós não as criamos.
fn sem_sessao(s: Ref<ID3D12ProtectedResourceSession>) -> Result<()> {
    if s.is_null() { Ok(()) } else { Err(E_NOTIMPL.into()) }
}

/// A descrição nova é a antiga com a região do sampler feedback no fim, que não
/// oferecemos.
fn antiga(d: *const D3D12_RESOURCE_DESC1) -> Result<*const D3D12_RESOURCE_DESC> {
    const {
        assert!(std::mem::offset_of!(D3D12_RESOURCE_DESC1, Flags) == std::mem::offset_of!(D3D12_RESOURCE_DESC, Flags));
        assert!(size_of::<D3D12_RESOURCE_DESC1>() >= size_of::<D3D12_RESOURCE_DESC>());
    }
    if d.is_null() {
        return Err(E_INVALIDARG.into());
    }
    // SAFETY: descrição do programa.
    let r = unsafe { (*d).SamplerFeedbackMipRegion };
    if (r.Width, r.Height, r.Depth) != (0, 0, 0) {
        return Err(E_NOTIMPL.into());
    }
    Ok(d.cast())
}

/// Tamanho e alinhamento do que vem depois do tipo, em cada pedaço da descrição
/// de um pipeline em fluxo.
fn pedaco(t: D3D12_PIPELINE_STATE_SUBOBJECT_TYPE) -> Option<(usize, usize)> {
    macro_rules! de {
        ($t:ty) => {
            (size_of::<$t>(), align_of::<$t>())
        };
    }
    Some(match t {
        D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_ROOT_SIGNATURE => de!(*mut c_void),
        D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_VS
        | D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_PS
        | D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_DS
        | D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_HS
        | D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_GS
        | D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_CS
        | D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_AS
        | D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_MS => de!(D3D12_SHADER_BYTECODE),
        D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_STREAM_OUTPUT => de!(D3D12_STREAM_OUTPUT_DESC),
        D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_BLEND => de!(D3D12_BLEND_DESC),
        D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_SAMPLE_MASK | D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_NODE_MASK => de!(u32),
        D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_RASTERIZER => de!(D3D12_RASTERIZER_DESC),
        D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_RASTERIZER1 => de!(D3D12_RASTERIZER_DESC1),
        D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_RASTERIZER2 => de!(D3D12_RASTERIZER_DESC2),
        D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_DEPTH_STENCIL => de!(D3D12_DEPTH_STENCIL_DESC),
        D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_DEPTH_STENCIL1 => de!(D3D12_DEPTH_STENCIL_DESC1),
        D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_DEPTH_STENCIL2 => de!(D3D12_DEPTH_STENCIL_DESC2),
        D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_INPUT_LAYOUT => de!(D3D12_INPUT_LAYOUT_DESC),
        D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_IB_STRIP_CUT_VALUE => de!(D3D12_INDEX_BUFFER_STRIP_CUT_VALUE),
        D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_PRIMITIVE_TOPOLOGY => de!(D3D12_PRIMITIVE_TOPOLOGY_TYPE),
        D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_RENDER_TARGET_FORMATS => de!(D3D12_RT_FORMAT_ARRAY),
        D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_DEPTH_STENCIL_FORMAT => de!(DXGI_FORMAT),
        D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_SAMPLE_DESC => de!(DXGI_SAMPLE_DESC),
        D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_CACHED_PSO => de!(D3D12_CACHED_PIPELINE_STATE),
        D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_FLAGS => de!(D3D12_PIPELINE_STATE_FLAGS),
        D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_VIEW_INSTANCING => de!(D3D12_VIEW_INSTANCING_DESC),
        _ => return None,
    })
}

/// Cópia da descrição em fluxo com a assinatura trocada pela do sistema. Um
/// pedaço que não conhecemos é recusado: sem o tamanho dele não dá para achar
/// os outros, e uma assinatura nossa chegaria ao driver.
fn fluxo(d: *const D3D12_PIPELINE_STATE_STREAM_DESC) -> Result<Vec<usize>> {
    const PASSO: usize = align_of::<usize>();
    let ruim = || E_INVALIDARG.into();
    // SAFETY: descrição do programa.
    let D3D12_PIPELINE_STATE_STREAM_DESC { SizeInBytes: n, pPipelineStateSubobjectStream: p } = *unsafe { d.as_ref() }.ok_or_else(ruim)?;
    if n == 0 || p.is_null() || !n.is_multiple_of(PASSO) {
        return Err(ruim());
    }
    let mut v = vec![0usize; n / PASSO];
    // SAFETY: `n` bytes do programa num lugar nosso do mesmo tamanho.
    unsafe { std::ptr::copy_nonoverlapping(p.cast::<u8>(), v.as_mut_ptr().cast(), n) };
    let base = v.as_mut_ptr().cast::<u8>();
    let mut em = 0;
    while em < n {
        // SAFETY: `em` é múltiplo de `PASSO` e menor que `n`.
        let t = D3D12_PIPELINE_STATE_SUBOBJECT_TYPE(unsafe { base.add(em).cast::<i32>().read() });
        let (tam, alinha) = pedaco(t).ok_or(E_NOTIMPL)?;
        let dado = em + size_of::<i32>().next_multiple_of(alinha);
        let fim = (dado + tam).next_multiple_of(PASSO);
        if fim > n {
            return Err(ruim());
        }
        if t == D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_ROOT_SIGNATURE {
            // SAFETY: um ponteiro alinhado dentro da nossa cópia, só emprestado.
            unsafe {
                let lugar = base.add(dado).cast::<*mut c_void>();
                *lugar = cru!(emprestar::<ID3D12RootSignature>(*lugar), Assinatura);
            }
        }
        em = fim;
    }
    Ok(v)
}

impl ID3D12Device2_Impl for Dispositivo_Impl {
    fn CreatePipelineState(&self, d: *const D3D12_PIPELINE_STATE_STREAM_DESC, riid: *const GUID, s: *mut *mut c_void) -> Result<()> {
        let mut v = fluxo(d)?;
        let d = D3D12_PIPELINE_STATE_STREAM_DESC { SizeInBytes: size_of_val(&v[..]), pPipelineStateSubobjectStream: v.as_mut_ptr().cast() };
        let h: &ID3D12Device2 = self.dez()?;
        let h = criar(|g, s| no_hosp!(*h, CreatePipelineState, &d, g, s))?;
        entregar(Pipeline::novo(self.eu(), h), riid, s)
    }
}

impl ID3D12Device3_Impl for Dispositivo_Impl {
    fn OpenExistingHeapFromAddress(&self, _: *const c_void, _: *const GUID, s: *mut *mut c_void) -> Result<()> {
        recusar(s)
    }
    fn OpenExistingHeapFromFileMapping(&self, _: HANDLE, _: *const GUID, s: *mut *mut c_void) -> Result<()> {
        recusar(s)
    }
    fn EnqueueMakeResident(
        &self, f: D3D12_RESIDENCY_FLAGS, n: u32, o: *const Option<ID3D12Pageable>, c: Ref<ID3D12Fence>, v: u64,
    ) -> Result<()> {
        let h: &ID3D12Device3 = self.dez()?;
        no_hosp!(*h, EnqueueMakeResident, f, n, hospedeiros(n, o)?.as_ptr(), cru!(c, Cerca), v).ok()
    }
}

impl ID3D12Device4_Impl for Dispositivo_Impl {
    fn CreateCommandList1(
        &self, no: u32, t: D3D12_COMMAND_LIST_TYPE, f: D3D12_COMMAND_LIST_FLAGS, riid: *const GUID, s: *mut *mut c_void,
    ) -> Result<()> {
        let h: &ID3D12Device4 = self.dez()?;
        let h = criar(|g, s| no_hosp!(*h, CreateCommandList1, no, t, f, g, s))?;
        entregar(Lista::nova(self.eu(), h)?, riid, s)
    }
    fn CreateProtectedResourceSession(&self, _: *const D3D12_PROTECTED_RESOURCE_SESSION_DESC, _: *const GUID, s: *mut *mut c_void) -> Result<()> {
        recusar(s)
    }
    fn CreateCommittedResource1(
        &self, p: *const D3D12_HEAP_PROPERTIES, f: D3D12_HEAP_FLAGS, d: *const D3D12_RESOURCE_DESC, e: D3D12_RESOURCE_STATES,
        c: *const D3D12_CLEAR_VALUE, sessao: Ref<ID3D12ProtectedResourceSession>, riid: *const GUID, s: *mut *mut c_void,
    ) -> Result<()> {
        sem_sessao(sessao)?;
        let h: &ID3D12Device4 = self.dez()?;
        self.com_memoria(p, f, d, riid, s, |p, g, s| no_hosp!(*h, CreateCommittedResource1, p, f, d, e, c, std::ptr::null_mut(), g, s))
    }
    fn CreateHeap1(&self, d: *const D3D12_HEAP_DESC, sessao: Ref<ID3D12ProtectedResourceSession>, riid: *const GUID, s: *mut *mut c_void) -> Result<()> {
        sem_sessao(sessao)?;
        let h: &ID3D12Device4 = self.dez()?;
        let h = criar(|g, s| no_hosp!(*h, CreateHeap1, d, std::ptr::null_mut(), g, s))?;
        entregar(bloco(&self.nucleo, self.eu(), h), riid, s)
    }
    fn CreateReservedResource1(
        &self, d: *const D3D12_RESOURCE_DESC, e: D3D12_RESOURCE_STATES, c: *const D3D12_CLEAR_VALUE, sessao: Ref<ID3D12ProtectedResourceSession>,
        riid: *const GUID, s: *mut *mut c_void,
    ) -> Result<()> {
        sem_sessao(sessao)?;
        let h: &ID3D12Device4 = self.dez()?;
        let h = criar(|g, s| no_hosp!(*h, CreateReservedResource1, d, e, c, std::ptr::null_mut(), g, s))?;
        entregar(embrulhar(self.eu(), h, None, false), riid, s)
    }
    fn GetResourceAllocationInfo1(
        &self, m: u32, n: u32, d: *const D3D12_RESOURCE_DESC, cada: *mut D3D12_RESOURCE_ALLOCATION_INFO1,
    ) -> D3D12_RESOURCE_ALLOCATION_INFO {
        let mut i = D3D12_RESOURCE_ALLOCATION_INFO::default();
        if let Ok(h) = self.dez() {
            let h: &ID3D12Device4 = h;
            no_hosp!(*h, GetResourceAllocationInfo1, &mut i, m, n, d, cada);
        }
        i
    }
}

impl ID3D12Device5_Impl for Dispositivo_Impl {
    fn CreateLifetimeTracker(&self, _: Ref<ID3D12LifetimeOwner>, _: *const GUID, s: *mut *mut c_void) -> Result<()> {
        recusar(s)
    }
    fn RemoveDevice(&self) {
        if let Ok(h) = self.dez() {
            let h: &ID3D12Device5 = h;
            no_hosp!(*h, RemoveDevice);
        }
    }
    // O driver pode ter alguns; nós não temos nenhum, e a conta diz isso.
    fn EnumerateMetaCommands(&self, n: *mut u32, _: *mut D3D12_META_COMMAND_DESC) -> Result<()> {
        // SAFETY: lugar de um número, do programa.
        *unsafe { n.as_mut() }.ok_or(E_INVALIDARG)? = 0;
        Ok(())
    }
    fn EnumerateMetaCommandParameters(
        &self, _: *const GUID, _: D3D12_META_COMMAND_PARAMETER_STAGE, _: *mut u32, _: *mut u32, _: *mut D3D12_META_COMMAND_PARAMETER_DESC,
    ) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn CreateMetaCommand(&self, _: *const GUID, _: u32, _: *const c_void, _: usize, _: *const GUID, s: *mut *mut c_void) -> Result<()> {
        recusar(s)
    }
    fn CreateStateObject(&self, _: *const D3D12_STATE_OBJECT_DESC, _: *const GUID, s: *mut *mut c_void) -> Result<()> {
        recusar(s)
    }
    fn GetRaytracingAccelerationStructurePrebuildInfo(
        &self, _: *const D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_INPUTS, i: *mut D3D12_RAYTRACING_ACCELERATION_STRUCTURE_PREBUILD_INFO,
    ) {
        // Tamanho zero é a resposta documentada para o que não dá para construir.
        // SAFETY: lugar do programa.
        if let Some(i) = unsafe { i.as_mut() } {
            *i = Default::default();
        }
    }
    fn CheckDriverMatchingIdentifier(
        &self, _: D3D12_SERIALIZED_DATA_TYPE, _: *const D3D12_SERIALIZED_DATA_DRIVER_MATCHING_IDENTIFIER,
    ) -> D3D12_DRIVER_MATCHING_IDENTIFIER_STATUS {
        D3D12_DRIVER_MATCHING_IDENTIFIER_UNSUPPORTED_TYPE
    }
}

impl ID3D12Device6_Impl for Dispositivo_Impl {
    fn SetBackgroundProcessingMode(
        &self, m: D3D12_BACKGROUND_PROCESSING_MODE, a: D3D12_MEASUREMENTS_ACTION, evento: HANDLE, mais: *mut BOOL,
    ) -> Result<()> {
        let h: &ID3D12Device6 = self.dez()?;
        no_hosp!(*h, SetBackgroundProcessingMode, m, a, evento, mais).ok()
    }
}

impl ID3D12Device7_Impl for Dispositivo_Impl {
    fn AddToStateObject(&self, _: *const D3D12_STATE_OBJECT_DESC, _: Ref<ID3D12StateObject>, _: *const GUID, s: *mut *mut c_void) -> Result<()> {
        recusar(s)
    }
    fn CreateProtectedResourceSession1(&self, _: *const D3D12_PROTECTED_RESOURCE_SESSION_DESC1, _: *const GUID, s: *mut *mut c_void) -> Result<()> {
        recusar(s)
    }
}

impl ID3D12Device8_Impl for Dispositivo_Impl {
    fn GetResourceAllocationInfo2(
        &self, m: u32, n: u32, d: *const D3D12_RESOURCE_DESC1, cada: *mut D3D12_RESOURCE_ALLOCATION_INFO1,
    ) -> D3D12_RESOURCE_ALLOCATION_INFO {
        let mut i = D3D12_RESOURCE_ALLOCATION_INFO::default();
        if let Ok(h) = self.dez() {
            let h: &ID3D12Device8 = h;
            no_hosp!(*h, GetResourceAllocationInfo2, &mut i, m, n, d, cada);
        }
        i
    }
    fn CreateCommittedResource2(
        &self, p: *const D3D12_HEAP_PROPERTIES, f: D3D12_HEAP_FLAGS, d: *const D3D12_RESOURCE_DESC1, e: D3D12_RESOURCE_STATES,
        c: *const D3D12_CLEAR_VALUE, sessao: Ref<ID3D12ProtectedResourceSession>, riid: *const GUID, s: *mut *mut c_void,
    ) -> Result<()> {
        sem_sessao(sessao)?;
        let h: &ID3D12Device8 = self.dez()?;
        self.com_memoria(p, f, antiga(d)?, riid, s, |p, g, s| no_hosp!(*h, CreateCommittedResource2, p, f, d, e, c, std::ptr::null_mut(), g, s))
    }
    fn CreatePlacedResource1(
        &self, b: Ref<ID3D12Heap>, em: u64, d: *const D3D12_RESOURCE_DESC1, e: D3D12_RESOURCE_STATES, c: *const D3D12_CLEAR_VALUE,
        riid: *const GUID, s: *mut *mut c_void,
    ) -> Result<()> {
        antiga(d)?;
        let h: &ID3D12Device8 = self.dez()?;
        let h = criar(|g, s| no_hosp!(*h, CreatePlacedResource1, cru!(b, Bloco), em, d, e, c, g, s))?;
        entregar(embrulhar(self.eu(), h, None, false), riid, s)
    }
    fn CreateSamplerFeedbackUnorderedAccessView(&self, a: Ref<ID3D12Resource>, r: Ref<ID3D12Resource>, em: &D3D12_CPU_DESCRIPTOR_HANDLE) {
        if let Ok(h) = self.dez() {
            let h: &ID3D12Device8 = h;
            no_hosp!(*h, CreateSamplerFeedbackUnorderedAccessView, cru!(a, Recurso), cru!(r, Recurso), *em);
        }
    }
    fn GetCopyableFootprints1(
        &self, d: *const D3D12_RESOURCE_DESC1, p: u32, n: u32, em: u64, l: *mut D3D12_PLACED_SUBRESOURCE_FOOTPRINT, nl: *mut u32, tl: *mut u64,
        t: *mut u64,
    ) {
        if let Ok(h) = self.dez() {
            let h: &ID3D12Device8 = h;
            no_hosp!(*h, GetCopyableFootprints1, d, p, n, em, l, nl, tl, t);
        }
    }
}

impl ID3D12Device9_Impl for Dispositivo_Impl {
    fn CreateShaderCacheSession(&self, _: *const D3D12_SHADER_CACHE_SESSION_DESC, _: *const GUID, s: *mut *mut c_void) -> Result<()> {
        recusar(s)
    }
    fn ShaderCacheControl(&self, q: D3D12_SHADER_CACHE_KIND_FLAGS, c: D3D12_SHADER_CACHE_CONTROL_FLAGS) -> Result<()> {
        let h: &ID3D12Device9 = self.dez()?;
        no_hosp!(*h, ShaderCacheControl, q, c).ok()
    }
    fn CreateCommandQueue1(&self, d: *const D3D12_COMMAND_QUEUE_DESC, dono: *const GUID, riid: *const GUID, s: *mut *mut c_void) -> Result<()> {
        let h: &ID3D12Device9 = self.dez()?;
        let h = criar(|g, s| no_hosp!(*h, CreateCommandQueue1, d, dono, g, s))?;
        entregar(fila::nova(&self.nucleo, self.eu(), h)?, riid, s)
    }
}

impl ID3D12Device10_Impl for Dispositivo_Impl {
    fn CreateCommittedResource3(
        &self, p: *const D3D12_HEAP_PROPERTIES, f: D3D12_HEAP_FLAGS, d: *const D3D12_RESOURCE_DESC1, l: D3D12_BARRIER_LAYOUT,
        c: *const D3D12_CLEAR_VALUE, sessao: Ref<ID3D12ProtectedResourceSession>, nf: u32, formatos: *const DXGI_FORMAT, riid: *const GUID,
        s: *mut *mut c_void,
    ) -> Result<()> {
        sem_sessao(sessao)?;
        let h = self.dez()?;
        self.com_memoria(p, f, antiga(d)?, riid, s, |p, g, s| {
            no_hosp!(*h, CreateCommittedResource3, p, f, d, l, c, std::ptr::null_mut(), nf, formatos, g, s)
        })
    }
    fn CreatePlacedResource2(
        &self, b: Ref<ID3D12Heap>, em: u64, d: *const D3D12_RESOURCE_DESC1, l: D3D12_BARRIER_LAYOUT, c: *const D3D12_CLEAR_VALUE, nf: u32,
        formatos: *const DXGI_FORMAT, riid: *const GUID, s: *mut *mut c_void,
    ) -> Result<()> {
        antiga(d)?;
        let h = self.dez()?;
        let h = criar(|g, s| no_hosp!(*h, CreatePlacedResource2, cru!(b, Bloco), em, d, l, c, nf, formatos, g, s))?;
        entregar(embrulhar(self.eu(), h, None, false), riid, s)
    }
    fn CreateReservedResource2(
        &self, d: *const D3D12_RESOURCE_DESC, l: D3D12_BARRIER_LAYOUT, c: *const D3D12_CLEAR_VALUE, sessao: Ref<ID3D12ProtectedResourceSession>,
        nf: u32, formatos: *const DXGI_FORMAT, riid: *const GUID, s: *mut *mut c_void,
    ) -> Result<()> {
        sem_sessao(sessao)?;
        let h = self.dez()?;
        let h = criar(|g, s| no_hosp!(*h, CreateReservedResource2, d, l, c, std::ptr::null_mut(), nf, formatos, g, s))?;
        entregar(embrulhar(self.eu(), h, None, false), riid, s)
    }
}

/// Rodam no Windows, com um D3D12 qualquer que tenha o `ID3D12Device10`.
#[cfg(test)]
pub(crate) mod provas {
    use std::sync::{Mutex, PoisonError};

    use fruki_contrato::{Conta, NaPlaca, Onde, Pedido, Politica};
    use windows::Win32::Foundation::LUID;
    use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_11_0;
    use windows::Win32::Graphics::Dxgi::IDXGIFactory7;
    use windows::core::{IUnknown, IUnknown_Vtbl, Interface};

    use super::*;
    use crate::comum::{hospedeiro_de, vivos};
    use crate::dispositivo::envolver;
    use crate::recurso::lugar_real;

    fn do_sistema() -> ID3D12Device10 {
        let mut d = None;
        // SAFETY: dispositivo novo.
        unsafe { D3D12CreateDevice(None, D3D_FEATURE_LEVEL_11_0, &mut d) }.unwrap();
        d.unwrap()
    }
    fn nosso(hosp: &ID3D12Device10) -> ID3D12Device10 {
        envolver(ID3D12Device::clone(hosp), Box::new(NaPlaca)).unwrap().cast().unwrap()
    }

    /// Roda `f` com a tabela de `o` trocada pela cópia que `muda` alterou.
    pub fn com_tabela<V>(o: *mut c_void, muda: impl FnOnce(&mut V), f: impl FnOnce()) {
        // SAFETY: a primeira palavra de `o` é uma tabela que começa por `V`, e
        // volta a ser a dele antes do fim. `f` só chama o que está em `V`.
        unsafe {
            let lugar = o.cast::<*const V>();
            let certa = *lugar;
            let mut outra = std::ptr::read(certa);
            muda(&mut outra);
            *lugar = &outra;
            f();
            *lugar = certa;
        }
    }

    type Consulta = unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT;
    pub static CERTAS: Mutex<Vec<(usize, Consulta)>> = Mutex::new(Vec::new());
    /// Um sistema de antes do `ID3D12Device10`, da `ID3D12GraphicsCommandList8` e
    /// da `IDXGIFactory7`.
    unsafe extern "system" fn velho(eu: *mut c_void, riid: *const GUID, s: *mut *mut c_void) -> HRESULT {
        unsafe {
            if [ID3D12Device10::IID, ID3D12GraphicsCommandList8::IID, IDXGIFactory7::IID].contains(&*riid) {
                *s = std::ptr::null_mut();
                return E_NOINTERFACE;
            }
            let certa = CERTAS.lock().unwrap().iter().find(|(o, _)| *o == eu as usize).unwrap().1;
            certa(eu, riid, s)
        }
    }
    pub fn envelhecer<V>(o: *mut c_void) -> impl FnOnce(&mut V) {
        move |t| {
            // SAFETY: toda tabela começa pela de `IUnknown`.
            let t = unsafe { &mut *(&raw mut *t).cast::<IUnknown_Vtbl>() };
            CERTAS.lock().unwrap().push((o as usize, t.QueryInterface));
            t.QueryInterface = velho;
        }
    }

    #[test]
    fn sistema_sem_device10_nao_o_ganha_de_nos() {
        let _um = crate::UM_POR_VEZ.lock().unwrap_or_else(PoisonError::into_inner);
        let antes = vivos();
        let hosp = do_sistema();
        macro_rules! recusa {
            ($o:expr, $($i:ident)+) => { $(assert_eq!($o.cast::<$i>().unwrap_err().code(), E_NOINTERFACE, stringify!($i));)+ };
        }
        com_tabela(hosp.as_raw(), envelhecer::<ID3D12Device10_Vtbl>(hosp.as_raw()), || {
            let d = envolver(ID3D12Device::clone(&hosp), Box::new(NaPlaca)).unwrap();
            let eu: IUnknown = d.cast().unwrap();
            for o in [&eu, &d.cast::<ID3D12Device1>().unwrap().cast().unwrap()] {
                recusa!(o, ID3D12Device2 ID3D12Device3 ID3D12Device4 ID3D12Device5 ID3D12Device6 ID3D12Device7 ID3D12Device8 ID3D12Device9 ID3D12Device10);
                assert_eq!(o.cast::<ID3D12Device>().unwrap().as_raw(), d.as_raw());
                assert_eq!(o.cast::<IUnknown>().unwrap().as_raw(), eu.as_raw());
            }
            recusa!(d, ID3D12Device2 ID3D12Device10);
        });
        // Um dispositivo novo no mesmo sistema, agora inteiro, volta a ter.
        let d = nosso(&hosp);
        // SAFETY: objetos nossos.
        unsafe {
            let a: ID3D12CommandAllocator = hosp.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT).unwrap();
            let h: ID3D12GraphicsCommandList = hosp.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &a, None).unwrap();
            com_tabela(h.as_raw(), envelhecer::<ID3D12GraphicsCommandList8_Vtbl>(h.as_raw()), || {
                let l = Lista::nova(ID3D12Device::clone(&d), h.clone()).unwrap();
                for o in [l.cast::<IUnknown>().unwrap(), l.cast::<ID3D12GraphicsCommandList>().unwrap().cast().unwrap()] {
                    recusa!(o, ID3D12GraphicsCommandList1 ID3D12GraphicsCommandList2 ID3D12GraphicsCommandList3 ID3D12GraphicsCommandList4 ID3D12GraphicsCommandList5 ID3D12GraphicsCommandList6 ID3D12GraphicsCommandList7 ID3D12GraphicsCommandList8);
                }
                recusa!(l, ID3D12GraphicsCommandList8);
                l.Close().unwrap();
            });
            let l = Lista::nova(ID3D12Device::clone(&d), h).unwrap();
            assert_eq!(l.cast::<ID3D12GraphicsCommandList7>().unwrap().as_raw(), l.as_raw());
        }
        drop(d);
        CERTAS.lock().unwrap().clear();
        assert_eq!(vivos(), antes);
    }

    #[test]
    fn metodo_que_devolve_estrutura_devolve_o_lugar_dela() {
        let _um = crate::UM_POR_VEZ.lock().unwrap_or_else(PoisonError::into_inner);
        let d = nosso(&do_sistema());
        let x = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
            Width: 70000,
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
            ..Default::default()
        };
        let x1 = D3D12_RESOURCE_DESC1 {
            Dimension: x.Dimension,
            Width: x.Width,
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            SampleDesc: x.SampleDesc,
            Layout: x.Layout,
            ..Default::default()
        };
        // SAFETY: como o C++ chama: o lugar entra depois de `this` e volta em `rax`.
        unsafe {
            let (v8, eu) = (&d.vtable().base__.base__, d.as_raw());
            let v4 = &v8.base__.base__.base__.base__;
            let v0 = &v4.base__.base__.base__.base__;
            macro_rules! chama {
                ($m:expr, $r:ty $(, $a:expr => $t:ty)*) => {{
                    let mut r = <$r>::default();
                    let f: unsafe extern "system" fn(*mut c_void, *mut $r $(, $t)*) -> *mut $r = std::mem::transmute($m as *const c_void);
                    assert_eq!(f(eu, &mut r $(, $a)*), &raw mut r, stringify!($m));
                    r
                }};
            }
            let nulo = std::ptr::null_mut();
            type I = D3D12_RESOURCE_ALLOCATION_INFO;
            type I1 = *mut D3D12_RESOURCE_ALLOCATION_INFO1;
            let a = chama!(v0.GetResourceAllocationInfo, I, 0 => u32, 1 => u32, &x => *const D3D12_RESOURCE_DESC);
            let b = chama!(v4.GetResourceAllocationInfo1, I, 0 => u32, 1 => u32, &x => *const D3D12_RESOURCE_DESC, nulo => I1);
            let c = chama!(v8.GetResourceAllocationInfo2, I, 0 => u32, 1 => u32, &x1 => *const D3D12_RESOURCE_DESC1, nulo => I1);
            assert_eq!([a.SizeInBytes, b.SizeInBytes, c.SizeInBytes], [131072; 3]);
            chama!(v0.GetCustomHeapProperties, D3D12_HEAP_PROPERTIES, 0 => u32, D3D12_HEAP_TYPE_UPLOAD => D3D12_HEAP_TYPE);
            assert_eq!(chama!(v0.GetAdapterLuid, LUID), d.GetAdapterLuid());
        }
    }

    struct SoNoPc(std::sync::Arc<Mutex<Vec<(u64, Onde)>>>);
    impl Politica for SoNoPc {
        fn colocar(&self, _: &Pedido, _: &dyn Fn() -> Conta) -> Option<Onde> {
            Some(Onde::Pc)
        }
        fn criado(&self, p: &Pedido, onde: Onde) {
            self.0.lock().unwrap().push((p.bytes, onde));
        }
    }

    #[test]
    fn a_politica_tambem_decide_o_que_nasce_por_layout() {
        let _um = crate::UM_POR_VEZ.lock().unwrap_or_else(PoisonError::into_inner);
        let vistos = std::sync::Arc::default();
        let d: ID3D12Device10 = envolver(ID3D12Device::clone(&do_sistema()), Box::new(SoNoPc(std::sync::Arc::clone(&vistos)))).unwrap().cast().unwrap();
        let em = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
        let x = D3D12_RESOURCE_DESC1 {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
            Width: 65536,
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
            ..Default::default()
        };
        // SAFETY: descrições nossas.
        unsafe {
            let mut r: Option<ID3D12Resource> = None;
            d.CreateCommittedResource3(&em, D3D12_HEAP_FLAG_NONE, &x, D3D12_BARRIER_LAYOUT_UNDEFINED, None, None, None, &mut r).unwrap();
            let r = r.unwrap();
            assert_eq!(lugar_real(&r).unwrap().Type, D3D12_HEAP_TYPE_CUSTOM);
            let mut diz = D3D12_HEAP_PROPERTIES::default();
            r.GetHeapProperties(Some(&mut diz), None).unwrap();
            assert_eq!(diz.Type, D3D12_HEAP_TYPE_DEFAULT);
        }
        assert_eq!(*vistos.lock().unwrap(), [(65536, Onde::Pc)]);
    }

    static CHEGOU: Mutex<Vec<usize>> = Mutex::new(Vec::new());
    unsafe extern "system" fn atomica(
        _: *mut c_void, d: *mut c_void, pd: u64, o: *mut c_void, po: u64, n: u32, dep: *const *mut c_void, f: *const D3D12_SUBRESOURCE_RANGE_UINT64,
    ) {
        let mut c = CHEGOU.lock().unwrap();
        c.extend([d as usize, pd as usize, o as usize, po as usize, f as usize]);
        // SAFETY: `n` ponteiros, do teste abaixo.
        c.extend((0..n as usize).map(|i| unsafe { *dep.add(i) } as usize));
    }

    unsafe extern "system" fn residente(_: *mut c_void, f: D3D12_RESIDENCY_FLAGS, n: u32, o: *const *mut c_void, c: *mut c_void, v: u64) -> HRESULT {
        // SAFETY: um objeto, do teste abaixo.
        CHEGOU.lock().unwrap().extend([f.0 as usize, n as usize, unsafe { *o } as usize, c as usize, v as usize]);
        HRESULT(0)
    }
    unsafe extern "system" fn regiao(
        _: *mut c_void, d: *mut c_void, sd: u32, x: u32, y: u32, o: *mut c_void, so: u32, r: *const windows::Win32::Foundation::RECT, _: DXGI_FORMAT,
        _: D3D12_RESOLVE_MODE,
    ) {
        CHEGOU.lock().unwrap().extend([d as usize, sd as usize, x as usize, y as usize, o as usize, so as usize, r as usize]);
    }
    unsafe extern "system" fn taxa(_: *mut c_void, r: *mut c_void) {
        CHEGOU.lock().unwrap().push(r as usize);
    }
    /// O número do grupo, e de cada barreira dele o recurso e o tamanho.
    unsafe extern "system" fn barreiras(_: *mut c_void, n: u32, g: *const D3D12_BARRIER_GROUP) {
        let mut c = CHEGOU.lock().unwrap();
        for i in 0..n as usize {
            c.push(i);
            // SAFETY: `n` grupos, e em cada um o que `Type` diz.
            unsafe {
                let g = &*g.add(i);
                for k in 0..g.NumBarriers as usize {
                    match g.Type {
                        D3D12_BARRIER_TYPE_TEXTURE => c.push(std::mem::transmute_copy(&(*g.Anonymous.pTextureBarriers.add(k)).pResource)),
                        D3D12_BARRIER_TYPE_BUFFER => {
                            let b = &*g.Anonymous.pBufferBarriers.add(k);
                            c.extend([std::mem::transmute_copy(&b.pResource), b.Size as usize]);
                        }
                        _ => c.push(g.Anonymous.pGlobalBarriers as usize),
                    }
                }
            }
        }
    }

    #[test]
    fn comandos_chegam_com_os_recursos_do_sistema() {
        let _um = crate::UM_POR_VEZ.lock().unwrap_or_else(PoisonError::into_inner);
        let hosp = do_sistema();
        let d = nosso(&hosp);
        let em = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
        // SAFETY: objetos nossos; a tabela trocada é a da lista do sistema.
        unsafe {
            let novo = || {
                let x = D3D12_RESOURCE_DESC {
                    Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
                    Width: 256,
                    Height: 1,
                    DepthOrArraySize: 1,
                    MipLevels: 1,
                    SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                    Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
                    ..Default::default()
                };
                let mut r: Option<ID3D12Resource> = None;
                d.CreateCommittedResource1(&em, D3D12_HEAP_FLAG_NONE, &x, D3D12_RESOURCE_STATE_COMMON, None, None, &mut r).unwrap();
                r.unwrap()
            };
            let (a, b, c) = (novo(), novo(), novo());
            let aloc: ID3D12CommandAllocator = d.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT).unwrap();
            let l: ID3D12GraphicsCommandList8 = d.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &aloc, None).unwrap();
            let atras = |o: &IUnknown| hospedeiro_de(o);
            let h = |r: &ID3D12Resource| atras(&r.cast().unwrap()) as usize;
            let faixas = [D3D12_SUBRESOURCE_RANGE_UINT64::default(); 2];
            com_tabela(atras(&l.cast().unwrap()), |t: &mut ID3D12GraphicsCommandList1_Vtbl| t.AtomicCopyBufferUINT = atomica, || {
                l.AtomicCopyBufferUINT(&a, 4, &b, 8, 2, [Some(c.clone()), Some(a.clone())].as_ptr(), faixas.as_ptr());
            });
            assert_eq!(*CHEGOU.lock().unwrap(), [h(&a), 4, h(&b), 8, faixas.as_ptr() as usize, h(&c), h(&a)]);
            CHEGOU.lock().unwrap().clear();
            // O D3D12 por software daqui não olha o recurso de uma barreira de
            // buffer: só vendo o que chega se sabe que foi o certo.
            let de = |r: &ID3D12Resource, n| D3D12_BUFFER_BARRIER { pResource: emprestar(r.as_raw()), Size: n, ..Default::default() };
            let (um, dois) = ([de(&a, 1)], [de(&b, 2), de(&c, 3)]);
            let (textura, geral) = ([D3D12_TEXTURE_BARRIER { pResource: emprestar(c.as_raw()), ..Default::default() }], [D3D12_GLOBAL_BARRIER::default()]);
            let grupo = |t, n, u| D3D12_BARRIER_GROUP { Type: t, NumBarriers: n, Anonymous: u };
            let grupos = [
                grupo(D3D12_BARRIER_TYPE_BUFFER, 1, D3D12_BARRIER_GROUP_0 { pBufferBarriers: um.as_ptr() }),
                grupo(D3D12_BARRIER_TYPE_GLOBAL, 1, D3D12_BARRIER_GROUP_0 { pGlobalBarriers: geral.as_ptr() }),
                grupo(D3D12_BARRIER_TYPE_TEXTURE, 1, D3D12_BARRIER_GROUP_0 { pTextureBarriers: textura.as_ptr() }),
                grupo(D3D12_BARRIER_TYPE_BUFFER, 2, D3D12_BARRIER_GROUP_0 { pBufferBarriers: dois.as_ptr() }),
            ];
            com_tabela(atras(&l.cast().unwrap()), |t: &mut ID3D12GraphicsCommandList7_Vtbl| t.Barrier = barreiras, || l.Barrier(&grupos));
            assert_eq!(*CHEGOU.lock().unwrap(), [0, h(&a), 1, 1, geral.as_ptr() as usize, 2, h(&c), 3, h(&b), 2, h(&c), 3]);
            CHEGOU.lock().unwrap().clear();
            let dl = atras(&l.cast().unwrap());
            com_tabela(dl, |t: &mut ID3D12GraphicsCommandList1_Vtbl| t.ResolveSubresourceRegion = regiao, || {
                l.ResolveSubresourceRegion(&a, 1, 2, 3, &b, 4, None, DXGI_FORMAT::default(), D3D12_RESOLVE_MODE_AVERAGE);
            });
            com_tabela(dl, |t: &mut ID3D12GraphicsCommandList5_Vtbl| t.RSSetShadingRateImage = taxa, || l.RSSetShadingRateImage(&c));
            let cerca: ID3D12Fence = d.CreateFence(0, D3D12_FENCE_FLAG_NONE).unwrap();
            com_tabela(hosp.as_raw(), |t: &mut ID3D12Device3_Vtbl| t.EnqueueMakeResident = residente, || {
                d.EnqueueMakeResident(D3D12_RESIDENCY_FLAG_DENY_OVERBUDGET, &[Some(a.cast().unwrap())], &cerca, 9).unwrap();
            });
            let hc = atras(&cerca.cast().unwrap()) as usize;
            assert_eq!(*CHEGOU.lock().unwrap(), [h(&a), 1, 2, 3, h(&b), 4, 0, h(&c), 1, 1, h(&a), hc, 9]);
            l.Close().unwrap();
            // Um recurso nulo na lista não chega ao driver, e o `Close` diz.
            l.Reset(&aloc, None).unwrap();
            l.AtomicCopyBufferUINT(&a, 4, &b, 8, 1, &None, faixas.as_ptr());
            assert_eq!(l.Close().unwrap_err().code(), E_NOTIMPL);
        }
    }
}
