//! O controle: o que vai para o menu, o que vai para o jogo, e nunca os dois.
//!
//! A leitura do aparelho (`aparelhos`) só diz o que está apertado. Quem decide
//! é [`Entrada`], que não conhece aparelho nem Windows.

#[cfg(windows)]
mod aparelhos;
mod jogo;
mod menu_sessao;
mod perfil;
mod rota;

#[cfg(windows)]
pub use aparelhos::{Aparelhos, iniciar_programa, xinput_get_state, xinput_get_state_programa};
pub use jogo::{Pacote, publicar, visivel_ao_jogo, xinput};
pub use menu_sessao::SessaoMenu;
pub use perfil::{Familia, Perfil, gravar};
pub use rota::Rota;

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

/// Por onde o controle foi lido. O número separa dois do mesmo tipo. Mudar de
/// fonte vale como desligar e ligar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fonte {
    XInput(u32),
    DualSense(u32),
}

impl Fonte {
    pub fn familia(self) -> Familia {
        match self {
            Fonte::XInput(_) => Familia::Xbox,
            Fonte::DualSense(_) => Familia::DualSense,
        }
    }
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
    Feita(FrukiHotkey, FrukiButton),
    /// Mais de um botão. Num par o jogo veria o primeiro antes de o segundo
    /// chegar, e segurar o primeiro para ver seria atraso em todo aperto dele.
    Demais,
    /// O menu precisa deste botão: como atalho, o controle não o usaria mais.
    DoMenu,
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
    /// Um atalho por botão, para cada família: o que sobra num controle não
    /// existe no outro.
    perfil: Perfil,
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
    fn default() -> Self {
        Self::com(Perfil::default())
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
/// Estes o menu não pode perder; os das abas, sim.
const DO_MENU: usize = 7;

fn do_menu(b: FrukiButton) -> bool {
    ACOES[..DO_MENU].iter().any(|(x, _)| *x == b)
}

impl Entrada {
    pub fn com(perfil: Perfil) -> Self {
        Self {
            atalhos: FrukiControllerBindings::default(),
            perfil,
            trocando: None,
            fonte: None,
            presos: Presos::default(),
            esperar_soltar: false,
            gatilhos: 0,
            setas: 0,
            repetir: None,
        }
    }

    pub fn perfil(&self) -> &Perfil {
        &self.perfil
    }

    /// O atalho no controle que está na mão.
    pub fn atalho(&self, qual: FrukiHotkey) -> Option<FrukiButton> {
        self.perfil.atalho(self.fonte?.familia(), qual)
    }

    /// Tira o atalho do controle que está na mão. `false` se não havia.
    pub fn tirar(&mut self, qual: FrukiHotkey) -> bool {
        let Some(f) = self.fonte else { return false };
        let havia = self.perfil.atalho(f.familia(), qual).is_some();
        self.perfil.por(f.familia(), qual, None);
        self.aplicar(f.familia());
        havia
    }

    /// Passa os atalhos da família ao modelo do núcleo.
    fn aplicar(&mut self, f: Familia) {
        for limpar in [true, false] {
            for qual in [FrukiHotkey::F9, FrukiHotkey::F10] {
                let b = self.perfil.atalho(f, qual).filter(|_| !limpar);
                let b = b.map(|b| FrukiBinding::new(b.mask()).expect("um botão"));
                self.atalhos.bind(qual, b).expect("o perfil não repete botão");
            }
        }
    }

    /// Os botões que são atalho: o jogo nunca os vê, nem um pouco.
    fn reservados(&self) -> u32 {
        [FrukiHotkey::F9, FrukiHotkey::F10].iter().filter_map(|&q| self.atalhos.get(q)).fold(0, |m, b| m | b.mask())
    }

    pub fn trocando(&self) -> Option<FrukiHotkey> {
        self.trocando.map(|(q, _)| q)
    }

    pub fn fonte(&self) -> Option<Fonte> {
        self.fonte
    }

    /// O próximo botão passa a ser o atalho `qual`.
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

    /// Uma leitura. `lido` é `None` sem controle; `menu` diz se há um painel que
    /// usa o controle, já contando o teclado deste quadro. O rápido só mostra,
    /// e não conta.
    pub fn quadro(&mut self, lido: Option<(Fonte, Controle)>, foco: bool, menu: bool, agora_ms: u64) -> Quadro {
        self.quadro_com_atalhos(lido, foco, menu, true, agora_ms)
    }

    /// Sem renderer cooperante, nenhum atalho reservado captura um botão.
    pub(crate) fn quadro_com_atalhos(&mut self, lido: Option<(Fonte, Controle)>, foco: bool, menu: bool, atalhos: bool, agora_ms: u64) -> Quadro {
        let mut q = Quadro::default();
        if !atalhos { self.desistir(); }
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
            self.aplicar(fonte.familia());
        }

        // Um gatilho é botão com folga entre apertar e soltar, para não tremer.
        for (i, b) in [FrukiButton::Lt, FrukiButton::Rt].into_iter().enumerate() {
            let limite = if self.gatilhos & b.mask() != 0 { GATILHO_SOLTO } else { GATILHO_APERTADO };
            self.gatilhos = self.gatilhos & !b.mask() | if c.gatilhos[i] > limite { b.mask() } else { 0 };
        }
        let botoes = c.botoes | self.gatilhos;
        // Só os atalhos interessam fora de uma troca: o resto pode estar
        // apertado, que jogar é isso.
        let reservados = if atalhos { self.reservados() } else { 0 };
        let atalho = botoes & reservados;
        self.esperar_soltar &= atalho != 0;

        let mut nosso = menu || self.trocando.is_some();
        let mut navega = menu && self.trocando.is_none();
        if self.trocando.is_some() {
            self.trocar_agora(botoes, fonte.familia(), agora_ms, &mut q);
        } else if atalhos && !self.esperar_soltar {
            q.atalho = self.atalhos.observe(atalho).hotkey;
            // O painel completo toma o controle já neste quadro.
            nosso |= q.atalho == Some(FrukiHotkey::F10);
            navega &= q.atalho.is_none();
        }
        // Um botão de atalho não navega.
        let sem_atalho = Controle { botoes: c.botoes & !reservados, ..c };
        q.acao = self.navegar(&sem_atalho, navega, voltou, agora_ms);

        if nosso {
            self.presos = agem;
            q.jogo = Some(Controle::default());
        } else {
            self.presos = self.presos.e(agem);
            q.jogo = Some(self.presos.tirar(c));
        }
        if let Some(j) = &mut q.jogo {
            // Recalcula: uma troca pode ter acabado neste quadro.
            let fora = if atalhos { self.reservados() } else { 0 };
            j.botoes &= !fora;
            for (i, b) in [FrukiButton::Lt, FrukiButton::Rt].into_iter().enumerate() {
                if fora & b.mask() != 0 {
                    j.gatilhos[i] = 0;
                }
            }
        }
        q
    }

    /// Um passo da troca de atalho.
    fn trocar_agora(&mut self, botoes: u32, familia: Familia, agora_ms: u64, q: &mut Quadro) {
        let Some((qual, desde)) = self.trocando else { return };
        let e = self.atalhos.observe(botoes);
        if let Some((_, b)) = e.captured {
            // O núcleo aceita mais do que aqui se aceita; o de antes volta.
            q.troca = Some(match perfil::um_so(b.mask()) {
                Some(b) if do_menu(b) => Troca::DoMenu,
                Some(b) => {
                    self.perfil.por(familia, qual, Some(b));
                    Troca::Feita(qual, b)
                }
                None => Troca::Demais,
            });
            self.trocando = None;
            self.aplicar(familia);
        } else if e.error == Some(FrukiBindError::Conflicts) {
            q.troca = Some(Troca::Conflito);
            self.trocando = None;
        } else if e.error.is_some() {
            q.troca = Some(Troca::Demais);
            self.desistir();
        } else if agora_ms.saturating_sub(desde) >= DESISTIR_MS {
            self.desistir();
            q.troca = Some(Troca::Desistiu);
        }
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

/// O nome de um botão, como está escrito no controle.
pub fn por_extenso(b: Option<FrukiButton>, familia: Familia) -> &'static str {
    const XBOX: [&str; 17] =
        ["A", "B", "X", "Y", "cima", "baixo", "esquerda", "direita", "LB", "RB", "LT", "RT", "LS", "RS", "Menu", "View", "-"];
    const SONY: [&str; 17] = [
        "xis", "círculo", "quadrado", "triângulo", "cima", "baixo", "esquerda", "direita", "L1", "R1", "L2", "R2", "L3", "R3", "Options",
        "Create", "touchpad",
    ];
    let nomes = if familia == Familia::DualSense { SONY } else { XBOX };
    b.map_or("nenhum", |b| nomes[b as usize])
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

#[cfg(test)]
mod provas;
