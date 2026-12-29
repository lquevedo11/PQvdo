use std::ffi::c_void;
use std::mem::ManuallyDrop;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};

use fruki_core::fruki_memory::FrukiHostMemory;
use fruki_contrato::{Conta, Protegida, Relogio};
use windows::Win32::Foundation::S_FALSE;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::{
    DXGI_MEMORY_SEGMENT_GROUP_LOCAL, DXGI_MEMORY_SEGMENT_GROUP_NON_LOCAL, DXGI_QUERY_VIDEO_MEMORY_INFO, IDXGIAdapter3,
};
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::core::{Error, GUID, HRESULT, IUnknown, IUnknown_Vtbl, Interface, Result, interface};

/// O que todos os objetos de um dispositivo dividem.
pub(crate) struct Nucleo {
    pub hosp: ID3D12Device,
    pub placa: Option<IDXGIAdapter3>,
    pub unificada: bool,
    pub politica: Protegida,
    /// Gráficos, computação e cópia.
    pub relogios: Mutex<[Relogio; 3]>,
}

impl Nucleo {
    pub fn conta(&self) -> Conta {
        let ler = |grupo| {
            let mut i = DXGI_QUERY_VIDEO_MEMORY_INFO::default();
            // SAFETY: consulta que preenche a nossa estrutura.
            let ok = self.placa.as_ref().is_some_and(|p| unsafe { p.QueryVideoMemoryInfo(0, grupo, &mut i) }.is_ok());
            if ok { (i.Budget, i.CurrentUsage) } else { (0, 0) }
        };
        let (orcamento, usado) = ler(DXGI_MEMORY_SEGMENT_GROUP_LOCAL);
        let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
        // SAFETY: consulta que preenche a nossa estrutura.
        let pc = unsafe { GlobalMemoryStatusEx(&mut m) }.is_ok().then_some(FrukiHostMemory {
            physical_total: m.ullTotalPhys,
            physical_free: m.ullAvailPhys,
            commit_limit: m.ullTotalPageFile,
            commit_free: m.ullAvailPageFile,
        });
        let (orcamento_pc, usado_pc) = ler(DXGI_MEMORY_SEGMENT_GROUP_NON_LOCAL);
        Conta { orcamento, usado, orcamento_pc, usado_pc, unificada: self.unificada, pc }
    }
}

static VIVOS: AtomicUsize = AtomicUsize::new(0);

/// Quantos objetos nossos o programa ainda segura.
pub fn vivos() -> usize {
    VIVOS.load(Relaxed)
}

pub(crate) fn novo_id() -> u64 {
    static ID: AtomicU64 = AtomicU64::new(1);
    ID.fetch_add(1, Relaxed)
}

pub(crate) struct Vivo;
impl Vivo {
    pub fn novo() -> Self {
        VIVOS.fetch_add(1, Relaxed);
        Self
    }
}
impl Drop for Vivo {
    fn drop(&mut self) {
        VIVOS.fetch_sub(1, Relaxed);
    }
}

/// O objeto do sistema atrás de um nosso, sem contar referência. Só os nossos
/// respondem, e é por aqui que passa o que chega com tipo genérico.
#[interface("7b1f0c52-93de-4e0a-8f43-5d2a6c1be974")]
pub(crate) unsafe trait IFruki: IUnknown {
    fn Hospedeiro(&self) -> *mut c_void;
}

pub(crate) fn hospedeiro_de(o: &IUnknown) -> *mut c_void {
    // SAFETY: a interface é só nossa e o ponteiro vive enquanto `o` viver.
    o.cast::<IFruki>().map_or(std::ptr::null_mut(), |f| unsafe { f.Hospedeiro() })
}

/// Entrega `obj` pela interface pedida. Sem lugar para escrever, o D3D12
/// responde que daria certo (`S_FALSE`).
pub(crate) fn entregar<T: Interface>(obj: T, riid: *const GUID, saida: *mut *mut c_void) -> Result<()> {
    if saida.is_null() {
        return Err(Error::from_hresult(S_FALSE));
    }
    // SAFETY: ponteiros do programa, conforme o contrato da API.
    unsafe { obj.query(riid, saida) }.ok()
}

/// Cria no sistema por uma função que escreve um ponteiro.
pub(crate) fn criar<T: Interface>(f: impl FnOnce(*const GUID, *mut *mut c_void) -> HRESULT) -> Result<T> {
    let mut p = std::ptr::null_mut();
    f(&T::IID, &mut p).ok()?;
    // SAFETY: o sistema devolveu uma referência nova desse tipo.
    Ok(unsafe { T::from_raw(p) })
}

/// Um ponteiro emprestado dentro de uma estrutura do D3D12.
pub(crate) fn emprestar<T: Interface>(p: *mut c_void) -> ManuallyDrop<Option<T>> {
    // SAFETY: mesma disposição de um ponteiro anulável; `ManuallyDrop` não solta.
    unsafe { std::mem::transmute_copy(&p) }
}

