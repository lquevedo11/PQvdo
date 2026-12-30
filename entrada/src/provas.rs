//! Um jogo de mentira do outro lado: anota tudo o que veria do controle, e o
//! que não era para ele não pode aparecer.

use fruki_core::fruki_menu::{FrukiButton as B, FrukiHotkey::*, FrukiMenu, FrukiPanel};

use super::*;

const X: Fonte = Fonte::XInput(0);
const D: Fonte = Fonte::DualSense(0);

fn com(botoes: &[B]) -> Controle {
    Controle { botoes: botoes.iter().fold(0, |m, b| m | b.mask()), ..Default::default() }
}

/// O programa inteiro em miniatura: menu, entrada e o jogo que só anota. Com um
/// DualSense, que tem o touchpad como atalho de fábrica.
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
        let mut m = Self { e: Entrada::default(), menu: FrukiMenu::default(), agora: 0, jogo: vec![], viradas: 0, trocas: vec![] };
        m.solta();
        m
    }
    fn cru(&mut self, lido: Option<(Fonte, Controle)>, foco: bool) -> Quadro {
        self.agora += 16;
        let q = self.e.quadro(lido, foco, self.menu.panel() == FrukiPanel::Advanced, self.agora);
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
        (0..n).for_each(|_| drop(self.cru(Some((D, c)), true)));
    }
    fn solta(&mut self) {
        self.segura(Controle::default(), 2);
    }
    /// O F9 e o F10 do teclado, como a janela os trata.
    fn tecla(&mut self, qual: FrukiHotkey) {
        self.e.desistir();
        self.menu.key_down(qual, false);
    }
    fn trocar(&mut self, qual: FrukiHotkey, por: &[B]) {
        self.e.trocar(qual, self.agora);
        self.solta();
        self.segura(com(por), 3);
        self.solta();
    }
    fn nada_vazou(&self) {
        assert_eq!(self.jogo, []);
    }
}

/// Com o painel completo aberto pelo teclado, e o controle parado.
fn aberta() -> Mesa {
    let mut m = Mesa::nova();
    m.tecla(F10);
    m
}

#[test]
fn com_o_menu_fechado_o_jogo_ve_tudo() {
    let mut m = Mesa::nova();
    let c = Controle { botoes: B::South.mask(), gatilhos: [200, 3], eixos: [30_000, -5, 7, -30_000] };
    assert_eq!(m.cru(Some((D, c)), true).jogo, Some(c));
}

#[test]
fn o_painel_completo_fica_com_tudo() {
    let mut m = aberta();
    let c = Controle { botoes: B::DpadDown.mask() | B::West.mask(), gatilhos: [255, 255], eixos: [i16::MIN, i16::MAX, 20_000, -20_000] };
    m.segura(c, 5);
    m.solta();
    m.nada_vazou();
}

#[test]
fn o_painel_rapido_so_mostra_e_o_jogo_continua() {
    let mut m = Mesa::nova();
    let c = Controle { botoes: B::South.mask() | B::East.mask() | B::DpadUp.mask(), gatilhos: [0, 255], eixos: [25_000, 0, 0, 0] };
    // Aberto no meio do jogo, com tudo apertado: nem um quadro de falha.
    m.segura(c, 5);
    m.tecla(F9);
    m.segura(c, 5);
    assert_eq!((m.menu.panel(), &m.jogo[..]), (FrukiPanel::Quick, &[c; 10][..]));
    // E pelo controle, com o botão dele no meio de outros.
    m.tecla(F10);
    m.trocar(F9, &[B::View]);
    m.tecla(F10);
    m.solta();
    m.jogo.clear();
    let abre = Controle { botoes: c.botoes | B::View.mask(), ..c };
    m.segura(c, 2);
    m.segura(abre, 30);
    m.segura(c, 2);
    assert_eq!((m.menu.panel(), m.viradas, &m.jogo[..]), (FrukiPanel::Quick, 1, &[c; 34][..]));
}

#[test]
fn o_completo_toma_o_controle_ja_no_quadro_em_que_abre() {
    let mut m = Mesa::nova();
    m.segura(com(&[B::South]), 3);
    m.jogo.clear();
    let q = m.cru(Some((D, com(&[B::South, B::Touchpad]))), true);
    assert_eq!((q.atalho, q.jogo), (Some(F10), Some(Controle::default())));
    m.segura(com(&[B::South]), 3);
    m.nada_vazou();
}

