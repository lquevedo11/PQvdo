//! As DLLs oficiais: conferidas pelo SHA-256 antes de carregar, e as funções
//! que o programa recebe no lugar das delas.

use std::ffi::c_void;
use std::os::windows::fs::OpenOptionsExt;
use std::path::Path;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

use windows::Win32::Security::Cryptography::{BCRYPT_SHA256_ALG_HANDLE, BCryptHash};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
use windows::core::{HSTRING, PCSTR, s};

use crate::{Cabecalho, Chamada, DLL, Recusa, conferir, conferir_memoria};

/// As do `signedbin` da FidelityFX SDK 2.4.0. O efeito vai primeiro: quando a
/// `DLL` o procurar pelo nome, já é este que está carregado.
const OFICIAIS: [(&str, &str); 2] = [
    ("amd_fidelityfx_upscaler_dx12.dll", "aad4fccccb29084a655f9a4f9f613bd22c8c03fb4a0f8840148cc6543b4ccace"),
    (DLL, "e2191d3c0828be45eb8affd4e3ec0378f2293adc345b772a7170edcf3b021ecb"),
];

type Contexto = *mut *mut c_void;
type ComDescritor = unsafe extern "system" fn(Contexto, *const Cabecalho) -> u32;

struct Funcoes {
    criar: unsafe extern "system" fn(Contexto, *const Cabecalho, *const c_void) -> u32,
    destruir: unsafe extern "system" fn(Contexto, *const c_void) -> u32,
    consultar: ComDescritor,
    despachar: ComDescritor,
    configurar: ComDescritor,
}

static FUNCOES: OnceLock<Funcoes> = OnceLock::new();

fn sha256(b: &[u8]) -> Result<String, String> {
    let mut h = [0; 32];
    // SAFETY: os tamanhos vão com as fatias.
    unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, b, &mut h) }.ok().map_err(|e| format!("SHA-256: {}", e.message()))?;
    Ok(h.iter().map(|x| format!("{x:02x}")).collect())
}

/// Carrega as DLLs da AMD de `pasta`. Uma vez por processo, e até o fim dele.
pub fn abrir(pasta: &Path) -> Result<(), String> {
    let pasta = std::path::absolute(pasta).map_err(|e| e.to_string())?;
    let mut abertas = Vec::new();
    for (nome, certo) in OFICIAIS {
        let onde = pasta.join(nome);
        // Ninguém a troca entre a conferência e a carga: só se divide a leitura.
        let mut f = std::fs::OpenOptions::new().read(true).share_mode(1).open(&onde).map_err(|e| format!("{nome}: {e}"))?;
        let mut b = Vec::new();
        std::io::Read::read_to_end(&mut f, &mut b).map_err(|e| format!("{nome}: {e}"))?;
        if sha256(&b)? != certo {
            return Err(format!("{nome}: não é a da FidelityFX SDK 2.4.0 oficial, e não foi carregada"));
        }
        abertas.push((onde, f));
    }
    let mut m = Default::default();
    for (onde, _) in &abertas {
        // SAFETY: o caminho é inteiro e o arquivo foi conferido.
        m = unsafe { LoadLibraryExW(&HSTRING::from(onde.as_path()), None, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32) }.map_err(|e| format!("{}: {}", onde.file_name().unwrap_or_default().display(), e.message()))?;
    }
    // SAFETY: a biblioteca fica carregada.
    let pedir = |n: PCSTR| unsafe { GetProcAddress(m, n) }.ok_or_else(|| format!("{DLL}: falta uma das cinco funções"));
    // SAFETY: as assinaturas do `ffx_api.h`.
    let f = unsafe {
        Funcoes {
            criar: std::mem::transmute::<unsafe extern "system" fn() -> isize, _>(pedir(s!("ffxCreateContext"))?),
            destruir: std::mem::transmute::<unsafe extern "system" fn() -> isize, _>(pedir(s!("ffxDestroyContext"))?),
            consultar: std::mem::transmute::<unsafe extern "system" fn() -> isize, _>(pedir(s!("ffxQuery"))?),
            despachar: std::mem::transmute::<unsafe extern "system" fn() -> isize, _>(pedir(s!("ffxDispatch"))?),
            configurar: std::mem::transmute::<unsafe extern "system" fn() -> isize, _>(pedir(s!("ffxConfigure"))?),
        }
    };
    FUNCOES.set(f).map_err(|_| "a FidelityFX já estava aberta".to_owned())
}

