//! A cena de prova numa janela, com o menu por cima.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::ffi::c_void;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use fruki_contrato::Admissao;
use fruki_core::fruki_menu::{FrukiAction, FrukiHotkey, FrukiMenu, FrukiMenuIntent, FrukiPanel};
use fruki_core::fruki_settings::*;
use fruki_core::fruki_telemetry::FrukiFrameWindow;
use fruki_d3d12::Apresentador;
use fruki_entrada::{Aparelhos, Entrada, Fonte, Perfil, Troca, publicar};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Direct3D12::{ID3D12CommandQueue, ID3D12Resource};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Performance::QueryPerformanceFrequency;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{Interface, Result, w};

use crate::ensaio::Ensaio;
use crate::painel::{Dados, Pintor};

/// As linhas do menu depois dos ajustes: trocar cada atalho do controle.
pub const ATALHOS: [FrukiHotkey; 2] = [FrukiHotkey::F9, FrukiHotkey::F10];
pub const TAMANHO: (u32, u32) = (1280, 720);
/// De quanto em quanto o painel aberto refaz os números.
const REFAZER: Duration = Duration::from_millis(100);

thread_local! {
    static TELA: RefCell<Option<Tela>> = const { RefCell::new(None) };
    /// Avisos de controle ligado e desligado.
    static LIGADOS: RefCell<Vec<(WPARAM, LPARAM)>> = const { RefCell::new(Vec::new()) };
    /// Teclas apertadas na janela: qual, e se é repetição.
    static TECLAS: RefCell<VecDeque<(u16, bool)>> = const { RefCell::new(VecDeque::new()) };
}

pub struct Tela {
    pub janela: HWND,
    apresentador: Option<Apresentador>,
    pintor: Pintor,
    pub menu: FrukiMenu,
    pub ajustes: FrukiSettings,
    pub entrada: Entrada,
    /// `None` no ensaio, que traz o próprio controle.
    aparelhos: Option<Aparelhos>,
    /// Como acabou a última troca de atalho.
    aviso: Option<(FrukiHotkey, Troca)>,
    /// Onde ficam os atalhos do controle; `None` se o Windows não diz.
    perfil: Option<PathBuf>,
    guardado: &'static str,
    comeco: Instant,
    /// Pedidos de efeito imediato ainda não vistos valendo.
    pedidos: Vec<FrukiSettingIntent>,
    pub quadros: FrukiFrameWindow,
    ultimo: Option<Instant>,
    exibido: Option<(u32, i64)>,
    pintado: Option<Instant>,
    contagens_por_s: i64,
    ensaio: Option<Ensaio>,
    pub fim: Option<std::result::Result<(), String>>,
}

extern "system" fn mensagem(janela: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        // F10 chega como tecla de sistema e abriria o menu da janela.
        WM_KEYDOWN | WM_SYSKEYDOWN if m == WM_KEYDOWN || w.0 == usize::from(VK_F10.0) => {
            TECLAS.with_borrow_mut(|t| t.push_back((w.0 as u16, l.0 & 1 << 30 != 0)));
            LRESULT(0)
        }
        WM_INPUT_DEVICE_CHANGE => {
            LIGADOS.with_borrow_mut(|f| f.push((w, l)));
            LRESULT(0)
        }
        WM_DESTROY => {
            // SAFETY: chamada simples.
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        // SAFETY: repasse dos mesmos argumentos.
        _ => unsafe { DefWindowProcW(janela, m, w, l) },
    }
}

fn abrir() -> Result<HWND> {
    // SAFETY: classe e janela nossas, na thread que vai ler as mensagens.
    unsafe {
        let modulo: HINSTANCE = GetModuleHandleW(None)?.into();
        let classe = WNDCLASSW {
            lpfnWndProc: Some(mensagem),
            hInstance: modulo,
            lpszClassName: w!("Fruki"),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            ..Default::default()
        };
        RegisterClassW(&classe);
        let mut r = RECT { left: 0, top: 0, right: TAMANHO.0 as i32, bottom: TAMANHO.1 as i32 };
        AdjustWindowRect(&mut r, WS_OVERLAPPEDWINDOW, false)?;
        CreateWindowExW(
            WINDOW_EX_STYLE(0), w!("Fruki"), w!("FRUKI - cena de prova"), WS_OVERLAPPEDWINDOW | WS_VISIBLE,
            CW_USEDEFAULT, CW_USEDEFAULT, r.right - r.left, r.bottom - r.top, None, None, Some(modulo), None,
        )
    }
}

