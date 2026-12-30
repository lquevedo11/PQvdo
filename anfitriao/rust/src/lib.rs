//! Os módulos do GDK dentro de um executável Rust, sobre a sessão única do `base`. As telas são as da sessão de UI do host.
#![deny(unsafe_op_in_unsafe_fn)]

use fruki_core::fruki_base_host::Session as Base;
use std::ffi::{CString, c_char, c_void};
use std::path::Path;

// Dele vêm `usuario` e os salvos em Rust. A sessão dele e a daqui não coexistem: ela pede o `base` só para si.
extern crate fruki_perfil_host as _;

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

/// Enquanto vive, o `base` não fecha, e a sessão do perfil local, que reconfigura os mesmos salvos, não abre.
pub struct Ligado<'a> {
    _base: &'a Base,
}

/// Antes de o programa rodar. As pastas: caminho inteiro, só deste programa.
pub fn ligar<'a>(base: &'a Base, salvos: &Path, local: &Path, size_mb: u32, growable_to_mb: u32) -> Result<Ligado<'a>, Recusa> {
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
    feito(unsafe { fruki_anfitriao_ligar(&a) })?;
    Ok(Ligado { _base: base })
}

impl Ligado<'_> {
    /// Quem joga. As regras de `numero` e `nome` estão em `usuario/fruki_usuario.h`.
    pub fn entrar(&self, numero: u64, nome: &str) -> Result<(), Recusa> {
        let nome = texto(nome)?;
        // SAFETY: texto terminado em zero, copiado pela chamada.
        feito(unsafe { fruki_usuario_entrar(numero, nome.as_ptr()) })
    }
}

impl Drop for Ligado<'_> {
    fn drop(&mut self) {
        // SAFETY: não recebe nada; sem ninguém dentro, não faz nada.
        unsafe { fruki_usuario_sair() }
    }
}