#[test]
fn do_rapido_para_o_completo_o_controle_muda_de_dono() {
    let mut m = Mesa::nova();
    m.tecla(F9);
    m.segura(com(&[B::Touchpad]), 3);
    assert_eq!(m.menu.panel(), FrukiPanel::Advanced);
    m.segura(com(&[B::West]), 3);
    m.nada_vazou();
    // De volta ao rápido, o que vinha apertado não vira ação no jogo.
    m.tecla(F9);
    m.segura(com(&[B::West]), 3);
    m.solta();
    m.nada_vazou();
    m.segura(com(&[B::West]), 1);
    assert_eq!(m.jogo, [com(&[B::West])]);
}

#[test]
fn trocar_o_atalho_nao_vaza_nem_abre_nada() {
    let mut m = aberta();
    m.segura(com(&[B::South]), 3);
    m.e.trocar(F9, m.agora);
    m.segura(com(&[B::South]), 3); // o mesmo aperto que pediu a troca
    m.solta();
    m.segura(com(&[B::Lb]), 3);
    m.solta();
    assert_eq!(m.trocas, [Troca::Feita(F9, B::Lb)]);
    assert_eq!((m.e.atalho(F9), m.e.atalho(F10)), (Some(B::Lb), Some(B::Touchpad)));
    assert_eq!((m.viradas, m.menu.panel(), m.e.trocando()), (0, FrukiPanel::Advanced, None));
    m.nada_vazou();
    // Só o controle desta família mudou.
    m.cru(Some((X, Controle::default())), true);
    assert_eq!((m.e.atalho(F9), m.e.atalho(F10)), (None, None));
}

#[test]
fn troca_recusada_guarda_o_que_havia() {
    for (qual, por, fim) in [
        (F10, &[B::Lb, B::West][..], Troca::Demais),
        (F10, &[B::Lb, B::Rb, B::West], Troca::Demais),
        (F10, &[B::Touchpad, B::Lb], Troca::Demais),
        (F9, &[B::Touchpad], Troca::Conflito),
        (F9, &[B::South], Troca::DoMenu),
        (F10, &[B::DpadLeft], Troca::DoMenu),
    ] {
        let mut m = aberta();
        m.trocar(qual, por);
        assert_eq!((&m.trocas[..], m.e.trocando()), (&[fim][..], None), "{por:?}");
        assert_eq!((*m.e.perfil(), m.viradas), (Perfil::default(), 0), "{por:?}");
        m.nada_vazou();
        // E o de antes ainda abre e fecha.
        m.segura(com(&[B::Touchpad]), 3);
        assert_eq!((m.viradas, m.menu.panel()), (1, FrukiPanel::Closed), "{por:?}");
        m.nada_vazou();
    }
}

#[test]
fn desistir_guarda_o_atalho_de_todo_jeito() {
    // Pelo teclado, no meio do aperto; pelo tempo; sem foco; sem controle.
    for jeito in 0..4 {
        let mut m = aberta();
        let c = com(&[B::Lb]);
        m.e.trocar(F10, m.agora);
        m.solta();
        m.segura(c, 2);
        match jeito {
            0 => assert!(m.e.desistir()),
            1 => m.agora += DESISTIR_MS,
            2 => drop(m.cru(Some((D, c)), false)),
            _ => drop(m.cru(None, true)),
        }
        // Na hora, sem esperar o controle voltar: o teclado precisa do menu.
        assert!(jeito == 1 || m.e.trocando().is_none(), "jeito {jeito}");
        m.segura(c, 3);
        m.solta();
        assert_eq!((*m.e.perfil(), m.viradas, m.e.trocando()), (Perfil::default(), 0, None), "jeito {jeito}");
        assert_eq!(m.trocas.len(), usize::from(jeito != 0), "jeito {jeito}");
        m.nada_vazou();
    }
}

#[test]
fn um_aperto_vira_o_painel_uma_vez() {
    let mut m = Mesa::nova();
    for (n, painel) in [(1, FrukiPanel::Advanced), (2, FrukiPanel::Closed)] {
        m.segura(com(&[B::Touchpad]), 200);
        assert_eq!((m.viradas, m.menu.panel()), (n, painel));
        // Outros botões indo e vindo não fazem dele um aperto novo.
        m.segura(com(&[B::Touchpad, B::Lb]), 20);
        m.segura(com(&[B::Touchpad]), 20);
        m.solta();
        assert_eq!(m.viradas, n);
        m.jogo.retain(|j| *j != com(&[B::Lb]));
    }
    m.nada_vazou();
}