fn ajustes() -> FrukiSettings {
    let mut a = FrukiSettings::default();
    // Só entra aqui o que `Tela::quadro` aplica e consegue ver valendo.
    for spec in [
        FrukiSettingSpec {
            id: FrukiSettingId::GraphicsApi,
            domain: FrukiDomain::Choices(vec![12]),
            default: FrukiValue::Choice(12),
            apply: FrukiApply::Restart,
        },
        FrukiSettingSpec {
            id: FrukiSettingId::VSync,
            domain: FrukiDomain::Toggle,
            default: FrukiValue::Toggle(true),
            apply: FrukiApply::Immediate,
        },
    ] {
        let padrao = spec.default;
        a.register(spec, padrao).expect("ajuste novo e dentro do domínio");
    }
    a
}

/// O valor seguinte de um ajuste. `sobe`: para a direita, para a esquerda, ou
/// `None` para o Enter, que dá a volta.
fn seguinte(s: &FrukiSettingState, sobe: Option<bool>) -> FrukiValue {
    match (&s.spec.domain, s.requested) {
        (FrukiDomain::Toggle, FrukiValue::Toggle(v)) => FrukiValue::Toggle(sobe.unwrap_or(!v)),
        (FrukiDomain::Choices(c), FrukiValue::Choice(v)) => {
            let i = c.iter().position(|&x| x == v).unwrap_or(0);
            let n = match sobe {
                None => (i + 1) % c.len(),
                Some(true) => (i + 1).min(c.len() - 1),
                Some(false) => i.saturating_sub(1),
            };
            FrukiValue::Choice(c[n])
        }
        (FrukiDomain::Range { min, max, step }, FrukiValue::Step(v)) => {
            let passo = if sobe == Some(false) { -i64::from(*step) } else { i64::from(*step) };
            FrukiValue::Step((i64::from(v) + passo).clamp((*min).into(), (*max).into()) as i32)
        }
        (_, v) => v,
    }
}

impl Tela {
    fn tecla(&mut self, vk: u16, repete: bool) {
        let acao = match VIRTUAL_KEY(vk) {
            // O teclado manda sempre, com qualquer coisa acontecendo no controle.
            tecla @ (VK_F9 | VK_F10) => {
                if !repete {
                    self.entrada.desistir();
                }
                return self.menu.key_down(if tecla == VK_F9 { FrukiHotkey::F9 } else { FrukiHotkey::F10 }, repete);
            }
            // O painel rápido só mostra: o resto do teclado não é dele.
            _ if !self.usa_o_controle() => return,
            VK_ESCAPE if !repete && self.entrada.desistir() => return,
            VK_UP => FrukiAction::Up,
            VK_DOWN => FrukiAction::Down,
            VK_LEFT => FrukiAction::AdjustLeft,
            VK_RIGHT => FrukiAction::AdjustRight,
            VK_RETURN => FrukiAction::Confirm,
            VK_SPACE => FrukiAction::ToggleDetails,
            VK_ESCAPE => FrukiAction::Back,
            _ => return,
        };
        self.agir(acao, repete);
    }

    /// Só o painel completo é para mexer; o rápido fica por cima do jogo.
    fn usa_o_controle(&self) -> bool {
        self.menu.panel() == FrukiPanel::Advanced
    }

    fn guardar(&mut self) {
        let certo = self.perfil.as_ref().is_some_and(|p| self.entrada.perfil().guardar(p).is_ok());
        self.guardado = if certo { "neste PC" } else { "não deu: só até fechar" };
    }

    fn agir(&mut self, acao: FrukiAction, repete: bool) {
        if self.entrada.trocando().is_some() {
            return;
        }
        let ajustes = self.ajustes.entries().count();
        let linhas = if self.usa_o_controle() { ajustes + ATALHOS.len() } else { 0 };
        let (linha, sobe) = match self.menu.navigate(acao, repete, &[linhas]).intent {
            Some(FrukiMenuIntent::Activate { row, .. }) => (row, None),
            Some(FrukiMenuIntent::Adjust { row, increase, .. }) => (row, Some(increase)),
            None => return,
        };
        if let Some(&qual) = linha.checked_sub(ajustes).and_then(|i| ATALHOS.get(i)) {
            if sobe.is_none() && self.entrada.fonte().is_some() {
                self.aviso = None;
                self.entrada.trocar(qual, self.agora());
            } else if sobe == Some(false) && self.entrada.tirar(qual) {
                self.aviso = None;
                self.guardar();
            }
            return;
        }
        let Some(s) = self.ajustes.entries().nth(linha) else { return };
        let (id, novo) = (s.spec.id, seguinte(s, sobe));
        if novo == s.requested {
            return;
        }
        if let Ok(p) = self.ajustes.request(id, novo)
            && p.apply == FrukiApply::Immediate
        {
            self.pedidos.push(p);
        }
    }

