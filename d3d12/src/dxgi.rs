//! A fábrica e a cadeia de apresentação do DXGI que o programa recebe.
//!
//! No Direct3D 12 a cadeia nasce de uma fila, e a do programa é nossa: o DXGI do
//! sistema não a conhece. Aqui a fila vai trocada pela do sistema, e as imagens
//! voltam com a nossa casca. O resto é repassado.
use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::{Mutex, PoisonError};

use windows::Win32::Foundation::{E_INVALIDARG, E_NOINTERFACE, E_NOTIMPL, HANDLE, HMODULE, HWND, LUID};
use windows::Win32::Graphics::Direct3D12::{ID3D12CommandQueue, ID3D12Device, ID3D12Resource};
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::core::{AsImpl, BOOL, ComObjectInterface, GUID, HRESULT, IUnknown, Interface, OutRef, Ref, Result, Weak, implement};

use crate::comum::{Vivo, criar, entregar, hospedeiro_de};
use crate::fila::Fila;
use crate::recurso::embrulhar;

/// O que só se oferece se o sistema também tem.
const FABRICA_NOVA: [GUID; 1] = [IDXGIFactory7::IID];
const CADEIA_NOVA: [GUID; 1] = [IDXGISwapChain4::IID];

#[implement(IDXGIFactory7)]
struct Fabrica {
    hosp: IDXGIFactory6,
    hosp7: Option<IDXGIFactory7>,
    _vivo: Vivo,
}

#[implement(IDXGISwapChain4)]
struct Cadeia {
    hosp: IDXGISwapChain3,
    hosp4: Option<IDXGISwapChain4>,
    disp: ID3D12Device,
    fabrica: IDXGIFactory6,
    buffers: Mutex<HashMap<usize, Weak<ID3D12Resource>>>,
    _vivo: Vivo,
}

/// `None` só se o sistema diz que não tem; outra falha é de quem chamou.
fn se_tem<T: Interface>(hosp: &impl Interface) -> Result<Option<T>> {
    match hosp.cast() {
        Err(e) if e.code() == E_NOINTERFACE => Ok(None),
        r => r.map(Some),
    }
}

impl Cadeia {
    fn nova(hosp: IDXGISwapChain3, disp: ID3D12Device, fabrica: IDXGIFactory6) -> Result<IDXGISwapChain4> {
        let hosp4 = se_tem(&hosp)?;
        let tem4 = hosp4.is_some();
        let nova: IDXGISwapChain4 = Self { hosp, hosp4, disp, fabrica, buffers: Mutex::default(), _vivo: Vivo::novo() }.into();
        Ok(if tem4 { nova } else { sem_interfaces!(nova, IDXGISwapChain4_Vtbl, CADEIA_NOVA) })
    }
}

/// Todo objeto do DXGI é um `IDXGIObject` no mesmo ponteiro.
fn como_objeto<T: Interface>(o: &T) -> &IDXGIObject {
    // SAFETY: herança simples: a tabela de `T` começa pela de `IDXGIObject`.
    unsafe { std::mem::transmute(o) }
}

fn cru<T: Interface>(o: &Ref<T>) -> *mut c_void {
    o.as_ref().map_or(std::ptr::null_mut(), |o| o.as_raw())
}

/// A nossa fila por trás do que o programa deu para criar a cadeia.
fn fila_de(o: Option<&IUnknown>) -> Option<ID3D12CommandQueue> {
    let o = o?;
    (!hospedeiro_de(o).is_null()).then(|| o.cast().ok()).flatten()
}

/// As filas do sistema, na mesma ordem.
fn do_hospedeiro(filas: &[Option<IUnknown>]) -> Result<Vec<*mut c_void>> {
    filas.iter().map(|o| o.as_ref().filter(|o| fila_de(Some(o)).is_some()).map(hospedeiro_de).ok_or(E_INVALIDARG.into())).collect()
}

macro_rules! dados {
    ($imp:ident) => {
        fn SetPrivateData(&self, g: *const GUID, n: u32, d: *const c_void) -> Result<()> {
            no_hosp!(*como_objeto(&self.hosp), SetPrivateData, g, n, d).ok()
        }
        fn SetPrivateDataInterface(&self, g: *const GUID, d: Ref<IUnknown>) -> Result<()> {
            no_hosp!(*como_objeto(&self.hosp), SetPrivateDataInterface, g, cru(&d)).ok()
        }
        fn GetPrivateData(&self, g: *const GUID, n: *mut u32, d: *mut c_void) -> Result<()> {
            no_hosp!(*como_objeto(&self.hosp), GetPrivateData, g, n, d).ok()
        }
    };
}

