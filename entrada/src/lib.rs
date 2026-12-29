//! O controle: o que vai para o menu, o que vai para o jogo, e nunca os dois.
//!
//! A leitura do aparelho (`aparelhos`) só diz o que está apertado. Quem decide
//! é [`Entrada`], que não conhece aparelho nem Windows.

#[cfg(windows)]
mod aparelhos;
mod jogo;

#[cfg(windows)]
pub use aparelhos::{Aparelhos, xinput_get_state};
pub use jogo::{Pacote, publicar, xinput};

use fruki_core::fruki_menu::{FrukiAction, FrukiBindError, FrukiBinding, FrukiButton, FrukiControllerBindings, FrukiHotkey};

/// Abaixo disto o gatilho ou o direcional está solto: os valores que a
/// documentação do XInput recomenda.
const GATILHO_SOLTO: u8 = 30;
const GATILHO_APERTADO: u8 = 60;
const EIXO_SOLTO: u16 = 8689;
/// Quanto o direcional tem de andar para valer como seta no menu.
const EIXO_SETA: i16 = 16_000;
const REPETIR_DEPOIS_MS: u64 = 400;
const REPETIR_A_CADA_MS: u64 = 120;
/// Sem teclado por perto, é assim que se desiste de trocar um atalho.
const DESISTIR_MS: u64 = 10_000;

/// O aparelho como está agora. Os eixos crescem para a direita e para cima.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Controle {
    /// Máscaras de [`FrukiButton`]. Os gatilhos ficam só em `gatilhos`.
    pub botoes: u32,
    pub gatilhos: [u8; 2],
    /// Esquerdo x, y; direito x, y.
    pub eixos: [i16; 4],
}

/// Por onde o controle foi lido. Mudar de fonte vale como desligar e ligar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fonte {
    XInput(u8),
    DualSense,
}

/// O que esperar soltar antes de deixar passar ao jogo, parte por parte: quem
/// segura um botão antigo já pode usar os outros.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Presos {
    botoes: u32,
    gatilhos: [bool; 2],
    eixos: [bool; 2],
}

impl Presos {
    fn tudo_que_age(c: &Controle) -> Self {
        let fora = |a: i16, b: i16| a.unsigned_abs() > EIXO_SOLTO || b.unsigned_abs() > EIXO_SOLTO;
        Self {
            botoes: c.botoes,
            gatilhos: c.gatilhos.map(|g| g > GATILHO_SOLTO),
            eixos: [fora(c.eixos[0], c.eixos[1]), fora(c.eixos[2], c.eixos[3])],
        }
    }
    /// Continua preso só o que ainda não foi solto.
    fn e(self, o: Self) -> Self {
        let dois = |a: [bool; 2], b: [bool; 2]| [a[0] && b[0], a[1] && b[1]];
        Self { botoes: self.botoes & o.botoes, gatilhos: dois(self.gatilhos, o.gatilhos), eixos: dois(self.eixos, o.eixos) }
    }
    fn tirar(self, mut c: Controle) -> Controle {
        c.botoes &= !self.botoes;
        for i in 0..2 {
            if self.gatilhos[i] {
                c.gatilhos[i] = 0;
            }
            if self.eixos[i] {
                c.eixos[2 * i..2 * i + 2].fill(0);
            }
        }
        c
    }
}

/// O fim ou o tropeço de uma troca de atalho.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Troca {
    Feita(FrukiHotkey, FrukiBinding),
    /// Botões demais: continua esperando.
    Demais,
    /// O outro painel já usa: o atalho antigo continua valendo.
    Conflito,
    /// Tempo esgotado, foco ou controle perdido: o antigo continua valendo.
    Desistiu,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Quadro {
    pub atalho: Option<FrukiHotkey>,
    /// Para o menu, só com ele aberto. O segundo valor diz se é repetição.
    pub acao: Option<(FrukiAction, bool)>,
    pub troca: Option<Troca>,
    /// O que o jogo pode ver. `None`: nenhum controle ligado.
    pub jogo: Option<Controle>,
}

pub struct Entrada {
    atalhos: FrukiControllerBindings,
    trocando: Option<(FrukiHotkey, u64)>,
    fonte: Option<Fonte>,
    presos: Presos,
    /// O que já estava apertado quando o controle ou o foco voltou não aciona
    /// atalho nenhum até tudo ser solto.
    esperar_soltar: bool,
    gatilhos: u32,
    setas: u32,
    repetir: Option<(u32, u64)>,
}

impl Default for Entrada {
    /// Os dois direcionais apertados abrem o painel completo; os dois botões do
    /// meio, o rápido.
    fn default() -> Self {
        let mut atalhos = FrukiControllerBindings::default();
        for (qual, a, b) in [
            (FrukiHotkey::F9, FrukiButton::View, FrukiButton::Menu),
            (FrukiHotkey::F10, FrukiButton::LeftStick, FrukiButton::RightStick),
        ] {
            let par = FrukiBinding::new(a.mask() | b.mask()).expect("dois botões");
            atalhos.bind(qual, Some(par)).expect("os padrões não se cruzam");
        }
        Self {
            atalhos,
            trocando: None,
            fonte: None,
            presos: Presos::default(),
            esperar_soltar: false,
            gatilhos: 0,
            setas: 0,
            repetir: None,
        }
    }
}

