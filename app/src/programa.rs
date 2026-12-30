//! Abre um programa D3D12 de PC, com o Direct3D 12, o DXGI e o controle da Fruki.
//!
//! O carregador é o nosso, e não o do Windows: `GetModuleFileName(NULL)` e
//! `GetModuleHandle(NULL)` ainda respondem pelo `fruki.exe`.

use std::ffi::c_void;
use std::ops::Range;
use std::path::Path;
use std::process::ExitCode;
use std::sync::OnceLock;

use fruki_carregador::{Modulo, Nome};
use fruki_contrato::Admissao;
use windows::Win32::System::Diagnostics::Debug::RtlPcToFileHeader;

use crate::conferir::{do_sistema, sair};

/// O fim do programa, que não volta para nós: é aqui que se vê o que sobrou.
extern "system" fn fim(codigo: u32) {
    println!("o programa saiu com o código {codigo}; objetos da Fruki ainda vivos: {}, eventos de retenção por cerca não confirmada: {}", fruki_d3d12::vivos(), fruki_d3d12::retidas());
    std::process::exit(codigo as i32);
}

/// Onde o programa está.
static FAIXA: OnceLock<Range<usize>> = OnceLock::new();

/// `throw` pede ao Windows a base do módulo que lança, e ele só conhece os que
/// ele mesmo carregou; não há função pública para apresentar outro. Seguir
/// leria endereços sem a base: melhor parar com o motivo.
fn sem_identidade() -> ! {
    eprintln!("ERRO: o programa lançou uma exceção de C++, ou perguntou ao Windows de que módulo ele é. O Windows não o conhece, porque quem o carregou foi a Fruki, e isso ainda não é suportado");
    std::process::exit(1)
}

/// A resposta é sempre a do sistema.
unsafe extern "system" fn de_que_modulo(endereco: *const c_void, base: *mut *mut c_void) -> *mut c_void {
    // SAFETY: os argumentos de quem chamou.
    let r = unsafe { RtlPcToFileHeader(endereco, base) };
    if r.is_null() && FAIXA.get().is_some_and(|f| f.contains(&(endereco as usize))) {
        sem_identidade();
    }
    r
}

/// Com a CRT em DLL, a pergunta sai de dentro dela; para-se um passo antes.
extern "system" fn lancar(_: *mut c_void, _: *const c_void) {
    sem_identidade()
}

fn dono(dll: &str, f: Nome) -> Option<u64> {
    match (dll, f) {
        ("d3d12.dll", Nome::Ordinal(n)) => fruki_d3d12::ordinal(n).and_then(fruki_d3d12::nomes),
        // O que a Fruki não tem fica faltando, com o nome: nunca o do sistema,
        // que não conhece os nossos objetos.
        ("d3d12.dll" | "dxgi.dll", Nome::Texto(f)) => fruki_d3d12::nomes(f),
        ("dxgi.dll", Nome::Ordinal(_)) => None,
        // Nunca a que estiver por perto: só as conferidas, se o usuário deu a pasta.
        (fruki_efeitos::DLL, Nome::Texto(f)) => fruki_efeitos::nomes(f),
        (fruki_efeitos::DLL, Nome::Ordinal(_)) => None,
        ("kernel32.dll", Nome::Texto("ExitProcess")) => Some(fim as *const c_void as u64),
        ("kernel32.dll" | "ntdll.dll", Nome::Texto("RtlPcToFileHeader")) => Some(de_que_modulo as *const c_void as u64),
        (_, Nome::Texto("_CxxThrowException")) => Some(lancar as *const c_void as u64),
        (dll, f) => {
            let (nome, ordinal) = match f {
                Nome::Texto(n) => (Some(n), 0),
                Nome::Ordinal(n) => (None, n),
            };
            fruki_entrada::xinput_programa(dll, nome, ordinal).map(|p| p as u64).or_else(|| do_sistema(dll, f))
        }
    }
}

/// O programa roda com os direitos de quem chamou: só um em que se confia.
pub fn rodar(exe: &Path, efeitos: Option<&Path>) -> ExitCode {
    let feito = || {
        efeitos.map_or(Ok(()), fruki_efeitos::abrir)?;
        let bytes = std::fs::read(exe).map_err(|e| format!("{}: {e}", exe.display()))?;
        fruki_d3d12::usar_politica(|| Box::new(Admissao::nova(256 << 20, 0)));
        let modulo = Modulo::carregar(&bytes, dono).map_err(|e| e.to_string())?;
        let _ = FAIXA.set(modulo.faixa());
        // O programa PC não usa Tela: a entrada tem um dono separado e só
        // publica na própria consulta, com a janela deste processo na frente.
        let _entrada = fruki_entrada::iniciar_programa().map_err(str::to_owned)?;
        eprintln!("controle PC: XInput da janela deste processo, uma posição ativa; sem foco, indisponível; painel/captura e DualSense HID só na janela de prova por enquanto");
        // SAFETY: quem chamou escolheu o programa.
        fim(unsafe { modulo.executar() });
        Ok(())
    };
    sair(feito())
}

#[cfg(test)]
mod provas {
    use super::*;

    /// Parar é provado à mão, com `prova/excecoes_crt.cpp`: acaba o processo.
    #[test]
    fn de_que_modulo_responde_o_que_o_sistema_responde() {
        let local = 0u8;
        for a in [dono as *const c_void, RtlPcToFileHeader as *const c_void, (&raw const local).cast(), std::ptr::null()] {
            let (mut x, mut y) = (std::ptr::dangling_mut(), std::ptr::dangling_mut());
            // SAFETY: o endereço só é procurado, e a saída é nossa.
            unsafe { assert_eq!((de_que_modulo(a, &mut x), x), (RtlPcToFileHeader(a, &mut y), y)) };
        }
        // SAFETY: como acima.
        assert!(!unsafe { de_que_modulo(dono as *const c_void, &mut std::ptr::null_mut()) }.is_null());
    }
}
