//! Desenha o menu numa imagem, com o GDI. Só mostra o que foi medido e o que o
//! runtime aplica de fato.

use fruki_contrato::Conta;
use fruki_core::fruki_menu::{FrukiHotkey, FrukiMenu, FrukiPanel};
use fruki_core::fruki_settings::{FrukiApply, FrukiDomain, FrukiSettingId, FrukiSettingState, FrukiSettingStatus, FrukiSettings, FrukiValue};
use fruki_core::fruki_telemetry::FrukiFrameWindow;
use fruki_d3d12::Painel;
use fruki_entrada::{Entrada, Familia, Perfil, Troca, por_extenso, visivel_ao_jogo};
use windows::Win32::Foundation::{COLORREF, RECT};
use windows::Win32::Graphics::Gdi::*;
use windows::core::w;

use crate::janela::ATALHOS;

/// 0xRRGGBB.
const GRAFITE: u32 = 0x1b2024;
const GRAFITE_CLARO: u32 = 0x2a3238;
const TURQUESA: u32 = 0x2ec4b6;
const AMBAR: u32 = 0xffb000;
const CLARO: u32 = 0xe8edf0;
const CINZA: u32 = 0x93a1ab;
/// Quanto o fundo do painel cobre a imagem, de 255.
const FUNDO_ALFA: u32 = 222;

const RAPIDO: (i32, i32) = (320, 238);
const PRINCIPAL: (i32, i32) = (560, 500);
const GAVETA: (i32, i32) = (300, 360);
const VAO: i32 = 10;
const MARGEM: i32 = 24;

pub struct Dados<'a> {
    pub menu: &'a FrukiMenu,
    pub ajustes: &'a FrukiSettings,
    pub quadros: &'a FrukiFrameWindow,
    pub conta: Conta,
    pub entrada: &'a Entrada,
    pub aviso: Option<(FrukiHotkey, Troca)>,
    pub guardado: &'static str,
    pub ajustes_guardados: Option<bool>,
}

impl Dados<'_> {
    fn do_atalho(&self, qual: FrukiHotkey) -> (&'static str, u32) {
        if self.entrada.trocando() == Some(qual) {
            return ("aperte um botão", AMBAR);
        }
        let b = self.entrada.atalho(qual);
        match self.aviso {
            _ if self.entrada.fonte().is_none() => ("sem controle", CINZA),
            Some((q, Troca::Demais)) if q == qual => ("só um botão por vez", AMBAR),
            Some((q, Troca::DoMenu)) if q == qual => ("o menu usa esse botão", AMBAR),
            Some((q, Troca::Conflito)) if q == qual => ("já é do outro painel", AMBAR),
            Some((q, Troca::Desistiu)) if q == qual => ("não mudou", CINZA),
            _ if b.is_none() => ("sem atalho", CINZA),
            _ if b.is_some_and(visivel_ao_jogo) => ("o jogo fica sem ele", AMBAR),
            _ => ("aplicado", TURQUESA),
        }
    }

    fn familia(&self) -> Familia {
        self.entrada.fonte().map_or(Familia::Xbox, |f| f.familia())
    }
}

fn nome_atalho(qual: FrukiHotkey) -> &'static str {
    match qual {
        FrukiHotkey::F9 => "Controle: painel rápido",
        FrukiHotkey::F10 => "Controle: este painel",
    }
}

