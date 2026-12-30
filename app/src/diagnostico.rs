use std::{
    fs::{File, OpenOptions},
    io::{self, Write},
    path::Path,
    process::ExitCode,
    time::{SystemTime, UNIX_EPOCH},
};

fn identidade() -> &'static str {
    option_env!("FRUKI_BUILD_ID")
        .filter(|s| matches!(s.len(), 40 | 64) && s.bytes().all(|b| b.is_ascii_hexdigit()))
        .unwrap_or("nao-identificada")
}

fn abrir(pasta: &Path) -> io::Result<File> {
    if !pasta.is_absolute() || !pasta.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput, "pasta absoluta existente obrigatoria"));
    }
    let agora = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
    let nome = pasta.join(format!("fruki-diagnostico-{}-{agora}.txt", std::process::id()));
    let mut arquivo = OpenOptions::new().write(true).create_new(true).open(nome)?;
    writeln!(arquivo, "fruki_diag_v1\nversao={}\nbuild={}\ninicio=janela", env!("CARGO_PKG_VERSION"), identidade())?;
    arquivo.sync_data()?;
    Ok(arquivo)
}

fn registrar(mut arquivo: File, evento: &str) {
    if writeln!(arquivo, "fim={evento}").and_then(|()| arquivo.sync_data()).is_err() {
        eprintln!("Fruki: nao foi possivel concluir o diagnostico local");
    }
}

pub fn rodar(pasta: &Path, tarefa: impl FnOnce() -> ExitCode) -> ExitCode {
    let arquivo = match abrir(pasta) {
        Ok(v) => v,
        Err(_) => {
            eprintln!("Fruki: diagnostico requer pasta absoluta existente e gravavel");
            return ExitCode::from(2);
        }
    };
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(tarefa)) {
        Ok(codigo) => {
            registrar(arquivo, if codigo == ExitCode::SUCCESS { "ok" } else { "erro" });
            codigo
        }
        Err(panic) => {
            registrar(arquivo, "panic_unwind_thread_principal");
            std::panic::resume_unwind(panic)
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    #[test]
    fn propria_fixture() {
        let pasta = std::env::temp_dir().join(format!("fruki-diag-teste-{}-{}", std::process::id(),
            SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()));
        std::fs::create_dir(&pasta).unwrap();
        assert_eq!(rodar(Path::new("relativa"), || unreachable!()), ExitCode::from(2));
        assert_eq!(rodar(&pasta, || ExitCode::SUCCESS), ExitCode::SUCCESS);
        assert_eq!(rodar(&pasta, || ExitCode::FAILURE), ExitCode::FAILURE);
        assert!(std::panic::catch_unwind(|| rodar(&pasta, || panic!("marcador-ficticio-payload-nao-gravar"))).is_err());
        let arquivos: Vec<_> = std::fs::read_dir(&pasta).unwrap().map(|e| e.unwrap().path()).collect();
        let logs: Vec<_> = arquivos.iter().map(|p| std::fs::read_to_string(p).unwrap()).collect();
        assert_eq!(logs.len(), 3);
        for evento in ["ok", "erro", "panic_unwind_thread_principal"] {
            assert_eq!(logs.iter().filter(|s| s.ends_with(&format!("fim={evento}\n"))).count(), 1);
        }
        assert!(logs.iter().all(|s| s.contains("inicio=janela\n") && !s.contains("marcador-ficticio-payload-nao-gravar")));
        for p in arquivos { std::fs::remove_file(p).unwrap(); }
        std::fs::remove_dir(pasta).unwrap();
    }
}
