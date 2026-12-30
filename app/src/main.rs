//! `fruki.exe`: carrega um módulo D3D12 pelo carregador e pelo runtime da Fruki.

#[cfg(windows)]
mod cache;
#[cfg(windows)]
mod conferir;
#[cfg(windows)]
mod dependencias;
#[cfg(windows)]
mod device10;
#[cfg(any(windows, test))]
mod diagnostico;
#[cfg(windows)]
mod dxgi;
#[cfg(windows)]
mod identidade;
#[cfg(windows)]
mod ensaio;
#[cfg(windows)]
mod enviar;
#[cfg(windows)]
mod interfaces;
#[cfg(windows)]
mod janela;
#[cfg(windows)]
mod medir;
#[cfg(windows)]
mod painel;
#[cfg(windows)]
mod perfil_cache;
#[cfg(all(windows, feature = "perfil-host"))]
mod perfil_local;
#[cfg(windows)]
mod placa;
#[cfg(windows)]
mod programa;
#[cfg(windows)]
mod teto;
#[cfg(windows)]
mod transbordo;

fn main() -> std::process::ExitCode {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let qual = args.iter().position(|a| a == "--placa").map(|i| args.drain(i..args.len().min(i + 2)).nth(1).unwrap_or_default());
    #[cfg(windows)]
    if matches!(args.first().map(String::as_str), Some("conferir" | "janela" | "diagnostico" | "ensaio" | "transbordo" | "interfaces" | "device10" | "dxgi" | "programa" | "medir" | "teto" | "cache"))
        && let Err(e) = placa::escolher(qual.as_deref())
    {
        return conferir::sair(Err(e));
    }
    #[cfg(not(windows))]
    drop(qual);
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        #[cfg(windows)]
        ["conferir"] => conferir::tudo(None),
        #[cfg(windows)]
        ["conferir", saida] => conferir::tudo(Some(saida.as_ref())),
        #[cfg(windows)]
        ["janela"] => conferir::sair(janela::rodar(None)),
        #[cfg(windows)]
        ["diagnostico", pasta, "janela"] => diagnostico::rodar(pasta.as_ref(), || conferir::sair(janela::rodar(None))),
        #[cfg(windows)]
        ["janela", "ajustes", pasta] => conferir::sair(janela::rodar_com_ajustes(pasta.into())),
        #[cfg(windows)]
        ["ensaio", saida] => conferir::sair(janela::rodar(Some(saida.into()))),
        #[cfg(windows)]
        ["transbordo"] => transbordo::rodar(),
        #[cfg(windows)]
        ["interfaces"] => interfaces::rodar(None),
        #[cfg(windows)]
        ["interfaces", pasta] => interfaces::rodar(Some(pasta.as_ref())),
        #[cfg(windows)]
        ["device10"] => device10::rodar(),
        #[cfg(windows)]
        ["dxgi"] => dxgi::rodar(),
        #[cfg(windows)]
        ["programa", exe] => programa::rodar(exe.as_ref(), None),
        #[cfg(windows)]
        ["programa", exe, "efeitos", pasta] => programa::rodar(exe.as_ref(), Some(pasta.as_ref())),
        #[cfg(windows)]
        ["dependencias", exe] => dependencias::rodar(exe.as_ref(), false),
        #[cfg(windows)]
        ["dependencias", exe, "nomes"] => dependencias::rodar(exe.as_ref(), true),
        #[cfg(windows)]
        ["medir", pasta] => medir::rodar(pasta.as_ref()),
        #[cfg(windows)]
        ["teto", pasta] => teto::rodar(pasta.as_ref()),
        #[cfg(windows)]
        ["cache", pasta] => perfil_cache::rodar(pasta.as_ref()),
        #[cfg(all(windows, feature = "perfil-host"))]
        ["perfil-local", numero, nome, pasta] => perfil_local::rodar(numero, nome, pasta),
        ["--version"] => {
            println!("Fruki {}", env!("CARGO_PKG_VERSION"));
            std::process::ExitCode::SUCCESS
        }
        _ => {
            eprintln!(
                "Fruki {}: protótipo, ainda não roda jogo nenhum.\n\n  \
                 fruki conferir [pasta]   desenha a cena de prova pelo D3D12 do sistema e pela Fruki, e compara\n  \
                 fruki janela             a cena numa janela, com o menu (F9 e F10)\n  \
                 fruki janela ajustes <pasta absoluta> guarda apenas ajustes Fruki nesta pasta\n  \
                 fruki diagnostico <pasta absoluta existente> janela  registra inicio/fim local; nao gera minidump\n  \
                 fruki ensaio <pasta>     usa o menu sozinho, confere o efeito e guarda as telas\n  \
                 fruki transbordo         prova a reserva de memória do PC com uma textura pequena\n  \
                 fruki interfaces [pasta] exercita o ID3D12Device1 no sistema e na Fruki; com pasta, prova o cache\n  \
                 fruki device10           exercita o ID3D12Device10 e a lista de comandos 8 no sistema e na Fruki\n  \
                 fruki dxgi               abre janelas e apresenta pelo DXGI, no sistema e na Fruki, e compara\n  \
                 fruki programa <exe>     abre um programa D3D12 de PC simples pela Fruki; diz o que falta se não der\n  \
                 fruki programa <exe> efeitos <pasta>  o mesmo, com a FidelityFX oficial da AMD que está na pasta\n  \
                 fruki dependencias <exe> [nomes]  conta as bibliotecas que ele declara, só lendo o arquivo\n  \
                 fruki medir <pasta>      a mesma carga com e sem o controlador de memória, com os tempos e o ruído\n  \
                 fruki teto <pasta>       ofertas entregues no prazo sob um teto de memória inventado\n  \
                 fruki cache <pasta>      onde vai o tempo de criar pipelines, com e sem o nosso cache\n  \
                 fruki --version\n\n\
                 --placa <parte do nome>  escolhe a placa; sem isto, a de maior desempenho",
                env!("CARGO_PKG_VERSION")
            );
            std::process::ExitCode::from(2)
        }
    }
}
