//! Variáveis por thread (TLS) de um módulo nosso, pela seção ".tls Section" do
//! "PE Format". O Windows só dá um bloco por thread a quem ele mesmo carregou;
//! então o executável reserva o começo do bloco dele e o empresta ao módulo, com
//! o índice dele. O Windows cria, copia e solta os blocos; nós só pomos o modelo
//! do módulo em cada thread nova e repassamos os avisos.
//!
//! Para a reserva começar no byte 0, o `_tls_used` é nosso, e não o da CRT: é o
//! que a especificação manda fazer a quem usa TLS com o linker da Microsoft. As
//! seções `.CRT$XLA` a `.CRT$XLZ` são onde a CRT e o Rust põem os avisos deles;
//! isso é convenção das ferramentas, e por isso `hospedeiro` confere o resultado.

use std::cell::Cell;
use std::ffi::c_void;
use std::mem::offset_of;
use std::ptr::null_mut;
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};

use windows::Win32::System::Diagnostics::Debug::{IMAGE_DIRECTORY_ENTRY_TLS, IMAGE_NT_HEADERS64};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemServices::{
    DLL_PROCESS_ATTACH, DLL_PROCESS_DETACH, DLL_THREAD_ATTACH, DLL_THREAD_DETACH, IMAGE_DOS_HEADER,
};

use crate::pe::{Erro, Tls};

// shortcut: um módulo por vez e tamanho fixo; cada thread do processo paga por ele.
const RESERVA: usize = 64 * 1024;
const ALINHAR: u32 = 64;

#[repr(C, align(64))]
struct Reserva([u8; RESERVA]);

type Aviso = unsafe extern "system" fn(*mut c_void, u32, *mut c_void);

/// `IMAGE_TLS_DIRECTORY64`, com ponteiros para o linker preencher.
#[repr(C)]
#[derive(Clone, Copy, PartialEq)]
struct Diretorio {
    inicio: *const Reserva,
    fim: *const u8,
    indice: *const u32,
    avisos: *const Option<Aviso>,
    zeros: u32,
    alinhamento: u32,
}
// SAFETY: endereços fixos da imagem.
unsafe impl Sync for Diretorio {}

// `static mut` só para as seções saírem graváveis, como as do compilador.
#[used]
#[unsafe(link_section = ".tls")]
static mut INICIO: Reserva = Reserva([0; RESERVA]);
#[used]
#[unsafe(link_section = ".tls$ZZZ")]
static mut FIM: u8 = 0;
#[used]
#[unsafe(link_section = ".CRT$XLA")]
static ANTES: Option<Aviso> = None;
/// O primeiro de todos: o módulo tem o bloco dele antes de qualquer outro aviso,
/// e perde o dele antes de o Rust soltar as variáveis da thread.
#[used]
#[unsafe(link_section = ".CRT$XLAF")]
static NOSSO: Option<Aviso> = Some(aviso);
#[used]
#[unsafe(link_section = ".CRT$XLZ")]
static DEPOIS: Option<Aviso> = None;
#[used]
#[unsafe(export_name = "_tls_index")]
static mut INDICE: u32 = 0;
#[used]
#[unsafe(export_name = "_tls_used")]
static DIRETORIO: Diretorio = Diretorio {
    inicio: &raw const INICIO,
    fim: &raw const FIM,
    indice: &raw const INDICE,
    avisos: (&raw const ANTES).wrapping_add(1),
    zeros: 0,
    alinhamento: 7 << 20, // IMAGE_SCN_ALIGN_64BYTES
};

/// Acha a variável `FIO` dentro do modelo do executável.
const MARCA: [u64; 4] = [0x9d3f_61c8_a75e_02b4, 0x4be0_97d2_1c86_f35a, 0xe218_5fa6_c04b_7d93, 0x36a9_c40d_8e72_1bf5];

#[repr(C)]
struct Fio {
    marca: [u64; 4],
    inicial: Cell<bool>,
    /// Nasceu com o módulo carregado: conta em `vivas`.
    contada: Cell<bool>,
    /// O módulo soube dela.
    avisada: Cell<bool>,
}

thread_local! {
    static FIO: Fio = const { Fio { marca: MARCA, inicial: Cell::new(false), contada: Cell::new(false), avisada: Cell::new(false) } };
}

#[derive(Clone, Copy)]
struct Ativo {
    base: usize,
    tls: Tls,
    comecou: bool,
}

struct Estado {
    ocupada: bool,
    ativo: Option<Ativo>,
    /// Threads criadas depois da inicial e ainda não terminadas.
    vivas: usize,
}

static ESTADO: Mutex<Estado> = Mutex::new(Estado { ocupada: false, ativo: None, vivas: 0 });

