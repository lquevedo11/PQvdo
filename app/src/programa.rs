//! Abre um programa D3D12 de PC, com o Direct3D 12, o DXGI e o controle da Fruki.
//!
//! O carregador é o nosso, e não o do Windows: `GetModuleFileName(NULL)` e
//! `GetModuleHandle(NULL)` ainda respondem pelo `fruki.exe`.

use std::ffi::c_void;
use std::path::Path;
use std::process::ExitCode;

use fruki_carregador::{Modulo, Nome};
use fruki_contrato::Admissao;

use crate::conferir::{do_sistema, sair};

/// O fim do programa, que não volta para nós: é aqui que se vê o que sobrou.
extern "system" fn fim(codigo: u32) {
    println!("o programa saiu com o código {codigo}; objetos da Fruki ainda vivos: {}, memória retida: {}", fruki_d3d12::vivos(), fruki_d3d12::retidas());
    std::process::exit(codigo as i32);
}

fn dono(dll: &str, f: Nome) -> Option<u64> {
    match (dll, f) {
        ("d3d12.dll", Nome::Ordinal(n)) => fruki_d3d12::ordinal(n).and_then(fruki_d3d12::nomes),
        // O que a Fruki não tem fica faltando, com o nome: nunca o do sistema,
        // que não conhece os nossos objetos.
        ("d3d12.dll" | "dxgi.dll", Nome::Texto(f)) => fruki_d3d12::nomes(f),
        ("dxgi.dll", Nome::Ordinal(_)) => None,
        ("xinput1_4.dll", Nome::Texto("XInputGetState") | Nome::Ordinal(2)) => Some(fruki_entrada::xinput_get_state as *const c_void as u64),
        ("kernel32.dll", Nome::Texto("ExitProcess")) => Some(fim as *const c_void as u64),
        (dll, f) => do_sistema(dll, f),
    }
}

/// O programa roda com os direitos de quem chamou: só um em que se confia.
pub fn rodar(exe: &Path) -> ExitCode {
    let feito = || {
        let bytes = std::fs::read(exe).map_err(|e| format!("{}: {e}", exe.display()))?;
        fruki_d3d12::usar_politica(|| Box::new(Admissao::nova(256 << 20, 0)));
        let modulo = Modulo::carregar(&bytes, dono).map_err(|e| e.to_string())?;
        // SAFETY: quem chamou escolheu o programa.
        fim(unsafe { modulo.executar() });
        Ok(())
    };
    sair(feito())
}