/// Chama um método do objeto do sistema pela tabela, com os argumentos crus.
macro_rules! no_hosp {
    ($h:expr, $m:ident $(, $a:expr)*) => {{
        let h = &$h;
        #[allow(unused_unsafe)]
        // SAFETY: objeto vivo do sistema; os argumentos são os do programa,
        // com os objetos já trocados pelos do sistema.
        unsafe { (::windows::core::Interface::vtable(h).$m)(::windows::core::Interface::as_raw(h) $(, $a)*) }
    }};
}

/// O ponteiro do sistema de um argumento `Ref`; nulo continua nulo.
macro_rules! cru {
    ($r:expr, $t:ty) => {
        $r.as_ref().map_or(::std::ptr::null_mut(), |o| {
            #[allow(unused_unsafe)]
            // SAFETY: o programa só tem objetos feitos por este runtime.
            let nosso: &$t = unsafe { ::windows::core::AsImpl::as_impl(o) };
            ::windows::core::Interface::as_raw(&nosso.hosp)
        })
    };
}

/// A descrição de um pipeline com a assinatura trocada pela do sistema.
macro_rules! com_raiz {
    ($d:expr) => {{
        #[allow(unused_unsafe)]
        // SAFETY: descrição do programa. Cópia de bits: o `clone` contaria uma
        // referência que ninguém solta.
        let mut d = unsafe { $d.read() };
        d.pRootSignature = $crate::comum::emprestar(cru!(d.pRootSignature, $crate::recurso::Assinatura));
        d
    }};
}

/// Os métodos que todo filho do dispositivo tem.
macro_rules! filho {
    ($imp:ident $(, $pagina:ident)?) => {
        impl ID3D12Object_Impl for $imp {
            fn GetPrivateData(&self, g: *const GUID, n: *mut u32, d: *mut c_void) -> Result<()> {
                no_hosp!(*como_objeto(&self.hosp), GetPrivateData, g, n, d).ok()
            }
            fn SetPrivateData(&self, g: *const GUID, n: u32, d: *const c_void) -> Result<()> {
                no_hosp!(*como_objeto(&self.hosp), SetPrivateData, g, n, d).ok()
            }
            fn SetPrivateDataInterface(&self, g: *const GUID, d: Ref<IUnknown>) -> Result<()> {
                let d = d.as_ref().map_or(::std::ptr::null_mut(), |d| d.as_raw());
                no_hosp!(*como_objeto(&self.hosp), SetPrivateDataInterface, g, d).ok()
            }
            fn SetName(&self, nome: &PCWSTR) -> Result<()> {
                no_hosp!(*como_objeto(&self.hosp), SetName, *nome).ok()
            }
        }
        impl ID3D12DeviceChild_Impl for $imp {
            fn GetDevice(&self, riid: *const GUID, saida: *mut *mut c_void) -> Result<()> {
                $crate::comum::entregar(self.disp.clone(), riid, saida)
            }
        }
        impl $crate::comum::IFruki_Impl for $imp {
            unsafe fn Hospedeiro(&self) -> *mut c_void {
                self.hosp.as_raw()
            }
        }
        $(impl $pagina for $imp {})?
    };
}

/// Todo objeto do D3D12 é um `ID3D12Object` no mesmo ponteiro.
pub(crate) fn como_objeto<T: Interface>(o: &T) -> &ID3D12Object {
    // SAFETY: herança simples: a tabela de `T` começa pela de `ID3D12Object`.
    unsafe { std::mem::transmute(o) }
}

/// Troca métodos na tabela de um objeto recém-criado. Em C++, um método que
/// devolve estrutura recebe o lugar dela e devolve esse mesmo ponteiro em
/// `rax`; as tabelas geradas pela crate `windows` não devolvem nada, e um
/// programa em C++ leria lixo.
macro_rules! com_retorno {
    ($obj:expr, $i:ident, $vt:ident, $($($m:ident).+($($a:ident: $t:ty),*) -> $r:ty),+) => {{
        // A tabela gerada e a corrigida.
        static TABELAS: ::std::sync::OnceLock<($vt, $vt)> = ::std::sync::OnceLock::new();
        let obj: $i = $obj;
        let tabelas = TABELAS.get_or_init(|| {
            // SAFETY: cópias de uma tabela de ponteiros de função.
            let gerada: $vt = unsafe { ::std::ptr::read(::windows::core::Interface::vtable(&obj)) };
            let mut certa: $vt = unsafe { ::std::ptr::read(&gerada) };
            $({
                unsafe extern "system" fn f(eu: *mut c_void, r: *mut $r $(, $a: $t)*) -> *mut $r {
                    let gerada = &TABELAS.get().expect("tabela pronta antes do objeto").0;
                    // SAFETY: os mesmos argumentos, para o mesmo objeto.
                    unsafe { (gerada.$($m).+)(eu, r $(, $a)*) };
                    r
                }
                // SAFETY: a mesma convenção; só muda o que fica em `rax`.
                certa.$($m).+ = unsafe { ::std::mem::transmute(f as *const c_void) };
            })+
            (gerada, certa)
        });
        // SAFETY: a primeira palavra do objeto é a tabela, e ele ainda é só nosso.
        unsafe { *obj.as_raw().cast::<*const $vt>() = &tabelas.1 };
        obj
    }};
}
