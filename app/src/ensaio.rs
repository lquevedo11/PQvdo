//! Usa o menu pela janela, com teclas de verdade, e confere o que mudou na tela.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::Instant;

use fruki_core::fruki_menu::{FrukiButton as B, FrukiHotkey, FrukiPanel};
use fruki_core::fruki_settings::{FrukiSettingId, FrukiSettingStatus, FrukiValue};
use fruki_entrada::{Controle, Perfil};
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Input::XboxController::{XINPUT_GAMEPAD, XINPUT_STATE};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_KEYDOWN, WM_SYSKEYDOWN};

use crate::janela::{TAMANHO, Tela as Janela};

type Caixa = (u32, u32, u32, u32);

enum Passo {
    Tecla(VIRTUAL_KEY),
    /// O painel que tem de estar aberto, e se a gaveta também.
    Aberto(FrukiPanel, bool),
    /// Confere e guarda a tela com este nome.
    Tela(&'static str),
    /// Mede tantos quadros com o VSync assim.
    Medir(bool, u32),
    /// O controle fica assim até o próximo.
    Aperta(&'static [B]),
    /// Se o módulo, no lugar do jogo, viu algo além do controle parado.
    Viu(bool),
    /// Trocando este atalho, ou nenhum.
    Trocando(Option<FrukiHotkey>),
    /// O atalho do painel rápido, e se o arquivo já diz o mesmo que o programa.
    Atalho(Option<B>, bool),
}
use Passo::*;

const ROTEIRO: &[Passo] = &[
    Medir(true, 90),
    Aberto(FrukiPanel::Closed, false),
    Tecla(VK_F9), Aberto(FrukiPanel::Quick, false), Tela("rapido"),
    Tecla(VK_F10), Aberto(FrukiPanel::Advanced, false), Tela("principal"),
    Tecla(VK_DOWN), Tecla(VK_SPACE), Aberto(FrukiPanel::Advanced, true),
    Tecla(VK_RETURN), Medir(false, 90), Tela("gaveta"),
    Tecla(VK_RIGHT), Medir(true, 30),
    Tecla(VK_ESCAPE), Aberto(FrukiPanel::Advanced, false),
    Tecla(VK_ESCAPE), Aberto(FrukiPanel::Closed, false), Tela("fechado"),
    // Daqui em diante o controle, um DualSense. Fechado, o jogo vê.
    Aperta(&[]), Viu(false), Aperta(&[B::South]), Viu(true), Aperta(&[]), Viu(false),
    // O painel rápido só mostra: o jogo continua, e nem B nem Esc são dele.
    Tecla(VK_F9), Aperta(&[B::East]), Viu(true), Aberto(FrukiPanel::Quick, false), Tecla(VK_ESCAPE), Aberto(FrukiPanel::Quick, false),
    Aperta(&[]), Tecla(VK_F9), Aberto(FrukiPanel::Closed, false),
    // O touchpad abre o completo, uma vez só, e o jogo não vê nada.
    Aperta(&[B::Touchpad]), Viu(false), Aberto(FrukiPanel::Advanced, false), Aperta(&[]), Viu(false),
    // Desce até o atalho do painel rápido, abre a gaveta e troca.
    Aperta(&[B::DpadDown]), Aperta(&[]), Aperta(&[B::DpadDown]), Aperta(&[]), Aperta(&[B::North]), Viu(false), Aberto(FrukiPanel::Advanced, true),
    Aperta(&[]), Aperta(&[B::South]), Viu(false), Trocando(Some(FrukiHotkey::F9)), Tela("trocando"),
    // Um par é recusado, e nada muda.
    Aperta(&[]), Aperta(&[B::Lb]), Aperta(&[B::Lb, B::West]), Viu(false), Aperta(&[]), Viu(false), Trocando(None), Atalho(None, false), Tela("recusado"),
    Aperta(&[B::South]), Aperta(&[]), Aperta(&[B::View]), Viu(false), Aperta(&[]), Viu(false), Trocando(None), Atalho(Some(B::View), true), Tela("trocado"),
    // Volta: a gaveta, depois o painel, e o botão ainda apertado não vaza.
    Aperta(&[B::East]), Aperta(&[]), Aperta(&[B::East]), Viu(false), Aberto(FrukiPanel::Closed, false), Aperta(&[]), Viu(false),
    // O atalho novo vale, no meio do jogo, e só ele fica fora do jogo.
    Aperta(&[B::View]), Viu(false), Aberto(FrukiPanel::Quick, false), Aperta(&[B::View, B::South]), Viu(true), Aberto(FrukiPanel::Quick, false),
    Aperta(&[]), Aperta(&[B::View]), Viu(false), Aberto(FrukiPanel::Closed, false),
    // Uma troca largada no meio pelo F10 o guarda.
    Aperta(&[]), Tecla(VK_F10), Tecla(VK_UP), Tecla(VK_UP), Tecla(VK_RETURN), Aberto(FrukiPanel::Advanced, false), Trocando(Some(FrukiHotkey::F9)),
    Aperta(&[B::West]), Viu(false), Tecla(VK_F10), Viu(false), Aberto(FrukiPanel::Closed, false), Trocando(None), Atalho(Some(B::View), true),
    Aperta(&[]), Viu(false),
];

/// O perfil do ensaio, sempre de fábrica no começo.
pub fn perfil(pasta: &Path) -> Result<PathBuf, String> {
    let p = pasta.join("controle.txt");
    match std::fs::remove_file(&p) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(format!("perfil do ensaio: {e}")),
        _ => Ok(p),
    }
}

fn mascara(b: &[B]) -> u32 {
    b.iter().fold(0, |m, b| m | b.mask())
}

/// Quantas leituras do módulo tiveram algo apertado ou movido, e quantas houve.
static VISTO: Mutex<(u32, u32)> = Mutex::new((0, 0));

/// Chamada pelo módulo com o que o `XInputGetState` dele respondeu.
pub extern "system" fn controle_visto(resposta: u32, estado: *const XINPUT_STATE) {
    // SAFETY: o módulo passa a estrutura dele.
    let agiu = resposta == 0 && unsafe { (*estado).Gamepad } != XINPUT_GAMEPAD::default();
    let mut v = VISTO.lock().unwrap_or_else(PoisonError::into_inner);
    *v = (v.0 + u32::from(agiu), v.1 + 1);
}

pub struct Ensaio {
    pasta: PathBuf,
    passo: usize,
    /// Quadros neste passo; o primeiro ainda pode ser de antes da tecla.
    quadros: u32,
    desde: Instant,
    controle: Controle,
}

fn certo(c: bool, o: impl Into<String>) -> Result<(), String> {
    if c { Ok(()) } else { Err(o.into()) }
}

impl Ensaio {
    pub fn novo(pasta: PathBuf) -> Self {
        Self { pasta, passo: 0, quadros: 0, desde: Instant::now(), controle: Controle::default() }
    }

