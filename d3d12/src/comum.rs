use std::ffi::c_void;
use std::mem::ManuallyDrop;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::time::{Duration, Instant};

use fruki_core::fruki_memory::FrukiHostMemory;
use fruki_contrato::{Conta, Protegida, Relogio};
use windows::Win32::Foundation::{E_NOTIMPL, E_UNEXPECTED, HANDLE, S_FALSE};
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::{
    DXGI_ERROR_DEVICE_REMOVED, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, DXGI_MEMORY_SEGMENT_GROUP_NON_LOCAL, DXGI_QUERY_VIDEO_MEMORY_INFO, IDXGIAdapter3,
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

/// Uma fila só nossa, com a cerca que diz até onde a placa chegou nela.
///
/// O sinal pode falhar depois de a lista já ter ido: a placa trabalha e a cerca
/// não vai contar. Por isso o que falta sinalizar é lembrado e tentado de novo.
pub struct Marco {
    disp: ID3D12Device,
    pub fila: ID3D12CommandQueue,
    pub cerca: ID3D12Fence,
    /// O valor da última lista enviada.
    pub enviado: u64,
    sinalizado: u64,
}

impl Marco {
    pub fn novo(disp: &ID3D12Device, fila: ID3D12CommandQueue) -> Result<Self> {
        // SAFETY: cerca nova num dispositivo vivo.
        Ok(Self { disp: disp.clone(), fila, cerca: unsafe { disp.CreateFence(0, D3D12_FENCE_FLAG_NONE) }?, enviado: 0, sinalizado: 0 })
    }
    /// Com erro a lista foi assim mesmo, e vale `enviado`.
    pub fn enviar(&mut self, lista: ID3D12CommandList) -> Result<()> {
        // SAFETY: quem chama guarda o que a lista usa até `enviado` passar.
        unsafe { self.fila.ExecuteCommandLists(&[Some(lista)]) };
        self.enviado += 1;
        self.sinalizar()
    }
    /// Põe na fila o sinal que ficou devendo.
    pub fn sinalizar(&mut self) -> Result<()> {
        if self.sinalizado < self.enviado {
            // SAFETY: fila e cerca vivas.
            unsafe { self.fila.Signal(&self.cerca, self.enviado) }?;
            self.sinalizado = self.enviado;
        }
        Ok(())
    }
    /// Até onde a placa terminou.
    pub fn ate(&self) -> Result<u64> {
        // SAFETY: consultas.
        unsafe {
            let v = self.cerca.GetCompletedValue();
            if v != u64::MAX {
                return Ok(v);
            }
            // Dispositivo perdido: a cerca pula para o fim sem nada ter terminado.
            self.disp.GetDeviceRemovedReason()?;
        }
        Err(DXGI_ERROR_DEVICE_REMOVED.into())
    }
    pub fn esperar(&mut self, valor: u64) -> Result<()> {
        if self.ate()? >= valor {
            return Ok(());
        }
        self.sinalizar()?;
        // SAFETY: sem evento, a chamada só volta com a cerca no valor.
        unsafe { self.cerca.SetEventOnCompletion(valor, HANDLE::default()) }?;
        // Perder o dispositivo também acorda quem espera.
        if self.ate()? >= valor { Ok(()) } else { Err(E_UNEXPECTED.into()) }
    }
    /// Se a placa largou tudo ou o sistema confirma que o dispositivo se perdeu.
    /// Pergunta até [`ESPERA_AO_SOLTAR`], em vez de pedir um aviso: a cerca pode
    /// nunca andar, e um evento teria de viver tanto quanto ela.
    fn largou(&mut self) -> bool {
        let fim = Instant::now() + ESPERA_AO_SOLTAR;
        loop {
            let _ = self.sinalizar();
            // SAFETY: consulta.
            if self.ate().is_ok_and(|v| v >= self.enviado) || unsafe { self.disp.GetDeviceRemovedReason() }.is_err() {
                return true;
            }
            if Instant::now() >= fim {
                return false;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }
    /// Solta `uso`, que é tudo o que as listas enviadas tocam, depois de a placa
    /// acabar ou de o sistema confirmar que o dispositivo se perdeu. Sem nenhuma
    /// das duas provas no prazo fica preso para sempre, e [`retidas`] conta.
    pub fn soltar<T>(&mut self, uso: T) {
        if !self.largou() {
            RETIDAS.fetch_add(1, Relaxed);
            std::mem::forget((uso, self.fila.clone(), self.cerca.clone()));
        }
    }
}

/// Mais que os 2 s em que o Windows costuma dar uma placa travada por perdida:
/// se ela se perder, dá tempo de saber.
const ESPERA_AO_SOLTAR: Duration = Duration::from_millis(if cfg!(test) { 500 } else { 5000 });

static RETIDAS: AtomicUsize = AtomicUsize::new(0);

/// Quantas vezes a Fruki preferiu prender memória a soltá-la sem prova de que a
/// placa a largou. O normal é zero; cada uma dura até o fim do programa.
pub fn retidas() -> usize {
    RETIDAS.load(Relaxed)
}

/// Envia `lista` e só volta com a placa parada. Num erro sem prova disso, `uso`,
/// que é tudo o que ela toca, fica preso: veja [`retidas`].
pub fn executar<T>(disp: &ID3D12Device, fila: &ID3D12CommandQueue, lista: &ID3D12GraphicsCommandList, uso: T) -> Result<T> {
    let cru = lista.cast()?;
    let mut m = Marco::novo(disp, fila.clone())?;
    match m.enviar(cru).and_then(|()| m.esperar(m.enviado)) {
        Ok(()) => Ok(uso),
        Err(e) => {
            m.soltar((uso, lista.clone()));
            Err(e)
        }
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

/// Guarda apenas a maior interface realmente obtida do sistema. A cadeia
/// D3D12 é de herança simples: o tipo mais alto já contém os métodos dos
/// anteriores. Começa no topo: um QI basta no host moderno; só desce quando
/// recebe E_NOINTERFACE, nunca quando outra falha pede atenção.
macro_rules! niveis_hospedeiro {
    ($enum:ident, $base:literal; $( $nivel:literal => $var:ident($i:ident) ),+ $(,)?) => {
        pub(crate) enum $enum {
            Base,
            $( $var($i), )+
        }
        impl $enum {
            pub fn negociar(h: &impl ::windows::core::Interface) -> ::windows::core::Result<Self> {
                $( match h.cast::<$i>() {
                    Ok(h) => return Ok(Self::$var(h)),
                    Err(e) if e.code() == ::windows::Win32::Foundation::E_NOINTERFACE => {},
                    Err(e) => return Err(e),
                } )+
                Ok(Self::Base)
            }
            pub fn nivel(&self) -> usize {
                match self {
                    Self::Base => $base,
                    $( Self::$var(_) => $nivel, )+
                }
            }
        }
    };
}

/// Empresta o prefixo tipado de todas as variantes aceitas, por Deref da
/// própria hierarquia da crate windows, sem QI, AddRef nem conversão crua.
macro_rules! prefixos_hospedeiro {
    ($enum:ident; $( $tipo:ident [ $($var:ident),+ ] ),+ $(,)?) => {
        impl $enum {
            $( pub fn $tipo(&self) -> Option<&$tipo> {
                match self {
                    $( Self::$var(h) => Some(h), )+
                    _ => None,
                }
            } )+
        }
    };
}

/// Cada nível recusado tem sua própria expansão (e portanto suas próprias
/// tabelas OnceLock). O nível de um objeto não pode alterar as tabelas que
/// outro objeto já está usando. Vale também para a `IFruki`, que dispositivo,
/// lista e cerca têm.
macro_rules! sem_interfaces_acima {
    ($obj:expr, $vt:ty, $iids:expr, $nivel:expr, $base:literal, $topo:literal; $($n:literal),+ $(,)?) => {{
        let obj = $obj;
        match $nivel {
            $( $n => {
                let obj = sem_interfaces!(obj, $vt, &$iids[$n - $base..]);
                let fruki: $crate::comum::IFruki = obj.cast()?;
                sem_interfaces!(@tabela fruki, $crate::comum::IFruki_Vtbl, &$iids[$n - $base..]);
                obj
            } )+
            $topo => obj,
            _ => return Err(::windows::Win32::Foundation::E_UNEXPECTED.into()),
        }
    }};
}

/// Num sistema que não tem as interfaces `$iids`, faz o objeto recém-criado
/// recusá-las também: a estrutura gerada responderia por todas as que declara.
/// Vale para a interface e a identidade; os objetos do DXGI não têm `IFruki`. A
/// referência fraca da crate windows também consulta pela identidade.
macro_rules! sem_interfaces {
    ($obj:expr, $vt:ty, $iids:expr) => {{
        let obj = $obj;
        let eu: ::windows::core::IUnknown = obj.cast()?;
        sem_interfaces!(@tabela obj, $vt, $iids);
        sem_interfaces!(@tabela eu, ::windows::core::IInspectable_Vtbl, $iids);
        obj
    }};
    (@tabela $o:ident, $vt:ty, $iids:expr) => {{
        type Consulta = unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> ::windows::core::HRESULT;
        static TABELA: ::std::sync::OnceLock<(Consulta, $vt)> = ::std::sync::OnceLock::new();
        unsafe extern "system" fn consulta(eu: *mut c_void, riid: *const GUID, s: *mut *mut c_void) -> ::windows::core::HRESULT {
            // SAFETY: argumentos do programa, conforme o contrato de `QueryInterface`.
            unsafe {
                if !riid.is_null() && !s.is_null() && $iids.contains(&*riid) {
                    *s = ::std::ptr::null_mut();
                    return ::windows::Win32::Foundation::E_NOINTERFACE;
                }
                (TABELA.get().expect("tabela pronta antes do objeto").0)(eu, riid, s)
            }
        }
        // SAFETY: a primeira palavra de uma interface é a tabela dela, e o
        // objeto ainda é só nosso; toda tabela começa pela de `IUnknown`.
        unsafe {
            let lugar = $o.as_raw().cast::<*const $vt>();
            *lugar = &TABELA.get_or_init(|| {
                let mut t: $vt = ::std::ptr::read(*lugar);
                let base = (&raw mut t).cast::<::windows::core::IUnknown_Vtbl>();
                let gerada = (*base).QueryInterface;
                (*base).QueryInterface = consulta;
                (gerada, t)
            }).1;
        }
    }};
}

/// Recusa criar o que não temos como embrulhar, sem deixar lixo na saída.
pub(crate) fn recusar(s: *mut *mut c_void) -> Result<()> {
    if !s.is_null() {
        // SAFETY: lugar de um ponteiro, do programa.
        unsafe { *s = std::ptr::null_mut() };
    }
    Err(E_NOTIMPL.into())
}
