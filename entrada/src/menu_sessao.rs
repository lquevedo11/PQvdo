//! Contrato cooperante entre a entrada e o apresentador que possui a janela.
//! Sem confirmação de Present próprio não há menu, captura ou atalho reservado.
use fruki_core::fruki_menu::{FrukiAction, FrukiHotkey, FrukiMenu, FrukiMenuOutcome, FrukiPanel};

use crate::{Controle, Entrada, Fonte, Perfil, Quadro};

/// A última apresentação aceita (não é prova de scanout físico) vence se
/// ficar sem renovação. Evita deixar entrada presa com um renderer parado.
const LIMITE_MS: u64 = 2_000;

#[derive(Clone, Copy)]
struct Apresentado {
    janela: usize,
    agora: u64,
    painel: FrukiPanel,
}

/// Usada tanto pela janela cooperante da Fruki quanto pelo modo programa PC.
/// Esse último não pode conceder capacidade sozinho: só um renderer que
/// realmente apresente a composição pode chamar `confirmar_apresentacao`.
#[derive(Default)]
pub struct SessaoMenu {
    menu: FrukiMenu,
    entrada: Entrada,
    apresentado: Option<Apresentado>,
}

impl SessaoMenu {
    pub fn com(perfil: Perfil) -> Self {
        Self { entrada: Entrada::com(perfil), ..Default::default() }
    }

    pub fn menu(&self) -> &FrukiMenu { &self.menu }
    pub fn entrada(&self) -> &Entrada { &self.entrada }

    pub fn capturando(&self) -> bool {
        self.apresentado.is_some_and(|a| a.painel == FrukiPanel::Advanced)
    }

    pub fn interativo(&self) -> bool {
        self.capturando() && self.menu.panel() == FrukiPanel::Advanced
    }

    /// O módulo pode consultar XInput imediatamente depois de Present, antes
    /// da próxima coleta. Se Advanced foi confirmado, substitui o snapshot
    /// antigo pelo neutro (ou ausente), ainda neste quadro. None = não muda.
    pub fn bloquear_publicacao(&self) -> Option<Option<Controle>> {
        self.capturando().then(|| self.entrada.fonte().map(|_| Controle::default()))
    }

    fn resetar_entrada(&mut self) {
        // Mantém somente as escolhas da família. Descarta captura, repetição,
        // chaves antigas; o primeiro estado físico na volta espera soltar.
        self.entrada = Entrada::com(*self.entrada.perfil());
    }

    /// Modo padrão, janela perdeu foco, fechou, Present falhou ou não renovou.
    pub fn revogar(&mut self) -> bool {
        let mudou = self.apresentado.take().is_some() || self.menu.panel() != FrukiPanel::Closed || self.entrada.trocando().is_some();
        if mudou {
            self.menu.close();
            self.resetar_entrada();
        }
        mudou
    }

    pub fn validar(&mut self, janela: Option<usize>, agora: u64) -> bool {
        let vale = self.apresentado.is_some_and(|a| Some(a.janela) == janela && agora >= a.agora && agora - a.agora <= LIMITE_MS);
        if !vale { self.revogar(); }
        vale
    }

    /// Só o host que possui o apresentador chama depois de Present == S_OK.
    /// `None`: falhou, não houve foco próprio ou o painel pedido não foi
    /// realmente composto. Para adquirir uma lease, primeiro apresenta uma
    /// imagem sem menu. A confirmação deve corresponder ao painel pedido.
    pub fn confirmar_apresentacao(&mut self, janela: Option<usize>, agora: u64, painel: Option<FrukiPanel>) -> bool {
        let Some(janela) = janela.filter(|j| *j != 0) else { self.revogar(); return false };
        let Some(painel) = painel else { self.revogar(); return false };
        let anterior = self.apresentado;
        let vigente = self.validar(Some(janela), agora);
        if (painel != self.menu.panel()) || (!vigente && painel != FrukiPanel::Closed) {
            self.revogar();
            return false;
        }
        if !vigente || (anterior.is_some_and(|a| a.painel == FrukiPanel::Advanced) && painel != FrukiPanel::Advanced) {
            // Nem um atalho que estava apertado antes da aquisição nem uma
            // entrada que começou entre a última consulta e o fechamento
            // deve virar evento novo.
            self.resetar_entrada();
        }
        self.apresentado = Some(Apresentado { janela, agora, painel });
        true
    }

    /// Tecla enviada pela própria janela; não consulta teclado global.
    pub fn tecla(&mut self, janela: Option<usize>, agora: u64, qual: FrukiHotkey, repete: bool) -> bool {
        if !self.validar(janela, agora) { return false; }
        if !repete { self.entrada.desistir(); }
        self.menu.key_down(qual, repete);
        true
    }