const ACOES: [(FrukiButton, FrukiAction); 9] = [
    (FrukiButton::DpadUp, FrukiAction::Up),
    (FrukiButton::DpadDown, FrukiAction::Down),
    (FrukiButton::DpadLeft, FrukiAction::AdjustLeft),
    (FrukiButton::DpadRight, FrukiAction::AdjustRight),
    (FrukiButton::South, FrukiAction::Confirm),
    (FrukiButton::East, FrukiAction::Back),
    (FrukiButton::North, FrukiAction::ToggleDetails),
    (FrukiButton::Lb, FrukiAction::PreviousTab),
    (FrukiButton::Rb, FrukiAction::NextTab),
];
/// Só as setas repetem quando seguradas.
const REPETEM: usize = 4;

impl Entrada {
    pub fn atalho(&self, qual: FrukiHotkey) -> Option<FrukiBinding> {
        self.atalhos.get(qual)
    }

    pub fn trocando(&self) -> Option<FrukiHotkey> {
        self.trocando.map(|(q, _)| q)
    }

    pub fn fonte(&self) -> Option<Fonte> {
        self.fonte
    }

    /// O próximo botão, ou par, passa a ser o atalho `qual`.
    pub fn trocar(&mut self, qual: FrukiHotkey, agora_ms: u64) {
        self.atalhos.begin_capture(qual);
        self.trocando = Some((qual, agora_ms));
    }

    /// Desiste da troca; o atalho antigo continua. `false` se não havia troca.
    pub fn desistir(&mut self) -> bool {
        let havia = self.trocando.take().is_some();
        if havia {
            self.atalhos.cancel_capture();
        }
        havia
    }

    /// Uma leitura. `lido` é `None` sem controle; `menu` diz se há painel
    /// aberto, já contando o teclado deste quadro.
    pub fn quadro(&mut self, lido: Option<(Fonte, Controle)>, foco: bool, menu: bool, agora_ms: u64) -> Quadro {
        let mut q = Quadro::default();
        let Some((fonte, c)) = lido.filter(|_| foco) else {
            // Sem foco o jogo ainda tem um controle, mas parado.
            q.jogo = lido.map(|_| Controle::default());
            q.troca = self.desistir().then_some(Troca::Desistiu);
            self.fonte = None;
            self.repetir = None;
            return q;
        };
        let agem = Presos::tudo_que_age(&c);
        let voltou = self.fonte != Some(fonte);
        if voltou {
            // Nada do que já vem apertado é novo, nem para o jogo nem para nós.
            q.troca = self.desistir().then_some(Troca::Desistiu);
            self.fonte = Some(fonte);
            self.presos = agem;
            self.esperar_soltar = true;
        }

        // Um gatilho é botão com folga entre apertar e soltar, para não tremer.
        for (i, b) in [FrukiButton::Lt, FrukiButton::Rt].into_iter().enumerate() {
            let limite = if self.gatilhos & b.mask() != 0 { GATILHO_SOLTO } else { GATILHO_APERTADO };
            self.gatilhos = self.gatilhos & !b.mask() | if c.gatilhos[i] > limite { b.mask() } else { 0 };
        }
        let botoes = c.botoes | self.gatilhos;
        self.esperar_soltar &= botoes != 0;

        let mut nosso = menu || self.trocando.is_some();
        if !self.esperar_soltar {
            let e = self.atalhos.observe(botoes);
            nosso |= e.consumed;
            q.atalho = e.hotkey;
            if let Some((qual, par)) = e.captured {
                q.troca = Some(Troca::Feita(qual, par));
                self.trocando = None;
            } else if let Some(erro) = e.error {
                q.troca = Some(if erro == FrukiBindError::Conflicts { Troca::Conflito } else { Troca::Demais });
                if erro == FrukiBindError::Conflicts {
                    self.trocando = None;
                }
            } else if self.trocando.is_some_and(|(_, desde)| agora_ms.saturating_sub(desde) >= DESISTIR_MS) {
                self.desistir();
                q.troca = Some(Troca::Desistiu);
            }
            // Com um atalho ou uma troca no meio, nada disto é navegação.
            q.acao = self.navegar(&c, menu && !e.consumed, voltou, agora_ms);
        } else {
            q.acao = self.navegar(&c, menu, voltou, agora_ms);
        }

        if nosso {
            self.presos = agem;
            q.jogo = Some(Controle::default());
        } else {
            self.presos = self.presos.e(agem);
            q.jogo = Some(self.presos.tirar(c));
        }
        q
    }