// Nunca fica preso durante um aviso do módulo, que pode esperar por outra thread.
fn estado() -> MutexGuard<'static, Estado> {
    ESTADO.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A distância de `FIO` ao começo do bloco, se o executável foi ligado como se
/// espera. O diretório lido é o que o Windows usou, e não o que nós escrevemos.
fn hospedeiro() -> Result<usize, Erro> {
    static ACHADO: OnceLock<Option<usize>> = OnceLock::new();
    let achar = || {
        // SAFETY: os cabeçalhos do próprio executável, que o Windows carregou, e o
        // modelo de TLS que o diretório deles descreve.
        unsafe {
            let base = GetModuleHandleW(None).ok()?.0.cast::<u8>().cast_const();
            let nt = base.add((*base.cast::<IMAGE_DOS_HEADER>()).e_lfanew as usize).cast::<IMAGE_NT_HEADERS64>();
            let dir = (*nt).OptionalHeader.DataDirectory[usize::from(IMAGE_DIRECTORY_ENTRY_TLS.0)];
            if dir.VirtualAddress == 0 || (dir.Size as usize) < size_of::<Diretorio>() {
                return None;
            }
            let d = base.add(dir.VirtualAddress as usize).cast::<Diretorio>().read_unaligned();
            // O linker pode trocar o alinhamento pelo da seção, que não é menor.
            if (Diretorio { alinhamento: DIRETORIO.alinhamento, ..d }) != DIRETORIO || d.alinhamento >> 20 & 15 < 7 {
                return None;
            }
            // O nosso aviso é o primeiro, e o nulo que acaba a lista é o último.
            let mut p = d.avisos;
            while (*p).is_some() {
                p = p.add(1);
            }
            if !std::ptr::eq(d.avisos, &raw const NOSSO) || !std::ptr::eq(p, &raw const DEPOIS) {
                return None;
            }
            let inicio = d.inicio.cast::<u8>();
            let modelo = std::slice::from_raw_parts(inicio, d.fim as usize - inicio as usize);
            let marca: [u8; 32] = std::mem::transmute(MARCA);
            let mut onde = modelo.windows(32).enumerate().filter(|(_, m)| *m == marca).map(|(i, _)| i);
            onde.next().filter(|&i| i >= RESERVA && onde.next().is_none())
        }
    };
    ACHADO.get_or_init(achar).ok_or(Erro::SemSuporte("TLS: este executável não foi ligado com a reserva da Fruki"))
}

/// O começo do bloco desta thread.
fn bloco(desloc: usize) -> *mut u8 {
    FIO.with(|f| (&raw const *f).cast::<u8>().wrapping_sub(desloc + offset_of!(Fio, marca)).cast_mut())
}

impl Ativo {
    fn em(&self, rva: u32) -> *mut u8 {
        (self.base + rva as usize) as *mut u8
    }

    /// Põe o modelo do módulo no bloco desta thread.
    ///
    /// # Safety
    /// O módulo está mapeado, e a thread ainda não usou as variáveis dele.
    unsafe fn encher(&self) -> Result<(), Erro> {
        let b = bloco(hospedeiro()?);
        if !(b as usize).is_multiple_of(self.tls.alinhar as usize) {
            return Err(Erro::SemSuporte("TLS: o Windows não alinhou o bloco como o diretório pede"));
        }
        let (dados, zeros) = (self.tls.dados as usize, self.tls.zeros as usize);
        // SAFETY: `ler` conferiu a origem; `pedir`, que tudo cabe na reserva.
        unsafe {
            std::ptr::copy_nonoverlapping(self.em(self.tls.modelo), b, dados);
            b.add(dados).write_bytes(0, zeros);
        }
        Ok(())
    }

    /// Chama os avisos do módulo na ordem da lista, até o nulo.
    ///
    /// # Safety
    /// O módulo está mapeado e já pode executar.
    unsafe fn avisar(&self, por: u32) {
        if self.tls.avisos == 0 {
            return;
        }
        let mut p = self.em(self.tls.avisos).cast::<Option<Aviso>>();
        // SAFETY: `ligar` conferiu a lista, que é do módulo.
        unsafe {
            while let Some(f) = *p {
                f(self.base as *mut c_void, por, null_mut());
                p = p.add(1);
            }
        }
    }
}