#[test]
fn um_gatilho_de_atalho_nao_treme_nem_chega_ao_jogo() {
    let mut m = aberta();
    m.e.trocar(F9, m.agora);
    m.solta();
    m.segura(Controle { gatilhos: [255, 0], ..Default::default() }, 2);
    m.solta();
    m.tecla(F10);
    assert_eq!(m.e.atalho(F9), Some(B::Lt));
    // Nem o começo do curso, antes de valer como botão.
    for g in [5, 40, 58, 61, 59, 61, 40, 61, 31, 61] {
        m.segura(Controle { gatilhos: [g, 0], ..Default::default() }, 1);
    }
    assert_eq!(m.viradas, 1);
    m.nada_vazou();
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
    m.tecla(F10);
    m.segura(com(&[B::South]), 10);
    assert_eq!(m.menu.panel(), FrukiPanel::Closed);
    m.solta();
    m.nada_vazou();
}

#[test]
fn segurar_atraves_de_religar_foco_ou_troca_de_fonte_nao_vaza() {
    // Só o atalho, que sozinho abriria o painel; e ele com o resto do controle.
    let so = com(&[B::Touchpad]);
    let tudo = Controle { botoes: so.botoes | B::South.mask(), gatilhos: [255, 0], eixos: [0, 32_000, 0, 0] };
    for (jeito, c) in (0..3).flat_map(|j| [(j, so), (j, tudo)]) {
        let mut m = Mesa::nova();
        let fonte = match jeito {
            0 => {
                m.cru(None, true);
                D
            }
            1 => {
                m.cru(Some((D, c)), false);
                D
            }
            _ => Fonte::DualSense(1),
        };
        (0..30).for_each(|_| drop(m.cru(Some((fonte, c)), true)));
        assert_eq!((m.viradas, m.menu.panel()), (0, FrukiPanel::Closed), "jeito {jeito}");
        m.nada_vazou();
        (0..2).for_each(|_| drop(m.cru(Some((fonte, Controle::default())), true)));
        m.cru(Some((fonte, so)), true);
        assert_eq!(m.viradas, 1, "depois de solto o atalho volta a valer");
        m.nada_vazou();
    }
}

#[test]
fn sem_foco_o_jogo_ve_o_controle_parado_e_sem_controle_nenhum() {
    let mut m = Mesa::nova();
    assert_eq!(m.cru(Some((D, com(&[B::South]))), false).jogo, Some(Controle::default()));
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
    // Trocando atalho, sem controle, sem foco, com botões presos, sem atalho
    // nenhum no controle: abre e fecha.
    let mut m = aberta();
    m.e.trocar(F10, m.agora);
    m.solta();
    m.segura(com(&[B::Lb]), 2);
    m.tecla(F10);
    assert_eq!((m.menu.panel(), m.e.trocando(), *m.e.perfil()), (FrukiPanel::Closed, None, Perfil::default()));
    m.segura(com(&[B::Lb]), 5);
    m.nada_vazou();
    assert!(m.e.tirar(F10) && !m.e.tirar(F10));
    m.segura(com(&[B::Touchpad]), 5);
    assert_eq!(m.viradas, 0, "tirado, não abre mais");
    m.cru(None, false);
    m.tecla(F10);
    assert_eq!(m.menu.panel(), FrukiPanel::Advanced);
}

#[test]
fn segurar_a_seta_repete_e_confirmar_nao() {
    let mut m = aberta();
    let mut acoes = |c, n| (0..n).filter_map(|_| m.cru(Some((D, c)), true).acao).collect::<Vec<_>>();
    let desce = acoes(Controle { eixos: [0, -30_000, 0, 0], ..Default::default() }, 63); // um segundo
    assert_eq!(desce[0], (FrukiAction::Down, false));
    assert!((4..=7).contains(&desce.len()) && desce[1..].iter().all(|a| *a == (FrukiAction::Down, true)), "{desce:?}");
    acoes(Controle::default(), 1);
    assert_eq!(acoes(com(&[B::South]), 63), [(FrukiAction::Confirm, false)]);
}

#[test]
fn de_fabrica_so_o_que_o_jogo_nao_ve() {
    let p = Perfil::default();
    for f in [Familia::Xbox, Familia::DualSense] {
        for b in [p.atalho(f, F9), p.atalho(f, F10)].into_iter().flatten() {
            assert!(!visivel_ao_jogo(b), "{f:?} {b:?}");
        }
    }
    assert!(visivel_ao_jogo(B::Lt) && visivel_ao_jogo(B::View) && !visivel_ao_jogo(B::Touchpad));
}