    fn agora(&self) -> u64 {
        self.comeco.elapsed().as_millis() as u64
    }

    /// Lê o controle, dá ao menu o que é do menu e publica o resto para o
    /// programa. `true` se algo mudou no painel.
    fn controle(&mut self) -> bool {
        // SAFETY: consulta.
        let frente = unsafe { GetForegroundWindow() } == self.janela;
        let (lido, foco) = match (&self.ensaio, &mut self.aparelhos) {
            (Some(e), _) => (Some((Fonte::DualSense(0), e.controle())), true),
            (None, Some(a)) => (a.ler(), frente),
            (None, None) => (None, frente),
        };
        let (trocava, tinha) = (self.entrada.trocando(), self.entrada.fonte());
        let q = self.entrada.quadro(lido, foco, self.usa_o_controle(), self.agora());
        publicar(q.jogo);
        if let Some((qual, t)) = trocava.zip(q.troca) {
            self.aviso = Some((qual, t));
            if matches!(t, Troca::Feita(..)) {
                self.guardar();
            }
        }
        if let Some(a) = q.atalho {
            self.menu.key_down(a, false);
        }
        if let Some((a, repete)) = q.acao {
            self.agir(a, repete);
        }
        q.atalho.is_some() || q.acao.is_some() || q.troca.is_some() || tinha != self.entrada.fonte()
    }

    fn medir(&mut self) {
        let agora = Instant::now();
        if let Some(antes) = self.ultimo.replace(agora) {
            self.quadros.native_frame((agora - antes).as_micros() as u64);
        }
        let Some(novo) = self.apresentador.as_ref().and_then(Apresentador::exibidos) else { return };
        if let Some(antes) = self.exibido {
            let n = novo.0.wrapping_sub(antes.0);
            // Depois de um salto absurdo (janela escondida, contador zerado)
            // recomeça, em vez de inventar quadros.
            if (1..=16).contains(&n) && novo.1 > antes.1 {
                let us = (novo.1 - antes.1) * 1_000_000 / self.contagens_por_s / i64::from(n);
                (0..n).for_each(|_| self.quadros.displayed_frame(us as u64));
            }
        }
        self.exibido = Some(novo);
    }

    /// Um quadro do programa. `false` quando acabou.
    fn quadro(&mut self, fila: &ID3D12CommandQueue, imagem: &ID3D12Resource) -> Result<bool> {
        let mut m = MSG::default();
        // SAFETY: fila de mensagens desta thread.
        while unsafe { PeekMessageW(&mut m, None, 0, 0, PM_REMOVE) }.as_bool() {
            if m.message == WM_QUIT {
                self.fim.get_or_insert(Ok(()));
                return Ok(false);
            }
            if let (WM_INPUT, Some(a)) = (m.message, &mut self.aparelhos) {
                a.mensagem(m.message, m.wParam, m.lParam);
            }
            // SAFETY: a mensagem que acabou de chegar.
            unsafe { DispatchMessageW(&m) };
        }
        for (w, l) in LIGADOS.take() {
            if let Some(a) = &mut self.aparelhos {
                a.mensagem(WM_INPUT_DEVICE_CHANGE, w, l);
            }
        }
        self.medir();
        let mut mudou = false;
        while let Some((vk, repete)) = TECLAS.with_borrow_mut(VecDeque::pop_front) {
            self.tecla(vk, repete);
            mudou = true;
        }
        mudou |= self.controle();
        let ap = match &mut self.apresentador {
            Some(a) => a,
            vazio => vazio.insert(Apresentador::novo(fila, imagem, self.janela)?),
        };
        let velho = self.pintado.is_none_or(|p| p.elapsed() >= REFAZER);
        if mudou || self.menu.panel() != FrukiPanel::Closed && velho {
            let dados = Dados {
                menu: &self.menu,
                ajustes: &self.ajustes,
                quadros: &self.quadros,
                conta: ap.conta(),
                entrada: &self.entrada,
                aviso: self.aviso,
                guardado: self.guardado,
            };
            self.pintor.pintar(&dados);
            self.pintado = Some(Instant::now());
        }
        let vsync = self.ajustes.get(FrukiSettingId::VSync).is_some_and(|s| s.requested == FrukiValue::Toggle(true));
        let painel = self.pintor.painel();
        let capturar = self.ensaio.as_ref().is_some_and(Ensaio::quer_tela);
        let lisa = if capturar { ap.apresentar(imagem, None, vsync, true)?.tela } else { None };
        let feito = ap.apresentar(imagem, painel.as_ref(), vsync, capturar)?;
        for p in self.pedidos.drain(..) {
            // Vale o que o `Present` recebeu, não o que foi pedido. Um pedido
            // já trocado por outro mais novo é recusado, e está certo.
            let visto = (p.id == FrukiSettingId::VSync).then_some(FrukiValue::Toggle(feito.intervalo == 1));
            let _ = self.ajustes.acknowledge(p, visto);
            self.pintado = None;
        }
        let telas = lisa.zip(feito.tela);
        if let Some(mut e) = self.ensaio.take() {
            let onde = self.pintor.painel().map(|p| (p.x, p.y, p.largura, p.altura));
            if let Some(fim) = e.passo(self, feito.intervalo, telas, onde) {
                self.fim = Some(fim);
                return Ok(false);
            }
            self.ensaio = Some(e);
        }
        Ok(true)
    }
}

