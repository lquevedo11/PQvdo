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
        let h = self.hosp_nivel.ID3D12Device2().ok_or(E_NOINTERFACE)?;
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
        let h = self.hosp_nivel.ID3D12Device3().ok_or(E_NOINTERFACE)?;
        no_hosp!(*h, EnqueueMakeResident, f, n, hospedeiros(n, o)?.as_ptr(), cru!(c, Cerca), v).ok()
    }
}

impl ID3D12Device4_Impl for Dispositivo_Impl {
    fn CreateCommandList1(
        &self, no: u32, t: D3D12_COMMAND_LIST_TYPE, f: D3D12_COMMAND_LIST_FLAGS, riid: *const GUID, s: *mut *mut c_void,
    ) -> Result<()> {
        let h = self.hosp_nivel.ID3D12Device4().ok_or(E_NOINTERFACE)?;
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
        let h = self.hosp_nivel.ID3D12Device4().ok_or(E_NOINTERFACE)?;
        self.com_memoria(p, f, d, riid, s, |p, g, s| no_hosp!(*h, CreateCommittedResource1, p, f, d, e, c, std::ptr::null_mut(), g, s))
    }
    fn CreateHeap1(&self, d: *const D3D12_HEAP_DESC, sessao: Ref<ID3D12ProtectedResourceSession>, riid: *const GUID, s: *mut *mut c_void) -> Result<()> {
        sem_sessao(sessao)?;
        let h = self.hosp_nivel.ID3D12Device4().ok_or(E_NOINTERFACE)?;
        let h = criar(|g, s| no_hosp!(*h, CreateHeap1, d, std::ptr::null_mut(), g, s))?;
        entregar(bloco(&self.nucleo, self.eu(), h), riid, s)
    }
    fn CreateReservedResource1(
        &self, d: *const D3D12_RESOURCE_DESC, e: D3D12_RESOURCE_STATES, c: *const D3D12_CLEAR_VALUE, sessao: Ref<ID3D12ProtectedResourceSession>,
        riid: *const GUID, s: *mut *mut c_void,
    ) -> Result<()> {
        sem_sessao(sessao)?;
        let h = self.hosp_nivel.ID3D12Device4().ok_or(E_NOINTERFACE)?;
        let h = criar(|g, s| no_hosp!(*h, CreateReservedResource1, d, e, c, std::ptr::null_mut(), g, s))?;
        entregar(embrulhar(self.eu(), h, None, false), riid, s)
    }
    fn GetResourceAllocationInfo1(
        &self, m: u32, n: u32, d: *const D3D12_RESOURCE_DESC, cada: *mut D3D12_RESOURCE_ALLOCATION_INFO1,
    ) -> D3D12_RESOURCE_ALLOCATION_INFO {
        let mut i = D3D12_RESOURCE_ALLOCATION_INFO::default();
        if let Some(h) = self.hosp_nivel.ID3D12Device4() {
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
        if let Some(h) = self.hosp_nivel.ID3D12Device5() {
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
        let h = self.hosp_nivel.ID3D12Device6().ok_or(E_NOINTERFACE)?;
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
        if let Some(h) = self.hosp_nivel.ID3D12Device8() {
            no_hosp!(*h, GetResourceAllocationInfo2, &mut i, m, n, d, cada);
        }
        i
    }
    fn CreateCommittedResource2(
        &self, p: *const D3D12_HEAP_PROPERTIES, f: D3D12_HEAP_FLAGS, d: *const D3D12_RESOURCE_DESC1, e: D3D12_RESOURCE_STATES,
        c: *const D3D12_CLEAR_VALUE, sessao: Ref<ID3D12ProtectedResourceSession>, riid: *const GUID, s: *mut *mut c_void,
    ) -> Result<()> {
        sem_sessao(sessao)?;
        let h = self.hosp_nivel.ID3D12Device8().ok_or(E_NOINTERFACE)?;
        self.com_memoria(p, f, antiga(d)?, riid, s, |p, g, s| no_hosp!(*h, CreateCommittedResource2, p, f, d, e, c, std::ptr::null_mut(), g, s))
    }
    fn CreatePlacedResource1(
        &self, b: Ref<ID3D12Heap>, em: u64, d: *const D3D12_RESOURCE_DESC1, e: D3D12_RESOURCE_STATES, c: *const D3D12_CLEAR_VALUE,
        riid: *const GUID, s: *mut *mut c_void,
    ) -> Result<()> {
        antiga(d)?;
        let h = self.hosp_nivel.ID3D12Device8().ok_or(E_NOINTERFACE)?;
        let h = criar(|g, s| no_hosp!(*h, CreatePlacedResource1, cru!(b, Bloco), em, d, e, c, g, s))?;
        entregar(embrulhar(self.eu(), h, None, false), riid, s)
    }
    fn CreateSamplerFeedbackUnorderedAccessView(&self, a: Ref<ID3D12Resource>, r: Ref<ID3D12Resource>, em: &D3D12_CPU_DESCRIPTOR_HANDLE) {
        if let Some(h) = self.hosp_nivel.ID3D12Device8() {
            no_hosp!(*h, CreateSamplerFeedbackUnorderedAccessView, cru!(a, Recurso), cru!(r, Recurso), *em);
        }
    }
    fn GetCopyableFootprints1(
        &self, d: *const D3D12_RESOURCE_DESC1, p: u32, n: u32, em: u64, l: *mut D3D12_PLACED_SUBRESOURCE_FOOTPRINT, nl: *mut u32, tl: *mut u64,
        t: *mut u64,
    ) {
        if let Some(h) = self.hosp_nivel.ID3D12Device8() {
            no_hosp!(*h, GetCopyableFootprints1, d, p, n, em, l, nl, tl, t);
        }
    }
}

impl ID3D12Device9_Impl for Dispositivo_Impl {
    fn CreateShaderCacheSession(&self, _: *const D3D12_SHADER_CACHE_SESSION_DESC, _: *const GUID, s: *mut *mut c_void) -> Result<()> {
        recusar(s)
    }
    fn ShaderCacheControl(&self, q: D3D12_SHADER_CACHE_KIND_FLAGS, c: D3D12_SHADER_CACHE_CONTROL_FLAGS) -> Result<()> {
        let h = self.hosp_nivel.ID3D12Device9().ok_or(E_NOINTERFACE)?;
        no_hosp!(*h, ShaderCacheControl, q, c).ok()
    }
    fn CreateCommandQueue1(&self, d: *const D3D12_COMMAND_QUEUE_DESC, dono: *const GUID, riid: *const GUID, s: *mut *mut c_void) -> Result<()> {
        let h = self.hosp_nivel.ID3D12Device9().ok_or(E_NOINTERFACE)?;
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
        let h = self.hosp_nivel.ID3D12Device10().ok_or(E_NOINTERFACE)?;
        self.com_memoria(p, f, antiga(d)?, riid, s, |p, g, s| {
            no_hosp!(*h, CreateCommittedResource3, p, f, d, l, c, std::ptr::null_mut(), nf, formatos, g, s)
        })
    }
    fn CreatePlacedResource2(
        &self, b: Ref<ID3D12Heap>, em: u64, d: *const D3D12_RESOURCE_DESC1, l: D3D12_BARRIER_LAYOUT, c: *const D3D12_CLEAR_VALUE, nf: u32,
        formatos: *const DXGI_FORMAT, riid: *const GUID, s: *mut *mut c_void,
    ) -> Result<()> {
        antiga(d)?;
        let h = self.hosp_nivel.ID3D12Device10().ok_or(E_NOINTERFACE)?;
        let h = criar(|g, s| no_hosp!(*h, CreatePlacedResource2, cru!(b, Bloco), em, d, l, c, nf, formatos, g, s))?;
        entregar(embrulhar(self.eu(), h, None, false), riid, s)
    }
    fn CreateReservedResource2(
        &self, d: *const D3D12_RESOURCE_DESC, l: D3D12_BARRIER_LAYOUT, c: *const D3D12_CLEAR_VALUE, sessao: Ref<ID3D12ProtectedResourceSession>,
        nf: u32, formatos: *const DXGI_FORMAT, riid: *const GUID, s: *mut *mut c_void,
    ) -> Result<()> {
        sem_sessao(sessao)?;
        let h = self.hosp_nivel.ID3D12Device10().ok_or(E_NOINTERFACE)?;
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

    /// Roda `f` com uma cópia da tabela alterada, restaurando mesmo em panic.
    pub fn com_tabela<V>(o: *mut c_void, muda: impl FnOnce(&mut V), f: impl FnOnce()) {
        struct Restaura<V>(*mut *const V, *const V);
        impl<V> Drop for Restaura<V> {
            fn drop(&mut self) {
                // SAFETY: a tabela era a original do objeto ainda vivo.
                unsafe { *self.0 = self.1; }
            }
        }
        // SAFETY: a primeira palavra de `o` é uma tabela que começa por `V`.
        unsafe {
            let lugar = o.cast::<*const V>();
            let certa = *lugar;
            let mut outra = std::ptr::read(certa);
            muda(&mut outra);
            let _restaura = Restaura(lugar, certa);
            *lugar = &outra;
            f();
        }
    }

    type Consulta = unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT;
    type Referencia = unsafe extern "system" fn(*mut c_void) -> u32;
    const DISP: [GUID; 10] = [
        ID3D12Device1::IID, ID3D12Device2::IID, ID3D12Device3::IID, ID3D12Device4::IID, ID3D12Device5::IID,
        ID3D12Device6::IID, ID3D12Device7::IID, ID3D12Device8::IID, ID3D12Device9::IID, ID3D12Device10::IID,
    ];
    const LISTA: [GUID; 9] = [
        ID3D12GraphicsCommandList::IID, ID3D12GraphicsCommandList1::IID, ID3D12GraphicsCommandList2::IID,
        ID3D12GraphicsCommandList3::IID, ID3D12GraphicsCommandList4::IID, ID3D12GraphicsCommandList5::IID,
        ID3D12GraphicsCommandList6::IID, ID3D12GraphicsCommandList7::IID, ID3D12GraphicsCommandList8::IID,
    ];
    pub struct Simulado {
        o: usize,
        certa: Consulta,
        addref: Referencia,
        familia: &'static [GUID],
        quantas: usize,
        erro: HRESULT,
        consultas: Vec<GUID>,
    }
    pub static CERTAS: Mutex<Vec<Simulado>> = Mutex::new(Vec::new());

    /// Simula uma cadeia curta sobre uma tabela da interface topo realmente
    /// obtida. Prefixos aceitos recebem a mesma referência COM. Pode simular
    /// tanto E_NOINTERFACE como uma falha que NÃO autoriza tentar nível menor.
    unsafe extern "system" fn velho(eu: *mut c_void, riid: *const GUID, s: *mut *mut c_void) -> HRESULT {
        unsafe {
            if riid.is_null() || s.is_null() { return windows::Win32::Foundation::E_POINTER; }
            let (certa, addref, conhecida, aceita, erro) = {
                let mut certas = CERTAS.lock().unwrap();
                let h = certas.iter_mut().rev().find(|h| h.o == eu as usize).unwrap();
                let i = h.familia.iter().position(|id| id == &*riid);
                if i.is_some() { h.consultas.push(*riid); }
                (h.certa, h.addref, i.is_some(), i.is_some_and(|i| i < h.quantas), h.erro)
            };
            if conhecida {
                if aceita { *s = eu; addref(eu); return HRESULT(0); }
                *s = std::ptr::null_mut();
                return erro;
            }
            certa(eu, riid, s)
        }
    }

    pub fn envelhecer<V>(o: *mut c_void, familia: &'static [GUID], quantas: usize, erro: HRESULT) -> impl FnOnce(&mut V) {
        move |t| {
            // SAFETY: V começa pela tabela de IUnknown.
            let t = unsafe { &mut *(&raw mut *t).cast::<IUnknown_Vtbl>() };
            CERTAS.lock().unwrap().push(Simulado {
                o: o as usize, certa: t.QueryInterface, addref: t.AddRef, familia, quantas, erro, consultas: Vec::new(),
            });
            t.QueryInterface = velho;
        }
    }

    fn consultas(o: *mut c_void) -> Vec<GUID> {
        CERTAS.lock().unwrap().iter().rev().find(|h| h.o == o as usize).unwrap().consultas.clone()
    }

    macro_rules! recusa {
        ($o:expr, $($i:ident)+) => { $(assert_eq!($o.cast::<$i>().unwrap_err().code(), E_NOINTERFACE, stringify!($i));)+ };
    }

    #[test]
    fn niveis_do_dispositivo_intermediarios_e_identidade_sao_estaticos() {
        use crate::comum::IFruki;
        use crate::dispositivo::NivelDispositivo;

        let _um = crate::UM_POR_VEZ.lock().unwrap_or_else(PoisonError::into_inner);
        let antes = vivos();
        let hosp = do_sistema();
        let mut d4 = None;
        let x = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER, Width: 70000, Height: 1, DepthOrArraySize: 1, MipLevels: 1,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 }, Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
            ..Default::default()
        };
        com_tabela(hosp.as_raw(), envelhecer::<ID3D12Device10_Vtbl>(hosp.as_raw(), &DISP, 4, E_NOINTERFACE), || {
            let d = envolver(ID3D12Device::clone(&hosp), Box::new(NaPlaca)).unwrap();
            // QI do Device1, seguido de Device10,9,8,7,6,5,4. Nada abaixo do máximo.
            let esperado = std::iter::once(DISP[0]).chain(DISP[3..].iter().rev().copied()).collect::<Vec<_>>();
            assert_eq!(consultas(hosp.as_raw()), esperado);
            let i = d.cast::<ID3D12Device4>().unwrap();
            let eu: IUnknown = d.cast().unwrap();
            // SAFETY: a consulta é só descritiva; o host simulado tem o prefixo 4.
            unsafe {
                let real = hosp.GetResourceAllocationInfo1(0, 1, &x, None);
                let nossa = i.GetResourceAllocationInfo1(0, 1, &x, None);
                assert_ne!(real.SizeInBytes, 0);
                assert_eq!(real.SizeInBytes, nossa.SizeInBytes);
                assert_eq!(real.Alignment, nossa.Alignment);
                // O filtro QI copiou a tabela já ajustada: o C++ ainda recebe
                // em rax o lugar da estrutura (mesma prova da interface topo).
                let f: unsafe extern "system" fn(*mut c_void, *mut D3D12_RESOURCE_ALLOCATION_INFO, u32, u32, *const D3D12_RESOURCE_DESC, *mut D3D12_RESOURCE_ALLOCATION_INFO1)
                    -> *mut D3D12_RESOURCE_ALLOCATION_INFO = std::mem::transmute(i.vtable().GetResourceAllocationInfo1 as *const c_void);
                let mut r = D3D12_RESOURCE_ALLOCATION_INFO::default();
                assert_eq!(f(i.as_raw(), &mut r, 0, 1, &x, std::ptr::null_mut()), &raw mut r);
                assert_eq!(r.SizeInBytes, real.SizeInBytes);
                assert_eq!(r.Alignment, real.Alignment);
                assert_eq!(i.CreateProtectedResourceSession::<ID3D12ProtectedResourceSession>(&D3D12_PROTECTED_RESOURCE_SESSION_DESC::default()).unwrap_err().code(), E_NOTIMPL);
            }
            assert_eq!(consultas(hosp.as_raw()), esperado, "método fez QI no host");
            let privado: IFruki = d.cast().unwrap();
            for o in [d.cast::<IUnknown>().unwrap(), i.cast::<IUnknown>().unwrap(), privado.cast::<IUnknown>().unwrap()] {
                assert_eq!(o.as_raw(), eu.as_raw());
                assert_eq!(o.cast::<ID3D12Device2>().unwrap().as_raw(), i.as_raw());
                recusa!(o, ID3D12Device5 ID3D12Device6 ID3D12Device7 ID3D12Device8 ID3D12Device9 ID3D12Device10);
            }
            // Rotas diretas pelas tabelas, sem normalizar para IUnknown.
            recusa!(d, ID3D12Device5 ID3D12Device10);
            recusa!(i, ID3D12Device5 ID3D12Device10);
            recusa!(privado, ID3D12Device5 ID3D12Device10);
            let fraca = d.downgrade().unwrap();
            let viva = fraca.upgrade().unwrap();
            recusa!(viva, ID3D12Device10);
            assert_eq!(viva.as_raw(), d.as_raw());
            // Um filho deve entregar a identidade original e respeitar o nível 4.
            unsafe {
                let a: ID3D12CommandAllocator = d.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT).unwrap();
                let mut bom: Option<ID3D12Device4> = None;
                a.GetDevice(&mut bom).unwrap();
                assert_eq!(bom.unwrap().cast::<IUnknown>().unwrap().as_raw(), eu.as_raw());
                let mut nao: Option<ID3D12Device10> = None;
                assert_eq!(a.GetDevice(&mut nao).unwrap_err().code(), E_NOINTERFACE);
                assert!(nao.is_none());
            }
            d4 = Some(d);
        });
        // Primeiro objeto continua restrito quando outras instâncias nascem.
        let d4 = d4.unwrap();
        for (quantas, aceitas) in [(1, 1), (8, 8)] {
            com_tabela(hosp.as_raw(), envelhecer::<ID3D12Device10_Vtbl>(hosp.as_raw(), &DISP, quantas, E_NOINTERFACE), || {
                let d = envolver(ID3D12Device::clone(&hosp), Box::new(NaPlaca)).unwrap();
                for (i, id) in DISP.iter().enumerate() {
                    let mut p = std::ptr::dangling_mut::<c_void>();
                    // SAFETY: IID e saída válidos; solta a referência obtida.
                    unsafe {
                        let hr = d.query(id, &mut p);
                        if i < aceitas { hr.ok().unwrap(); drop(IUnknown::from_raw(p)); }
                        else { assert_eq!(hr, E_NOINTERFACE); assert!(p.is_null()); }
                    }
                }
                assert!(d4.cast::<ID3D12Device4>().is_ok());
                recusa!(d4, ID3D12Device5 ID3D12Device8 ID3D12Device10);
            });
        }
        // Host moderno custa uma consulta; erro real não vira falta de interface.
        com_tabela(hosp.as_raw(), envelhecer::<ID3D12Device10_Vtbl>(hosp.as_raw(), &DISP, 10, E_NOINTERFACE), || {
            assert_eq!(NivelDispositivo::negociar(&hosp).unwrap().nivel(), 10);
            assert_eq!(consultas(hosp.as_raw()), [ID3D12Device10::IID]);
        });
        com_tabela(hosp.as_raw(), envelhecer::<ID3D12Device10_Vtbl>(hosp.as_raw(), &DISP, 4, E_OUTOFMEMORY), || {
            assert_eq!(NivelDispositivo::negociar(&hosp).err().unwrap().code(), E_OUTOFMEMORY);
            assert_eq!(consultas(hosp.as_raw()), [ID3D12Device10::IID]);
            // O dispositivo inteiro não nasce, em vez de nascer menor.
            assert_eq!(envolver(ID3D12Device::clone(&hosp), Box::new(NaPlaca)).unwrap_err().code(), E_OUTOFMEMORY);
        });
        let moderno = nosso(&hosp);
        assert_eq!(moderno.cast::<ID3D12Device9>().unwrap().as_raw(), moderno.as_raw());
        recusa!(d4, ID3D12Device10);
        drop((moderno, d4));
        CERTAS.lock().unwrap().clear();
        assert_eq!(vivos(), antes);
    }

