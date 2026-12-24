//! The F10 menu of the Polar, in the colours of the flag of Rio Grande do Sul; after LarpSandwich's, as its v0.8.0 paints it (`larp-hle/src/settings/look.rs`): what it looks like. What it does is `menu.rs`'s.
use std::collections::HashMap;
use std::ffi::c_void;

use windows_sys::Win32::Foundation::SIZE;
use windows_sys::Win32::Graphics::Gdi::*;

type Rgb = (u8, u8, u8);
/// A face, its height in pixels, its weight.
type Font = (&'static str, u32, i32);

/// What the picture is made of.
#[derive(Clone, Default, Debug)]
pub(super) struct View {
    pub(super) tabs: Vec<&'static str>,
    pub(super) tab: usize,
    pub(super) lines: Vec<Line>,
    /// The row the player is at, among the lines.
    pub(super) picked: usize,
    pub(super) help_title: String,
    pub(super) help_text: String,
    /// What there is to choose from, and which of it counts.
    pub(super) options: Vec<(String, bool)>,
    /// The list is open: which of them the player is at.
    pub(super) choosing: Option<usize>,
    /// Said under the help; before a tab in pink.
    pub(super) notes: Vec<String>,
    /// How it went with the last change, and whether it went wrong.
    pub(super) said: Option<(String, bool)>,
    pub(super) search: Option<String>,
    pub(super) ask_reset: bool,
    pub(super) pad: bool,
}

#[derive(Clone, Debug)]
pub(super) enum Line {
    Heading(String),
    /// `count`: its place among its values.
    Row { label: String, value: String, count: Option<(usize, usize)>, dim: bool, pending: bool },
}

const BUTTONS: [(&str, char); 5] = [("Restaurar aba", 'Y'), ("Padrão", 'X'), ("Trocar aba", 'T'), ("Escolher", 'A'), ("Voltar", 'B')];

/// The part of a long list that fits, with the one in focus in it.
fn list_window(len: usize, room: usize, focus: usize) -> (usize, usize) {
    if len <= room || room < 3 {
        return (0, len.saturating_sub(1));
    }
    let focus = focus.min(len - 1);
    let mut first = focus.saturating_sub(room / 2);
    if first + room > len {
        first = len - room;
    }
    // A cut start's "..." row must not hide the focus: shift down one; likewise at the end.
    if first > 0 && first == focus {
        first -= 1;
    }
    let mut last = first + room - 1;
    if last + 1 < len && last == focus {
        first += 1;
        last += 1;
    }
    (first, last)
}


/// Memory Windows writes into, with the fonts made so far.
struct Canvas {
    dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u8,
    w: i32,
    h: i32,
    fonts: HashMap<Font, HFONT>,
}

impl Canvas {
    fn new(w: u32, h: u32) -> Option<Canvas> {
        // SAFETY: a DC and a DIB section of our own, released in `drop`.
        unsafe {
            let mut info: BITMAPINFO = std::mem::zeroed();
            info.bmiHeader = BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w as i32,
                biHeight: -(h as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..std::mem::zeroed()
            };
            let dc = CreateCompatibleDC(std::ptr::null_mut());
            if dc.is_null() {
                return None;
            }
            let mut bits: *mut c_void = std::ptr::null_mut();
            let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
            if bitmap.is_null() || bits.is_null() {
                DeleteDC(dc);
                return None;
            }
            let old = SelectObject(dc, bitmap);
            SetBkMode(dc, TRANSPARENT as i32);
            Some(Canvas { dc, bitmap, old, bits: bits.cast(), w: w as i32, h: h as i32, fonts: HashMap::new() })
        }
    }

    fn px(&mut self) -> &mut [u8] {
        // SAFETY: the DIB section's pixels, 4 bytes each, ours while the canvas lives; GDI's
        // drawing so far is finished first.
        unsafe {
            GdiFlush();
            std::slice::from_raw_parts_mut(self.bits, (self.w * self.h * 4) as usize)
        }
    }

    fn font(&mut self, (face, px, weight): Font) -> HFONT {
        *self.fonts.entry((face, px, weight)).or_insert_with(|| {
            let name: Vec<u16> = face.encode_utf16().chain([0]).collect();
            // SAFETY: a font of our own, deleted in `drop`.
            unsafe { CreateFontW(-(px as i32), 0, 0, 0, weight, 0, 0, 0, u32::from(DEFAULT_CHARSET), 0, 0, u32::from(ANTIALIASED_QUALITY), 0, name.as_ptr()) }
        })
    }

    fn width(&mut self, text: &str, font: Font) -> f32 {
        let f = self.font(font);
        let wide: Vec<u16> = text.encode_utf16().collect();
        let mut size = SIZE { cx: 0, cy: 0 };
        // SAFETY: our DC and font; the text and size are ours.
        unsafe {
            SelectObject(self.dc, f);
            GetTextExtentPoint32W(self.dc, wide.as_ptr(), wide.len() as i32, &mut size);
        }
        size.cx as f32
    }

    /// Text at `x` with its middle at `mid`.
    fn text(&mut self, x: f32, mid: f32, text: &str, font: Font, (r, g, b): Rgb) {
        let f = self.font(font);
        let wide: Vec<u16> = text.encode_utf16().collect();
        let top = mid - font.1 as f32 * 0.62;
        // SAFETY: our DC and font; the text is ours.
        unsafe {
            SelectObject(self.dc, f);
            SetTextColor(self.dc, u32::from(r) | u32::from(g) << 8 | u32::from(b) << 16);
            TextOutW(self.dc, x.round() as i32, top.round() as i32, wide.as_ptr(), wide.len() as i32);
        }
    }

    fn text_right(&mut self, right: f32, mid: f32, text: &str, font: Font, rgb: Rgb) {
        let w = self.width(text, font);
        self.text(right - w, mid, text, font, rgb);
    }

    /// `text` cut with "…" to fit `room`.
    fn fitted(&mut self, text: &str, font: Font, room: f32) -> String {
        if self.width(text, font) <= room {
            return text.to_owned();
        }
        let chars: Vec<char> = text.chars().collect();
        for n in (0..chars.len()).rev() {
            let cut = chars[..n].iter().collect::<String>().trim_end().to_owned() + "…";
            if self.width(&cut, font) <= room {
                return cut;
            }
        }
        String::new()
    }

    /// `text` broken into lines no wider than `room`.
    fn wrap(&mut self, text: &str, font: Font, room: f32) -> Vec<String> {
        let mut lines = Vec::new();
        let mut line = String::new();
        let cjk = text.chars().any(|c| c as u32 >= 0x2e80);
        let pieces: Vec<String> =
            if cjk { text.chars().map(String::from).collect() } else { text.split_whitespace().map(|w| format!("{w} ")).collect() };
        for p in pieces {
            let next = format!("{line}{p}");
            if !line.is_empty() && self.width(next.trim_end(), font) > room {
                lines.push(line.trim_end().to_owned());
                line = p;
            } else {
                line = next;
            }
        }
        if !line.trim().is_empty() {
            lines.push(line.trim_end().to_owned());
        }
        lines
    }

    /// `rgb` over pixel `(x, y)` by `a`; `solid`: the pixel becomes as solid as that much of it.
    fn put(px: &mut [u8], w: i32, h: i32, x: i32, y: i32, (r, g, b): Rgb, a: f32, solid: bool) {
        if x < 0 || y < 0 || x >= w || y >= h || a <= 0.0 {
            return;
        }
        let a = a.min(1.0);
        let i = (y * w + x) as usize * 4;
        let p = &mut px[i..i + 4];
        p[0] = mix(p[0], b, a);
        p[1] = mix(p[1], g, a);
        p[2] = mix(p[2], r, a);
        if solid {
            let old = if p[3] == 0 { 255.0 } else { f32::from(p[3]) };
            p[3] = (old + (255.0 - old) * a).round().clamp(1.0, 255.0) as u8;
        }
    }

    fn rect(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, rgb: Rgb, a: f32, solid: bool) {
        let (w, h) = (self.w, self.h);
        let px = self.px();
        for y in (y0.floor() as i32).max(0)..(y1.ceil() as i32).min(h) {
            let cy = (y1.min(y as f32 + 1.0) - y0.max(y as f32)).clamp(0.0, 1.0);
            for x in (x0.floor() as i32).max(0)..(x1.ceil() as i32).min(w) {
                let cx = (x1.min(x as f32 + 1.0) - x0.max(x as f32)).clamp(0.0, 1.0);
                Self::put(px, w, h, x, y, rgb, a * cx * cy, solid);
            }
        }
    }

    /// The flag of Rio Grande do Sul, `height` high. (Drawn by Srfortes, public domain: Wikimedia Commons, `Bandeira do Rio Grande do Sul.svg`.)
    fn flag(&mut self, x: f32, y: f32, height: f32) {
        const SIZE: [usize; 2] = [200, 140];
        static FLAG: &[u8; SIZE[0] * SIZE[1] * 3] = include_bytes!("rs.rgb");
        let (w, h) = (self.w, self.h);
        let px = self.px();
        let [wide, high] = [height * SIZE[0] as f32 / SIZE[1] as f32, height].map(|v| (v.round() as usize).max(1));
        for (row, column) in (0..high).flat_map(|row| (0..wide).map(move |column| (row, column))) {
            // The mean of the texels under this one.
            let under = |at: usize, of: usize, texels: usize| (at * texels / of)..((at + 1) * texels / of).max(at * texels / of + 1);
            let (mut sum, mut n) = ([0u32; 3], 0);
            for (v, u) in under(row, high, SIZE[1]).flat_map(|v| under(column, wide, SIZE[0]).map(move |u| (v, u))) {
                let texel = 3 * (v * SIZE[0] + u);
                (0..3).for_each(|i| sum[i] += u32::from(FLAG[texel + i]));
                n += 1;
            }
            let [r, g, b] = sum.map(|s| (s / n) as u8);
            Self::put(px, w, h, x as i32 + column as i32, y as i32 + row as i32, (r, g, b), 1.0, true);
        }
    }

    fn outline(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, t: f32, rgb: Rgb, a: f32) {
        self.rect(x0, y0, x1, y0 + t, rgb, a, true);
        self.rect(x0, y1 - t, x1, y1, rgb, a, true);
        self.rect(x0, y0 + t, x0 + t, y1 - t, rgb, a, true);
        self.rect(x1 - t, y0 + t, x1, y1 - t, rgb, a, true);
    }

    /// The texels: Windows' letters (which leave how much they cover at 0) are solid.
    fn finish(mut self) -> Vec<u32> {
        let texel = |p: &[u8]| {
            let a = if p[3] == 0 { 255 } else { u32::from(p[3]) };
            let part = |c: u8| (u32::from(c) * a + 127) / 255;
            a << 24 | part(p[2]) << 16 | part(p[1]) << 8 | part(p[0])
        };
        self.px().chunks_exact(4).map(texel).collect()
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        // SAFETY: objects created by `new` and `font`, deselected before deletion.
        unsafe {
            SelectObject(self.dc, self.old);
            for &f in self.fonts.values() {
                DeleteObject(f);
            }
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
        }
    }
}

fn mix(a: u8, b: u8, t: f32) -> u8 {
    (f32::from(a) + (f32::from(b) - f32::from(a)) * t).round().clamp(0.0, 255.0) as u8
}

/// The reference's measures scaled into the picture: `k` reference pixels to one, and the
/// 16:9 area's corner.
#[derive(Clone, Copy)]
struct Geo {
    k: f32,
    ox: f32,
    oy: f32,
    /// The text's own scale ([`TEXTS`]).
    text: f32,
}

impl Geo {
    fn x(&self, v: f32) -> f32 {
        self.ox + v * self.k
    }
    fn y(&self, v: f32) -> f32 {
        self.oy + v * self.k
    }
    fn s(&self, v: f32) -> f32 {
        v * self.k
    }
    fn px(&self, v: f32) -> u32 {
        (v * self.k * self.text).round().max(8.0) as u32
    }
}

/// LarpSandwich look: the launcher's palette and type, square and editorial.
/// As cores da bandeira do Rio Grande do Sul sobre preto.
const L_PANEL: Rgb = (10, 11, 10);
const L_SIDE: Rgb = (5, 5, 5);
const L_GREEN: Rgb = (0, 220, 76);
const L_YELLOW: Rgb = (252, 196, 35);
const L_RED: Rgb = (255, 53, 36);
const L_WHITE: Rgb = (250, 248, 252);
const L_INK: Rgb = (3, 19, 10);
const L_DIM: Rgb = (163, 161, 153);
const L_FAINT: Rgb = (128, 127, 120);
const L_BODY: &str = "Bahnschrift";
const L_HEAD: &str = "Bahnschrift SemiBold";

/// Text drawn letter by letter with `track` extra (reference) pixels between letters; its width.
fn tracked(c: &mut Canvas, x: f32, mid: f32, text: &str, font: Font, rgb: Rgb, track: f32) -> f32 {
    let mut at = x;
    for ch in text.chars() {
        let s = ch.to_string();
        c.text(at, mid, &s, font, rgb);
        at += c.width(&s, font) + track;
    }
    (at - x - track).max(0.0)
}

fn tracked_width(c: &mut Canvas, text: &str, font: Font, track: f32) -> f32 {
    let n = text.chars().count();
    text.chars().map(|ch| c.width(&ch.to_string(), font)).sum::<f32>() + track * n.saturating_sub(1) as f32
}

/// A key in a box, its middle at `mid`, starting at `x`. Its width.
fn key_box(c: &mut Canvas, geo: Geo, x: f32, mid: f32, key: &str) -> f32 {
    let font = (L_HEAD, geo.px(17.0), 400);
    let kw = c.width(key, font);
    let (bw, bh) = ((kw + geo.s(16.0)).max(geo.s(30.0)), geo.s(26.0));
    let line = geo.s(1.5).max(1.0);
    c.outline(x, mid - bh / 2.0, x + bw, mid + bh / 2.0, line, L_WHITE, 0.55);
    c.text(x + (bw - kw) / 2.0, mid, key, font, L_WHITE);
    bw
}

/// The panel's corners in a picture of 1920 x 1080, and which part of it is seen through.
const PANEL: (f32, f32, f32, f32) = (230.0, 1690.0, 100.0, 980.0);
const SEE: f32 = 0.20;

/// The panel for `v` over a picture of this size, where it lies in that, and its texels (blue lowest, multiplied by how much they cover): tabs on one
/// line, the list on the left and the help on the right.
pub(super) fn paint(v: &View, picture: [u32; 2]) -> Option<([u32; 2], [u32; 2], Vec<u32>)> {
    let [w, h] = picture.map(|n| n as f32);
    if w < 64.0 || h < 36.0 {
        return None;
    }
    let k = (w / 1920.0).min(h / 1080.0);
    let (px0, px1, py0, py1) = PANEL;
    let at = [((w - 1920.0 * k) / 2.0 + px0 * k).round() as u32, ((h - 1080.0 * k) / 2.0 + py0 * k).round() as u32];
    let size = [((px1 - px0) * k).ceil() as u32, ((py1 - py0) * k).ceil() as u32];
    let size = [size[0].min(picture[0] - at[0]), size[1].min(picture[1] - at[1])];
    let whole = size;
    let mut c = Canvas::new(size[0], size[1])?;
    let geo = Geo { k, ox: -px0 * k, oy: -py0 * k, text: 1.0 };
    let alpha = (255.0 * (1.0 - SEE)).round() as u8;
    {
        let (side, tb1, foot0) = (geo.x(px0 + 1000.0) as usize, geo.y(py0 + 194.0) as usize, geo.y(py1 - 62.0) as usize);
        for (i, p) in c.px().chunks_exact_mut(4).enumerate() {
            let (x, y) = (i % size[0] as usize, i / size[0] as usize);
            let col = if x >= side && y > tb1 && y < foot0 { L_SIDE } else { L_PANEL };
            p.copy_from_slice(&[col.2, col.1, col.0, alpha]);
        }
    }
    let line = geo.s(1.0).max(1.0);
    // The flag's three colours down the left edge.
    for (i, colour) in [L_GREEN, L_RED, L_YELLOW].into_iter().enumerate() {
        let at = |n: usize| geo.y(py0 + (py1 - py0) * n as f32 / 3.0);
        c.rect(geo.x(px0), at(i), geo.x(px0 + 4.0), at(i + 1), colour, 1.0, true);
    }

    // Header: the brand, the tab's name large, the search field at the right.
    let (cx0, cx1) = (px0 + 46.0, px1 - 46.0);
    let brand = (L_HEAD, geo.px(17.0), 400);
    c.flag(geo.x(cx0), geo.y(py0 + 29.0), geo.s(26.0));
    tracked(&mut c, geo.x(cx0 + 48.0), geo.y(py0 + 42.0), concat!("POLAR ", env!("CARGO_PKG_VERSION"), " FOR PADRE QUEVEDO"), brand, L_GREEN, geo.s(3.0));
    let title = if v.search.is_some() { "BUSCA".to_owned() } else { v.tabs.get(v.tab).map(|t| t.to_uppercase()).unwrap_or_default() };
    let title_font = (L_HEAD, geo.px(50.0), 400);
    tracked(&mut c, geo.x(cx0), geo.y(py0 + 86.0), &title, title_font, L_WHITE, geo.s(1.5));
    {
        let sf = (L_BODY, geo.px(19.0), 400);
        let sx0 = geo.x(cx1 - 330.0);
        match &v.search {
            Some(q) => {
                let shown = if q.is_empty() { "Digite para buscar".to_uppercase() } else { q.to_uppercase() };
                let ink = if q.is_empty() { L_FAINT } else { L_WHITE };
                let fit = c.fitted(&shown, sf, geo.s(310.0));
                let wd = tracked(&mut c, sx0, geo.y(py0 + 92.0), &fit, sf, ink, geo.s(2.0));
                // The caret after what was typed.
                let caret_x = if q.is_empty() { sx0 } else { sx0 + wd + geo.s(4.0) };
                c.rect(caret_x, geo.y(py0 + 80.0), caret_x + geo.s(2.0).max(1.0), geo.y(py0 + 104.0), L_GREEN, 1.0, true);
                c.rect(sx0, geo.y(py0 + 108.0), geo.x(cx1), geo.y(py0 + 108.0) + geo.s(2.0).max(1.0), L_GREEN, 1.0, true);
            }
            None => {
                tracked(&mut c, sx0, geo.y(py0 + 92.0), &"Buscar opção".to_uppercase(), sf, L_FAINT, geo.s(2.0));
                c.rect(sx0, geo.y(py0 + 108.0), geo.x(cx1), geo.y(py0 + 108.0) + line, L_WHITE, 0.32, true);
            }
        }
    }

    // The tab bar: Q and E boxes at the ends, every tab on one line, spread evenly between them.
    let (tb0, tb1) = (py0 + 140.0, py0 + 194.0);
    let tmid = geo.y((tb0 + tb1) / 2.0);
    c.rect(geo.x(px0 + 4.0), geo.y(tb0), geo.x(px1), geo.y(tb0) + line, L_WHITE, 0.14, true);
    c.rect(geo.x(px0 + 4.0), geo.y(tb1) - line, geo.x(px1), geo.y(tb1), L_WHITE, 0.14, true);
    let (key_l, key_r) = if v.pad { ("LB", "RB") } else { ("Q", "E") };
    let lw = key_box(&mut c, geo, geo.x(cx0), tmid, key_l);
    let rw = {
        let font = (L_HEAD, geo.px(17.0), 400);
        (c.width(key_r, font) + geo.s(16.0)).max(geo.s(30.0))
    };
    key_box(&mut c, geo, geo.x(cx1) - rw, tmid, key_r);
    let (room0, room1) = (geo.x(cx0) + lw + geo.s(18.0), geo.x(cx1) - rw - geo.s(18.0));
    let room = room1 - room0;
    let tabs: Vec<String> = v.tabs.iter().map(|t| t.to_uppercase()).collect();
    // Fit: shrink the padding, then the letters, until the names fit with some space between.
    let mut size = 19.0;
    let mut pad = 16.0;
    let mut widths: Vec<f32>;
    loop {
        let f = (L_HEAD, geo.px(size), 400);
        widths = tabs.iter().map(|n| tracked_width(&mut c, n, f, geo.s(1.5)) + geo.s(2.0 * pad)).collect();
        let total: f32 = widths.iter().sum();
        if total <= room || size <= 12.0 {
            break;
        }
        if pad > 8.0 {
            pad -= 2.0;
        } else {
            size -= 1.0;
        }
    }
    let tab_font = (L_HEAD, geo.px(size), 400);
    let total: f32 = widths.iter().sum();
    let gap = if v.tabs.len() > 1 { ((room - total) / (v.tabs.len() - 1) as f32).max(0.0) } else { 0.0 };
    let mut x = room0;
    for (i, name) in tabs.iter().enumerate() {
        let active = i == v.tab && v.search.is_none();
        if active {
            c.rect(x, geo.y(tb0) + line, x + widths[i], geo.y(tb1) - line, L_WHITE, 1.0, true);
        }
        let tw = tracked_width(&mut c, name, tab_font, geo.s(1.5));
        tracked(&mut c, x + (widths[i] - tw) / 2.0, tmid, name, tab_font, if active { L_INK } else { L_DIM }, geo.s(1.5));
        x += widths[i] + gap;
    }

    // The list: numbered section headings and rows; it scrolls to keep the row picked in sight.
    let (lx0, lx1) = (cx0, px0 + 978.0);
    let (top, bottom) = (tb1 + 22.0, py1 - 84.0);
    let (row_h, head_h, head_gap) = (52.0, 44.0, 16.0);
    let mut ys: Vec<(f32, f32)> = Vec::with_capacity(v.lines.len());
    let mut y = top;
    for (i, l) in v.lines.iter().enumerate() {
        let hgt = if matches!(l, Line::Heading(_)) {
            if i > 0 {
                y += head_gap;
            }
            head_h
        } else {
            row_h
        };
        ys.push((y, y + hgt));
        y += hgt;
    }
    let content_end = y;
    let mut scroll: f32 = 0.0;
    if let Some(&(_, end)) = ys.get(v.picked) {
        let at = v.picked;
        let first = if at > 0 && matches!(v.lines[at - 1], Line::Heading(_)) { at - 1 } else { at };
        if end > bottom {
            scroll = end - bottom;
        }
        if ys[first].0 - scroll < top {
            scroll = ys[first].0 - top;
        }
    }
    scroll = scroll.clamp(0.0, (content_end - bottom).max(0.0));
    let label_font = (L_BODY, geo.px(23.0), 400);
    let value_font = (L_HEAD, geo.px(21.0), 400);
    let count_font = (L_BODY, geo.px(19.0), 400);
    let head_font = (L_HEAD, geo.px(16.0), 400);
    let mut counter = (0, 0);
    let mut section = 0;
    for (i, (l, &(y0, y1))) in v.lines.iter().zip(&ys).enumerate() {
        if matches!(l, Line::Heading(_)) {
            section += 1;
        } else {
            counter.1 += 1;
            if i == v.picked {
                counter.0 = counter.1;
            }
        }
        let (y0, y1) = (y0 - scroll, y1 - scroll);
        if y0 < top - 0.5 || y1 > bottom + 0.5 {
            continue;
        }
        if matches!(l, Line::Heading(_)) && ys.get(i + 1).is_some_and(|&(_, next)| next - scroll > bottom + 0.5) {
            continue;
        }
        let mid = geo.y((y0 + y1) / 2.0);
        match l {
            Line::Heading(title) => {
                let text = format!("{section:02}  {title}");
                tracked(&mut c, geo.x(lx0 + 14.0), geo.y(y1 - 14.0), &text, head_font, L_FAINT, geo.s(2.5));
            }
            Line::Row { label, value, count, dim, pending } => {
                let picked = i == v.picked;
                let ink = if picked { L_INK } else if *dim { L_DIM } else { L_WHITE };
                if picked {
                    c.rect(geo.x(lx0), geo.y(y0 + 1.0), geo.x(lx1), geo.y(y1 - 1.0), L_WHITE, 1.0, true);
                } else {
                    c.rect(geo.x(lx0), geo.y(y1) - line, geo.x(lx1), geo.y(y1), L_WHITE, 0.07, true);
                }
                if *pending {
                    c.rect(geo.x(lx0 + 3.0), mid - geo.s(3.0), geo.x(lx0 + 9.0), mid + geo.s(3.0), L_GREEN, 1.0, true);
                }
                // The place in the list at the far right, the value before it, the label at the left.
                let count_end = geo.x(lx1 - 14.0);
                let up = value.to_uppercase();
                // A default with a long explanation in brackets reads just "PADRÃO".
                let shown = if up.starts_with("PADRÃO (") && up.chars().count() > 24 { "PADRÃO".to_owned() } else { up };
                let count = count.map(|(at, n)| format!("{}/{n}", at + 1));
                if let Some(cnt) = &count {
                    c.text_right(count_end, mid, cnt, count_font, if picked { L_INK } else { L_FAINT });
                }
                let value_end = count_end - geo.s(74.0);
                let label = c.fitted(label, label_font, geo.s(470.0));
                c.text(geo.x(lx0 + 16.0), mid, &label, label_font, ink);
                let label_end = geo.x(lx0 + 16.0) + c.width(&label, label_font);
                let shown = c.fitted(&shown, value_font, (value_end - label_end - geo.s(30.0)).clamp(geo.s(120.0), geo.s(380.0)));
                c.text_right(value_end, mid, &shown, value_font, ink);
            }
        }
    }
    if v.lines.is_empty() {
        let msg = if v.search.as_deref().is_some_and(|q| !q.trim().is_empty()) { "Nenhuma opção encontrada" } else { "Digite para buscar" };
        c.text(geo.x(lx0 + 16.0), geo.y(top + 30.0), msg, label_font, L_DIM);
    }
    // More above or below: a thin bar beside the list, as long as the part shown.
    let total_h = content_end - top;
    if total_h > bottom - top + 0.5 {
        let shown = (bottom - top) / total_h;
        let t0 = top + (bottom - top) * (scroll / total_h);
        let t1 = (t0 + (bottom - top) * shown).min(bottom);
        c.rect(geo.x(lx1 + 8.0), geo.y(t0), geo.x(lx1 + 11.0), geo.y(t1), L_WHITE, 0.3, true);
    }

    // The help on the right: title, a pink rule, the text, the values to choose from, notes.
    let (hx0, hx1) = (px0 + 1028.0, cx1);
    let side_line = geo.x(px0 + 1000.0);
    c.rect(side_line, geo.y(tb1), side_line + line, geo.y(py1 - 62.0), L_WHITE, 0.12, true);
    let help_title_font = (L_HEAD, geo.px(26.0), 400);
    let help_font = (L_BODY, geo.px(20.0), 400);
    let help_strong = (L_HEAD, geo.px(20.0), 400);
    let mut hy = top + 22.0;
    for l in c.wrap(&v.help_title, help_title_font, geo.s(hx1 - hx0)) {
        tracked(&mut c, geo.x(hx0), geo.y(hy), &l, help_title_font, L_WHITE, geo.s(1.0));
        hy += 34.0;
    }
    c.rect(geo.x(hx0), geo.y(hy - 8.0), geo.x(hx1), geo.y(hy - 8.0) + geo.s(2.5).max(1.0), L_GREEN, 1.0, true);
    hy += 28.0;
    let step = 31.0;
    for l in c.wrap(&v.help_text, help_font, geo.s(hx1 - hx0)) {
        if hy > bottom - 10.0 {
            break;
        }
        c.text(geo.x(hx0), geo.y(hy), &l, help_font, (230, 227, 217));
        hy += step;
    }
    if v.options.len() > 1 {
        hy += 14.0;
        tracked(&mut c, geo.x(hx0), geo.y(hy), "OPÇÕES", head_font, L_FAINT, geo.s(2.5));
        hy += 34.0;
        // A long list (DLSS 5's 0 - 100 %) shows a window around the choice in focus (the cursor's
        // while choosing, else the current one), with "..." where it is cut, so it never runs off.
        let room = (((bottom - 10.0 - hy) / 34.0).floor().max(3.0) as usize).min(11);
        let (first, last) = list_window(v.options.len(), room, v.choosing.or_else(|| v.options.iter().position(|o| o.1)).unwrap_or(0));
        for (n, (o, current)) in v.options.iter().enumerate() {
            if n < first || n > last {
                continue;
            }
            if (n == first && first > 0) || (n == last && last + 1 < v.options.len()) {
                c.text(geo.x(hx0 + 12.0), geo.y(hy), "...", help_font, L_FAINT);
                hy += 34.0;
                continue;
            }
            if v.choosing == Some(n) {
                c.rect(geo.x(hx0), geo.y(hy - 16.0), geo.x(hx1), geo.y(hy + 16.0), L_WHITE, 1.0, true);
            }
            let ink = if v.choosing == Some(n) { L_INK } else if *current { L_GREEN } else { L_WHITE };
            let mut shown = o.clone();
            if let Some(first) = shown.chars().next().filter(char::is_ascii_lowercase) {
                shown.replace_range(..first.len_utf8(), &first.to_ascii_uppercase().to_string());
            }
            let f = if *current { help_strong } else { help_font };
            let shown = c.fitted(&shown, f, geo.s(hx1 - hx0 - 24.0));
            c.text(geo.x(hx0 + 12.0), geo.y(hy), &shown, f, ink);
            hy += 34.0;
        }
    }
    if !v.notes.is_empty() {
        hy += 14.0;
        for note in &v.notes {
            let (warn, plain) = note.split_once('\t').unwrap_or((note.as_str(), ""));
            for (part, ink) in [(warn, L_GREEN), (plain, L_WHITE)] {
                for l in c.wrap(part, help_font, geo.s(hx1 - hx0)) {
                    if hy > bottom - 10.0 {
                        break;
                    }
                    c.text(geo.x(hx0), geo.y(hy), &l, help_font, ink);
                    hy += step;
                }
            }
        }
    }

    // The foot: a rule, the keys at the left with their words, the place in the list at the right.
    let foot_rule = py1 - 62.0;
    c.rect(geo.x(px0 + 4.0), geo.y(foot_rule), geo.x(px1), geo.y(foot_rule) + line, L_WHITE, 0.14, true);
    let foot_mid = geo.y(py1 - 31.0);
    let foot_font = (L_HEAD, geo.px(16.0), 400);
    let key_name = |key: char, pad: bool| -> String {
        if pad {
            match key {
                'T' => "LB / RB".into(),
                k => k.to_string(),
            }
        } else {
            match key {
                'T' => "Q / E".into(),
                'A' => "ENTER".into(),
                'X' => "ESPAÇO".into(),
                'Y' => "F".into(),
                _ => "ESC".into(),
            }
        }
    };
    let mut fx = geo.x(cx0);
    let order = [('T', 2usize), ('A', 3), ('X', 1), ('Y', 0), ('B', 4)];
    for (_, idx) in order {
        let (word, key) = &BUTTONS[idx];
        fx += key_box(&mut c, geo, fx, foot_mid, &key_name(*key, v.pad)) + geo.s(9.0);
        fx += tracked(&mut c, fx, foot_mid, &word.to_uppercase(), foot_font, (230, 227, 217), geo.s(1.5)) + geo.s(26.0);
    }
    if !v.pad {
        fx += key_box(&mut c, geo, fx, foot_mid, "/") + geo.s(9.0);
        tracked(&mut c, fx, foot_mid, &"Buscar".to_uppercase(), foot_font, (230, 227, 217), geo.s(1.5));
    }
    if counter.0 > 0 {
        let txt = format!("{} / {}", counter.0, counter.1);
        c.text_right(geo.x(cx1), foot_mid, &txt, count_font, L_FAINT);
    }
    if let Some((note, wrong)) = &v.said {
        let f = (L_BODY, geo.px(19.0), 400);
        let note = c.fitted(note, f, geo.s(lx1 - lx0));
        c.text(geo.x(lx0), geo.y(foot_rule - 14.0), &note, f, if *wrong { (255, 128, 120) } else { L_GREEN });
    }

    // Reset the tab? Over the whole panel.
    if v.ask_reset {
        c.rect(geo.x(px0 + 4.0), geo.y(py0), geo.x(px1), geo.y(py1), L_SIDE, 1.0, true);
        let big = (L_HEAD, geo.px(54.0), 400);
        let mut yy = 400.0;
        for l in c.wrap(&"VOLTAR AO PADRÃO?", big, geo.s(900.0)) {
            c.text(geo.x(cx0 + 60.0), geo.y(yy), &l, big, L_WHITE);
            yy += 62.0;
        }
        c.rect(geo.x(cx0 + 60.0), geo.y(yy - 20.0), geo.x(cx0 + 520.0), geo.y(yy - 20.0) + geo.s(2.5).max(1.0), L_GREEN, 1.0, true);
        let mut ty = yy + 20.0;
        for l in c.wrap("As opções desta aba voltam aos valores padrão.", help_font, geo.s(720.0)) {
            c.text(geo.x(cx0 + 60.0), geo.y(ty), &l, help_font, L_WHITE);
            ty += step;
        }
        let mut fx = geo.x(cx0);
        for (word, key) in [("Sim", 'A'), ("Não", 'B')] {
            fx += key_box(&mut c, geo, fx, foot_mid, &key_name(key, v.pad)) + geo.s(9.0);
            fx += tracked(&mut c, fx, foot_mid, &word.to_uppercase(), foot_font, L_WHITE, geo.s(1.5)) + geo.s(26.0);
        }
    }
    Some((at, whole, c.finish()))
}