/// Um aparelho e a cópia dele, atrasada: cada aperto chega uma vez só ao jogo,
/// e a vez nunca muda de lugar no meio.
#[test]
fn a_copia_de_um_emulador_nao_vale_em_dobro() {
    let mut sorte = 11u64;
    let mut sorteia = |n: u64| {
        sorte = sorte.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (sorte >> 33) % n
    };
    for copia_na_frente in [false, true] {
        for atraso in 0..5usize {
            let (mut rota, mut m) = (Rota::default(), Mesa::nova());
            // Até 80 ms de atraso, com apertos de 16 a 320 ms e pausas curtas e longas.
            let mut passado = vec![Controle::default(); 5];
            // Começa solto: o que já vem apertado não conta, de propósito.
            let lido = rota.escolher(&[(X, Controle::default()), (D, Controle::default())], m.agora + 16);
            m.cru(lido, true);
            let (mut feitos, mut fontes) = (0, vec![]);
            let mut antes = false;
            let mut vistos = 0;
            for aperto in 0..300 {
                let c = Controle { eixos: [(sorteia(3) as i16) * 7000, 0, 0, 0], ..com(&[B::South]) };
                let (aperta, solta) = (1 + sorteia(20), if aperto % 7 == 0 { 40 } else { 1 + sorteia(12) });
                feitos += 1;
                for i in 0..aperta + solta {
                    passado.push(if i < aperta { c } else { Controle::default() });
                    let (agora, velho) = (*passado.last().unwrap(), passado[passado.len() - 1 - atraso]);
                    let (ds, xi) = if copia_na_frente { (velho, agora) } else { (agora, velho) };
                    let lido = rota.escolher(&[(X, xi), (D, ds)], m.agora + 16);
                    fontes.push(lido.unwrap().0);
                    let ve = m.cru(lido, true).jogo.unwrap().botoes & B::South.mask() != 0;
                    vistos += usize::from(ve && !antes);
                    antes = ve;
                }
            }
            fontes.dedup();
            assert_eq!((fontes.len(), vistos), (1, feitos), "atraso {atraso}, cópia na frente {copia_na_frente}");
        }
    }
}

#[test]
fn dois_controles_de_verdade_se_revezam() {
    let (mut rota, nada, a) = (Rota::default(), Controle::default(), com(&[B::South]));
    let mut t = 0;
    let mut por = |xi, ds, n: u64| {
        let mut r = None;
        for _ in 0..n {
            t += 16;
            r = rota.escolher(&[(X, xi), (D, ds)], t);
        }
        r.unwrap().0
    };
    // Um Xbox ligado e parado não cala o DualSense.
    assert_eq!(por(nada, nada, 20), X);
    assert_eq!(por(nada, a, 2), X, "cedo demais para saber que não é cópia");
    assert_eq!(por(nada, a, 10), D);
    assert_eq!(por(a, a, 30), D, "com o atual em uso, ninguém entra");
    // Um direcional gasto, ou empurrado de leve, não toma a vez.
    let leve = |e| Controle { eixos: [e, 0, 0, 0], ..nada };
    assert_eq!(por(leve(15_000), nada, 100), D);
    assert_eq!(por(leve(5_000), leve(4_000), 100), D);
    assert_eq!(por(leve(30_000), leve(4_000), 20), X);
    // Desligado o atual, o outro assume na hora; sem nenhum, nada.
    assert_eq!(rota.escolher(&[(D, nada)], t + 16).unwrap().0, D);
    assert_eq!(rota.escolher(&[], t + 32), None);
    // Entre dois ligados ao mesmo tempo, vale o que está sendo usado.
    assert_eq!(Rota::default().escolher(&[(X, nada), (D, a)], 0), Some((D, a)));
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
    publicar(None);
    assert_eq!(xinput(0), None);
    publicar(Some(Controle::default()));
    assert_ne!(xinput(0).unwrap().numero, p.numero, "reconectar não pode repetir número de estado distinto");
    assert_eq!(xinput(1), None);
}

