//! Um jogo de mentira do outro lado: anota tudo o que veria do controle, e o
//! que não era para ele não pode aparecer.

use fruki_core::fruki_menu::{FrukiBindError, FrukiBinding, FrukiButton as B, FrukiHotkey::*, FrukiMenu, FrukiPanel};

use super::*;

const X: Fonte = Fonte::XInput(0);

fn com(botoes: &[B]) -> Controle {
    Controle { botoes: botoes.iter().fold(0, |m, b| m | b.mask()), ..Default::default() }
}

/// O programa inteiro em miniatura: menu, entrada e o jogo que só anota.
struct Mesa {
    e: Entrada,
    menu: FrukiMenu,
    agora: u64,
    /// Tudo o que o jogo viu diferente de parado.
    jogo: Vec<Controle>,
    viradas: usize,
    trocas: Vec<Troca>,
}

impl Mesa {
    fn nova() -> Self {
        Self { e: Entrada::default(), menu: FrukiMenu::default(), agora: 0, jogo: vec![], viradas: 0, trocas: vec![] }
    }
    fn cru(&mut self, lido: Option<(Fonte, Controle)>, foco: bool) -> Quadro {
        self.agora += 16;
        let q = self.e.quadro(lido, foco, self.menu.panel() != FrukiPanel::Closed, self.agora);
        if let Some(a) = q.atalho {
            self.viradas += 1;
            self.menu.key_down(a, false);
        }
        if let Some((a, r)) = q.acao {
            self.menu.navigate(a, r, &[4]);
        }
        self.trocas.extend(q.troca);
        self.jogo.extend(q.jogo.filter(|j| *j != Controle::default()));
        q
    }
    /// Segura isto por `n` leituras.
    fn segura(&mut self, c: Controle, n: usize) {
        (0..n).for_each(|_| drop(self.cru(Some((X, c)), true)));
    }
    fn solta(&mut self) {
        self.segura(Controle::default(), 2);
    }
    /// O F10 do teclado, como a janela o trata.
    fn f10(&mut self) {
        self.e.desistir();
        self.menu.key_down(F10, false);
    }
    fn atalhos(&self) -> [Option<FrukiBinding>; 2] {
        [self.e.atalho(F9), self.e.atalho(F10)]
    }
    fn nada_vazou(&self) {
        assert_eq!(self.jogo, []);
    }
}

/// Aberta pelo teclado, com o controle parado.
fn aberta() -> Mesa {
    let mut m = Mesa::nova();
    m.solta();
    m.f10();
    m
}

#[test]
fn com_o_menu_fechado_o_jogo_ve_tudo() {
    let mut m = Mesa::nova();
    m.solta();
    let c = Controle { botoes: B::South.mask(), gatilhos: [200, 3], eixos: [30_000, -5, 7, -30_000] };
    assert_eq!(m.cru(Some((X, c)), true).jogo, Some(c));
}

#[test]
fn aberto_o_menu_fica_com_tudo() {
    let mut m = aberta();
    let c = Controle { botoes: B::DpadDown.mask() | B::West.mask(), gatilhos: [255, 255], eixos: [i16::MIN, i16::MAX, 20_000, -20_000] };
    m.segura(c, 5);
    m.solta();
    m.nada_vazou();
}

#[test]
fn trocar_o_atalho_nao_vaza_nem_abre_nada() {
    let mut m = aberta();
    m.segura(com(&[B::South]), 3);
    m.e.trocar(F9, m.agora);
    m.segura(com(&[B::South]), 3); // o mesmo aperto que pediu a troca
    m.solta();
    // Um depois do outro, com o par que hoje abre o painel completo no meio.
    m.segura(com(&[B::Lb]), 2);
    m.segura(com(&[B::Lb, B::West]), 4);
    m.segura(com(&[B::West]), 1);
    m.solta();
    let novo = FrukiBinding::new(B::Lb.mask() | B::West.mask()).unwrap();
    assert_eq!(m.trocas, [Troca::Feita(F9, novo)]);
    assert_eq!(m.e.atalho(F9), Some(novo));
    assert_eq!((m.viradas, m.menu.panel(), m.e.trocando()), (0, FrukiPanel::Advanced, None));
    m.nada_vazou();
}