    #[test]
    fn das_formas_de_cache_so_a_sessao_deixa_de_ser_anunciada() {
        static DIZ: Mutex<i32> = Mutex::new(0);
        unsafe extern "system" fn consulta(_: *mut c_void, f: D3D12_FEATURE, d: *mut c_void, n: u32) -> HRESULT {
            if (f, n as usize) != (D3D12_FEATURE_SHADER_CACHE, size_of::<D3D12_FEATURE_DATA_SHADER_CACHE>()) {
                return E_INVALIDARG;
            }
            // SAFETY: a estrutura deste pedido, do tamanho conferido.
            unsafe { (*d.cast::<D3D12_FEATURE_DATA_SHADER_CACHE>()).SupportFlags.0 = *DIZ.lock().unwrap() };
            HRESULT(0)
        }
        let _um = crate::UM_POR_VEZ.lock().unwrap_or_else(PoisonError::into_inner);
        let hosp = do_sistema();
        let d = nosso(&hosp);
        let espia = |t: &mut ID3D12Device10_Vtbl| t.base__.base__.base__.base__.base__.base__.base__.base__.base__.base__.CheckFeatureSupport = consulta;
        com_tabela(hosp.as_raw(), espia, || {
            for diz in (0..31).map(|b| 1 << b).chain([0, 0x3f, 0x7f, i32::MAX]) {
                *DIZ.lock().unwrap() = diz;
                let mut f = D3D12_FEATURE_DATA_SHADER_CACHE::default();
                // SAFETY: estrutura nossa, do tamanho dito.
                unsafe { d.CheckFeatureSupport(D3D12_FEATURE_SHADER_CACHE, (&raw mut f).cast(), size_of_val(&f) as u32) }.unwrap();
                assert_eq!(f.SupportFlags.0, diz & !0x40, "o sistema disse {diz:#x}");
            }
        });
    }

