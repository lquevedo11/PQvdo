//! De que bibliotecas um executável diz depender, só pelo arquivo: não o mapeia,
//! não o executa e não carrega nenhuma delas.

use std::ffi::{CString, OsString, c_void};
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use fruki_carregador::{Imagem, Nome};
use windows::Win32::System::SystemInformation::GetSystemDirectoryW;

use crate::conferir::{do_sistema, sair};

const GRUPOS: [&str; 4] = [
    "conjuntos de API que este Windows diz ter",
    "conjuntos de API que ele não diz ter",
    "arquivos presentes na pasta do sistema",
    "não comprovadas",
];

/// Separa os nomes nos `GRUPOS`, perguntando a `api` e a `sistema`.
fn separar(nomes: Vec<String>, api: impl Fn(&str) -> bool, sistema: impl Fn(&str) -> bool) -> [Vec<String>; 4] {
    let mut g = <[Vec<String>; 4]>::default();
    for n in nomes {
        // O nome vem do arquivo: um caminho não é procurado em lugar nenhum.
        let simples = n.bytes().all(|c| c.is_ascii_alphanumeric() || b".-_+".contains(&c));
        let qual = if !simples {
            3
        } else if n.starts_with("api-") || n.starts_with("ext-") {
            usize::from(!api(n.strip_suffix(".dll").unwrap_or(&n)))
        } else if sistema(&n) {
            2
        } else {
            3
        };
        g[qual].push(n);
    }
    g
}

/// `IsApiSetImplemented`, pedida pelo nome: sem ela, o `fruki.exe` ainda abre.
fn pergunta() -> Result<impl Fn(&str) -> bool, String> {
    let f = do_sistema("api-ms-win-core-apiquery-l2-1-0.dll", Nome::Texto("IsApiSetImplemented")).ok_or("este Windows não tem IsApiSetImplemented")?;
    // SAFETY: a assinatura de `apiquery2.h`.
    let f = unsafe { std::mem::transmute::<*const c_void, unsafe extern "system" fn(*const i8) -> i32>(f as *const c_void) };
    Ok(move |n: &str| {
        // SAFETY: o texto acaba em zero e vive até a volta.
        CString::new(n).is_ok_and(|n| unsafe { f(n.as_ptr()) } != 0)
    })
}

fn pasta_do_sistema() -> Result<PathBuf, String> {
    let mut b = [0; 260];
    // SAFETY: o tamanho vai com a fatia.
    let n = unsafe { GetSystemDirectoryW(Some(&mut b)) } as usize;
    b.get(..n).filter(|p| !p.is_empty()).map(|p| OsString::from_wide(p).into()).ok_or_else(|| "a pasta do sistema não veio".to_owned())
}

pub fn rodar(exe: &Path, com_nomes: bool) -> ExitCode {
    let feito = || -> Result<(), String> {
        let b = std::fs::read(exe).map_err(|e| e.to_string())?;
        let im = Imagem::ler(&b).map_err(|e| e.to_string())?;
        let nomes = im.dependencias(&b).map_err(|e| e.to_string())?;
        let pasta = pasta_do_sistema()?;
        println!("{} bibliotecas declaradas", nomes.len());
        for (grupo, n) in GRUPOS.iter().zip(separar(nomes, pergunta()?, |n| pasta.join(n).is_file())) {
            println!("{:5} {grupo}", n.len());
            if com_nomes {
                n.iter().for_each(|n| println!("        {n}"));
            }
        }
        if !im.adiadas.is_empty() {
            println!("{:5} funções adiadas, que o programa só procura quando as chama", im.adiadas.len());
            if com_nomes {
                im.adiadas.iter().for_each(|n| println!("        {n}"));
            }
        }
        println!("Presença não prova função, ordinal nem ABI. O arquivo só foi lido, e nenhuma foi carregada para isto.");
        Ok(())
    };
    // Sem o `CERTO` dos testes: contar não aprova nada.
    match feito() {
        Ok(()) => ExitCode::SUCCESS,
        e => sair(e),
    }
}

#[cfg(test)]
mod provas {
    use super::*;

    #[test]
    fn cada_nome_cai_num_grupo_so() {
        let nomes = ["api-tem-l1-1-0.dll", "ext-falta-l1-1-0.dll", "api-tem-l1-1-0", "tem.dll", "falta.dll", "..\\tem.dll", "c:tem.dll", "api-tem/x.dll"];
        let api = |n: &str| {
            assert!(!n.ends_with(".dll"), "a consulta é sem a extensão");
            n == "api-tem-l1-1-0"
        };
        let sistema = |n: &str| {
            assert!(!n.contains(['\\', ':', '/']), "procurou um caminho: {n}");
            n == "tem.dll"
        };
        let g = separar(nomes.map(str::to_owned).to_vec(), api, sistema);
        assert_eq!(g[0], ["api-tem-l1-1-0.dll", "api-tem-l1-1-0"]);
        assert_eq!(g[1], ["ext-falta-l1-1-0.dll"]);
        assert_eq!(g[2], ["tem.dll"]);
        assert_eq!(g[3], ["falta.dll", "..\\tem.dll", "c:tem.dll", "api-tem/x.dll"]);
    }

    #[test]
    fn o_modulo_de_prova_neste_sistema() {
        let b = include_bytes!("../../gerado/tls.bin");
        let nomes = Imagem::ler(b).unwrap().dependencias(b).unwrap();
        let pasta = pasta_do_sistema().unwrap();
        let g = separar(nomes, |_| panic!("não há conjunto de API nele"), |n| pasta.join(n).is_file());
        assert_eq!(g, [vec![], vec![], vec!["kernel32.dll".to_owned()], vec!["prova.dll".to_owned()]]);
        if let Ok(api) = pergunta() {
            assert!(!api("api-fruki-nao-existe-l1-1-0"));
        }
    }
}