/// O Windows chama isto em cada thread, com a trava do carregador dele.
unsafe extern "system" fn aviso(_: *mut c_void, por: u32, _: *mut c_void) {
    match por {
        DLL_PROCESS_ATTACH => FIO.with(|f| f.inicial.set(true)),
        DLL_THREAD_ATTACH => {
            let ativo = {
                let mut e = estado();
                e.vivas += 1;
                e.ativo
            };
            FIO.with(|f| f.contada.set(true));
            let Some(a) = ativo else { return };
            // SAFETY: com esta thread contada, `encerrar` não solta o módulo.
            unsafe {
                if let Err(e) = a.encher() {
                    // Seguir daria ao módulo variáveis erradas, e não há a quem recusar.
                    eprintln!("ERRO: numa thread nova: {e}");
                    std::process::abort();
                }
                if a.comecou {
                    FIO.with(|f| f.avisada.set(true));
                    a.avisar(por);
                }
            }
        }
        DLL_THREAD_DETACH => {
            let ativo = estado().ativo;
            if let Some(a) = ativo.filter(|_| FIO.with(|f| f.avisada.replace(false))) {
                // SAFETY: como acima.
                unsafe { a.avisar(por) };
            }
            if FIO.with(|f| f.contada.replace(false)) {
                estado().vivas -= 1;
            }
        }
        // As outras threads já acabaram, talvez com a trava na mão: não esperar.
        DLL_PROCESS_DETACH => {
            let ativo = ESTADO.try_lock().ok().and_then(|mut e| e.ativo.take());
            if let Some(a) = ativo.filter(|a| a.comecou) {
                // SAFETY: o módulo ainda está mapeado.
                unsafe { a.avisar(por) };
            }
        }
        _ => {}
    }
}

/// O direito de um módulo à reserva. Volta no `Drop` de quem não chegou a rodar.
pub struct Vaga {
    tls: Tls,
    presa: bool,
}

impl Vaga {
    /// Antes de haver memória para o módulo.
    pub fn pedir(tls: Tls) -> Result<Self, Erro> {
        hospedeiro()?;
        if tls.dados as usize + tls.zeros as usize > RESERVA {
            return Err(Erro::SemSuporte("TLS de mais de 64 KiB por thread"));
        }
        if tls.alinhar > ALINHAR {
            return Err(Erro::SemSuporte("TLS com alinhamento de mais de 64 bytes"));
        }
        let mut e = estado();
        if e.ocupada {
            return Err(Erro::SemSuporte("TLS em dois módulos ao mesmo tempo"));
        }
        so_a_inicial(&e)?;
        e.ocupada = true;
        Ok(Self { tls, presa: false })
    }

    /// Dá ao módulo o índice e, à thread inicial, o modelo.
    ///
    /// # Safety
    /// `base` é o módulo de `tls`, mapeado e relocado, até `encerrar` deixar soltar.
    pub unsafe fn ligar(&self, base: *mut c_void) -> Result<(), Erro> {
        let a = Ativo { base: base as usize, tls: self.tls, comecou: false };
        let mut e = estado();
        so_a_inicial(&e)?;
        // SAFETY: `ler` conferiu que o índice cai em dados graváveis; o nosso, o
        // Windows escreveu antes de o programa começar.
        unsafe {
            a.encher()?;
            a.em(self.tls.indice).cast::<u32>().write(INDICE);
        }
        e.ativo = Some(a);
        Ok(())
    }

    /// Avisa o módulo de que o processo começou, uma vez, antes da entrada dele.
    ///
    /// # Safety
    /// Roda código do módulo.
    pub unsafe fn comecar(&self) {
        let mut e = estado();
        if let Some(a) = e.ativo.as_mut().filter(|a| !a.comecou) {
            a.comecou = true;
            let a = *a;
            drop(e);
            FIO.with(|f| f.avisada.set(true));
            // SAFETY: de quem chama.
            unsafe { a.avisar(DLL_PROCESS_ATTACH) };
        }
    }

    /// `false`: o módulo não pode ser solto. Depois de rodar, ele pode ter criado
    /// uma thread que ainda não chegou ao primeiro aviso, e não há como saber;
    /// fica até o fim do processo, como um programa que o Windows carregou.
    pub fn encerrar(&mut self) -> bool {
        let mut e = estado();
        self.presa = e.ativo.is_some_and(|a| a.comecou || e.vivas != 0);
        if !self.presa {
            e.ativo = None;
        }
        !self.presa
    }
}

impl Drop for Vaga {
    fn drop(&mut self) {
        if !self.presa {
            estado().ocupada = false;
        }
    }
}

/// Uma thread que já existia não teria o modelo do módulo, e não há como dar.
fn so_a_inicial(e: &Estado) -> Result<(), Erro> {
    if e.vivas == 0 && FIO.with(|f| f.inicial.get()) {
        Ok(())
    } else {
        Err(Erro::SemSuporte("TLS com outras threads já criadas: carregar da inicial, antes delas"))
    }
}