    pub fn controle(&self) -> Controle {
        self.controle
    }

    pub fn quer_tela(&self) -> bool {
        matches!(ROTEIRO.get(self.passo), Some(Tela(_)))
    }

    /// Depois de cada quadro. `Some` quando o ensaio acabou.
    pub fn passo(&mut self, t: &Janela, intervalo: u32, telas: Option<(Vec<u8>, Vec<u8>)>, onde: Option<Caixa>) -> Option<Result<(), String>> {
        match self.um(t, intervalo, telas, onde) {
            Ok(false) => return None,
            Ok(true) => {}
            Err(e) => return Some(Err(format!("ensaio, passo {}: {e}", self.passo))),
        }
        self.passo += 1;
        self.quadros = 0;
        self.desde = Instant::now();
        (self.passo == ROTEIRO.len()).then(|| {
            println!("controle: atalho, troca e volta certos, e nada do menu chegou ao módulo");
            Ok(())
        })
    }

    fn um(&mut self, t: &Janela, intervalo: u32, telas: Option<(Vec<u8>, Vec<u8>)>, onde: Option<Caixa>) -> Result<bool, String> {
        self.quadros += 1;
        match &ROTEIRO[self.passo] {
            Tecla(vk) => {
                let m = if *vk == VK_F10 { WM_SYSKEYDOWN } else { WM_KEYDOWN };
                // SAFETY: mensagem simples para a janela deste programa.
                unsafe { PostMessageW(Some(t.janela), m, WPARAM(vk.0.into()), LPARAM(1)) }.map_err(|e| e.to_string())?;
                Ok(true)
            }
            Aberto(painel, gaveta) => {
                if self.quadros < 2 {
                    return Ok(false);
                }
                let e = (t.controle_menu.menu().panel(), t.controle_menu.menu().drawer_is_open());
                certo(e == (*painel, *gaveta), format!("o menu está em {e:?}"))?;
                Ok(true)
            }
            Medir(vsync, n) => {
                if self.quadros == 1 {
                    self.desde = Instant::now();
                    return Ok(false);
                }
                certo(intervalo == u32::from(*vsync), format!("o Present recebeu {intervalo}"))?;
                let s = t.ajustes.get(FrukiSettingId::VSync).ok_or("sem VSync")?;
                certo(s.effective == FrukiValue::Toggle(*vsync) && s.status == FrukiSettingStatus::Applied, format!("ajuste em {s:?}"))?;
                if self.quadros <= *n {
                    return Ok(false);
                }
                let fps = f64::from(*n) / self.desde.elapsed().as_secs_f64();
                println!("VSync {}: {n} quadros, {fps:.0} por segundo", if *vsync { "ligado" } else { "desligado" });
                Ok(true)
            }
            Aperta(b) => {
                self.controle = Controle { botoes: mascara(b), ..Default::default() };
                Ok(true)
            }
            Viu(algo) => {
                let mut v = VISTO.lock().unwrap_or_else(PoisonError::into_inner);
                if self.quadros == 1 {
                    // A última leitura ainda foi do que valia antes.
                    *v = (0, 0);
                }
                if v.1 < 5 {
                    return Ok(false);
                }
                certo((v.0 != 0) == *algo, format!("o módulo viu algo em {} de {} leituras", v.0, v.1))?;
                Ok(true)
            }
            Trocando(qual) => {
                certo(t.controle_menu.entrada().trocando() == *qual, format!("trocando {:?}", t.controle_menu.entrada().trocando()))?;
                Ok(true)
            }
            Atalho(b, guardado) => {
                let a = t.controle_menu.entrada().atalho(FrukiHotkey::F9);
                certo(a == *b, format!("o atalho é {a:?}"))?;
                let no_arquivo = Perfil::ler(&self.pasta.join("controle.txt")).map_err(|e| e.to_string())?;
                certo(no_arquivo == guardado.then_some(*t.controle_menu.entrada().perfil()), format!("no arquivo está {no_arquivo:?}"))?;
                Ok(true)
            }
            Passo::Tela(nome) => {
                let (lisa, com) = telas.ok_or("a tela não veio")?;
                self.comparar(nome, &lisa, &com, onde, t.controle_menu.menu().panel() != FrukiPanel::Closed)?;
                Ok(true)
            }
        }
    }

