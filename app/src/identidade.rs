//! Quem o programa é e onde procura funções. O Windows só conhece o `fruki.exe`: sem isto o programa acharia os arquivos,
//! a linha de comando e os recursos dele, e um `GetProcAddress` escaparia da Fruki sem ninguém ver.

use std::ffi::{CStr, c_void};
use std::ops::Range;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::sync::OnceLock;

use fruki_carregador::Nome;
use windows::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, ERROR_INVALID_PARAMETER, ERROR_PROC_NOT_FOUND, SetLastError};

type Alca = *mut c_void;

/// As do Windows, com os ponteiros como o programa os dá.
mod do_windows {
    use super::Alca;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        pub fn GetModuleFileNameW(m: Alca, nome: *mut u16, n: u32) -> u32;
        pub fn GetModuleFileNameA(m: Alca, nome: *mut u8, n: u32) -> u32;
        pub fn GetModuleHandleW(nome: *const u16) -> Alca;
        pub fn GetModuleHandleA(nome: *const u8) -> Alca;
        pub fn GetModuleHandleExW(como: u32, nome: *const u16, m: *mut Alca) -> i32;
        pub fn GetModuleHandleExA(como: u32, nome: *const u8, m: *mut Alca) -> i32;
        pub fn GetProcAddress(m: Alca, nome: *const u8) -> Alca;
        pub fn RtlPcToFileHeader(pc: Alca, base: *mut Alca) -> Alca;
        pub fn WideCharToMultiByte(cp: u32, como: u32, de: *const u16, n: i32, para: *mut u8, cabem: i32, falta: *const u8, usou: *mut i32) -> i32;
    }
}

/// Com o zero no fim. A linha fica na memória para sempre: o programa recebe um ponteiro em que pode escrever.
struct Textos {
    caminho: Vec<u16>,
    caminho_a: Vec<u8>,
    linha: usize,
    linha_a: usize,
}

static TEXTOS: OnceLock<Textos> = OnceLock::new();
static FAIXA: OnceLock<Range<usize>> = OnceLock::new();

fn em_ansi(t: &[u16]) -> Vec<u8> {
    let n = t.len() as i32;
    // SAFETY: a primeira chamada só mede; a segunda escreve o que foi medido.
    unsafe {
        let cabem = do_windows::WideCharToMultiByte(0, 0, t.as_ptr(), n, std::ptr::null_mut(), 0, std::ptr::null(), std::ptr::null_mut());
        let mut b = vec![0; cabem.max(1) as usize];
        do_windows::WideCharToMultiByte(0, 0, t.as_ptr(), n, b.as_mut_ptr(), cabem, std::ptr::null(), std::ptr::null_mut());
        b
    }
}

/// Antes de carregar o módulo.
pub fn apresentar(exe: &Path) -> std::io::Result<()> {
    let exe = std::path::absolute(exe)?;
    let caminho: Vec<u16> = exe.as_os_str().encode_wide().chain([0]).collect();
    let linha: Vec<u16> = [34].into_iter().chain(exe.as_os_str().encode_wide()).chain([34, 0]).collect();
    let (caminho_a, linha_a) = (em_ansi(&caminho), em_ansi(&linha));
    let _ = TEXTOS.set(Textos { caminho, caminho_a, linha: linha.leak().as_mut_ptr() as usize, linha_a: linha_a.leak().as_mut_ptr() as usize });
    Ok(())
}

/// Antes de executar o módulo.
pub fn mapeado(faixa: Range<usize>) {
    let _ = FAIXA.set(faixa);
}

fn base() -> Option<Alca> {
    FAIXA.get().map(|f| f.start as Alca)
}

fn e_o_programa(m: Alca) -> Option<&'static Textos> {
    TEXTOS.get().filter(|_| m.is_null() || Some(m) == base())
}

/// A regra da folha de `GetModuleFileName`: o que não cabe é cortado, com o zero, e volta `n`.
unsafe fn copiar<T: Copy + Default>(de: &[T], para: *mut T, n: u32) -> u32 {
    let (inteiro, n) = (de.len(), n as usize);
    if n != 0 && para.is_null() {
        // SAFETY: só guarda o número.
        unsafe { SetLastError(ERROR_INVALID_PARAMETER) };
        return 0;
    }
    // SAFETY: quem chamou diz que cabem `n`.
    unsafe {
        if inteiro <= n {
            para.copy_from_nonoverlapping(de.as_ptr(), inteiro);
            return inteiro as u32 - 1;
        }
        if n != 0 {
            para.copy_from_nonoverlapping(de.as_ptr(), n - 1);
            para.add(n - 1).write(T::default());
        }
        SetLastError(ERROR_INSUFFICIENT_BUFFER);
    }
    n as u32
}

