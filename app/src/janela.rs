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
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Direct3D12::{ID3D12CommandQueue, ID3D12Resource};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Performance::QueryPerformanceFrequency;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{Interface, Result, w};

use crate::ensaio::Ensaio;
use crate::painel::{Dados, Pintor};

pub const TAMANHO: (u32, u32) = (1280, 720);
/// De quanto em quanto o painel aberto refaz os números.
const REFAZER: Duration = Duration::from_millis(100);

thread_local! {
    static TELA: RefCell<Option<Tela>> = const { RefCell::new(None) };
    /// Teclas apertadas na janela: qual, e se é repetição.
    static TECLAS: RefCell<VecDeque<(u16, bool)>> = const { RefCell::new(VecDeque::new()) };
}

pub struct Tela {
    pub janela: HWND,
    apresentador: Option<Apresentador>,
    pintor: Pintor,
    pub menu: FrukiMenu,
    pub ajustes: FrukiSettings,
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
            VK_F9 => return self.menu.key_down(FrukiHotkey::F9, repete),
            VK_F10 => return self.menu.key_down(FrukiHotkey::F10, repete),
            VK_UP => FrukiAction::Up,
            VK_DOWN => FrukiAction::Down,
            VK_LEFT => FrukiAction::AdjustLeft,
            VK_RIGHT => FrukiAction::AdjustRight,
            VK_RETURN => FrukiAction::Confirm,
            VK_SPACE => FrukiAction::ToggleDetails,
            VK_ESCAPE => FrukiAction::Back,
            _ => return,
        };
        let linhas = if self.menu.panel() == FrukiPanel::Advanced { self.ajustes.entries().count() } else { 0 };
        let (linha, sobe) = match self.menu.navigate(acao, repete, &[linhas]).intent {
            Some(FrukiMenuIntent::Activate { row, .. }) => (row, None),
            Some(FrukiMenuIntent::Adjust { row, increase, .. }) => (row, Some(increase)),
            None => return,
        };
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
            // SAFETY: a mensagem que acabou de chegar.
            unsafe { DispatchMessageW(&m) };
        }
        self.medir();
        let mut mudou = false;
        while let Some((vk, repete)) = TECLAS.with_borrow_mut(VecDeque::pop_front) {
            self.tecla(vk, repete);
            mudou = true;
        }
        let ap = match &mut self.apresentador {
            Some(a) => a,
            vazio => vazio.insert(Apresentador::novo(fila, imagem, self.janela)?),
        };
        let velho = self.pintado.is_none_or(|p| p.elapsed() >= REFAZER);
        if mudou || self.menu.panel() != FrukiPanel::Closed && velho {
            let dados = Dados { menu: &self.menu, ajustes: &self.ajustes, quadros: &self.quadros, conta: ap.conta() };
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
    let tela = Tela {
        janela: abrir().map_err(sistema)?,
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