impl Fabrica_Impl {
    /// Cria no sistema com a fila dele e devolve a nossa cadeia. O que não é do
    /// nosso D3D12, como um dispositivo D3D11, vai e volta como veio.
    fn cadeia(&self, de: Ref<IUnknown>, criar: impl FnOnce(*mut c_void, *mut *mut c_void) -> HRESULT) -> (HRESULT, Option<IDXGISwapChain1>) {
        let hosp = de.as_ref().map_or(std::ptr::null_mut(), hospedeiro_de);
        let fila = fila_de(de.as_ref());
        // SAFETY: `fila_de` conferiu que é nossa.
        let fila: Option<&Fila> = fila.as_ref().map(|f| unsafe { f.as_impl() });
        let mut p = std::ptr::null_mut();
        // De um objeto nosso que não é fila vai também o do sistema: quem recusa é ele.
        let r = criar(if hosp.is_null() { cru(&de) } else { hosp }, &mut p);
        if r.is_err() || p.is_null() {
            return (r, None);
        }
        // SAFETY: o sistema devolveu uma referência nova; toda cadeia do Windows 8
        // em diante é uma `IDXGISwapChain1`, e a base fica no mesmo ponteiro.
        let hosp = unsafe { IDXGISwapChain::from_raw(p) };
        let feita = match fila {
            None => hosp.cast(),
            Some(f) => hosp.cast().and_then(|hosp| {
                let fabrica = IDXGIFactory6::clone(&ComObjectInterface::<IDXGIFactory7>::as_interface_ref(self));
                Cadeia::nova(hosp, f.disp.clone(), fabrica).map(|c| IDXGISwapChain1::clone(&c))
            }),
        };
        match feita {
            Ok(c) => (r, Some(c)),
            Err(e) => (e.code(), None),
        }
    }
}

fn so_a_cadeia((r, c): (HRESULT, Option<IDXGISwapChain1>)) -> Result<IDXGISwapChain1> {
    r.ok()?;
    c.ok_or_else(|| DXGI_ERROR_INVALID_CALL.into())
}

impl IDXGIObject_Impl for Fabrica_Impl {
    dados!(Fabrica_Impl);
    fn GetParent(&self, riid: *const GUID, s: *mut *mut c_void) -> Result<()> {
        no_hosp!(*como_objeto(&self.hosp), GetParent, riid, s).ok()
    }
}

// SAFETY, em toda a fábrica: repasse ao objeto do sistema dos argumentos do
// programa, conforme o contrato da API.
impl IDXGIFactory_Impl for Fabrica_Impl {
    fn EnumAdapters(&self, i: u32) -> Result<IDXGIAdapter> {
        unsafe { self.hosp.EnumAdapters(i) }
    }
    fn MakeWindowAssociation(&self, j: HWND, f: DXGI_MWA_FLAGS) -> Result<()> {
        unsafe { self.hosp.MakeWindowAssociation(j, f) }
    }
    fn GetWindowAssociation(&self) -> Result<HWND> {
        unsafe { self.hosp.GetWindowAssociation() }
    }
    fn CreateSwapChain(&self, de: Ref<IUnknown>, d: *const DXGI_SWAP_CHAIN_DESC, s: OutRef<IDXGISwapChain>) -> HRESULT {
        let base: &IDXGIFactory = &self.hosp;
        let (r, c) = self.cadeia(de, |de, s| no_hosp!(*base, CreateSwapChain, de, d, s));
        match s.write(c.map(|c| IDXGISwapChain::clone(&c))) {
            Ok(()) => r,
            Err(e) => e.code(),
        }
    }
    fn CreateSoftwareAdapter(&self, m: HMODULE) -> Result<IDXGIAdapter> {
        unsafe { self.hosp.CreateSoftwareAdapter(m) }
    }
}

impl IDXGIFactory1_Impl for Fabrica_Impl {
    fn EnumAdapters1(&self, i: u32) -> Result<IDXGIAdapter1> {
        unsafe { self.hosp.EnumAdapters1(i) }
    }
    fn IsCurrent(&self) -> BOOL {
        unsafe { self.hosp.IsCurrent() }
    }
}

