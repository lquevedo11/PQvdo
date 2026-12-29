//! Carrega um módulo PE32+ x64 na memória, ligando os nomes que ele importa a
//! endereços nossos. Escrito a partir da especificação pública "PE Format" da
//! Microsoft; os números entre parênteses são os deslocamentos dela.

mod pe;
#[cfg(windows)]
mod mapa;

#[cfg(windows)]
pub use mapa::Modulo;
pub use pe::{Erro, Imagem, Nome, Secao};