    pub fn navegar(&mut self, janela: Option<usize>, agora: u64, acao: FrukiAction, repete: bool, linhas: &[usize]) -> FrukiMenuOutcome {
        if !self.validar(janela, agora) || !self.interativo() || self.entrada.trocando().is_some() { return FrukiMenuOutcome::default(); }
        self.menu.navigate(acao, repete, linhas)
    }

    pub fn trocar(&mut self, janela: Option<usize>, qual: FrukiHotkey, agora: u64) -> bool {
        if !self.validar(janela, agora) || !self.interativo() || self.entrada.fonte().is_none() { return false; }
        self.entrada.trocar(qual, agora);
        true
    }

    pub fn tirar(&mut self, janela: Option<usize>, agora: u64, qual: FrukiHotkey) -> bool {
        self.validar(janela, agora) && self.interativo() && self.entrada.tirar(qual)
    }

    pub fn desistir(&mut self) -> bool { self.entrada.desistir() }

    /// O estado do menu pode estar a caminho de ser exibido; navegação/captura
    /// só quando Advanced já confirmado. Na transição de fechamento, o painel
    /// anterior ainda recebe a exclusividade até confirmação do próximo frame.
    pub fn quadro(&mut self, lido: Option<(Fonte, Controle)>, foco: bool, janela: Option<usize>, agora: u64) -> Quadro {
        let permite = self.validar(janela.filter(|_| foco), agora);
        let captura = permite && self.capturando();
        let mut q = self.entrada.quadro_com_atalhos(lido, foco, captura, permite, agora);
        if permite {
            if let Some(a) = q.atalho { self.menu.key_down(a, false); }
            if !self.interativo() { q.acao = None; }
        }
        q
    }
}

#[cfg(test)]
mod provas {
    use super::*;
    use fruki_core::fruki_menu::{FrukiButton as B, FrukiHotkey::*, FrukiPanel::*};
    use crate::{Familia, Troca};
    const J: Option<usize> = Some(9);
    const X: Fonte = Fonte::XInput(0);
    fn c(b: B) -> Controle { Controle { botoes: b.mask(), ..Default::default() } }
    fn quadro(m: &mut SessaoMenu, t: u64, c: Controle) -> Quadro { m.quadro(Some((X, c)), true, J, t) }
    fn neutro(q: Quadro) -> bool { q.jogo == Some(Controle::default()) }
    fn confirmar(m: &mut SessaoMenu, t: u64, p: FrukiPanel) { assert!(m.confirmar_apresentacao(J, t, Some(p))); }
    fn com_atalhos() -> SessaoMenu {
        let mut perfil = Perfil::default();
        perfil.por(Familia::Xbox, F9, Some(B::View));
        perfil.por(Familia::Xbox, F10, Some(B::Menu));
        SessaoMenu::com(perfil)
    }

    #[test]
    fn sem_renderizador_nao_captura_nem_reserva_atalhos() {
        let mut m = com_atalhos();
        assert!(!m.tecla(J, 0, F10, false));
        assert!(!m.confirmar_apresentacao(J, 1, Some(Advanced)), "não se inicia com menu invisível");
        quadro(&mut m, 2, Controle::default());
        assert_eq!(quadro(&mut m, 3, c(B::Menu)).jogo, Some(c(B::Menu)));
        assert_eq!(m.menu().panel(), Closed);
        assert!(!m.trocar(J, F9, 4));
        assert!(!m.capturando());
    }

    #[test]
    fn atalho_segurado_antes_da_lease_nao_abre_painel() {
        let mut m = com_atalhos();
        quadro(&mut m, 0, Controle::default());
        assert_eq!(quadro(&mut m, 1, c(B::Menu)).jogo, Some(c(B::Menu)));
        confirmar(&mut m, 2, Closed);
        for t in 3..8 {
            let q = quadro(&mut m, t, c(B::Menu));
            assert_eq!(q.atalho, None);
            assert!(neutro(q));
        }
        quadro(&mut m, 8, Controle::default());
        assert_eq!(quadro(&mut m, 9, c(B::Menu)).atalho, Some(F10));
    }