impl IDXGIFactory2_Impl for Fabrica_Impl {
    fn IsWindowedStereoEnabled(&self) -> BOOL {
        unsafe { self.hosp.IsWindowedStereoEnabled() }
    }
    fn CreateSwapChainForHwnd(
        &self, de: Ref<IUnknown>, j: HWND, d: *const DXGI_SWAP_CHAIN_DESC1, t: *const DXGI_SWAP_CHAIN_FULLSCREEN_DESC, o: Ref<IDXGIOutput>,
    ) -> Result<IDXGISwapChain1> {
        let base: &IDXGIFactory2 = &self.hosp;
        so_a_cadeia(self.cadeia(de, |de, s| no_hosp!(*base, CreateSwapChainForHwnd, de, j, d, t, cru(&o), s)))
    }
    fn CreateSwapChainForCoreWindow(
        &self, de: Ref<IUnknown>, j: Ref<IUnknown>, d: *const DXGI_SWAP_CHAIN_DESC1, o: Ref<IDXGIOutput>,
    ) -> Result<IDXGISwapChain1> {
        let base: &IDXGIFactory2 = &self.hosp;
        so_a_cadeia(self.cadeia(de, |de, s| no_hosp!(*base, CreateSwapChainForCoreWindow, de, cru(&j), d, cru(&o), s)))
    }
    fn GetSharedResourceAdapterLuid(&self, h: HANDLE) -> Result<LUID> {
        unsafe { self.hosp.GetSharedResourceAdapterLuid(h) }
    }
    fn RegisterStereoStatusWindow(&self, j: HWND, m: u32) -> Result<u32> {
        unsafe { self.hosp.RegisterStereoStatusWindow(j, m) }
    }
    fn RegisterStereoStatusEvent(&self, e: HANDLE) -> Result<u32> {
        unsafe { self.hosp.RegisterStereoStatusEvent(e) }
    }
    fn UnregisterStereoStatus(&self, c: u32) {
        unsafe { self.hosp.UnregisterStereoStatus(c) }
    }
    fn RegisterOcclusionStatusWindow(&self, j: HWND, m: u32) -> Result<u32> {
        unsafe { self.hosp.RegisterOcclusionStatusWindow(j, m) }
    }
    fn RegisterOcclusionStatusEvent(&self, e: HANDLE) -> Result<u32> {
        unsafe { self.hosp.RegisterOcclusionStatusEvent(e) }
    }
    fn UnregisterOcclusionStatus(&self, c: u32) {
        unsafe { self.hosp.UnregisterOcclusionStatus(c) }
    }
    fn CreateSwapChainForComposition(&self, de: Ref<IUnknown>, d: *const DXGI_SWAP_CHAIN_DESC1, o: Ref<IDXGIOutput>) -> Result<IDXGISwapChain1> {
        let base: &IDXGIFactory2 = &self.hosp;
        so_a_cadeia(self.cadeia(de, |de, s| no_hosp!(*base, CreateSwapChainForComposition, de, d, cru(&o), s)))
    }
}

impl IDXGIFactory3_Impl for Fabrica_Impl {
    fn GetCreationFlags(&self) -> DXGI_CREATE_FACTORY_FLAGS {
        unsafe { self.hosp.GetCreationFlags() }
    }
}

impl IDXGIFactory4_Impl for Fabrica_Impl {
    fn EnumAdapterByLuid(&self, l: &LUID, riid: *const GUID, s: *mut *mut c_void) -> Result<()> {
        let base: &IDXGIFactory4 = &self.hosp;
        no_hosp!(*base, EnumAdapterByLuid, *l, riid, s).ok()
    }
    fn EnumWarpAdapter(&self, riid: *const GUID, s: *mut *mut c_void) -> Result<()> {
        let base: &IDXGIFactory4 = &self.hosp;
        no_hosp!(*base, EnumWarpAdapter, riid, s).ok()
    }
}

impl IDXGIFactory5_Impl for Fabrica_Impl {
    fn CheckFeatureSupport(&self, f: DXGI_FEATURE, d: *mut c_void, n: u32) -> Result<()> {
        unsafe { self.hosp.CheckFeatureSupport(f, d, n) }
    }
}

impl IDXGIFactory6_Impl for Fabrica_Impl {
    fn EnumAdapterByGpuPreference(&self, i: u32, p: DXGI_GPU_PREFERENCE, riid: *const GUID, s: *mut *mut c_void) -> Result<()> {
        no_hosp!(self.hosp, EnumAdapterByGpuPreference, i, p, riid, s).ok()
    }
}

// Sem a interface no sistema ninguém chega aqui: `FABRICA_NOVA`.
impl IDXGIFactory7_Impl for Fabrica_Impl {
    fn RegisterAdaptersChangedEvent(&self, e: HANDLE) -> Result<u32> {
        unsafe { self.hosp7.as_ref().ok_or(E_NOTIMPL)?.RegisterAdaptersChangedEvent(e) }
    }
    fn UnregisterAdaptersChangedEvent(&self, c: u32) -> Result<()> {
        unsafe { self.hosp7.as_ref().ok_or(E_NOTIMPL)?.UnregisterAdaptersChangedEvent(c) }
    }
}