    #[test]
    fn niveis_da_lista_intermediarios_repassam_comando_sem_qi() {
        use crate::comum::IFruki;
        use crate::lista::NivelLista;
        let _um = crate::UM_POR_VEZ.lock().unwrap_or_else(PoisonError::into_inner);
        let antes = vivos();
        let hosp = do_sistema();
        let d = nosso(&hosp);
        static CHAMADAS: Mutex<Vec<(u32, usize, usize)>> = Mutex::new(Vec::new());
        unsafe extern "system" fn imediata(
            _: *mut c_void, n: u32, p: *const D3D12_WRITEBUFFERIMMEDIATE_PARAMETER, m: *const D3D12_WRITEBUFFERIMMEDIATE_MODE,
        ) {
            CHAMADAS.lock().unwrap().push((n, p as usize, m as usize));
        }

        // SAFETY: lista e alocador reais de prova, nunca enviados à placa.
        unsafe {
            let a: ID3D12CommandAllocator = hosp.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT).unwrap();
            // Obtém a interface topo de verdade ANTES de copiar a tabela dela.
            let h: ID3D12GraphicsCommandList8 = hosp.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &a, None).unwrap();
            let mut l2_keep = None;
            com_tabela(h.as_raw(), |t: &mut ID3D12GraphicsCommandList8_Vtbl| {
                envelhecer::<ID3D12GraphicsCommandList8_Vtbl>(h.as_raw(), &LISTA, 3, E_NOINTERFACE)(t);
                t.base__.base__.base__.base__.base__.base__.WriteBufferImmediate = imediata;
            }, || {
                let l = Lista::nova(ID3D12Device::clone(&d), ID3D12GraphicsCommandList::clone(&h)).unwrap();
                let esperado = LISTA[2..].iter().rev().copied().collect::<Vec<_>>();
                assert_eq!(consultas(h.as_raw()), esperado);
                let l2 = l.cast::<ID3D12GraphicsCommandList2>().unwrap();
                let eu = l.cast::<IUnknown>().unwrap();
                let privado: IFruki = l.cast().unwrap();
                assert_eq!(l2.cast::<IUnknown>().unwrap().as_raw(), eu.as_raw());
                assert_eq!(privado.cast::<ID3D12GraphicsCommandList1>().unwrap().as_raw(), l.as_raw());
                assert_eq!(l2.cast::<ID3D12GraphicsCommandList1>().unwrap().as_raw(), l.as_raw());
                recusa!(l, ID3D12GraphicsCommandList3 ID3D12GraphicsCommandList4 ID3D12GraphicsCommandList5 ID3D12GraphicsCommandList6 ID3D12GraphicsCommandList7 ID3D12GraphicsCommandList8);
                recusa!(l2, ID3D12GraphicsCommandList3 ID3D12GraphicsCommandList8);
                recusa!(eu, ID3D12GraphicsCommandList3 ID3D12GraphicsCommandList8);
                recusa!(privado, ID3D12GraphicsCommandList3 ID3D12GraphicsCommandList8);
                let viva = l.downgrade().unwrap().upgrade().unwrap();
                recusa!(viva, ID3D12GraphicsCommandList3 ID3D12GraphicsCommandList8);
                assert_eq!(viva.cast::<ID3D12GraphicsCommandList2>().unwrap().as_raw(), l2.as_raw());
                let p = D3D12_WRITEBUFFERIMMEDIATE_PARAMETER::default();
                let m = D3D12_WRITEBUFFERIMMEDIATE_MODE_DEFAULT;
                // Os dois métodos caem no mesmo espião; nenhuma escrita na GPU.
                h.WriteBufferImmediate(1, &p, Some(&m));
                l2.WriteBufferImmediate(1, &p, Some(&m));
                assert_eq!(*CHAMADAS.lock().unwrap(), [(1, &raw const p as usize, &raw const m as usize); 2]);
                CHAMADAS.lock().unwrap().clear();
                assert_eq!(consultas(h.as_raw()), esperado, "comando fez QI no host");
                let mut pai: Option<ID3D12Device10> = None;
                l.GetDevice(&mut pai).unwrap();
                assert_eq!(pai.unwrap().cast::<IUnknown>().unwrap().as_raw(), d.cast::<IUnknown>().unwrap().as_raw());
                l.Close().unwrap();
                l2_keep = Some(l);
            });
            let l2_keep = l2_keep.unwrap();

