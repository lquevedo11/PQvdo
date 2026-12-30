//! Exceções estruturadas num módulo nosso, `prova/excecoes.cpp`: a tabela de
//! desempilhamento dele chega ao Windows por `RtlAddFunctionTable`.
#![cfg(windows)]

use std::ffi::c_void;

use fruki_carregador::{Modulo, Nome};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::core::{HSTRING, PCSTR};

const MODULO: &[u8] = include_bytes!("../../gerado/excecoes.bin");

#[test]
fn as_estruturadas_passam_pelas_funcoes_do_modulo() {
    let dono = |dll: &str, f: Nome| match (dll, f) {
        ("kernel32.dll" | "ntdll.dll", Nome::Texto(n)) => {
            let (dll, n) = (HSTRING::from(dll), format!("{n}\0"));
            // SAFETY: os dois estão sempre carregados, e o nome acaba em zero.
            unsafe { GetProcAddress(GetModuleHandleW(&dll).unwrap(), PCSTR(n.as_ptr())) }.map(|f| f as *const c_void as u64)
        }
        _ => None,
    };
    for _ in 0..2 {
        let m = Modulo::carregar(MODULO, dono).unwrap();
        // SAFETY: o módulo é o nosso.
        assert_eq!(unsafe { m.executar() }, 0, "a linha de prova/excecoes.cpp que falhou");
    }
}
