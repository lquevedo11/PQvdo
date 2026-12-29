//! O controle como o programa o vê, pela forma pública do XInput.

use std::sync::{Mutex, PoisonError};

use fruki_core::fruki_menu::FrukiButton;

use crate::Controle;

/// Os campos de `XINPUT_STATE`, na ordem.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Pacote {
    pub numero: u32,
    pub botoes: u16,
    pub gatilhos: [u8; 2],
    pub eixos: [i16; 4],
}

const BITS: [(FrukiButton, u16); 14] = [
    (FrukiButton::DpadUp, 0x0001),
    (FrukiButton::DpadDown, 0x0002),
    (FrukiButton::DpadLeft, 0x0004),
    (FrukiButton::DpadRight, 0x0008),
    (FrukiButton::Menu, 0x0010),
    (FrukiButton::View, 0x0020),
    (FrukiButton::LeftStick, 0x0040),
    (FrukiButton::RightStick, 0x0080),
    (FrukiButton::Lb, 0x0100),
    (FrukiButton::Rb, 0x0200),
    (FrukiButton::South, 0x1000),
    (FrukiButton::East, 0x2000),
    (FrukiButton::West, 0x4000),
    (FrukiButton::North, 0x8000),
];

/// Se um jogo recebe este botão. O que não recebe serve de atalho sem tirar
/// nada dele.
pub fn visivel_ao_jogo(b: FrukiButton) -> bool {
    matches!(b, FrukiButton::Lt | FrukiButton::Rt) || BITS.iter().any(|(x, _)| *x == b)
}

static ATUAL: Mutex<Option<Pacote>> = Mutex::new(None);

/// O que o programa vai ver a partir de agora. Só recebe o que
/// [`crate::Entrada`] deixou passar.
///
/// shortcut: uma leitura por quadro; ler na própria chamada quando houver um
/// programa que pergunte mais vezes que isso.
pub fn publicar(c: Option<Controle>) {
    let mut a = ATUAL.lock().unwrap_or_else(PoisonError::into_inner);
    let numero = a.map_or(0, |p| p.numero);
    *a = c.map(|c| {
        let botoes = BITS.iter().filter(|(b, _)| c.botoes & b.mask() != 0).fold(0, |s, (_, x)| s | x);
        let mut novo = Pacote { numero, botoes, gatilhos: c.gatilhos, eixos: c.eixos };
        // O número só anda quando algo muda, como a documentação manda.
        if *a != Some(novo) {
            novo.numero = numero.wrapping_add(1);
        }
        novo
    });
}

/// O controle da posição `qual`. Existe um só, na primeira.
pub fn xinput(qual: u32) -> Option<Pacote> {
    (*ATUAL.lock().unwrap_or_else(PoisonError::into_inner)).filter(|_| qual == 0)
}