impl IDXGIObject_Impl for Cadeia_Impl {
    dados!(Cadeia_Impl);
    fn GetParent(&self, riid: *const GUID, s: *mut *mut c_void) -> Result<()> {
        entregar(self.fabrica.clone(), riid, s)
    }
}

impl IDXGIDeviceSubObject_Impl for Cadeia_Impl {
    fn GetDevice(&self, riid: *const GUID, s: *mut *mut c_void) -> Result<()> {
        entregar(self.disp.clone(), riid, s)
    }
}

// SAFETY, em toda a cadeia: como na fábrica.
impl IDXGISwapChain_Impl for Cadeia_Impl {
    fn Present(&self, n: u32, f: DXGI_PRESENT) -> HRESULT {
        unsafe { self.hosp.Present(n, f) }
    }
    fn GetBuffer(&self, i: u32, riid: *const GUID, s: *mut *mut c_void) -> Result<()> {
        let base: &IDXGISwapChain = &self.hosp;
        let h = criar::<ID3D12Resource>(|g, s| no_hosp!(*base, GetBuffer, i, g, s))?;
        // A chave é a identidade COM da imagem do sistema, não o endereço de uma
        // interface que poderia variar. Enquanto há uma referência do programa,
        // outra consulta à mesma imagem precisa devolver a mesma identidade.
        let chave = h.cast::<IUnknown>()?.as_raw() as usize;
        let r = {
            let mut vivas = self.buffers.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some(r) = vivas.get(&chave).and_then(Weak::upgrade) {
                r
            } else {
                vivas.retain(|_, v| v.upgrade().is_some());
                // A memória é do sistema: a política não a decide nem a conta.
                let r = embrulhar(self.disp.clone(), h, None, false);
                vivas.insert(chave, r.downgrade()?);
                r
            }
        };
        // Só há referência fraca no cache: ResizeBuffers continua dependendo
        // exclusivamente das referências vivas do programa.
        entregar(r, riid, s)
    }
    fn SetFullscreenState(&self, t: BOOL, o: Ref<IDXGIOutput>) -> Result<()> {
        unsafe { self.hosp.SetFullscreenState(t.as_bool(), o.as_ref()) }
    }
    fn GetFullscreenState(&self, t: *mut BOOL, o: OutRef<IDXGIOutput>) -> Result<()> {
        let mut saida = None;
        let quer = !o.is_null();
        unsafe { self.hosp.GetFullscreenState((!t.is_null()).then_some(t), quer.then_some(&mut saida)) }?;
        if quer { o.write(saida) } else { Ok(()) }
    }
    fn GetDesc(&self) -> Result<DXGI_SWAP_CHAIN_DESC> {
        unsafe { self.hosp.GetDesc() }
    }
    fn ResizeBuffers(&self, n: u32, l: u32, a: u32, x: DXGI_FORMAT, f: &DXGI_SWAP_CHAIN_FLAG) -> Result<()> {
        unsafe { self.hosp.ResizeBuffers(n, l, a, x, *f) }
    }
    fn ResizeTarget(&self, m: *const DXGI_MODE_DESC) -> Result<()> {
        unsafe { self.hosp.ResizeTarget(m) }
    }
    fn GetContainingOutput(&self) -> Result<IDXGIOutput> {
        unsafe { self.hosp.GetContainingOutput() }
    }
    fn GetFrameStatistics(&self, e: *mut DXGI_FRAME_STATISTICS) -> Result<()> {
        unsafe { self.hosp.GetFrameStatistics(e) }
    }
    fn GetLastPresentCount(&self) -> Result<u32> {
        unsafe { self.hosp.GetLastPresentCount() }
    }
}

