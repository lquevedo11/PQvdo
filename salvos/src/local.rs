//! `XPersistentLocalStorage`: a pasta em que o programa escreve por conta própria, e a conta do espaço dela.
//! O pedido de espaço ao usuário fica em `local.cpp`, com o `XAsync`.

use super::{Alca, Falha, responder, texto};
use std::ffi::c_char;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

/// `HRESULT_FROM_WIN32` de `ERROR_FILE_NOT_FOUND`, `ERROR_PATH_NOT_FOUND` e `ERROR_DISK_FULL`, e `E_FAIL`.
const NAO_ACHADO: Falha = Falha(0x8007_0002);
const SEM_PASTA: Falha = Falha(0x8007_0003);
const DISCO_CHEIO: Falha = Falha(0x8007_0070);
const FALHOU: Falha = Falha(0x8000_4005);

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct XPersistentLocalStorageSpaceInfo {
    pub available_free_bytes: u64,
    pub total_free_bytes: u64,
    pub used_bytes: u64,
    pub total_bytes: u64,
}

#[derive(Clone)]
struct Local {
    pasta: PathBuf,
    total: u64,
}

static LOCAL: Mutex<Option<Local>> = Mutex::new(None);

fn local() -> Result<Local, Falha> {
    LOCAL.lock().unwrap_or_else(PoisonError::into_inner).clone().ok_or(SEM_PASTA)
}

/// O programa mexe na pasta até durante a conta: o que sumir no meio não é erro. Ligações não são seguidas:
/// o que está do outro lado não é dele.
fn ocupado(pasta: &Path) -> io::Result<u64> {
    let mut soma = 0;
    let mut falta = listar(pasta)?;
    while let Some((caminho, m)) = falta.pop() {
        if m.is_dir() {
            match insistir(&caminho) {
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                r => falta.append(&mut r?),
            }
        } else if m.is_file() {
            soma += m.len();
        }
    }
    Ok(soma)
}

/// O Windows recusa por um instante a pasta que está sendo apagada, em vez de dizer que ela sumiu.
fn insistir(pasta: &Path) -> io::Result<Vec<(PathBuf, fs::Metadata)>> {
    for _ in 0..50 {
        match listar(pasta) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => std::thread::sleep(std::time::Duration::from_millis(1)),
            r => return r,
        }
    }
    listar(pasta)
}

fn listar(pasta: &Path) -> io::Result<Vec<(PathBuf, fs::Metadata)>> {
    let mut lista = Vec::new();
    for item in fs::read_dir(pasta)? {
        let item = item?;
        match item.metadata() {
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            m => lista.push((item.path(), m?)),
        }
    }
    Ok(lista)
}

#[cfg(windows)]
fn livre(pasta: &Path) -> io::Result<u64> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetDiskFreeSpaceExW(pasta: *const u16, livre: *mut u64, total: *mut u64, do_disco: *mut u64) -> i32;
    }
    let largo: Vec<u16> = pasta.as_os_str().encode_wide().chain([0]).collect();
    let mut n = 0;
    let certo = unsafe { GetDiskFreeSpaceExW(largo.as_ptr(), &mut n, std::ptr::null_mut(), std::ptr::null_mut()) };
    if certo == 0 { Err(io::Error::last_os_error()) } else { Ok(n) }
}

/// Só para as provas: a disposição é a do Linux de 64 bits.
#[cfg(not(windows))]
fn livre(pasta: &Path) -> io::Result<u64> {
    use std::os::unix::ffi::OsStrExt;
    unsafe extern "C" {
        fn statvfs(pasta: *const c_char, saida: *mut [u64; 14]) -> i32;
    }
    let pasta = std::ffi::CString::new(pasta.as_os_str().as_bytes())?;
    let mut v = [0; 14];
    let certo = unsafe { statvfs(pasta.as_ptr(), &mut v) };
    // f_frsize * f_bavail
    if certo != 0 { Err(io::Error::last_os_error()) } else { Ok(v[1] * v[4]) }
}