            // Outras instâncias reais de lista com níveis simulados diferentes.
            for quantas in [1, 5, 8] {
                let h: ID3D12GraphicsCommandList8 = hosp.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &a, None).unwrap();
                com_tabela(h.as_raw(), envelhecer::<ID3D12GraphicsCommandList8_Vtbl>(h.as_raw(), &LISTA, quantas, E_NOINTERFACE), || {
                    let l = Lista::nova(ID3D12Device::clone(&d), ID3D12GraphicsCommandList::clone(&h)).unwrap();
                    for (i, id) in LISTA.iter().enumerate() {
                        let mut p = std::ptr::dangling_mut::<c_void>();
                        let hr = l.query(id, &mut p);
                        if i < quantas { hr.ok().unwrap(); drop(IUnknown::from_raw(p)); }
                        else { assert_eq!(hr, E_NOINTERFACE); assert!(p.is_null()); }
                    }
                    assert!(l2_keep.cast::<ID3D12GraphicsCommandList2>().is_ok());
                    recusa!(l2_keep, ID3D12GraphicsCommandList3 ID3D12GraphicsCommandList8);
                    l.Close().unwrap();
                });
            }

            let h: ID3D12GraphicsCommandList8 = hosp.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &a, None).unwrap();
            com_tabela(h.as_raw(), envelhecer::<ID3D12GraphicsCommandList8_Vtbl>(h.as_raw(), &LISTA, 9, E_NOINTERFACE), || {
                assert_eq!(NivelLista::negociar(&h).unwrap().nivel(), 8);
                assert_eq!(consultas(h.as_raw()), [ID3D12GraphicsCommandList8::IID]);
            });
            com_tabela(h.as_raw(), envelhecer::<ID3D12GraphicsCommandList8_Vtbl>(h.as_raw(), &LISTA, 3, E_OUTOFMEMORY), || {
                assert_eq!(Lista::nova(ID3D12Device::clone(&d), ID3D12GraphicsCommandList::clone(&h)).unwrap_err().code(), E_OUTOFMEMORY);
                assert_eq!(consultas(h.as_raw()), [ID3D12GraphicsCommandList8::IID]);
            });
            let l = Lista::nova(ID3D12Device::clone(&d), ID3D12GraphicsCommandList::clone(&h)).unwrap();
            assert_eq!(l.cast::<ID3D12GraphicsCommandList8>().unwrap().as_raw(), l.as_raw());
            recusa!(l2_keep, ID3D12GraphicsCommandList8);
            l.Close().unwrap();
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
