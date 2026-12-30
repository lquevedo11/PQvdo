//! O runtime D3D12 da Fruki: objetos COM próprios, com a disposição pública do
//! `d3d12.h`, por cima do D3D12 do sistema.
//!
//! Dispositivos e filhos gráficos são nossos. Só os controladores públicos
//! de configuração diagnóstica, quando pedidos, são do sistema. O que
//! ainda não existe é recusado com `E_NOINTERFACE` ou `E_NOTIMPL`, nunca
//! fingido. Escrito a partir da documentação pública do Direct3D 12.
#![cfg(windows)]
#![allow(non_snake_case)]

#[macro_use]
mod comum;
mod apresenta;
mod depuracao;
mod device10;
mod dispositivo;
mod dxgi;
mod envios;
mod fila;
mod geometria_raios;
mod lista;
mod lista8;
mod recurso;
mod raios;

/// Os testes que trocam métodos do dispositivo do sistema, que é um só por
/// placa, rodam um por vez.
#[cfg(test)]
static UM_POR_VEZ: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub use apresenta::{Apresentador, Feito, Painel};
pub use comum::{Marco, executar, retidas, vivos};
pub use envios::{Entrega, Envios, ErroEnvio, Passo};
pub use geometria_raios::InstanciaRaios;
pub use raios::{CenaRaios, MedidaRaios, construir_raios, medir_raios};
pub use dispositivo::{envolver, medir, nomes, ordinal, usar_politica};
pub use recurso::{biblioteca, lugar_real};