/// Do anfitrião, antes de o programa rodar. `pasta`: caminho inteiro, UTF-8, só deste programa; é criada.
/// Os tamanhos são os que ele declara no `MicrosoftGame.config`, com 0 no que não declara.
///
/// # Safety
/// `pasta` termina em zero.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fruki_local_configurar(pasta: *const c_char, size_mb: u32, growable_to_mb: u32) -> i32 {
    responder((|| {
        // Os limites das folhas de SizeMB e GrowableToMB.
        let size = size_mb == 0 || (10..=1_000_000).contains(&size_mb);
        let growable = growable_to_mb == 0 || growable_to_mb >= size_mb.max(10);
        let pasta = PathBuf::from(str::from_utf8(unsafe { texto(pasta) }?).map_err(|_| Falha::ARGUMENTO)?);
        if !size || !growable || size_mb.max(growable_to_mb) == 0 || !pasta.is_absolute() {
            return Err(Falha::ARGUMENTO);
        }
        fs::create_dir_all(&pasta)?;
        // SizeMB é espaço que o programa já encontra ao abrir.
        if ocupado(&pasta)? + livre(&pasta)? < u64::from(size_mb) << 20 {
            return Err(DISCO_CHEIO);
        }
        let total = u64::from(size_mb.max(growable_to_mb)) << 20;
        *LOCAL.lock().unwrap_or_else(PoisonError::into_inner) = Some(Local { pasta, total });
        Ok(())
    })())
}

/// # Safety
/// Como a folha.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn XPersistentLocalStorageGetPathSize(tamanho: *mut usize) -> i32 {
    let Some(tamanho) = (unsafe { tamanho.as_mut() }) else { return Falha::ARGUMENTO.0 as i32 };
    let r = local().map(|l| l.pasta.as_os_str().len() + 1);
    *tamanho = *r.as_ref().unwrap_or(&0);
    responder(r.map(drop))
}

/// # Safety
/// Como a folha: `caminho` tem lugar para `tamanho` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn XPersistentLocalStorageGetPath(tamanho: usize, caminho: *mut c_char, usados: *mut usize) -> i32 {
    if caminho.is_null() {
        return Falha::ARGUMENTO.0 as i32;
    }
    let r = local().and_then(|l| {
        // Veio de UTF-8: volta igual.
        let letras = l.pasta.to_str().ok_or(FALHOU)?.as_bytes();
        // E_FAIL é o do Xbox; no PC a folha pede ERROR_INSUFFICIENT_BUFFER.
        if tamanho <= letras.len() {
            return Err(FALHOU);
        }
        unsafe {
            caminho.cast::<u8>().copy_from_nonoverlapping(letras.as_ptr(), letras.len());
            caminho.add(letras.len()).write(0);
        }
        Ok(letras.len() + 1)
    });
    if r.is_err() && tamanho > 0 {
        unsafe { caminho.write(0) };
    }
    if let Some(u) = unsafe { usados.as_mut() } {
        *u = *r.as_ref().unwrap_or(&0);
    }
    responder(r.map(drop))
}

/// # Safety
/// Como a folha.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn XPersistentLocalStorageGetSpaceInfo(info: *mut XPersistentLocalStorageSpaceInfo) -> i32 {
    let Some(info) = (unsafe { info.as_mut() }) else { return Falha::ARGUMENTO.0 as i32 };
    let r = local().and_then(|l| {
        let (usado, livre) = (ocupado(&l.pasta)?, livre(&l.pasta)?);
        let resta = l.total.saturating_sub(usado);
        Ok(XPersistentLocalStorageSpaceInfo { available_free_bytes: resta.min(livre), total_free_bytes: resta, used_bytes: usado, total_bytes: l.total })
    });
    *info = *r.as_ref().unwrap_or(&Default::default());
    responder(r.map(drop))
}

/// A Fruki roda um programa e não guarda a pasta de nenhum outro: para qualquer nome, a folha manda dizer isto.
///
/// # Safety
/// Como a folha.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn XPersistentLocalStorageMountForPackage(pacote: *const c_char, alca: *mut Alca) -> i32 {
    let Some(alca) = (unsafe { alca.as_mut() }) else { return Falha::ARGUMENTO.0 as i32 };
    *alca = std::ptr::null_mut();
    responder(Err(if pacote.is_null() { Falha::ARGUMENTO } else { NAO_ACHADO }))
}

#[cfg(test)]
mod testes {
    use super::*;
    use std::ffi::CString;
    use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

    const MB: u64 = 1 << 20;

    fn configurar(p: &Path, s: u32, g: u32) -> u32 {
        let c = CString::new(p.to_str().unwrap()).unwrap();
        unsafe { fruki_local_configurar(c.as_ptr(), s, g) as u32 }
    }