unsafe extern "system" fn arquivo_w(m: Alca, nome: *mut u16, n: u32) -> u32 {
    // SAFETY: os argumentos de quem chamou, aqui e nas seguintes.
    unsafe { e_o_programa(m).map_or_else(|| do_windows::GetModuleFileNameW(m, nome, n), |t| copiar(&t.caminho, nome, n)) }
}

unsafe extern "system" fn arquivo_a(m: Alca, nome: *mut u8, n: u32) -> u32 {
    unsafe { e_o_programa(m).map_or_else(|| do_windows::GetModuleFileNameA(m, nome, n), |t| copiar(&t.caminho_a, nome, n)) }
}

unsafe extern "system" fn modulo_w(nome: *const u16) -> Alca {
    unsafe { base().filter(|_| nome.is_null()).unwrap_or_else(|| do_windows::GetModuleHandleW(nome)) }
}

unsafe extern "system" fn modulo_a(nome: *const u8) -> Alca {
    unsafe { base().filter(|_| nome.is_null()).unwrap_or_else(|| do_windows::GetModuleHandleA(nome)) }
}

/// Só o pedido sem nome e sem marcas estranhas. Por endereço responde o Windows: quem pergunta assim costuma soltar a alça
/// depois, com `FreeLibraryAndExitThread`, e esta não é dele.
fn sem_nome(como: u32, nulo: bool, m: *mut Alca) -> Option<Alca> {
    base().filter(|_| nulo && !m.is_null() && matches!(como, 0..=2))
}

unsafe extern "system" fn modulo_ex_w(como: u32, nome: *const u16, m: *mut Alca) -> i32 {
    unsafe {
        let Some(b) = sem_nome(como, nome.is_null(), m) else { return do_windows::GetModuleHandleExW(como, nome, m) };
        m.write(b);
    }
    1
}

unsafe extern "system" fn modulo_ex_a(como: u32, nome: *const u8, m: *mut Alca) -> i32 {
    unsafe {
        let Some(b) = sem_nome(como, nome.is_null(), m) else { return do_windows::GetModuleHandleExA(como, nome, m) };
        m.write(b);
    }
    1
}

extern "system" fn linha_w() -> *mut u16 {
    TEXTOS.get().map_or(std::ptr::null_mut(), |t| t.linha as *mut u16)
}

extern "system" fn linha_a() -> *mut u8 {
    TEXTOS.get().map_or(std::ptr::null_mut(), |t| t.linha_a as *mut u8)
}

/// "The base address of the image that contains the PC value". O Windows só procura entre as que ele carregou; o programa
/// também é uma imagem mapeada, e a base dele é esta. É o que o `throw` com a CRT estática pergunta.
unsafe extern "system" fn de_que_modulo(pc: Alca, saida: *mut Alca) -> Alca {
    let r = unsafe { do_windows::RtlPcToFileHeader(pc, saida) };
    match base().filter(|_| r.is_null() && FAIXA.get().is_some_and(|f| f.contains(&(pc as usize)))) {
        Some(b) => {
            unsafe { saida.write(b) };
            b
        }
        None => r,
    }
}

/// A mesma resposta que o programa teria se importasse a função pela tabela.
unsafe extern "system" fn procurar(m: Alca, nome: *const u8) -> Alca {
    let mut b = [0u16; 260];
    // SAFETY: o tamanho é o da fatia.
    let n = unsafe { do_windows::GetModuleFileNameW(m, b.as_mut_ptr(), b.len() as u32) } as usize;
    if !m.is_null() && (1..b.len()).contains(&n) {
        let dll = String::from_utf16_lossy(&b[..n]).to_ascii_lowercase();
        let dll = dll.rsplit(['\\', '/']).next().unwrap_or_default();
        let f = match nome as usize {
            o @ 0..=0xffff => Some(Nome::Ordinal(o as u16)),
            // SAFETY: um nome acaba em zero.
            _ => unsafe { CStr::from_ptr(nome.cast()) }.to_str().ok().map(Nome::Texto),
        };
        if let Some(r) = f.and_then(|f| crate::programa::nosso(dll, f)) {
            if r.is_none() {
                // SAFETY: só guarda o número.
                unsafe { SetLastError(ERROR_PROC_NOT_FOUND) };
            }
            return r.unwrap_or(0) as Alca;
        }
    }
    // SAFETY: os argumentos de quem chamou.
    unsafe { do_windows::GetProcAddress(m, nome) }
}

