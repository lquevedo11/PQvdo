//! Usa o menu pela janela, com teclas de verdade, e confere o que mudou na tela.

use std::path::PathBuf;
use std::time::Instant;

use fruki_core::fruki_menu::FrukiPanel;
use fruki_core::fruki_settings::{FrukiSettingId, FrukiSettingStatus, FrukiValue};
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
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
];

pub struct Ensaio {
    pasta: PathBuf,
    passo: usize,
    /// Quadros neste passo; o primeiro ainda pode ser de antes da tecla.
    quadros: u32,
    desde: Instant,
}

fn certo(c: bool, o: impl Into<String>) -> Result<(), String> {
    if c { Ok(()) } else { Err(o.into()) }
}

impl Ensaio {
    pub fn novo(pasta: PathBuf) -> Self {
        Self { pasta, passo: 0, quadros: 0, desde: Instant::now() }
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
        (self.passo == ROTEIRO.len()).then_some(Ok(()))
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
                let e = (t.menu.panel(), t.menu.drawer_is_open());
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
            Passo::Tela(nome) => {
                let (lisa, com) = telas.ok_or("a tela não veio")?;
                self.comparar(nome, &lisa, &com, onde, t.menu.panel() != FrukiPanel::Closed)?;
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