    /// O mesmo quadro sem e com o painel: fora dele, idênticos.
    fn comparar(&self, nome: &str, lisa: &[u8], com: &[u8], onde: Option<Caixa>, aberto: bool) -> Result<(), String> {
        let (l, a) = TAMANHO;
        certo(lisa.len() == (l * a * 4) as usize && com.len() == lisa.len(), "tela de outro tamanho")?;
        let (mut dentro, mut fora) = (0, 0);
        for (i, (x, y)) in lisa.chunks_exact(4).zip(com.chunks_exact(4)).enumerate() {
            if x != y {
                let (px, py) = (i as u32 % l, i as u32 / l);
                let no_painel = onde.is_some_and(|(x, y, l, a)| (x..x + l).contains(&px) && (y..y + a).contains(&py));
                *if no_painel { &mut dentro } else { &mut fora } += 1;
            }
        }
        std::fs::create_dir_all(&self.pasta).map_err(|e| e.to_string())?;
        let mut im = format!("P7\nWIDTH {l}\nHEIGHT {a}\nDEPTH 4\nMAXVAL 255\nTUPLTYPE RGB_ALPHA\nENDHDR\n").into_bytes();
        im.extend_from_slice(com);
        std::fs::write(self.pasta.join(format!("{nome}.pam")), im).map_err(|e| e.to_string())?;
        println!("tela {nome}: {dentro} pontos mudados no painel, {fora} fora dele");
        certo(fora == 0, "o painel mexeu fora do lugar dele")?;
        let area = onde.map_or(0, |(_, _, l, a)| l * a);
        certo(if aberto { dentro > area / 2 } else { dentro == 0 }, "o painel não está como devia")
    }
}