/// As que respondem pelo programa, venham da `kernel32` ou de um conjunto de API.
pub fn nomes(dll: &str, f: &str) -> Option<u64> {
    if !matches!(dll, "kernel32.dll" | "kernelbase.dll" | "ntdll.dll") && !dll.starts_with("api-ms-win-core-") {
        return None;
    }
    let f = match f {
        "GetModuleFileNameW" => arquivo_w as *const c_void,
        "GetModuleFileNameA" => arquivo_a as *const c_void,
        "GetModuleHandleW" => modulo_w as *const c_void,
        "GetModuleHandleA" => modulo_a as *const c_void,
        "GetModuleHandleExW" => modulo_ex_w as *const c_void,
        "GetModuleHandleExA" => modulo_ex_a as *const c_void,
        "GetCommandLineW" => linha_w as *const c_void,
        "GetCommandLineA" => linha_a as *const c_void,
        "GetProcAddress" => procurar as *const c_void,
        "RtlPcToFileHeader" => de_que_modulo as *const c_void,
        _ => return None,
    };
    Some(f as u64)
}

#[cfg(test)]
mod provas {
    use super::*;

    /// Os estáticos são do processo: um teste só. O resto é provado com `prova/programa.cpp`, sozinho e carregado.
    #[test]
    fn responde_pelo_programa_e_deixa_o_resto_ao_windows() {
        let local = 0u8;
        let pc = (&raw const local) as Alca;
        let nulo = std::ptr::null_mut();
        // SAFETY: os endereços só são procurados, e as saídas são nossas.
        unsafe {
            let mut x = std::ptr::dangling_mut();
            assert_eq!((de_que_modulo(pc, &mut x), x), (nulo, nulo));
            let fruki = do_windows::GetModuleHandleW(std::ptr::null());
            assert_eq!(modulo_w(std::ptr::null()), fruki);
            apresentar(Path::new("C:\\p\\a.exe")).unwrap();
            mapeado(pc as usize..pc as usize + 1);
            assert_eq!((de_que_modulo(pc, &mut x), x), (pc, pc));
            assert_eq!((de_que_modulo(pc.byte_add(1), &mut x), x), (nulo, nulo));
            assert_eq!((de_que_modulo(nomes as Alca, &mut x), x), (fruki, fruki));
            assert_eq!(modulo_a(std::ptr::null()), pc);
            assert_eq!((modulo_ex_w(0, std::ptr::null(), &mut x), x), (1, pc));
            // Por endereço, e com marcas que não se combinam, é com o Windows.
            assert_eq!(modulo_ex_w(4, pc.cast(), &mut x), 0);
            assert_eq!(modulo_ex_w(3, std::ptr::null(), &mut x), 0);

            let certo: Vec<u16> = "C:\\p\\a.exe\0".encode_utf16().collect();
            for m in [nulo, pc] {
                let mut b = [7u16; 12];
                assert_eq!(arquivo_w(m, b.as_mut_ptr(), 11), 10);
                assert_eq!((&b[..11], b[11]), (&certo[..], 7));
            }
            let mut b = [7u8; 12];
            assert_eq!(arquivo_a(nulo, b.as_mut_ptr(), 10), 10);
            assert_eq!(&b, b"C:\\p\\a.ex\0\x07\x07");
            assert_eq!(arquivo_a(nulo, b.as_mut_ptr(), 0), 0);
            let mut b = [0u16; 300];
            assert!(arquivo_w(fruki, b.as_mut_ptr(), 300) > 10); // outro módulo é ele mesmo
            assert_eq!(CStr::from_ptr(linha_a().cast()), c"\"C:\\p\\a.exe\"");

            let dxgi = windows::Win32::System::LibraryLoader::LoadLibraryW(windows::core::w!("dxgi.dll")).unwrap().0;
            let f = |n: &CStr| procurar(dxgi, n.as_ptr().cast()) as u64;
            assert_eq!(Some(f(c"CreateDXGIFactory1")), fruki_d3d12::nomes("CreateDXGIFactory1"));
            assert_eq!(f(c"DXGIGetDebugInterface1"), 0); // existe no sistema, e não temos
            let k = do_windows::GetModuleHandleW(windows::core::w!("kernel32.dll").0);
            assert_eq!(procurar(k, c"GetTickCount".as_ptr().cast()), do_windows::GetProcAddress(k, c"GetTickCount".as_ptr().cast()));
            assert_eq!(procurar(k, c"GetProcAddress".as_ptr().cast()), procurar as Alca);
        }
    }
}
