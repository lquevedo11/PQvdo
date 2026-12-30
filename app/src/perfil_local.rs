//! A real local-only host operation selected by explicit command, not a game.
pub fn rodar(numero: &str, nome: &str, pasta: &str) -> std::process::ExitCode {
    fn consultar(numero: &str, nome: &str, pasta: &str) -> Result<u64, Box<dyn std::error::Error>> {
        let numero = numero.parse::<u64>()?;
        let mut base = fruki_core::fruki_base_host::Session::open()?;
        let perfil = fruki_perfil_host::Session::open(&mut base, numero, nome, std::path::Path::new(pasta))?;
        Ok(perfil.quota_bytes()?)
    }
    match consultar(numero, nome, pasta) {
        Ok(resta) => {
            println!("Perfil local Fruki: {} bytes disponíveis; sem conta Xbox ou nuvem.", resta);
            std::process::ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("Perfil local Fruki: {err}");
            std::process::ExitCode::FAILURE
        }
    }
}