pub extern "system" fn tamanho(l: *mut u32, a: *mut u32) {
    let t = if TELA.with_borrow(Option::is_some) { TAMANHO } else { (256, 192) };
    // SAFETY: o módulo passa dois lugares dele.
    unsafe { (*l, *a) = t };
}

pub extern "system" fn apresentar(fila: *mut c_void, imagem: *mut c_void) -> i32 {
    TELA.with_borrow_mut(|t| {
        let Some(t) = t else { return 0 };
        // SAFETY: o módulo passa objetos vivos, feitos pelo runtime da Fruki.
        let (Some(fila), Some(imagem)) = (unsafe { (ID3D12CommandQueue::from_raw_borrowed(&fila), ID3D12Resource::from_raw_borrowed(&imagem)) }) else {
            return 0;
        };
        match t.quadro(fila, imagem) {
            Ok(true) => 1,
            Ok(false) => {
                t.apresentador = None;
                0
            }
            Err(e) => {
                t.fim = Some(Err(format!("apresentação: {e}")));
                t.apresentador = None;
                0
            }
        }
    })
}

/// Abre a janela e roda a cena até fechar, ou até o ensaio acabar.
pub fn rodar(ensaio: Option<PathBuf>) -> std::result::Result<(), String> {
    let sistema = |e: windows::core::Error| e.to_string();
    let mut contagens_por_s = 0;
    // SAFETY: consulta.
    unsafe { QueryPerformanceFrequency(&mut contagens_por_s) }.map_err(sistema)?;
    let janela = abrir().map_err(sistema)?;
    let aparelhos = match &ensaio {
        Some(_) => None,
        None => Some(Aparelhos::novo(janela).map_err(sistema)?),
    };
    // O ensaio tem o perfil dele: não lê nem muda o de quem joga.
    let perfil = match &ensaio {
        Some(pasta) => Some(crate::ensaio::perfil(pasta)?),
        None => std::env::var_os("LOCALAPPDATA").map(|p| PathBuf::from(p).join("Fruki").join("controle.txt")),
    };
    let (atalhos, guardado) = match perfil.as_deref().map(Perfil::ler) {
        Some(Ok(Some(p))) => (p, "neste PC"),
        Some(Err(_)) => (Perfil::default(), "arquivo ruim: padrão"),
        _ => (Perfil::default(), "ainda não mudou"),
    };
    let tela = Tela {
        janela,
        entrada: Entrada::com(atalhos),
        perfil,
        guardado,
        aparelhos,
        aviso: None,
        comeco: Instant::now(),
        apresentador: None,
        pintor: Pintor::novo(TAMANHO.1).map_err(sistema)?,
        menu: FrukiMenu::default(),
        ajustes: ajustes(),
        pedidos: Vec::new(),
        quadros: FrukiFrameWindow::new(240),
        ultimo: None,
        exibido: None,
        pintado: None,
        contagens_por_s,
        ensaio: ensaio.map(Ensaio::novo),
        fim: None,
    };
    TELA.set(Some(tela));
    fruki_d3d12::usar_politica(|| Box::new(Admissao::nova(256 << 20, 0)));
    let r = crate::conferir::rodar("janela", true);
    let tela = TELA.take().expect("posta acima");
    r?;
    match (tela.fim, fruki_d3d12::vivos()) {
        (Some(Ok(())), 0) => Ok(()),
        (Some(Err(e)), _) => Err(e),
        (Some(Ok(())), n) => Err(format!("{n} objetos vivos depois do fim")),
        (None, _) => Err("a cena parou sozinha".to_owned()),
    }
}