#[test]
fn conflito_guarda_os_dois_atalhos() {
    let mut m = aberta();
    let antes = m.atalhos();
    m.e.trocar(F9, m.agora);
    m.solta();
    m.segura(com(&[B::LeftStick, B::RightStick]), 3); // é o do painel completo
    m.solta();
    // E um só botão do par também: ele abriria antes do par se completar.
    m.e.trocar(F9, m.agora);
    m.solta();
    m.segura(com(&[B::LeftStick]), 3);
    m.solta();
    assert_eq!(m.trocas, [Troca::Conflito, Troca::Conflito]);
    assert_eq!((m.atalhos(), m.viradas, m.e.trocando()), (antes, 0, None));
    m.nada_vazou();
    assert_eq!(m.e.atalhos.bind(F9, antes[1]), Err(FrukiBindError::Conflicts));
}

#[test]
fn desistir_guarda_o_atalho_de_todo_jeito() {
    let antes = Mesa::nova().atalhos();
    let par = com(&[B::Lb, B::Rb]);
    // Pelo teclado, no meio do aperto; pelo tempo; sem foco; sem controle.
    for jeito in 0..4 {
        let mut m = aberta();
        m.e.trocar(F10, m.agora);
        m.solta();
        m.segura(par, 2);
        match jeito {
            0 => assert!(m.e.desistir()),
            1 => m.agora += DESISTIR_MS,
            2 => drop(m.cru(Some((X, par)), false)),
            _ => drop(m.cru(None, true)),
        }
        // Na hora, sem esperar o controle voltar: o teclado precisa do menu.
        assert!(jeito == 1 || m.e.trocando().is_none(), "jeito {jeito}");
        m.segura(par, 3);
        m.solta();
        assert_eq!((m.atalhos(), m.viradas, m.e.trocando()), (antes, 0, None), "jeito {jeito}");
        assert_eq!(m.trocas.len(), usize::from(jeito != 0), "jeito {jeito}");
        m.nada_vazou();
    }
}

#[test]
fn botoes_demais_avisa_e_continua_esperando() {
    let mut m = aberta();
    m.e.trocar(F9, m.agora);
    m.solta();
    m.segura(com(&[B::Lb, B::Rb, B::West]), 3);
    assert_eq!((&m.trocas[..], m.e.trocando()), (&[Troca::Demais][..], Some(F9)));
    m.solta();
    m.segura(com(&[B::Touchpad]), 2);
    m.solta();
    assert_eq!(m.e.atalho(F9).unwrap().mask(), B::Touchpad.mask());
    m.nada_vazou();
}

#[test]
fn um_aperto_vira_o_painel_uma_vez() {
    let mut m = Mesa::nova();
    m.solta();
    let par = com(&[B::LeftStick, B::RightStick]);
    for (n, painel) in [(1, FrukiPanel::Advanced), (2, FrukiPanel::Closed)] {
        m.segura(par, 200);
        assert_eq!((m.viradas, m.menu.panel()), (n, painel));
        m.segura(com(&[B::RightStick]), 20); // solta um e aperta de novo: ainda é o mesmo
        m.segura(par, 20);
        m.solta();
        assert_eq!(m.viradas, n);
    }
    m.nada_vazou();
}

#[test]
fn gatilho_no_limite_nao_treme() {
    let mut m = Mesa::nova();
    m.e.atalhos.bind(F9, Some(FrukiBinding::new(B::Lt.mask()).unwrap())).unwrap();
    m.solta();
    for g in [58, 61, 59, 61, 40, 61, 31, 61] {
        m.segura(Controle { gatilhos: [g, 0], ..Default::default() }, 1);
    }
    assert_eq!(m.viradas, 1);
}

