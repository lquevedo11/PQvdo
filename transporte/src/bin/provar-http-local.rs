//! Roda só a prova HTTP presa a 127.0.0.1 e confere, do lado do servidor, que
//! ninguém seguiu redirecionamento nem bateu na porta onde não se podia bater.
//!
//!     provar-http-local.exe
//!
//! Não escreve em disco, não lê nem muda a configuração de rede do Windows.

use std::net::TcpListener;
use std::path::Path;
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering::SeqCst};

#[path = "../main.rs"]
#[allow(dead_code)]
mod base;

const REGRESSOES: [&str; 3] = ["PASS 302 not followed", "PASS proxy refused", "PASS other URLs refused"];

fn provar(aqui: &Path, sem_timeout: bool) -> Result<(u8, String), String> {
    let abrir = |onde: &str| TcpListener::bind(onde).map_err(|e| e.to_string());
    let (servidor, armadilha) = (abrir("127.0.0.1:0")?, abrir("127.0.0.1:0")?);
    let porta = |l: &TcpListener| l.local_addr().map(|a| a.port()).map_err(|e| e.to_string());
    let (p, pa) = (porta(&servidor)?, porta(&armadilha)?);
    let (visto, batidas) = (Arc::new(base::Visto::default()), Arc::new(AtomicU32::new(0)));
    let v = visto.clone();
    std::thread::spawn(move || {
        for c in servidor.incoming().flatten() {
            let v = v.clone();
            std::thread::spawn(move || base::atender(c, &v, pa));
        }
    });
    // A mesma porta em IPv6, se este PC o tiver.
    for l in std::iter::once(armadilha).chain(TcpListener::bind(("::1", pa))) {
        let b = batidas.clone();
        std::thread::spawn(move || l.incoming().for_each(|_| { b.fetch_add(1, SeqCst); }));
    }
    let (ps, pas) = (p.to_string(), pa.to_string());
    let args: &[&str] = if sem_timeout { &[&ps, "sem-timeout", &pas] } else { &[&ps, &pas] };
    let r = base::rodar(&aqui.join("prova-http-local.exe"), args, aqui, 60)?;

    let regressoes = REGRESSOES.iter().filter(|l| r.tem(l)).count();
    let casos = r.texto.lines().filter(|l| l.starts_with("PASS ")).count() - regressoes;
    let (t, d, b) = (visto.tentativas.load(SeqCst), visto.destino.load(SeqCst), batidas.load(SeqCst));
    println!("    {casos} de 9 casos, {regressoes} de 3 recusas");
    println!("    servidor: {t} pedidos ao /retry, {d} ao destino do 302, {b} ligações à porta proibida");
    let limpo = r.codigo == Some(0) && regressoes == 3 && (t, d, b) == (2, 0, 0);
    Ok(match casos {
        9 if limpo && r.tem("FRUKI_HTTP_LOOPBACK_OK") => (0, "PASSOU".into()),
        8 if limpo && sem_timeout && r.tem("FRUKI_HTTP_LOOPBACK_INCOMPLETO") => (3, "NÃO PROVADO: o tempo limite foi pulado a pedido".into()),
        _ => (1, format!("FALHOU: {}", r.motivo())),
    })
}

fn main() -> ExitCode {
    // Só para o Wine, cujo WinHTTP corta no tempo certo mas com outro erro.
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let sem_timeout = args == ["--sem-timeout"];
    if !(args.is_empty() || sem_timeout) {
        println!("uso: provar-http-local.exe");
        return ExitCode::from(2);
    }
    let aqui = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_owned)).expect("a pasta do pacote");
    if let Err(e) = base::conferir_pacote(&aqui, &["provar-http-local.exe", "prova-http-local.exe"]) {
        println!("ERRO: {e}. Nada foi rodado");
        return ExitCode::from(2);
    }
    println!("pacote confere com o manifesto");
    // 0: tudo passou. 1: algo falhou. 3: ficou algo por provar.
    let (codigo, linha) = provar(&aqui, sem_timeout).unwrap_or_else(|e| (1, format!("FALHOU: {e}")));
    println!("\nRESULTADO\n  HTTP preso a 127.0.0.1: {linha}");
    ExitCode::from(codigo)
}