impl IDXGISwapChain1_Impl for Cadeia_Impl {
    fn GetDesc1(&self) -> Result<DXGI_SWAP_CHAIN_DESC1> {
        unsafe { self.hosp.GetDesc1() }
    }
    fn GetFullscreenDesc(&self) -> Result<DXGI_SWAP_CHAIN_FULLSCREEN_DESC> {
        unsafe { self.hosp.GetFullscreenDesc() }
    }
    fn GetHwnd(&self) -> Result<HWND> {
        unsafe { self.hosp.GetHwnd() }
    }
    fn GetCoreWindow(&self, riid: *const GUID, s: *mut *mut c_void) -> Result<()> {
        let base: &IDXGISwapChain1 = &self.hosp;
        no_hosp!(*base, GetCoreWindow, riid, s).ok()
    }
    fn Present1(&self, n: u32, f: DXGI_PRESENT, p: *const DXGI_PRESENT_PARAMETERS) -> HRESULT {
        unsafe { self.hosp.Present1(n, f, p) }
    }
    fn IsTemporaryMonoSupported(&self) -> BOOL {
        unsafe { self.hosp.IsTemporaryMonoSupported() }
    }
    fn GetRestrictToOutput(&self) -> Result<IDXGIOutput> {
        unsafe { self.hosp.GetRestrictToOutput() }
    }
    fn SetBackgroundColor(&self, c: *const DXGI_RGBA) -> Result<()> {
        unsafe { self.hosp.SetBackgroundColor(c) }
    }
    fn GetBackgroundColor(&self) -> Result<DXGI_RGBA> {
        unsafe { self.hosp.GetBackgroundColor() }
    }
    fn SetRotation(&self, r: DXGI_MODE_ROTATION) -> Result<()> {
        unsafe { self.hosp.SetRotation(r) }
    }
    fn GetRotation(&self) -> Result<DXGI_MODE_ROTATION> {
        unsafe { self.hosp.GetRotation() }
    }
}

impl IDXGISwapChain2_Impl for Cadeia_Impl {
    fn SetSourceSize(&self, l: u32, a: u32) -> Result<()> {
        unsafe { self.hosp.SetSourceSize(l, a) }
    }
    fn GetSourceSize(&self, l: *mut u32, a: *mut u32) -> Result<()> {
        unsafe { self.hosp.GetSourceSize(l, a) }
    }
    fn SetMaximumFrameLatency(&self, n: u32) -> Result<()> {
        unsafe { self.hosp.SetMaximumFrameLatency(n) }
    }
    fn GetMaximumFrameLatency(&self) -> Result<u32> {
        unsafe { self.hosp.GetMaximumFrameLatency() }
    }
    fn GetFrameLatencyWaitableObject(&self) -> HANDLE {
        unsafe { self.hosp.GetFrameLatencyWaitableObject() }
    }
    fn SetMatrixTransform(&self, m: *const DXGI_MATRIX_3X2_F) -> Result<()> {
        unsafe { self.hosp.SetMatrixTransform(m) }
    }
    fn GetMatrixTransform(&self, m: *mut DXGI_MATRIX_3X2_F) -> Result<()> {
        unsafe { self.hosp.GetMatrixTransform(m) }
    }
}

impl IDXGISwapChain3_Impl for Cadeia_Impl {
    fn GetCurrentBackBufferIndex(&self) -> u32 {
        unsafe { self.hosp.GetCurrentBackBufferIndex() }
    }
    fn CheckColorSpaceSupport(&self, c: DXGI_COLOR_SPACE_TYPE) -> Result<u32> {
        unsafe { self.hosp.CheckColorSpaceSupport(c) }
    }
    fn SetColorSpace1(&self, c: DXGI_COLOR_SPACE_TYPE) -> Result<()> {
        unsafe { self.hosp.SetColorSpace1(c) }
    }
    fn ResizeBuffers1(
        &self, n: u32, l: u32, a: u32, x: DXGI_FORMAT, f: &DXGI_SWAP_CHAIN_FLAG, nos: *const u32, filas: *const Option<IUnknown>,
    ) -> Result<()> {
        // Zero telas quer dizer "as que já tem", e então a lista tem essas.
        let quantas = if n == 0 { unsafe { self.hosp.GetDesc1() }?.BufferCount } else { n };
        // SAFETY: uma fila do programa por tela, conforme o contrato.
        let cruas = if filas.is_null() { Vec::new() } else { do_hospedeiro(unsafe { std::slice::from_raw_parts(filas, quantas as usize) })? };
        let p = if filas.is_null() { std::ptr::null() } else { cruas.as_ptr() };
        no_hosp!(self.hosp, ResizeBuffers1, n, l, a, x, f.0 as u32, nos, p).ok()
    }
}

// Idem: `CADEIA_NOVA`.
impl IDXGISwapChain4_Impl for Cadeia_Impl {
    fn SetHDRMetaData(&self, t: DXGI_HDR_METADATA_TYPE, n: u32, d: *const c_void) -> Result<()> {
        let hosp4 = self.hosp4.as_ref().ok_or(E_NOTIMPL)?;
        no_hosp!(*hosp4, SetHDRMetaData, t, n, d).ok()
    }
}