/// O que se entrega a um programa que importe `f` da [`DLL`]. Nada antes de [`abrir`].
pub fn nomes(f: &str) -> Option<u64> {
    FUNCOES.get()?;
    let p = match f {
        "ffxCreateContext" => criar as *const c_void,
        "ffxDestroyContext" => destruir as *const c_void,
        "ffxQuery" => consultar as *const c_void,
        "ffxDispatch" => despachar as *const c_void,
        "ffxConfigure" => configurar as *const c_void,
        _ => return None,
    };
    Some(p as u64)
}

fn passar(c: Chamada, conferido: Result<(), Recusa>, seguir: impl FnOnce(&Funcoes) -> u32) -> u32 {
    match (conferido, FUNCOES.get()) {
        (Ok(()), Some(f)) => seguir(f),
        // FFX_API_RETURN_NO_PROVIDER
        (Ok(()), None) => 4,
        (Err(r), _) => {
            // Um programa que insista a cada quadro não enche o terminal.
            static DITAS: AtomicU32 = AtomicU32::new(0);
            if DITAS.fetch_update(Relaxed, Relaxed, |n| (n < 20).then_some(n + 1)).is_ok() {
                eprintln!("Fruki, FidelityFX, {c:?}: recusado, {r}");
            }
            r.codigo()
        }
    }
}

// SAFETY, nas cinco: os argumentos são os do programa, com o contrato do `ffx_api.h`.
unsafe extern "system" fn criar(x: Contexto, d: *const Cabecalho, m: *const c_void) -> u32 {
    passar(Chamada::Criar, conferir_memoria(m).and_then(|()| unsafe { conferir(Chamada::Criar, d) }), |f| unsafe { (f.criar)(x, d, m) })
}
unsafe extern "system" fn destruir(x: Contexto, m: *const c_void) -> u32 {
    passar(Chamada::Destruir, conferir_memoria(m), |f| unsafe { (f.destruir)(x, m) })
}
unsafe extern "system" fn consultar(x: Contexto, d: *const Cabecalho) -> u32 {
    passar(Chamada::Consultar, unsafe { conferir(Chamada::Consultar, d) }, |f| unsafe { (f.consultar)(x, d) })
}
unsafe extern "system" fn despachar(x: Contexto, d: *const Cabecalho) -> u32 {
    passar(Chamada::Despachar, unsafe { conferir(Chamada::Despachar, d) }, |f| unsafe { (f.despachar)(x, d) })
}
unsafe extern "system" fn configurar(x: Contexto, d: *const Cabecalho) -> u32 {
    passar(Chamada::Configurar, unsafe { conferir(Chamada::Configurar, d) }, |f| unsafe { (f.configurar)(x, d) })
}

#[cfg(test)]
mod provas {
    use super::*;

    #[test]
    fn alocador_do_programa_nao_chega_a_dll() {
        let d = Cabecalho { tipo: crate::AUMENTO, proximo: std::ptr::null() };
        let m = (&raw const d).cast();
        let nulo = std::ptr::null();
        // Sem DLL aberta, quem passa da conferência recebe 4; quem não passa, 6.
        // SAFETY: descritor válido; `m` nunca é lido.
        unsafe {
            assert_eq!((criar(std::ptr::null_mut(), &d, nulo), criar(std::ptr::null_mut(), &d, m)), (4, 6));
            assert_eq!((destruir(std::ptr::null_mut(), nulo), destruir(std::ptr::null_mut(), m)), (4, 6));
        }
    }

    #[test]
    fn dll_que_nao_e_a_oficial_nao_carrega() {
        assert_eq!(sha256(b"abc").unwrap(), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        let pasta = std::env::temp_dir().join(format!("fruki-efeitos-{}", std::process::id()));
        std::fs::create_dir_all(&pasta).unwrap();
        assert!(abrir(&pasta).unwrap_err().starts_with(OFICIAIS[0].0));
        let falsa = pasta.join(OFICIAIS[0].0);
        std::fs::write(&falsa, b"MZ").unwrap();
        let e = abrir(&pasta).unwrap_err();
        std::fs::remove_file(falsa).unwrap();
        std::fs::remove_dir(pasta).unwrap();
        assert!(e.contains("não foi carregada"), "{e}");
        assert_eq!(nomes("ffxQuery"), None);
    }
}
