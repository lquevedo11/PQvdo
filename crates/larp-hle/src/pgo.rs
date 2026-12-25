//! Polar: a medição do PGO, só na versão de coleta (`--cfg polar_pgo_gen`).
//!
//! O runtime do LLVM acrescenta ao arquivo os contadores inteiros a cada
//! gravação, e o `merge` soma tudo. Por isso cada gravação vai para um arquivo
//! próprio, `polar-<pid>-<n>.profraw`, já completo: de cada partida vale só o
//! de maior número que o `llvm-profdata` conseguir ler.

use std::ffi::{CString, c_char};
use std::sync::Mutex;

const PASTA: &str = "C:/PolarBuild/pgo-data";

unsafe extern "C" {
    fn __llvm_profile_write_file() -> i32;
    fn __llvm_profile_set_filename(name: *const c_char);
}

/// O número do próximo arquivo. A trava também separa a gravação periódica da
/// final: o runtime usa áreas globais sem trava própria.
static PROXIMO: Mutex<u32> = Mutex::new(0);

fn aponta(pasta: &str, n: u32) {
    if let Ok(nome) = CString::new(format!("{pasta}/polar-%p-{n:04}.profraw")) {
        // SAFETY: texto terminado em zero; o runtime guarda uma cópia.
        unsafe { __llvm_profile_set_filename(nome.as_ptr()) };
    }
}

fn grava_em(pasta: &str) {
    let mut n = PROXIMO.lock().unwrap_or_else(|e| e.into_inner());
    aponta(pasta, *n);
    // SAFETY: rotina do runtime de perfil do LLVM, ligada por -C profile-generate.
    if unsafe { __llvm_profile_write_file() } != 0 {
        eprintln!("medição do PGO: a gravação {n} em {pasta} falhou");
    }
    *n += 1;
    // O runtime grava mais uma vez se o programa sair por `main`: que não seja por cima desta.
    aponta(pasta, *n);
}

/// Grava a medição até aqui.
pub fn grava() {
    grava_em(PASTA);
}

/// Grava a cada 2 min, para não perder a medição se o jogo cair. Chamar só ao
/// abrir o jogo: preparar shaders também rodaria e entraria na conta.
pub fn inicia() {
    // O runtime não cria a pasta: sem ela, a medição inteira se perde calada.
    if let Err(e) = std::fs::create_dir_all(PASTA) {
        eprintln!("medição do PGO: a pasta {PASTA} não pôde ser criada: {e}");
    }
    aponta(PASTA, 0);
    std::thread::spawn(|| {
        loop {
            std::thread::sleep(std::time::Duration::from_secs(120));
            grava();
        }
    });
}
