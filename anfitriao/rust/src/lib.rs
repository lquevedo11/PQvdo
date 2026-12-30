//! Os módulos do GDK dentro de um executável Rust. As telas e a `FrukiTela` ficam para quando o menu as tiver.
#![deny(unsafe_op_in_unsafe_fn)]

use std::ffi::{CString, c_char, c_void};
use std::path::Path;

// Os símbolos dos salvos vêm deste crate, e não da biblioteca estática dele: duas `std` no mesmo executável não se dão.
extern crate fruki_salvos as _;

#[repr(C)]
struct FrukiAnfitriao {
    pasta_salvos: *const c_char,
    pasta_local: *const c_char,
    size_mb: u32,
    growable_to_mb: u32,
    telas: *const c_void,
    tela: *const c_void,
}

unsafe extern "C" {
    fn fruki_anfitriao_ligar(a: *const FrukiAnfitriao) -> i32;
    fn fruki_usuario_entrar(numero: u64, nome: *const c_char) -> i32;
    fn fruki_usuario_sair();
}

/// O `HRESULT` de uma recusa.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Recusa(pub u32);

const ARGUMENTO: Recusa = Recusa(0x8007_0057);

fn feito(hr: i32) -> Result<(), Recusa> {
    if hr < 0 { Err(Recusa(hr as u32)) } else { Ok(()) }
}

fn texto(s: &str) -> Result<CString, Recusa> {
    CString::new(s).map_err(|_| ARGUMENTO)
}

/// Uma vez, antes de o programa rodar. As pastas: caminho inteiro, só deste programa.
pub fn ligar(salvos: &Path, local: &Path, size_mb: u32, growable_to_mb: u32) -> Result<(), Recusa> {
    let salvos = texto(salvos.to_str().ok_or(ARGUMENTO)?)?;
    let local = texto(local.to_str().ok_or(ARGUMENTO)?)?;
    let a = FrukiAnfitriao {
        pasta_salvos: salvos.as_ptr(),
        pasta_local: local.as_ptr(),
        size_mb,
        growable_to_mb,
        telas: std::ptr::null(),
        tela: std::ptr::null(),
    };
    // SAFETY: os textos vivem até a chamada voltar, e ela os copia.
    feito(unsafe { fruki_anfitriao_ligar(&a) })
}

/// Quem joga. As regras de `numero` e `nome` estão em `usuario/fruki_usuario.h`.
pub fn entrar(numero: u64, nome: &str) -> Result<(), Recusa> {
    let nome = texto(nome)?;
    // SAFETY: texto terminado em zero, copiado pela chamada.
    feito(unsafe { fruki_usuario_entrar(numero, nome.as_ptr()) })
}

pub fn sair() {
    // SAFETY: não recebe nada.
    unsafe { fruki_usuario_sair() }
}