    fn navegar(&mut self, c: &Controle, vale: bool, voltou: bool, agora: u64) -> Option<(FrukiAction, bool)> {
        let mut setas = c.botoes;
        for (longe, b) in [
            (c.eixos[1] > EIXO_SETA, FrukiButton::DpadUp),
            (c.eixos[1] < -EIXO_SETA, FrukiButton::DpadDown),
            (c.eixos[0] < -EIXO_SETA, FrukiButton::DpadLeft),
            (c.eixos[0] > EIXO_SETA, FrukiButton::DpadRight),
        ] {
            setas |= if longe { b.mask() } else { 0 };
        }
        let novas = setas & !self.setas;
        self.setas = setas;
        if !vale || voltou {
            self.repetir = None;
            return None;
        }
        if let Some(i) = ACOES.iter().position(|(b, _)| novas & b.mask() != 0) {
            let (b, acao) = ACOES[i];
            self.repetir = (i < REPETEM).then_some((b.mask(), agora + REPETIR_DEPOIS_MS));
            return Some((acao, false));
        }
        let (mascara, quando) = self.repetir?;
        if setas & mascara == 0 {
            self.repetir = None;
            return None;
        }
        if agora < quando {
            return None;
        }
        self.repetir = Some((mascara, agora + REPETIR_A_CADA_MS));
        ACOES.iter().find(|(b, _)| b.mask() == mascara).map(|&(_, a)| (a, true))
    }
}

/// O nome de um atalho, com os nomes do controle que está na mão.
pub fn por_extenso(par: Option<FrukiBinding>, fonte: Option<Fonte>) -> String {
    const XBOX: [&str; 17] =
        ["A", "B", "X", "Y", "cima", "baixo", "esquerda", "direita", "LB", "RB", "LT", "RT", "LS", "RS", "Menu", "View", "-"];
    const SONY: [&str; 17] = [
        "xis", "círculo", "quadrado", "triângulo", "cima", "baixo", "esquerda", "direita", "L1", "R1", "L2", "R2", "L3", "R3", "Options",
        "Create", "touchpad",
    ];
    let nomes = if fonte == Some(Fonte::DualSense) { SONY } else { XBOX };
    let Some(par) = par else { return "nenhum".to_owned() };
    let usados: Vec<_> = (0..17).filter(|i| par.mask() & 1 << i != 0).map(|i| nomes[i]).collect();
    usados.join(" + ")
}

#[cfg(any(windows, test))]
/// O DualSense pelo que o descritor HID dele declara: os números dos botões
/// apertados, o direcional em cruz (0 é cima, no sentido do relógio; fora de
/// 0 a 7 é solto), os eixos X, Y, Z, Rz e os gatilhos Rx, Ry.
fn dualsense(apertados: &[u16], cruz: u32, eixos: [u8; 4], gatilhos: [u8; 2]) -> Controle {
    use FrukiButton::*;
    // L2 e R2 (7 e 8) chegam também como gatilho; o 13 é o do sistema.
    const NUMEROS: [Option<FrukiButton>; 14] = [
        Some(West), Some(South), Some(East), Some(North), Some(Lb), Some(Rb), None, None, Some(View), Some(Menu), Some(LeftStick),
        Some(RightStick), None, Some(Touchpad),
    ];
    let mut botoes = 0;
    for &n in apertados {
        if let Some(Some(b)) = NUMEROS.get(usize::from(n).wrapping_sub(1)) {
            botoes |= b.mask();
        }
    }
    for (b, onde) in [(DpadUp, [7, 0, 1]), (DpadRight, [1, 2, 3]), (DpadDown, [3, 4, 5]), (DpadLeft, [5, 6, 7])] {
        if onde.contains(&cruz) {
            botoes |= b.mask();
        }
    }
    // 0 a 255 para o alcance todo; no HID o y cresce para baixo.
    let largo = |v: u8| (i32::from(v) * 257 - 32768) as i16;
    let [x, y, z, rz] = eixos;
    Controle { botoes, gatilhos, eixos: [largo(x), largo(255 - y), largo(z), largo(255 - rz)] }
}

/// Qual controle usar. Um só, sempre: com o Steam Input (ou outro emulador) o
/// mesmo DualSense aparece também como um controle XInput, e ler os dois faria
/// cada aperto valer duas vezes. Se existe XInput, o DualSense direto não conta.
///
/// Entre vários XInput fica o que já estava, até outro ser usado com ele parado.
#[cfg(any(windows, test))]
fn escolher(atual: Option<Fonte>, xinput: [Option<Controle>; 4], ds: Option<Controle>) -> Option<(Fonte, Controle)> {
    let age = |c: &Controle| Presos::tudo_que_age(c) != Presos::default();
    let ligados = || (0u8..4).filter_map(|i| Some((Fonte::XInput(i), xinput[usize::from(i)]?)));
    let mesmo = ligados().find(|(f, _)| Some(*f) == atual);
    if let Some(m) = mesmo.filter(|(_, c)| age(c)) {
        return Some(m);
    }
    ligados().find(|(_, c)| age(c)).or(mesmo).or_else(|| ligados().next()).or(ds.map(|c| (Fonte::DualSense, c)))
}

#[cfg(test)]
mod provas;
