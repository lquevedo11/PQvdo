//! Que um executável Rust liga sem duas `std`, e que os dois lados veem o mesmo estado.
use fruki_anfitriao::{Recusa, entrar, ligar, sair};
use std::ffi::c_void;
use std::path::Path;

unsafe extern "C" {
    fn XGameRuntimeInitialize() -> i32;
    fn XGameRuntimeIsFeatureAvailable(f: u32) -> bool;
    fn XSystemIsHandleValid(a: *mut c_void) -> bool;
    fn XPersistentLocalStorageGetPathSize(n: *mut usize) -> i32;
}

#[test]
fn liga() {
    let raiz = std::env::temp_dir().join("fruki-anfitriao-prova");
    assert_eq!(ligar(Path::new("relativa"), &raiz, 16, 0), Err(Recusa(0x8007_0057)));
    ligar(&raiz.join("s"), &raiz.join("l"), 16, 0).unwrap();
    assert!(entrar(1, "José").is_err());
    entrar(1, "Jogador").unwrap();
    // SAFETY: as assinaturas são as dos cabeçalhos; `n` é nosso.
    unsafe {
        assert_eq!(XGameRuntimeInitialize(), 0);
        assert!(XGameRuntimeIsFeatureAvailable(7) && !XGameRuntimeIsFeatureAvailable(4) && !XGameRuntimeIsFeatureAvailable(18));
        let mut n = 0;
        assert_eq!(XPersistentLocalStorageGetPathSize(&mut n), 0);
        assert_eq!(n, raiz.join("l").to_str().unwrap().len() + 1);
        // Uma alça dos salvos, feita em Rust, tem de aparecer no rastreio, feito em C++.
        let mut p: *mut c_void = std::ptr::null_mut();
        assert_eq!(fruki_salvos::XGameSaveInitializeProvider(usuario(), c"00000000-0000-0000-0000-000000000001".as_ptr(), false, &mut p), 0);
        assert!(XSystemIsHandleValid(p));
        fruki_salvos::XGameSaveCloseProvider(p);
        assert!(!XSystemIsHandleValid(p));
    }
    sair();
    // O espaço dos salvos fica aberto até o processo acabar, e o Windows não apaga o que está aberto.
    let _ = std::fs::remove_dir_all(&raiz);
}

/// O bloco do `XAsync`, zerado: fila do processo, sem retorno.
#[repr(C)]
#[derive(Default)]
struct Bloco([usize; 8]);

fn usuario() -> *mut c_void {
    unsafe extern "C" {
        fn XUserAddAsync(o: u32, b: *mut Bloco) -> i32;
        fn XUserAddResult(b: *mut Bloco, u: *mut *mut c_void) -> i32;
        fn XAsyncGetStatus(b: *mut Bloco, esperar: bool) -> i32;
    }
    let (mut b, mut u) = (Bloco::default(), std::ptr::null_mut());
    // SAFETY: `b` não sai do lugar até o resultado.
    unsafe {
        assert_eq!(XUserAddAsync(1, &mut b), 0);
        assert_eq!(XAsyncGetStatus(&mut b, true), 0);
        assert_eq!(XUserAddResult(&mut b, &mut u), 0);
    }
    u
}