/// O que a gaveta diz de uma linha.
struct Ficha {
    titulo: &'static str,
    texto: &'static str,
    linhas: [(&'static str, String); 4],
    estado: (&'static str, u32),
    quando: &'static str,
}

#[derive(Clone, Copy)]
enum Letra {
    Logo,
    Numero,
    Texto,
    Miuda,
}

pub struct Pintor {
    dc: HDC,
    mapa: HBITMAP,
    letras: [HFONT; 4],
    /// Pontos da imagem por ponto do desenho, em 1/64.
    escala: i32,
    tamanho: (i32, i32),
    crus: *mut u32,
    pontos: Vec<u8>,
    usado: (u32, u32),
    versao: u64,
}

pub fn nome(id: FrukiSettingId) -> &'static str {
    match id {
        FrukiSettingId::GraphicsApi => "API gráfica",
        FrukiSettingId::VSync => "VSync",
        FrukiSettingId::FrameGen => "Frame Gen",
        FrukiSettingId::Reflex => "NVIDIA Reflex",
        FrukiSettingId::DrawDistance => "Distância de desenho",
        FrukiSettingId::VehicleDensity => "Densidade de veículos",
        FrukiSettingId::PedestrianDensity => "Densidade de pedestres",
        FrukiSettingId::Resolution => "Resolução",
        FrukiSettingId::TextureQuality => "Texturas",
        FrukiSettingId::MemoryProfile => "Perfil de memória",
    }
}

fn valor(id: FrukiSettingId, v: FrukiValue) -> String {
    match v {
        FrukiValue::Toggle(true) => "ligado".to_owned(),
        FrukiValue::Toggle(false) => "desligado".to_owned(),
        FrukiValue::Choice(12) if id == FrukiSettingId::GraphicsApi => "DirectX 12".to_owned(),
        FrukiValue::Choice(n) => n.to_string(),
        FrukiValue::Step(n) => n.to_string(),
    }
}

fn estado(a: &FrukiSettingState) -> (&'static str, u32) {
    match a.status {
        FrukiSettingStatus::Applied => ("aplicado", TURQUESA),
        FrukiSettingStatus::AwaitingConfirmation => ("aplicando", CINZA),
        FrukiSettingStatus::PendingRestart => ("espera reiniciar", AMBAR),
        FrukiSettingStatus::Failed => ("não aplicou", AMBAR),
    }
}

fn gb(b: u64) -> String {
    format!("{:.1}", b as f64 / f64::from(1 << 30)).replace('.', ",")
}

impl Pintor {
    /// Para uma imagem de `altura` linhas: o desenho foi pensado em 720.
    pub fn novo(altura: u32) -> windows::core::Result<Self> {
        let escala = (altura as i32 * 64 / 720).max(64);
        let em = |n: i32| n * escala / 64;
        let tamanho = (em(PRINCIPAL.0 + VAO + GAVETA.0), em(PRINCIPAL.1));
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: tamanho.0,
                biHeight: -tamanho.1, // de cima para baixo
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut crus = std::ptr::null_mut();
        // SAFETY: objetos do GDI nossos, soltos no `Drop`.
        unsafe {
            let dc = CreateCompatibleDC(None);
            let mapa = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut crus, None, 0)?;
            SelectObject(dc, mapa.into());
            SetBkMode(dc, TRANSPARENT);
            let letra = |alto, peso| {
                CreateFontW(-em(alto), 0, 0, 0, peso, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, ANTIALIASED_QUALITY, 0, w!("Segoe UI"))
            };
            let letras = [letra(30, 800), letra(24, 700), letra(15, 400), letra(12, 400)];
            Ok(Self { dc, mapa, letras, escala, tamanho, crus: crus.cast(), pontos: Vec::new(), usado: (0, 0), versao: 0 })
        }
    }

    fn em(&self, n: i32) -> i32 {
        n * self.escala / 64
    }

    fn caixa(&self, x: i32, y: i32, l: i32, a: i32) -> RECT {
        RECT { left: self.em(x), top: self.em(y), right: self.em(x + l), bottom: self.em(y + a) }
    }

    fn cheio(&self, x: i32, y: i32, l: i32, a: i32, cor: u32) {
        self.preencher(self.caixa(x, y, l, a), cor);
    }

    fn preencher(&self, r: RECT, cor: u32) {
        // SAFETY: o pincel de estoque é do sistema; só muda a cor dele neste `dc`.
        unsafe {
            SetDCBrushColor(self.dc, COLORREF(cor.swap_bytes() >> 8));
            FillRect(self.dc, &r, HBRUSH(GetStockObject(DC_BRUSH).0));
        }
    }

    /// Escreve dentro da caixa; `modo` é o do `DrawTextW`.
    fn texto(&self, r: (i32, i32, i32, i32), letra: Letra, cor: u32, modo: DRAW_TEXT_FORMAT, t: &str) {
        let mut t: Vec<u16> = t.encode_utf16().collect();
        let mut r = self.caixa(r.0, r.1, r.2, r.3);
        // SAFETY: letra e `dc` nossos; o texto leva o tamanho junto.
        unsafe {
            SelectObject(self.dc, self.letras[letra as usize].into());
            SetTextColor(self.dc, COLORREF(cor.swap_bytes() >> 8));
            DrawTextW(self.dc, &mut t, &mut r, modo | DT_NOPREFIX);
        }
    }

    fn moldura(&self, x: i32, y: i32, l: i32, a: i32) {
        self.cheio(x, y, l, a, TURQUESA);
        self.cheio(x + 1, y + 1, l - 2, a - 2, GRAFITE);
    }

    fn cabeca(&self, l: i32) {
        self.texto((16, 8, 60, 40), Letra::Logo, TURQUESA, DT_LEFT, "FRU");
        // SAFETY: mede com a letra que acabou de ser escolhida.
        let largura = unsafe {
            let mut t = windows::Win32::Foundation::SIZE::default();
            let _ = GetTextExtentPoint32W(self.dc, &"FRU".encode_utf16().collect::<Vec<_>>(), &mut t);
            t.cx * 64 / self.escala
        };
        self.texto((16 + largura, 8, 80, 40), Letra::Logo, AMBAR, DT_LEFT, "KI");
        self.texto((l - 176, 20, 160, 20), Letra::Miuda, CINZA, DT_RIGHT, "For Padre Quevedo");
    }

    fn numeros(&self, y: i32, l: i32, d: &Dados) -> i32 {
        let meio = l / 2;
        for (x, rotulo, s, cor) in
            [(16, "FPS nativo", d.quadros.native_stats(), TURQUESA), (meio, "FPS exibido", d.quadros.displayed_stats(), CLARO)]
        {
            self.texto((x, y, meio - 20, 18), Letra::Miuda, CINZA, DT_LEFT, rotulo);
            let n = s.map_or("sem dado".to_owned(), |s| format!("{:.0}", s.fps));
            self.texto((x, y + 14, meio - 20, 34), Letra::Numero, cor, DT_LEFT, &n);
        }
        if let Some(s) = d.quadros.native_stats() {
            let t = format!("p50 {:.1}   p95 {:.1}   p99 {:.1} ms   pausas {}", s.p50_ms, s.p95_ms, s.p99_ms, s.pauses_over_100ms);
            self.texto((16, y + 48, l - 32, 18), Letra::Miuda, CLARO, DT_LEFT, &t.replace('.', ","));
        }
        y + 68
    }

    /// Uma barra por quadro nativo, o mais novo à direita.
    fn grafico(&self, y: i32, l: i32, a: i32, d: &Dados) -> i32 {
        self.cheio(16, y, l - 32, a, GRAFITE_CLARO);
        let r = self.caixa(16, y, l - 32, a);
        let n = d.quadros.native_intervals().count() as i32;
        let largo = self.em(2).max(1);
        let cabem = (r.right - r.left) / largo;
        // De 0 ao maior, nunca menos de 33 ms: uma linha calma parece calma.
        let teto = d.quadros.native_intervals().max().unwrap_or(0).max(33_333) as i64;
        let alto = i64::from(r.bottom - r.top);
        for (i, us) in d.quadros.native_intervals().skip((n - cabem).max(0) as usize).enumerate() {
            let x = r.right - (n.min(cabem) - i as i32) * largo;
            let h = (us as i64 * alto / teto).clamp(1, alto) as i32;
            let cor = if us > 50_000 { AMBAR } else { TURQUESA };
            self.preencher(RECT { left: x, top: r.bottom - h, right: x + largo, bottom: r.bottom }, cor);
        }
        self.texto((20, y + 2, l - 40, 16), Letra::Miuda, CINZA, DT_RIGHT, &format!("{} ms", teto / 1000));
        y + a + 8
    }

    fn memoria(&self, y: i32, l: i32, c: &Conta) {
        let t = if c.orcamento == 0 {
            "Memória da placa: o sistema não informa".to_owned()
        } else {
            format!("Memória da placa: {} de {} GB", gb(c.usado), gb(c.orcamento))
        };
        let cor = if c.orcamento != 0 && c.usado > c.orcamento { AMBAR } else { CLARO };
        self.texto((16, y, l - 32, 18), Letra::Miuda, cor, DT_LEFT, &t);
    }

    fn principal(&self, d: &Dados) {
        let (l, a) = PRINCIPAL;
        self.moldura(0, 0, l, a);
        self.cabeca(l);
        let y = self.numeros(56, l, d);
        let y = self.grafico(y, l, 84, d);
        self.memoria(y, l, &d.conta);
        let mut y = y + 30;
        let ajustes = d.ajustes.entries().map(|s| (nome(s.spec.id), valor(s.spec.id, s.requested), estado(s)));
        let atalhos = ATALHOS.map(|q| (nome_atalho(q), por_extenso(d.entrada.atalho(q), d.familia()).to_owned(), d.do_atalho(q)));
        for (i, (nome, valor, (est, cor))) in ajustes.chain(atalhos).enumerate() {
            if i == d.menu.focus().1 {
                self.cheio(10, y, l - 20, 32, GRAFITE_CLARO);
                self.cheio(10, y, 3, 32, TURQUESA);
            }
            self.texto((22, y, 210, 32), Letra::Texto, CLARO, DT_LEFT | DT_VCENTER | DT_SINGLELINE, nome);
            self.texto((232, y, 150, 32), Letra::Texto, CLARO, DT_LEFT | DT_VCENTER | DT_SINGLELINE, &valor);
            self.texto((l - 180, y, 160, 32), Letra::Miuda, cor, DT_RIGHT | DT_VCENTER | DT_SINGLELINE, est);
            y += 36;
        }
        self.texto((16, a - 26, l - 32, 18), Letra::Miuda, CINZA, DT_LEFT, "Setas escolhem    Enter ou A muda    Espaço ou Y explica    Esc ou B volta    F10 fecha");
    }

    fn gaveta(&self, f: &Ficha) {
        let (x, y, l, a) = (PRINCIPAL.0 + VAO, 60, GAVETA.0, GAVETA.1);
        self.moldura(x, y, l, a);
        self.texto((x + 16, y + 10, l - 32, 32), Letra::Numero, TURQUESA, DT_LEFT, f.titulo);
        self.texto((x + 16, y + 48, l - 32, 150), Letra::Texto, CLARO, DT_LEFT | DT_WORDBREAK, f.texto);
        for (i, (rotulo, v)) in f.linhas.iter().enumerate() {
            let y = y + 204 + 22 * i as i32;
            self.texto((x + 16, y, 90, 20), Letra::Miuda, CINZA, DT_LEFT, rotulo);
            self.texto((x + 106, y, l - 122, 20), Letra::Miuda, CLARO, DT_LEFT, v);
        }
        let (est, cor) = f.estado;
        self.texto((x + 16, y + 300, l - 32, 20), Letra::Texto, cor, DT_LEFT, est);
        self.texto((x + 16, y + 326, l - 32, 20), Letra::Miuda, CINZA, DT_LEFT, f.quando);
    }

    fn ficha(d: &Dados) -> Option<Ficha> {
        let linha = d.menu.focus().1;
        if let Some(s) = d.ajustes.entries().nth(linha) {
            let id = s.spec.id;
            return Some(Ficha {
                titulo: nome(id),
                texto: id.explain(),
                linhas: [
                    ("Valendo", valor(id, s.effective)),
                    ("Pedido", valor(id, s.requested)),
                    ("Antes", s.previous_effective.map_or("sem mudança".to_owned(), |v| valor(id, v))),
                    ("Padrão", valor(id, s.spec.default)),
                ],
                estado: estado(s),
                quando: if matches!(&s.spec.domain, FrukiDomain::Choices(c) if c.len() == 1) {
                    "Única opção disponível"
                } else {
                    match (s.spec.apply, d.ajustes_guardados) {
                        (FrukiApply::Immediate, None) => "Muda na hora",
                        (FrukiApply::Restart, None) => "Muda ao reiniciar",
                        (FrukiApply::Immediate, Some(true)) => "Muda na hora · config salvo",
                        (FrukiApply::Immediate, Some(false)) => "Muda na hora · não salvo",
                        (FrukiApply::Restart, Some(true)) => "Ao reiniciar · pedido salvo",
                        (FrukiApply::Restart, Some(false)) => "Ao reiniciar · não salvo",
                    }
                },
            });
        }
        let qual = *ATALHOS.get(linha - d.ajustes.entries().count())?;
        let b = d.entrada.atalho(qual);
        let no_jogo = match b {
            None => "-",
            Some(b) if visivel_ao_jogo(b) => "deixa de funcionar",
            Some(_) => "não faz falta",
        };
        Some(Ficha {
            titulo: if qual == FrukiHotkey::F9 { "Painel rápido" } else { "Este painel" },
            texto: "O botão do controle que abre e fecha. Só um: num par, o jogo veria o primeiro antes do segundo. O jogo não recebe o botão \
                    escolhido. Esquerda tira o atalho. F9 e F10 no teclado valem sempre.",
            linhas: [
                ("Valendo", por_extenso(b, d.familia()).to_owned()),
                ("Padrão", por_extenso(Perfil::default().atalho(d.familia(), qual), d.familia()).to_owned()),
                ("No jogo", no_jogo.to_owned()),
                ("Guardado", d.guardado.to_owned()),
            ],
            estado: d.do_atalho(qual),
            quando: "Muda na hora",
        })
    }

    /// Redesenha com os dados de agora.
    pub fn pintar(&mut self, d: &Dados) {
        // Preto puro é "nada aqui": nenhuma cor do painel é preta.
        self.preencher(RECT { left: 0, top: 0, right: self.tamanho.0, bottom: self.tamanho.1 }, 0);
        let (l, a) = match d.menu.panel() {
            FrukiPanel::Closed => (0, 0),
            FrukiPanel::Quick => {
                let (l, a) = RAPIDO;
                self.moldura(0, 0, l, a);
                self.cabeca(l);
                let y = self.numeros(56, l, d);
                let y = self.grafico(y, l, 70, d);
                self.memoria(y, l, &d.conta);
                RAPIDO
            }
            FrukiPanel::Advanced => {
                self.principal(d);
                match Self::ficha(d).filter(|_| d.menu.drawer_is_open()) {
                    Some(f) => {
                        self.gaveta(&f);
                        (PRINCIPAL.0 + VAO + GAVETA.0, PRINCIPAL.1)
                    }
                    None => PRINCIPAL,
                }
            }
        };
        self.usado = (self.em(l) as u32, self.em(a) as u32);
        self.versao += 1;
        self.pontos.clear();
        // SAFETY: o mapa tem `tamanho` pontos e o GDI já terminou neles.
        let crus = unsafe {
            let _ = GdiFlush();
            std::slice::from_raw_parts(self.crus, (self.tamanho.0 * self.tamanho.1) as usize)
        };
        for linha in crus.chunks_exact(self.tamanho.0 as usize).take(self.usado.1 as usize) {
            for &p in &linha[..self.usado.0 as usize] {
                let cor = p & 0xff_ffff;
                // Alfa pré-multiplicado; letras e barras cobrem tudo.
                let ponto = match cor {
                    0 => 0,
                    GRAFITE => {
                        let c = |d: u32| ((cor >> d & 255) * FUNDO_ALFA / 255) << d;
                        c(0) | c(8) | c(16) | FUNDO_ALFA << 24
                    }
                    _ => cor | 255 << 24,
                };
                self.pontos.extend_from_slice(&ponto.to_le_bytes());
            }
        }
    }

    pub fn painel(&self) -> Option<Painel<'_>> {
        let m = self.em(MARGEM) as u32;
        (self.usado.0 != 0).then(|| Painel {
            x: m, y: m, largura: self.usado.0, altura: self.usado.1, pontos: &self.pontos, versao: self.versao,
        })
    }
}

impl Drop for Pintor {
    fn drop(&mut self) {
        // SAFETY: tudo criado em `novo`; o `dc` sai antes do que ele segura.
        unsafe {
            let _ = DeleteDC(self.dc);
            let _ = DeleteObject(self.mapa.into());
            for l in self.letras {
                let _ = DeleteObject(l.into());
            }
        }
    }
}