#[test]
fn o_que_fechou_o_menu_nao_chega_ao_jogo() {
    let mut m = aberta();
    let tudo = Controle { botoes: B::East.mask(), gatilhos: [0, 255], eixos: [0, 0, 25_000, 0] };
    m.segura(tudo, 50);
    assert_eq!(m.menu.panel(), FrukiPanel::Closed);
    m.nada_vazou();
    // Um botão novo já passa, com o antigo ainda preso.
    m.segura(Controle { botoes: tudo.botoes | B::South.mask(), ..tudo }, 1);
    assert_eq!(m.jogo, [com(&[B::South])]);
    m.jogo.clear();
    m.solta();
    m.nada_vazou();
    // E solto e apertado de novo, vale.
    m.segura(tudo, 1);
    assert_eq!(m.jogo, [tudo]);
}

#[test]
fn fechar_pelo_teclado_tambem_segura() {
    let mut m = aberta();
    m.segura(com(&[B::South]), 3);
    m.f10();
    m.segura(com(&[B::South]), 10);
    assert_eq!(m.menu.panel(), FrukiPanel::Closed);
    m.solta();
    m.nada_vazou();
}

#[test]
fn segurar_atraves_de_religar_foco_ou_troca_de_fonte_nao_vaza() {
    // Só o atalho, que sozinho abriria o painel; e ele com o resto do controle.
    let so = com(&[B::LeftStick, B::RightStick]);
    let tudo = Controle { gatilhos: [255, 0], eixos: [0, 32_000, 0, 0], ..so };
    for (jeito, c) in (0..3).flat_map(|j| [(j, so), (j, tudo)]) {
        let mut m = Mesa::nova();
        m.solta();
        let fonte = match jeito {
            0 => {
                m.cru(None, true);
                X
            }
            1 => {
                m.cru(Some((X, c)), false);
                X
            }
            _ => Fonte::DualSense,
        };
        // Volta com tudo apertado, inclusive o atalho do painel completo.
        (0..30).for_each(|_| drop(m.cru(Some((fonte, c)), true)));
        assert_eq!((m.viradas, m.menu.panel()), (0, FrukiPanel::Closed), "jeito {jeito}");
        m.nada_vazou();
        (0..2).for_each(|_| drop(m.cru(Some((fonte, Controle::default())), true)));
        m.cru(Some((fonte, com(&[B::LeftStick, B::RightStick]))), true);
        assert_eq!(m.viradas, 1, "depois de solto o atalho volta a valer");
        m.nada_vazou();
    }
}

#[test]
fn sem_foco_o_jogo_ve_o_controle_parado_e_sem_controle_nenhum() {
    let mut m = Mesa::nova();
    m.solta();
    assert_eq!(m.cru(Some((X, com(&[B::South]))), false).jogo, Some(Controle::default()));
    assert_eq!(m.cru(None, true).jogo, None);
}

#[test]
fn menu_aberto_na_volta_nao_navega_com_o_que_ja_vinha() {
    let mut m = aberta();
    m.cru(None, true);
    m.segura(com(&[B::East]), 40);
    assert_eq!(m.menu.panel(), FrukiPanel::Advanced);
    m.solta();
    m.segura(com(&[B::East]), 1);
    assert_eq!(m.menu.panel(), FrukiPanel::Closed);
}

#[test]
fn f10_recupera_sempre() {
    // Trocando atalho, sem controle, sem foco, com botões presos: abre e fecha.
    let mut m = aberta();
    let antes = m.atalhos();
    m.e.trocar(F10, m.agora);
    m.solta();
    m.segura(com(&[B::Lb]), 2);
    m.f10();
    assert_eq!((m.menu.panel(), m.e.trocando(), m.atalhos()), (FrukiPanel::Closed, None, antes));
    m.segura(com(&[B::Lb]), 5);
    m.nada_vazou();
    m.cru(None, false);
    m.f10();
    assert_eq!(m.menu.panel(), FrukiPanel::Advanced);
}