fn nova(hosp: Result<IDXGIFactory6>, riid: *const GUID, s: *mut *mut c_void) -> HRESULT {
    let r = hosp.and_then(|hosp| {
        let hosp7 = se_tem(&hosp)?;
        let tem7 = hosp7.is_some();
        let f: IDXGIFactory7 = Fabrica { hosp, hosp7, _vivo: Vivo::novo() }.into();
        entregar(if tem7 { f } else { sem_interfaces!(f, IDXGIFactory7_Vtbl, FABRICA_NOVA) }, riid, s)
    });
    r.map_or_else(|e| e.code(), |()| HRESULT(0))
}

pub(crate) extern "system" fn criar_fabrica(riid: *const GUID, s: *mut *mut c_void) -> HRESULT {
    // SAFETY: chamada simples; a resposta é uma referência nova.
    nova(unsafe { CreateDXGIFactory() }, riid, s)
}

pub(crate) extern "system" fn criar_fabrica1(riid: *const GUID, s: *mut *mut c_void) -> HRESULT {
    // SAFETY: idem.
    nova(unsafe { CreateDXGIFactory1() }, riid, s)
}

pub(crate) extern "system" fn criar_fabrica2(f: DXGI_CREATE_FACTORY_FLAGS, riid: *const GUID, s: *mut *mut c_void) -> HRESULT {
    // SAFETY: idem.
    nova(unsafe { CreateDXGIFactory2(f) }, riid, s)
}

pub(crate) extern "system" fn placa_pode_sumir() -> HRESULT {
    // SAFETY: chamada simples, uma por processo.
    unsafe { DXGIDeclareAdapterRemovalSupport() }.map_or_else(|e| e.code(), |()| HRESULT(0))
}

/// Roda no Windows, com um D3D12 qualquer.
#[cfg(test)]
mod testes {
    use std::sync::atomic::{AtomicIsize, Ordering::SeqCst};

    use fruki_contrato::NaPlaca;
    use windows::Win32::Foundation::E_OUTOFMEMORY;
    use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_11_0;
    use windows::Win32::Graphics::Direct3D12::{D3D12CreateDevice, D3D12_COMMAND_QUEUE_DESC};
    use windows::core::IUnknown_Vtbl;

    use super::*;
    use crate::device10::provas::{CERTAS, com_tabela, envelhecer};

