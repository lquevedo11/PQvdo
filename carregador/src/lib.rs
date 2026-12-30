//! Carrega um módulo PE32+ x64 na memória, ligando os nomes que ele importa a
//! endereços nossos. Escrito a partir da especificação pública "PE Format" da
//! Microsoft; os números entre parênteses são os deslocamentos dela.

mod pe;
#[cfg(windows)]
mod mapa;
#[cfg(all(windows, target_env = "msvc"))]
mod tls;
/// A reserva depende do linker da Microsoft; nos outros alvos, TLS é recusado.
#[cfg(all(windows, not(target_env = "msvc")))]
mod tls {
    use crate::pe::{Erro, Tls};
    pub enum Vaga {}
    impl Vaga {
        pub fn pedir(_: Tls) -> Result<Self, Erro> {
            Err(Erro::SemSuporte("TLS: só no alvo msvc"))
        }
        pub unsafe fn ligar(&self, _: *mut std::ffi::c_void) -> Result<(), Erro> {
            match *self {}
        }
        pub unsafe fn comecar(&self) {
            match *self {}
        }
        pub fn encerrar(&mut self) -> bool {
            match *self {}
        }
    }
}

#[cfg(windows)]
pub use mapa::Modulo;
pub use pe::{Erro, Imagem, Nome, Secao, Tls};
