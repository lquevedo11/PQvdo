//! Abre um programa D3D12 de PC, com o Direct3D 12, o DXGI e o controle da Fruki.
//!
//! O carregador é o nosso, e não o do Windows: quem responde pela identidade do programa é [`crate::identidade`].

use std::ffi::c_void;
use std::path::Path;
use std::process::ExitCode;

use fruki_carregador::{Modulo, Nome};
use fruki_contrato::Admissao;

use crate::conferir::{do_sistema, sair};

/// O fim do programa, que não volta para nós: é aqui que se vê o que sobrou.
extern "system" fn fim(codigo: u32) {
    println!("o programa saiu com o código {codigo}; objetos da Fruki ainda vivos: {}, eventos de retenção por cerca não confirmada: {}", fruki_d3d12::vivos(), fruki_d3d12::retidas());
    std::process::exit(codigo as i32);
}

/// Onde o programa está.
/// O `throw` da CRT em DLL pergunta de dentro dela de que módulo é o tipo lançado, e a resposta do Windows não passa por
/// nós. Seguir leria endereços sem a base: melhor parar com o motivo.
extern "system" fn lancar(_: *mut c_void, _: *const c_void) {
    eprintln!("ERRO: o programa lançou uma exceção de C++ pela CRT em DLL, e isso ainda não é suportado: só com a CRT estática");
    std::process::exit(1)
}

/// A resposta da Fruki, que pode ser "não há"; `None` se a pergunta é para o Windows.
pub fn nosso(dll: &str, f: Nome) -> Option<Option<u64>> {
    let r = match (dll, f) {
        ("d3d12.dll", Nome::Ordinal(n)) => fruki_d3d12::ordinal(n).and_then(fruki_d3d12::nomes),
        // O que a Fruki não tem fica faltando, com o nome: nunca o do sistema,
        // que não conhece os nossos objetos.
        ("d3d12.dll" | "dxgi.dll", Nome::Texto(f)) => fruki_d3d12::nomes(f),
        ("dxgi.dll", Nome::Ordinal(_)) => None,
        // Nunca a que estiver por perto: só as conferidas, se o usuário deu a pasta.
        (fruki_efeitos::DLL, Nome::Texto(f)) => fruki_efeitos::nomes(f),
        (fruki_efeitos::DLL, Nome::Ordinal(_)) => None,
        (_, Nome::Texto("ExitProcess")) => Some(fim as *const c_void as u64),
        (_, Nome::Texto("_CxxThrowException")) => Some(lancar as *const c_void as u64),
        (dll, f) => {
            let (nome, ordinal) = match f {
                Nome::Texto(n) => (Some(n), 0),
                Nome::Ordinal(n) => (None, n),
            };
            let r = fruki_entrada::xinput_programa(dll, nome, ordinal).map(|p| p as u64).or_else(|| crate::identidade::nomes(dll, nome?));
            return r.map(Some);
        }
    };
    Some(r)
}

fn dono(dll: &str, f: Nome) -> Option<u64> {
    nosso(dll, f).unwrap_or_else(|| do_sistema(dll, f))
}

/// O programa roda com os direitos de quem chamou: só um em que se confia.
pub fn rodar(exe: &Path, efeitos: Option<&Path>) -> ExitCode {
    let feito = || {
        efeitos.map_or(Ok(()), fruki_efeitos::abrir)?;
        let bytes = std::fs::read(exe).map_err(|e| format!("{}: {e}", exe.display()))?;
        crate::identidade::apresentar(exe).map_err(|e| e.to_string())?;
        fruki_d3d12::usar_politica(|| Box::new(Admissao::nova(256 << 20, 0)));
        let modulo = Modulo::carregar_com_adiadas(&bytes, dono).map_err(|e| e.to_string())?;
        crate::identidade::mapeado(modulo.faixa());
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