#[test]
fn entrada_programa_nao_depende_do_snapshot_da_janela_e_retem_na_volta() {
    use crate::jogo::ProgramaEntrada;
    let mut entrada = ProgramaEntrada::default();
    let nada = Controle::default();
    let c = Controle { botoes: B::South.mask(), gatilhos: [255, 0], eixos: [32_000, 0, 0, 0] };
    let neutro = |p: Pacote| (p.botoes, p.gatilhos, p.eixos) == (0, [0; 2], [0; 4]);
    assert_eq!(entrada.quadro(None, 0), None);
    assert!(neutro(entrada.quadro(Some(&[(X, c)]), 1).unwrap()), "primeiro aperto já vinha antes do foco");
    let solto = entrada.quadro(Some(&[(X, nada)]), 2).unwrap();
    assert!(neutro(solto));
    let ativo = entrada.quadro(Some(&[(X, c)]), 3).unwrap();
    assert_eq!((ativo.botoes, ativo.gatilhos, ativo.eixos), (0x1000, [255, 0], [32_000, 0, 0, 0]));
    assert_eq!(entrada.quadro(Some(&[(X, c)]), 4), Some(ativo));
    // Sem foco e sem controle são indisponíveis, com o mesmo filtro na volta.
    assert_eq!(entrada.quadro(None, 5), None);
    let volta = entrada.quadro(Some(&[(X, c)]), 6).unwrap();
    assert!(neutro(volta));
    assert_ne!(volta.numero, ativo.numero);
    assert!(neutro(entrada.quadro(Some(&[(X, c)]), 7).unwrap()));
    entrada.quadro(Some(&[(X, nada)]), 8);
    assert_eq!(entrada.quadro(Some(&[(X, c)]), 9).unwrap().botoes, 0x1000);
    assert_eq!(entrada.quadro(Some(&[]), 10), None);
    // Nova fonte já apertada não vira ação do jogador; só novo aperto chega.
    let outro = Fonte::XInput(1);
    assert!(neutro(entrada.quadro(Some(&[(outro, c)]), 11).unwrap()));
    entrada.quadro(Some(&[(outro, nada)]), 12);
    assert_eq!(entrada.quadro(Some(&[(outro, c)]), 13).unwrap().botoes, 0x1000);
}

#[test]
fn programa_so_coleta_com_foco_e_descarta_se_mudar_durante_a_leitura() {
    use crate::jogo::ProgramaEntrada;
    let mut entrada = ProgramaEntrada::default();
    assert_eq!(entrada.amostrar(0, || None, |_| panic!("coletou sem janela própria")), None);
    let c = com(&[B::South]);
    let amostra = |e: &mut ProgramaEntrada, t, janelas: [Option<usize>; 2], reiniciar, c| {
        let mut j = janelas.into_iter();
        e.amostrar(t, || j.next().unwrap(), |r| {
            assert_eq!(r, reiniciar);
            vec![(X, c)]
        })
    };
    let janela = [Some(1), Some(1)];
    // A janela sumiu durante a chamada; a leitura não é publicada.
    assert_eq!(amostra(&mut entrada, 1, [Some(1), None], true, c), None);
    assert_eq!(amostra(&mut entrada, 2, janela, true, c).unwrap().botoes, 0);
    amostra(&mut entrada, 3, janela, false, Controle::default());
    assert_eq!(amostra(&mut entrada, 4, janela, false, c).unwrap().botoes, 0x1000);
    // Mudou para outra janela própria durante a coleta: descarta e retém na volta.
    assert_eq!(amostra(&mut entrada, 5, [Some(1), Some(2)], false, c), None);
    let outra = [Some(2), Some(2)];
    assert_eq!(amostra(&mut entrada, 6, outra, true, c).unwrap().botoes, 0);
    amostra(&mut entrada, 7, outra, false, Controle::default());
    assert_eq!(amostra(&mut entrada, 8, outra, false, c).unwrap().botoes, 0x1000);
    assert_eq!(entrada.amostrar(9, || None, |_| panic!("coletou após perda de foco")), None);
}

#[test]
fn programa_vibra_o_controle_que_ve_e_so_enquanto_o_ve() {
    use crate::jogo::ProgramaEntrada;
    let mut e = ProgramaEntrada::default();
    let (um, dois) = (Fonte::XInput(1), Fonte::XInput(2));
    let ver = |e: &mut ProgramaEntrada, t, lido: &[(Fonte, Controle)]| {
        e.amostrar(t, || Some(1), |_| lido.to_vec());
        (e.posicao(), e.parar())
    };
    let nada = Controle::default();
    assert_eq!((e.posicao(), e.parar()), (None, None));
    // O primeiro controle está na posição 1 do Windows, e é o 0 do programa.
    assert_eq!(ver(&mut e, 0, &[(um, nada), (dois, nada)]), (Some(1), None));
    e.vibrou();
    assert_eq!(ver(&mut e, 10, &[(um, nada), (dois, nada)]), (Some(1), None));
    // Desligou-se: o outro toma a vez, e o que vibrava para, uma vez só.
    assert_eq!(ver(&mut e, 20, &[(dois, nada)]), (Some(2), Some(1)));
    assert_eq!(ver(&mut e, 30, &[(dois, nada)]), (Some(2), None));
    e.vibrou();
    // Outra janela na frente.
    assert_eq!(e.amostrar(40, || None, |_| panic!("leu sem foco")), None);
    assert_eq!((e.posicao(), e.parar(), e.parar()), (None, Some(2), None));
}