    fn espaco() -> (u32, XPersistentLocalStorageSpaceInfo) {
        let mut e = XPersistentLocalStorageSpaceInfo { total_bytes: 9, ..Default::default() };
        let r = unsafe { XPersistentLocalStorageGetSpaceInfo(&mut e) };
        (r as u32, e)
    }

    fn ligar(para: &Path, em: &Path) -> bool {
        #[cfg(windows)]
        return std::os::windows::fs::symlink_dir(para, em).is_ok();
        #[cfg(not(windows))]
        std::os::unix::fs::symlink(para, em).is_ok()
    }

    /// Um teste só, porque a pasta é uma por processo.
    #[test]
    fn a_pasta_e_a_conta() {
        let raiz = std::env::temp_dir().join(format!("fruki-local-{}", std::process::id()));
        let _ = fs::remove_dir_all(&raiz);
        let (pasta, fora) = (raiz.join("área local"), raiz.join("fora"));
        let zero = XPersistentLocalStorageSpaceInfo::default();
        assert_eq!(espaco(), (SEM_PASTA.0, zero));

        assert_eq!(configurar(Path::new("solta"), 10, 0), Falha::ARGUMENTO.0);
        for (s, g) in [(0, 0), (9, 0), (1_000_001, 0), (0, 9), (20, 19)] {
            assert_eq!(configurar(&pasta, s, g), Falha::ARGUMENTO.0, "{s} {g}");
        }
        assert!(!raiz.exists());
        for (s, g, total) in [(10, 0, 10), (0, 20, 20), (10, 20, 20)] {
            assert_eq!(configurar(&pasta, s, g), 0);
            let livre = total * MB;
            let certo = XPersistentLocalStorageSpaceInfo { available_free_bytes: livre, total_free_bytes: livre, used_bytes: 0, total_bytes: livre };
            assert_eq!(espaco(), (0, certo));
        }

        fs::create_dir_all(pasta.join("x/ção")).unwrap();
        fs::create_dir(&fora).unwrap();
        fs::write(pasta.join("a"), vec![1; 1000]).unwrap();
        fs::write(pasta.join("x/ção/b"), vec![1; 3 << 20]).unwrap();
        fs::write(fora.join("c"), vec![1; 5 << 20]).unwrap();
        if !ligar(&fora, &pasta.join("atalho")) {
            eprintln!("sem licença para criar ligação: essa parte ficou de fora");
        }
        let e = espaco().1;
        assert_eq!((e.used_bytes, e.total_free_bytes), (3 * MB + 1000, 17 * MB - 1000));
        fs::write(pasta.join("demais"), vec![1; 20 << 20]).unwrap();
        let e = espaco().1;
        assert!(e.used_bytes > e.total_bytes && e.total_free_bytes == 0 && e.available_free_bytes == 0);
        fs::remove_file(pasta.join("demais")).unwrap();

        // Maior que o disco: o que cresce depende dele; o garantido é recusado, e fica a declaração de antes.
        assert_eq!(configurar(&pasta, 0, u32::MAX), 0);
        let e = espaco().1;
        assert!(e.available_free_bytes > 0 && e.available_free_bytes < e.total_free_bytes);
        if e.available_free_bytes < 900_000 * MB {
            assert_eq!(configurar(&pasta, 1_000_000, 0), DISCO_CHEIO.0);
            assert_eq!(espaco().1.total_bytes, u64::from(u32::MAX) * MB);
        }

        // Arquivos e pastas aparecendo e sumindo durante a conta.
        let fim = AtomicBool::new(false);
        std::thread::scope(|s| {
            s.spawn(|| {
                for i in (0..7).cycle().take_while(|_| !fim.load(Relaxed)) {
                    let d = pasta.join(format!("m{i}"));
                    let _ = fs::create_dir(&d);
                    let _ = fs::write(d.join("f"), [0; 10]);
                    let _ = fs::remove_dir_all(&d);
                }
            });
            let contas: Vec<_> = (0..200).map(|_| ocupado(&pasta)).collect();
            fim.store(true, Relaxed);
            for c in contas {
                let n = c.unwrap();
                assert!((3 * MB + 1000..=3 * MB + 1070).contains(&n), "{n}");
            }
        });

        // O usuário apagou a pasta com o programa aberto.
        fs::remove_dir_all(&raiz).unwrap();
        let (r, e) = espaco();
        assert!(r != 0 && e == zero);
    }
}
