//! `fruki.exe`: carrega um módulo D3D12 pelo carregador e pelo runtime da Fruki.

#[cfg(windows)]
mod conferir;
#[cfg(windows)]
mod ensaio;
#[cfg(windows)]
mod janela;
#[cfg(windows)]
mod painel;

fn main() -> std::process::ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        #[cfg(windows)]
        ["conferir"] => conferir::tudo(None),
        #[cfg(windows)]
        ["conferir", saida] => conferir::tudo(Some(saida.as_ref())),
        #[cfg(windows)]
        ["janela"] => conferir::sair(janela::rodar(None)),
        #[cfg(windows)]
        ["ensaio", saida] => conferir::sair(janela::rodar(Some(saida.into()))),
        ["--version"] => {
            println!("Fruki {}", env!("CARGO_PKG_VERSION"));
            std::process::ExitCode::SUCCESS
        }
        _ => {
            eprintln!(
                "Fruki {}: protótipo, ainda não roda jogo nenhum.\n\n  \
                 fruki conferir [pasta]   desenha a cena de prova pelo D3D12 do sistema e pela Fruki, e compara\n  \
                 fruki janela             a cena numa janela, com o menu (F9 e F10)\n  \
                 fruki ensaio <pasta>     usa o menu sozinho, confere o efeito e guarda as telas\n  \
                 fruki --version",
                env!("CARGO_PKG_VERSION")
            );
            std::process::ExitCode::from(2)
        }
    }
}