    /// A `ResizeBuffers1` leva uma lista de filas, e há sistema que a ignora:
    /// só olhando a lista se vê que nenhuma nossa escapou.
    #[test]
    fn a_lista_de_filas_vai_com_as_do_sistema() {
        let _um = crate::UM_POR_VEZ.lock().unwrap_or_else(|e| e.into_inner());
        let mut hosp: Option<ID3D12Device> = None;
        // SAFETY: objetos criados e soltos aqui.
        unsafe {
            D3D12CreateDevice(None, D3D_FEATURE_LEVEL_11_0, &mut hosp).unwrap();
            let hosp = hosp.unwrap();
            let d = crate::envolver(hosp.clone(), Box::new(NaPlaca)).unwrap();
            let nova = || d.CreateCommandQueue::<ID3D12CommandQueue>(&D3D12_COMMAND_QUEUE_DESC::default()).unwrap();
            let (a, b) = (nova(), nova());
            let un = |f: &ID3D12CommandQueue| Some(f.cast::<IUnknown>().unwrap());
            let host = |f: &ID3D12CommandQueue| AsImpl::<Fila>::as_impl(f).hosp.as_raw();
            assert_eq!(do_hospedeiro(&[un(&a), un(&b), un(&a)]).unwrap(), [host(&a), host(&b), host(&a)]);
            assert_ne!(host(&a), a.as_raw());
            // Nula, do sistema, ou um dispositivo no lugar da fila.
            let do_sistema: ID3D12CommandQueue = hosp.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC::default()).unwrap();
            for ruim in [None, un(&do_sistema), Some(d.cast().unwrap())] {
                assert_eq!(do_hospedeiro(&[un(&a), ruim]).unwrap_err().code(), E_INVALIDARG);
            }
        }
    }

    type Metadado = (i32, u32, Vec<u8>);
    static CHEGOU: Mutex<Vec<Metadado>> = Mutex::new(Vec::new());
    static RESPOSTA: Mutex<HRESULT> = Mutex::new(HRESULT(0));
    /// O que a cadeia do sistema responde a quem pede a `IDXGISwapChain4`.
    static NEGA: Mutex<HRESULT> = Mutex::new(HRESULT(0));
    static CONTA: AtomicIsize = AtomicIsize::new(0);

    unsafe extern "system" fn consulta(eu: *mut c_void, riid: *const GUID, s: *mut *mut c_void) -> HRESULT {
        // SAFETY: argumentos de `QueryInterface`.
        unsafe {
            let nega = *NEGA.lock().unwrap();
            if nega.is_err() && *riid == IDXGISwapChain4::IID {
                *s = std::ptr::null_mut();
                return nega;
            }
            CONTA.fetch_add(1, SeqCst);
            *s = eu;
        }
        HRESULT(0)
    }
    unsafe extern "system" fn mais(_: *mut c_void) -> u32 {
        CONTA.fetch_add(1, SeqCst) as u32 + 1
    }
    unsafe extern "system" fn menos(_: *mut c_void) -> u32 {
        CONTA.fetch_sub(1, SeqCst) as u32 - 1
    }
    unsafe extern "system" fn metadado(_: *mut c_void, t: DXGI_HDR_METADATA_TYPE, n: u32, d: *const c_void) -> HRESULT {
        // SAFETY: `n` bytes do teste, ou nulo.
        let b = if d.is_null() { Vec::new() } else { unsafe { std::slice::from_raw_parts(d.cast(), n as usize) }.to_vec() };
        CHEGOU.lock().unwrap().push((t.0, n, b));
        *RESPOSTA.lock().unwrap()
    }

    fn fabrica_do_sistema() -> IDXGIFactory6 {
        // SAFETY: chamada simples.
        unsafe { CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)) }.unwrap()
    }

    /// O sistema é de mentira: só o que o teste chama existe nele. Os metadados
    /// não se leem de volta, então só aqui se vê que chegam inteiros.
    #[test]
    fn metadados_de_hdr_chegam_inteiros_e_so_se_o_sistema_os_tem() {
        let _um = crate::UM_POR_VEZ.lock().unwrap_or_else(|e| e.into_inner());
        let antes = crate::vivos();
        // O resto da tabela é de `Cadeia`, e ninguém o chama neste ponteiro.
        let mut t = IDXGISwapChain4_Vtbl::new::<Cadeia_Impl, 0>();
        t.SetHDRMetaData = metadado;
        // SAFETY: toda tabela começa pela de `IUnknown`.
        let base = unsafe { &mut *(&raw mut t).cast::<IUnknown_Vtbl>() };
        (base.QueryInterface, base.AddRef, base.Release) = (consulta, mais, menos);
        let objeto: *const IDXGISwapChain4_Vtbl = &t;
        // SAFETY: `objeto` e a tabela vivem até o fim, e as cadeias somem antes.
        unsafe {
            let mut d: Option<ID3D12Device> = None;
            D3D12CreateDevice(None, D3D_FEATURE_LEVEL_11_0, &mut d).unwrap();
            let d = d.unwrap();
            let nova = |nega| {
                *NEGA.lock().unwrap() = nega;
                CONTA.fetch_add(1, SeqCst);
                Cadeia::nova(IDXGISwapChain3::from_raw((&raw const objeto).cast_mut().cast()), d.clone(), fabrica_do_sistema())
            };
            let c = nova(HRESULT(0)).unwrap();
            assert_eq!(c.cast::<IDXGISwapChain1>().unwrap().cast::<IDXGISwapChain4>().unwrap().as_raw(), c.as_raw());
            let x = DXGI_HDR_METADATA_HDR10 { RedPrimary: [34000, 16000], MaxMasteringLuminance: 1000, MaxFrameAverageLightLevel: 400, ..Default::default() };
            let b = std::slice::from_raw_parts((&raw const x).cast::<u8>(), size_of_val(&x));
            for r in [HRESULT(0), DXGI_ERROR_INVALID_CALL] {
                *RESPOSTA.lock().unwrap() = r;
                for (t, m) in [(DXGI_HDR_METADATA_TYPE_HDR10, Some(b)), (DXGI_HDR_METADATA_TYPE_NONE, None)] {
                    assert_eq!(c.SetHDRMetaData(t, m).map_or_else(|e| e.code(), |()| HRESULT(0)), r);
                    assert_eq!(CHEGOU.lock().unwrap().pop(), Some((t.0, m.map_or(0, |m| m.len() as u32), m.unwrap_or_default().to_vec())));
                }
            }
            drop(c);
            assert_eq!(CONTA.load(SeqCst), 0, "a cadeia do sistema ficou presa ou foi solta demais");

            assert_eq!(nova(E_OUTOFMEMORY).unwrap_err().code(), E_OUTOFMEMORY);
            assert_eq!(CONTA.load(SeqCst), 0);

            let c = nova(E_NOINTERFACE).unwrap();
            let eu: IUnknown = c.cast().unwrap();
            assert!(c.downgrade().unwrap().upgrade().is_none(), "a referência fraca devolveu a recusada");
            let fraca: IUnknown = c.cast::<IDXGISwapChain3>().unwrap().downgrade().unwrap().upgrade().unwrap().cast().unwrap();
            for o in [&eu, &fraca, &c.cast::<IDXGISwapChain3>().unwrap().cast().unwrap()] {
                assert_eq!(o.cast::<IDXGISwapChain4>().unwrap_err().code(), E_NOINTERFACE);
                assert_eq!(o.cast::<IDXGISwapChain3>().unwrap().as_raw(), c.as_raw());
            }
            assert_eq!(c.cast::<IDXGISwapChain4>().unwrap_err().code(), E_NOINTERFACE);
            drop((c, eu, fraca));
            assert_eq!(CONTA.load(SeqCst), 0);
        }
        assert_eq!(crate::vivos(), antes);
    }

    static AVISOS: Mutex<Vec<usize>> = Mutex::new(Vec::new());
    unsafe extern "system" fn registra(_: *mut c_void, e: HANDLE, c: *mut u32) -> HRESULT {
        AVISOS.lock().unwrap().push(e.0 as usize);
        // SAFETY: lugar de quem chama.
        unsafe { *c = 77 };
        *RESPOSTA.lock().unwrap()
    }
    unsafe extern "system" fn esquece(_: *mut c_void, c: u32) -> HRESULT {
        AVISOS.lock().unwrap().push(c as usize);
        *RESPOSTA.lock().unwrap()
    }

    #[test]
    fn aviso_de_placa_chega_ao_sistema_e_so_se_ele_o_tem() {
        let _um = crate::UM_POR_VEZ.lock().unwrap_or_else(|e| e.into_inner());
        let antes = crate::vivos();
        let nossa = |hosp: &IDXGIFactory6| -> Result<IDXGIFactory7> { criar(|g, s| nova(Ok(hosp.clone()), g, s)) };
        let hosp = fabrica_do_sistema();
        com_tabela(hosp.as_raw(), envelhecer::<IDXGIFactory7_Vtbl>(hosp.as_raw(), &FABRICA_NOVA, 0, E_NOINTERFACE), || {
            assert_eq!(nossa(&hosp).unwrap_err().code(), E_NOINTERFACE);
            let f: IDXGIFactory6 = criar(|g, s| nova(Ok(hosp.clone()), g, s)).unwrap();
            let fraca = f.downgrade().unwrap().upgrade().unwrap();
            assert_eq!(fraca.cast::<IDXGIFactory7>().unwrap_err().code(), E_NOINTERFACE);
            for o in [f.cast::<IUnknown>().unwrap(), fraca.cast().unwrap(), f.cast::<IDXGIFactory1>().unwrap().cast().unwrap()] {
                assert_eq!(o.cast::<IDXGIFactory7>().unwrap_err().code(), E_NOINTERFACE);
                assert_eq!(o.cast::<IDXGIFactory6>().unwrap().as_raw(), f.as_raw());
            }
        });
        com_tabela(hosp.as_raw(), envelhecer::<IDXGIFactory7_Vtbl>(hosp.as_raw(), &FABRICA_NOVA, 0, E_OUTOFMEMORY), || {
            assert_eq!(criar::<IDXGIFactory6>(|g, s| nova(Ok(hosp.clone()), g, s)).unwrap_err().code(), E_OUTOFMEMORY);
        });
        CERTAS.lock().unwrap().clear();
        if hosp.cast::<IDXGIFactory7>().is_err() {
            println!("este sistema não tem IDXGIFactory7: só a recusa foi provada");
            return;
        }
        let espia = |t: &mut IDXGIFactory7_Vtbl| (t.RegisterAdaptersChangedEvent, t.UnregisterAdaptersChangedEvent) = (registra, esquece);
        com_tabela(hosp.as_raw(), espia, || {
            let f = nossa(&hosp).unwrap();
            // SAFETY: o sistema aqui é o espião, que só anota.
            unsafe {
                *RESPOSTA.lock().unwrap() = HRESULT(0);
                assert_eq!(f.RegisterAdaptersChangedEvent(HANDLE(0x1234 as _)).unwrap(), 77);
                f.UnregisterAdaptersChangedEvent(77).unwrap();
                *RESPOSTA.lock().unwrap() = DXGI_ERROR_INVALID_CALL;
                assert_eq!(f.RegisterAdaptersChangedEvent(HANDLE(5 as _)).unwrap_err().code(), DXGI_ERROR_INVALID_CALL);
                assert_eq!(f.UnregisterAdaptersChangedEvent(6).unwrap_err().code(), DXGI_ERROR_INVALID_CALL);
            }
        });
        assert_eq!(*AVISOS.lock().unwrap(), [0x1234, 77, 5, 6]);
        assert_eq!(crate::vivos(), antes);
    }
}
