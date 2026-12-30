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

/// Cada dono da coleta tem sua publicação. O número não se perde quando não
/// há controle: uma conexão nova nunca reaproveita de imediato um estado antigo.
#[derive(Default)]
struct Publicacao {
    atual: Option<Pacote>,
    numero: u32,
}

impl Publicacao {
    fn publicar(&mut self, c: Option<Controle>) {
        let Some(c) = c else {
            self.atual = None;
            return;
        };
        let botoes = BITS.iter().filter(|(b, _)| c.botoes & b.mask() != 0).fold(0, |s, (_, x)| s | x);
        let mut novo = Pacote { numero: self.numero, botoes, gatilhos: c.gatilhos, eixos: c.eixos };
        if self.atual != Some(novo) {
            self.numero = self.numero.wrapping_add(1);
            novo.numero = self.numero;
        }
        self.atual = Some(novo);
    }
}

static ATUAL: Mutex<Publicacao> = Mutex::new(Publicacao { atual: None, numero: 0 });

/// O que o programa vai ver a partir de agora. Só recebe o que
/// [`crate::Entrada`] deixou passar. Usada pela janela/ensaio.
pub fn publicar(c: Option<Controle>) {
    ATUAL.lock().unwrap_or_else(PoisonError::into_inner).publicar(c);
}

/// O controle da posição `qual`. Existe um só, na primeira.
pub fn xinput(qual: u32) -> Option<Pacote> {
    ATUAL.lock().unwrap_or_else(PoisonError::into_inner).atual.filter(|_| qual == 0)
}

/// O programa PC não roda nossa janela de prova. Possui seu próprio estado
/// de coleta, sem ler a publicação da janela e sem contornar Entrada/Rota.
/// `None` significa que não há foco comprovado: não se mantém controle antigo.
#[cfg(any(windows, test))]
#[derive(Default)]
pub(crate) struct ProgramaEntrada {
    entrada: crate::SessaoMenu,
    rota: crate::Rota,
    publicacao: Publicacao,
    janela: Option<usize>,
    vibra: Option<u32>,
}

#[cfg(any(windows, test))]
impl ProgramaEntrada {
    /// Onde está, no Windows, o controle que o programa vê na posição 0.
    pub(crate) fn posicao(&self) -> Option<u32> {
        self.rota.posicao()
    }

    pub(crate) fn vibrou(&mut self) {
        self.vibra = self.posicao();
    }

    /// O controle que ficou vibrando e já não é o do programa: foi trocado, ou a janela saiu da frente. Diz uma vez.
    pub(crate) fn parar(&mut self) -> Option<u32> {
        self.vibra.take_if(|v| self.rota.posicao() != Some(*v))
    }

    pub(crate) fn quadro(&mut self, lido: Option<&[(crate::Fonte, Controle)]>, agora: u64) -> Option<Pacote> {
        if lido.is_none() {
            self.rota = crate::Rota::default();
            self.janela = None;
        }
        let escolhido = lido.and_then(|ligados| self.rota.escolher(ligados, agora));
        // O modo programa usa a mesma sessão da janela, porém não possui
        // apresentação cooperante: sem confirmação, não há captura/menu.
        let q = self.entrada.quadro(escolhido, lido.is_some(), self.janela, agora);
        self.publicacao.publicar(q.jogo);
        self.publicacao.atual
    }

    /// Consulta o foco antes de ler qualquer controle e confirma a mesma
    /// janela após a coleta. A fonte de foco devolve somente HWND próprio
    /// verificado, nunca PID de outro processo. A troca de janela também conta
    /// como perda de foco; o coletor recebe ordem de redescobrir dispositivos.
    pub(crate) fn amostrar(
        &mut self, agora: u64, mut foco: impl FnMut() -> Option<usize>,
        ler: impl FnOnce(bool) -> Vec<(crate::Fonte, Controle)>,
    ) -> Option<Pacote> {
        let Some(antes) = foco() else { return self.quadro(None, agora) };
        let reiniciar = self.janela != Some(antes);
        if reiniciar {
            self.quadro(None, agora);
        }
        let ligados = ler(reiniciar);
        if foco() != Some(antes) {
            return self.quadro(None, agora);
        }
        self.janela = Some(antes);
        self.quadro(Some(&ligados), agora)
    }
}