#[test]
fn segurar_a_seta_repete_e_confirmar_nao() {
    let mut m = aberta();
    let mut acoes = |c, n| (0..n).filter_map(|_| m.cru(Some((X, c)), true).acao).collect::<Vec<_>>();
    let desce = acoes(Controle { eixos: [0, -30_000, 0, 0], ..Default::default() }, 63); // um segundo
    assert_eq!(desce[0], (FrukiAction::Down, false));
    assert!((4..=7).contains(&desce.len()) && desce[1..].iter().all(|a| *a == (FrukiAction::Down, true)), "{desce:?}");
    acoes(Controle::default(), 1);
    assert_eq!(acoes(com(&[B::South]), 63), [(FrukiAction::Confirm, false)]);
}

#[test]
fn steam_input_nao_faz_valer_em_dobro() {
    let a = com(&[B::South]);
    let nada = Controle::default();
    let so = |i: usize, c| std::array::from_fn(|n| (n == i).then_some(c));
    // O mesmo aperto pelos dois caminhos: só o XInput conta, mesmo atrasado.
    assert_eq!(escolher(None, so(0, a), Some(a)), Some((X, a)));
    assert_eq!(escolher(Some(X), so(0, nada), Some(a)), Some((X, nada)));
    assert_eq!(escolher(None, [None; 4], Some(a)), Some((Fonte::DualSense, a)));
    assert_eq!(escolher(Some(Fonte::DualSense), so(2, nada), Some(a)), Some((Fonte::XInput(2), nada)));
    // Dois XInput: fica o atual até o outro ser usado com ele parado.
    let dois = |x, y| [Some(x), Some(y), None, None];
    assert_eq!(escolher(Some(X), dois(nada, nada), None), Some((X, nada)));
    assert_eq!(escolher(Some(X), dois(a, a), None), Some((X, a)));
    assert_eq!(escolher(Some(X), dois(nada, a), None), Some((Fonte::XInput(1), a)));
    // O emulador aparecendo no meio do aperto é como religar: nada novo.
    let mut m = Mesa::nova();
    m.cru(escolher(None, [None; 4], Some(nada)), true);
    m.cru(escolher(m.e.fonte(), [None; 4], Some(nada)), true);
    for _ in 0..5 {
        m.cru(escolher(m.e.fonte(), so(0, a), Some(a)), true);
    }
    m.nada_vazou();
}

#[test]
fn dualsense_pelo_descritor() {
    let c = dualsense(&[2, 9, 14, 7, 13, 15, 0, 999], 1, [0, 0, 255, 128], [9, 250]);
    assert_eq!(c.botoes, com(&[B::South, B::View, B::Touchpad, B::DpadUp, B::DpadRight]).botoes);
    assert_eq!((c.gatilhos, c.eixos[0], c.eixos[1], c.eixos[2]), ([9, 250], i16::MIN, i16::MAX, i16::MAX));
    let parado = dualsense(&[], 8, [128, 128, 127, 127], [0, 0]);
    assert_eq!(Presos::tudo_que_age(&parado), Presos::default());
}

#[test]
fn o_programa_ve_a_forma_do_xinput() {
    // Uma só prova mexe no estado global.
    publicar(None);
    assert_eq!(xinput(0), None);
    let c = Controle { botoes: B::South.mask() | B::Menu.mask() | B::Touchpad.mask(), gatilhos: [1, 2], eixos: [3, 4, 5, 6] };
    publicar(Some(c));
    let p = xinput(0).unwrap();
    assert_eq!((p.botoes, p.gatilhos, p.eixos), (0x1010, [1, 2], [3, 4, 5, 6]));
    publicar(Some(c));
    assert_eq!(xinput(0), Some(p), "sem mudança o número não anda");
    publicar(Some(Controle::default()));
    assert_ne!(xinput(0).unwrap().numero, p.numero);
    assert_eq!(xinput(1), None);
}