    #[test]
    fn f9_rapido_nao_bloqueia_e_f10_so_navega_depois_da_composicao() {
        let mut m = com_atalhos();
        confirmar(&mut m, 0, Closed);
        quadro(&mut m, 1, Controle::default());
        assert!(m.tecla(J, 2, F9, false));
        assert!(m.tecla(J, 3, F9, true));
        assert_eq!(m.menu().panel(), Quick);
        confirmar(&mut m, 4, Quick);
        assert_eq!(m.bloquear_publicacao(), None);
        assert_eq!(quadro(&mut m, 5, c(B::South)).jogo, Some(c(B::South)));
        quadro(&mut m, 6, Controle::default());
        assert!(m.tecla(J, 7, F10, false));
        assert_eq!(m.menu().panel(), Advanced);
        assert!(!m.capturando());
        assert!(!m.trocar(J, F9, 8));
        assert!(!m.navegar(J, 8, FrukiAction::Down, false, &[4]).consumed);
        assert_eq!(quadro(&mut m, 8, c(B::South)).jogo, Some(c(B::South)));
        assert_eq!(m.bloquear_publicacao(), None, "antes de Present, não há painel");
        confirmar(&mut m, 9, Advanced);
        assert_eq!(m.bloquear_publicacao(), Some(Some(Controle::default())), "snapshot neutro no mesmo frame aceito");
        assert!(m.capturando() && m.interativo());
        assert!(neutro(quadro(&mut m, 10, c(B::South))));
        assert!(m.navegar(J, 11, FrukiAction::Down, false, &[4]).consumed);
        assert_eq!(m.menu().focus(), (0, 1));
    }

    #[test]
    fn troca_de_atalho_e_fechamento_capturam_sem_vazar() {
        let mut m = com_atalhos();
        confirmar(&mut m, 0, Closed);
        quadro(&mut m, 1, Controle::default());
        let abre = quadro(&mut m, 2, c(B::Menu));
        assert_eq!(abre.atalho, Some(F10));
        assert!(neutro(abre), "só o atalho abre; não navega antes do Present");
        confirmar(&mut m, 3, Advanced);
        for t in 4..8 { assert!(neutro(quadro(&mut m, t, c(B::Menu)))); }
        assert_eq!(m.menu().panel(), Advanced);
        quadro(&mut m, 8, Controle::default());
        assert!(m.trocar(J, F9, 9));
        assert!(neutro(quadro(&mut m, 10, Controle::default())));
        assert!(neutro(quadro(&mut m, 11, c(B::West))));
        let q = quadro(&mut m, 12, Controle::default());
        assert_eq!(q.troca, Some(Troca::Feita(F9, B::West)));
        assert!(neutro(q));
        let segurado = Controle { botoes: B::South.mask(), gatilhos: [255, 0], eixos: [0, 32_000, 0, 0] };
        assert!(neutro(quadro(&mut m, 13, segurado)));
        assert!(m.tecla(J, 14, F10, false));
        assert_eq!(m.menu().panel(), Closed);
        assert!(m.capturando(), "até aceite do quadro sem painel");
        assert!(neutro(quadro(&mut m, 15, segurado)));
        confirmar(&mut m, 16, Closed);
        assert!(!m.capturando());
        assert_eq!(m.bloquear_publicacao(), None);
        assert!(neutro(quadro(&mut m, 17, segurado)), "pressionado durante fechamento não vaza");
        quadro(&mut m, 18, Controle::default());
        assert_eq!(quadro(&mut m, 19, segurado).jogo, Some(segurado));
        quadro(&mut m, 20, Controle::default());
        assert_eq!(quadro(&mut m, 21, c(B::West)).atalho, Some(F9));
        confirmar(&mut m, 22, Quick);
        assert_eq!(quadro(&mut m, 23, c(B::South)).jogo, Some(c(B::South)));
    }

    #[test]
    fn perde_foco_expira_ou_falha_present_sem_atalho_pendente() {
        for erro in 0..4 {
            let mut m = com_atalhos();
            confirmar(&mut m, 0, Closed);
            quadro(&mut m, 1, Controle::default());
            assert!(m.tecla(J, 2, F10, false));
            confirmar(&mut m, 3, Advanced);
            assert!(m.trocar(J, F9, 4));
            quadro(&mut m, 5, Controle::default());
            quadro(&mut m, 6, c(B::West));
            let t = if erro == 1 { 2_005 } else { 7 };
            match erro {
                0 => assert!(!m.validar(None, t)),
                1 => assert!(!m.validar(J, t)),
                2 => assert!(!m.confirmar_apresentacao(J, t, None)),
                _ => assert!(!m.confirmar_apresentacao(Some(10), t, Some(Advanced))),
            }
            assert_eq!(m.menu().panel(), Closed);
            assert!(!m.capturando());
            assert_eq!(m.entrada().trocando(), None);
            assert_eq!(m.entrada().perfil().atalho(Familia::Xbox, F9), Some(B::View));
            assert!(!m.tecla(J, t+1, F10, false));
            assert!(neutro(quadro(&mut m, t+2, c(B::Menu))));
            quadro(&mut m, t+3, Controle::default());
            assert_eq!(quadro(&mut m, t+4, c(B::Menu)).jogo, Some(c(B::Menu)));
            quadro(&mut m, t+5, Controle::default());
            confirmar(&mut m, t+6, Closed);
            assert!(m.tecla(J, t+7, F10, false));
            confirmar(&mut m, t+8, Advanced);
            assert!(m.capturando());
        }
    }
}
