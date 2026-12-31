//! What the base's stats panel (F3, `dstats.rs`) is drawn with, as in the base (its
//! `host/font.rs`): a canvas of Windows' own text drawing (GDI, anti-aliased:
//! Inter, which comes with the program, Consolas where columns must line up), each text with a drop shadow,
//! its pixels given to the overlay as RGBA (`super::Painter`), which blends them over the
//! picture in the swap chain's format. Also the measures every box is
//! scaled by, the colours they share, and the old 5x7 dot letters ([`glyph`]), which still
//! say which characters a save's name is shown with.
//!
//! And the shapes of the one look (`panels/theme.rs`): glass with round corners and its border, pills, switches, sliders and the mark
//! ([`Shapes`]), for this canvas and for the texels of the pages' and the figures' ([`Texels`]). All of it is worked out here, on the
//! panels' thread, when a panel is painted anew: nothing of it is done for a frame.

// the base's settings menu (F1) draws with the rest of these (its port is the next milestone).
#![allow(dead_code)]

use crate::marca;
use std::ffi::c_void;
use std::sync::OnceLock;

use crate::panels::theme as look;

/// A colour (sRGB, 0 to 255 each).
pub(in crate::panels) use crate::panels::theme::Rgb;

/// The faces: the rows and numbers that line up.
pub(in crate::panels) const MONO: &str = "Consolas";
const CJK: &str = "Microsoft YaHei UI";
/// The panels' face: Inter, as it comes with the program ([`inter`]). Where Windows does not take it, the faces after it in
/// [`host_face`]'s list are drawn, as before there was one.
pub(in crate::panels) const UI: &str = "Inter";
/// Its heavier cut, which is a family of its own to GDI: asked for by this name it is the cut itself, not Regular made thicker.
const UI_STRONG: &str = "Inter SemiBold";
/// What the menu was drawn in before, and is where there is no Inter.
const UI_BEFORE: [&str; 2] = ["Bahnschrift", "Tahoma"];

/// Inter's static cuts, Regular and SemiBold (The Inter Project Authors, SIL Open Font License 1.1: `assets/fonts/Inter-LICENSE.txt`).
static INTER: [&[u8]; 2] = [
    include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../assets/fonts/Inter-Regular.ttf")),
    include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../assets/fonts/Inter-SemiBold.ttf")),
];

/// The scale of every box in percent for a picture `height` lines high: 100 at about 920
/// lines, never under 95 nor over 275. `over` (`FRUKI_MOTOR_UI_PCT`, 50 or more) replaces it.
pub(in crate::panels) fn scale_for(height: u32, over: Option<u32>) -> u32 {
    over.filter(|&pct| pct >= 50).map_or_else(|| (height * 117 / 1080).clamp(95, 275), |pct| pct.min(400))
}

/// [`scale_for`] with `FRUKI_MOTOR_UI_PCT` as it was at the start.
pub(in crate::panels) fn ui_scale(height: u32) -> u32 {
    static OVER: OnceLock<Option<u32>> = OnceLock::new();
    scale_for(height, *OVER.get_or_init(|| std::env::var("FRUKI_MOTOR_UI_PCT").ok().and_then(|v| v.trim().parse().ok())))
}

/// `base` pixels (at 100%) at `pct` percent.
pub(in crate::panels) const fn s(base: u32, pct: u32) -> u32 {
    (base * pct + 50) / 100
}

/// The height of a text of `base` pixels (at 100%) at `pct` percent: never under the
/// smallest that still reads.
pub(in crate::panels) const fn text_px(base: u32, pct: u32) -> u32 {
    let px = s(base, pct);
    if px < SMALLEST { SMALLEST } else { px }
}

/// The scale a box's measures are taken at for `pct` percent. Under [`LEAST_LAYOUT`] the
/// text is not made smaller with the scale (it would not read), so its room is not either.
pub(in crate::panels) const fn layout_scale(pct: u32) -> u32 {
    if pct < LEAST_LAYOUT { LEAST_LAYOUT } else { pct }
}

const LEAST_LAYOUT: u32 = 73;

/// How thick a border or a dividing line is at `pct` percent.
pub(in crate::panels) const fn border(pct: u32) -> u32 {
    if pct < 200 { 1 } else { pct / 100 }
}

/// How far a text's shadow lies from it at `pct` percent.
pub(in crate::panels) const fn shadow(pct: u32) -> i32 {
    if pct < 220 { 1 } else { (pct / 110) as i32 }
}

#[repr(C)]
struct BitmapInfoHeader {
    size: u32,
    width: i32,
    height: i32,
    planes: u16,
    bit_count: u16,
    compression: u32,
    size_image: u32,
    x_pels_per_meter: i32,
    y_pels_per_meter: i32,
    clr_used: u32,
    clr_important: u32,
}

#[repr(C)]
struct BitmapInfo {
    header: BitmapInfoHeader,
    colors: [u32; 1],
}

#[repr(C)]
struct GdiSize {
    cx: i32,
    cy: i32,
}

#[link(name = "gdi32")]
unsafe extern "system" {
    fn CreateCompatibleDC(hdc: *mut c_void) -> *mut c_void;
    fn DeleteDC(hdc: *mut c_void) -> i32;
    fn CreateDIBSection(hdc: *mut c_void, info: *const BitmapInfo, usage: u32, bits: *mut *mut c_void, section: *mut c_void, offset: u32) -> *mut c_void;
    fn SelectObject(hdc: *mut c_void, object: *mut c_void) -> *mut c_void;
    fn DeleteObject(object: *mut c_void) -> i32;
    fn CreateFontW(
        height: i32,
        width: i32,
        escapement: i32,
        orientation: i32,
        weight: i32,
        italic: u32,
        underline: u32,
        strikeout: u32,
        charset: u32,
        out_precision: u32,
        clip_precision: u32,
        quality: u32,
        pitch_and_family: u32,
        face: *const u16,
    ) -> *mut c_void;
    fn SetBkMode(hdc: *mut c_void, mode: i32) -> i32;
    fn SetTextColor(hdc: *mut c_void, color: u32) -> u32;
    fn TextOutW(hdc: *mut c_void, x: i32, y: i32, text: *const u16, count: i32) -> i32;
    fn GetTextExtentPoint32W(hdc: *mut c_void, text: *const u16, count: i32, size: *mut GdiSize) -> i32;
    fn GetTextExtentExPointW(hdc: *mut c_void, text: *const u16, count: i32, room: i32, fit: *mut i32, widths: *mut i32, size: *mut GdiSize) -> i32;
    fn GetTextFaceW(hdc: *mut c_void, count: i32, face: *mut u16) -> i32;
    fn GetCharWidth32W(hdc: *mut c_void, first: u32, last: u32, widths: *mut i32) -> i32;
    fn AddFontMemResourceEx(file: *const c_void, size: u32, reserved: *mut c_void, fonts: *mut u32) -> *mut c_void;
    fn GdiFlush() -> i32;
}

const TRANSPARENT: i32 = 1;
const ANTIALIASED_QUALITY: u32 = 4;
const FW_NORMAL: i32 = 400;
const FW_SEMIBOLD: i32 = 600;
const FW_BOLD: i32 = 700;
/// The smallest text drawn, in pixels.
const SMALLEST: u32 = 8;

/// Gives Inter to this process, once, for as long as it runs: nothing is installed, and no other program sees it. Whether Windows took
/// both cuts. (It is asked before the first face is looked up, by [`host_face`].)
fn inter() -> bool {
    static TAKEN: OnceLock<bool> = OnceLock::new();
    *TAKEN.get_or_init(|| {
        INTER.iter().all(|cut| {
            let mut fonts = 0u32;
            // SAFETY: the bytes are the program's own and as many as is said; Windows keeps what it needs of them.
            let taken = unsafe { AddFontMemResourceEx(cut.as_ptr().cast(), cut.len() as u32, std::ptr::null_mut(), &mut fonts) };
            !taken.is_null() && fonts > 0
        })
    })
}

/// The host's name for the first of `families` it has, and whether that is not the first of them. Wine has no Consolas,
/// Bahnschrift or Microsoft YaHei UI and draws another face in their place,
/// a proportional one for Consolas, so a face Wine has comes next in the list.
/// With none of them the first is asked for all the same, and Windows draws what it likes.
fn installed(families: &[&str]) -> (Vec<u16>, bool) {
    let wide = |name: &str| name.encode_utf16().chain([0]).collect::<Vec<u16>>();
    // SAFETY: a device context and fonts of our own, each deleted after its
    // test; every name is a terminated string that outlives its call.
    let found = unsafe {
        let dc = CreateCompatibleDC(std::ptr::null_mut());
        if dc.is_null() {
            return (wide(families[0]), false);
        }
        let found = families.iter().copied().find(|family| {
            let asked = wide(family);
            let font = CreateFontW(-16, 0, 0, 0, FW_NORMAL, 0, 0, 0, 1, 0, 0, 0, 0, asked.as_ptr());
            if font.is_null() {
                return false;
            }
            let old = SelectObject(dc, font);
            if old.is_null() {
                DeleteObject(font);
                return false;
            }
            let mut got = [0u16; 64];
            let len = GetTextFaceW(dc, got.len() as i32, got.as_mut_ptr());
            SelectObject(dc, old);
            DeleteObject(font);
            let len = usize::try_from(len).unwrap_or(0).min(got.len());
            let got = String::from_utf16_lossy(&got[..len]);
            got.trim_end_matches('\0').eq_ignore_ascii_case(family)
        });
        DeleteDC(dc);
        found
    };
    let stand_in = found.is_some_and(|family| family != families[0]);
    (wide(found.unwrap_or(families[0])), stand_in)
}

/// The face drawn for `name` on this host ([`installed`]), looked up once,
/// and whether it stands in for the one asked for. `strong`: the panels' face in its heavier cut.
fn host_face(name: &'static str, strong: bool) -> &'static (Vec<u16>, bool) {
    static MONO_FACE: OnceLock<(Vec<u16>, bool)> = OnceLock::new();
    static UI_FACE: OnceLock<(Vec<u16>, bool)> = OnceLock::new();
    static UI_STRONG_FACE: OnceLock<(Vec<u16>, bool)> = OnceLock::new();
    static CJK_FACE: OnceLock<(Vec<u16>, bool)> = OnceLock::new();
    // (Without Inter its names are not asked for at all: one of that name installed on the PC is another's, in cuts nobody looked at.)
    let ours = |first: &'static str| if inter() { installed(&[first, UI_BEFORE[0], UI_BEFORE[1]]) } else { (installed(&UI_BEFORE).0, true) };
    match name {
        CJK => CJK_FACE.get_or_init(|| installed(&[CJK, "Microsoft YaHei"])),
        UI if strong => UI_STRONG_FACE.get_or_init(|| ours(UI_STRONG)),
        UI => UI_FACE.get_or_init(|| ours(UI)),
        _ => MONO_FACE.get_or_init(|| installed(&[MONO, "Courier New", "Lucida Console"])),
    }
}

/// How heavy a face is asked for. Inter's heavier cut is SemiBold (the look has nothing heavier); what stands in for it is bold, as before.
fn weight_of(name: &str, bold: bool, stand_in: bool) -> i32 {
    match (bold, name == UI && !stand_in) {
        (false, _) => FW_NORMAL,
        (true, true) => FW_SEMIBOLD,
        (true, false) => FW_BOLD,
    }
}

/// The panels' face for a canvas that is not this file's (`panels/paint.rs`, `panels/overlay/draw.rs`): the family as `CreateFontW` takes
/// it (it ends with a nought) and the weight to ask for. None where Inter is not drawn (Wine without it): the canvas's own face stays.
pub(in crate::panels) fn ui_family(bold: bool) -> Option<(&'static [u16], i32)> {
    let (name, stand_in) = host_face(UI, bold);
    (!stand_in && inter()).then(|| (name.as_slice(), weight_of(UI, bold, false)))
}

/// How wide the cell of a figure is in the face chosen in `hdc`, and how wide each of the ten is by itself. Inter's figures are not all as
/// wide as each other (its 1 is two thirds of its 4) and GDI cannot ask it for those that are, so a number that changes would move its
/// neighbours: each figure is drawn in the middle of a cell as wide as the widest.
fn figure_cells(hdc: *mut c_void) -> (i32, [i32; 10]) {
    let mut widths = [0i32; 10];
    // SAFETY: room for the ten widths asked for.
    if unsafe { GetCharWidth32W(hdc, u32::from(b'0'), u32::from(b'9'), widths.as_mut_ptr()) } == 0 {
        for (digit, width) in widths.iter_mut().enumerate() {
            let one = [u16::from(b'0') + digit as u16];
            let mut size = GdiSize { cx: 0, cy: 0 };
            // SAFETY: one character; room for the answer.
            unsafe { GetTextExtentPoint32W(hdc, one.as_ptr(), 1, &mut size) };
            *width = size.cx;
        }
    }
    (widths.iter().copied().max().unwrap_or(0), widths)
}

/// `text` cut where figures begin and end: each stretch, and whether it is of figures.
fn figure_runs(text: &[u16]) -> impl Iterator<Item = (&[u16], bool)> {
    let figure = |unit: &u16| (u16::from(b'0')..=u16::from(b'9')).contains(unit);
    text.chunk_by(move |a, b| figure(a) == figure(b)).map(move |run| (run, figure(&run[0])))
}

/// How wide `text` is in the face chosen in `hdc` with every figure in its cell ([`figure_cells`]): the same for 111 as for 888.
pub(in crate::panels) fn figures_width(hdc: *mut c_void, text: &[u16]) -> i32 {
    let (cell, _) = figure_cells(hdc);
    figure_runs(text)
        .map(|(run, figures)| {
            if figures {
                return cell * run.len() as i32;
            }
            let mut size = GdiSize { cx: 0, cy: 0 };
            // SAFETY: the run is as long as is said; room for the answer.
            unsafe { GetTextExtentPoint32W(hdc, run.as_ptr(), run.len() as i32, &mut size) };
            size.cx
        })
        .sum()
}

/// Draws `text` from `(x, y)` in the face and colour chosen in `hdc`, every figure in the middle of its cell. How wide it was. For any canvas
/// of GDI's: the figures of the monitor are drawn with this (or in a face whose letters are all as wide as each other).
pub(in crate::panels) fn figures_out(hdc: *mut c_void, x: i32, y: i32, text: &[u16]) -> i32 {
    let (cell, widths) = figure_cells(hdc);
    let mut at = x;
    for (run, figures) in figure_runs(text) {
        if figures {
            for unit in run {
                let own = widths[usize::from(unit - u16::from(b'0'))];
                // SAFETY: one character of the run; GDI clips to what it draws on.
                unsafe { TextOutW(hdc, at + (cell - own) / 2, y, unit, 1) };
                at += cell;
            }
        } else {
            let mut size = GdiSize { cx: 0, cy: 0 };
            // SAFETY: the run is as long as is said; room for the answer; GDI clips to what it draws on.
            unsafe {
                TextOutW(hdc, at, y, run.as_ptr(), run.len() as i32);
                GetTextExtentPoint32W(hdc, run.as_ptr(), run.len() as i32, &mut size);
            }
            at += size.cx;
        }
    }
    at - x
}

/// Consolas' advance, 1126 of its 2048 units an em: a monospaced face standing
/// in for it is drawn this wide, so the columns the boxes were sized for stay.
fn consolas_advance(px: u32) -> i32 {
    ((px * 1126 + 1024) / 2048) as i32
}

/// The width to ask GDI for so that the stand-in for Consolas advances as far
/// as Consolas does. GDI takes the asked width as an average and Wine makes
/// bold one pixel wider, so the width is measured once and corrected.
fn stand_in_width(name: &[u16], px: u32, bold: bool) -> i32 {
    static WIDTHS: std::sync::Mutex<Vec<(u32, bool, i32)>> = std::sync::Mutex::new(Vec::new());
    let mut widths = WIDTHS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(&(_, _, width)) = widths.iter().find(|w| (w.0, w.1) == (px, bold)) {
        return width;
    }
    let want = consolas_advance(px);
    let weight = if bold { FW_BOLD } else { FW_NORMAL };
    // SAFETY: a device context and a font of our own, deleted before returning;
    // `name` is a terminated string that outlives the call.
    let got = unsafe {
        let dc = CreateCompatibleDC(std::ptr::null_mut());
        let font = CreateFontW(-(px as i32), want, 0, 0, weight, 0, 0, 0, 0, 0, 0, ANTIALIASED_QUALITY, 0, name.as_ptr());
        let mut size = GdiSize { cx: want, cy: 0 };
        if !dc.is_null() && !font.is_null() {
            let old = SelectObject(dc, font);
            let zero = [u16::from(b'0'), 0];
            GetTextExtentPoint32W(dc, zero.as_ptr(), 1, &mut size);
            SelectObject(dc, old);
        }
        if !font.is_null() {
            DeleteObject(font);
        }
        if !dc.is_null() {
            DeleteDC(dc);
        }
        size.cx
    };
    let width = (2 * want - got).max(1);
    widths.push((px, bold, width));
    width
}

fn colorref((r, g, b): Rgb) -> u32 {
    u32::from(r) | (u32::from(g) << 8) | (u32::from(b) << 16)
}

/// A text as it is drawn: its face, its height in pixels, and whether it is bold.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(in crate::panels) struct Face {
    pub(in crate::panels) name: &'static str,
    pub(in crate::panels) px: u32,
    pub(in crate::panels) bold: bool,
}

impl Face {
    pub(in crate::panels) const fn mono(px: u32, bold: bool) -> Face {
        Face { name: MONO, px, bold }
    }

    pub(in crate::panels) const fn ui(px: u32, bold: bool) -> Face {
        Face { name: UI, px, bold }
    }

    fn for_text(self, text: &str) -> Face {
        if !text.is_ascii() && text.chars().any(|c| ('\u{3400}'..='\u{9fff}').contains(&c)) {
            Face { name: CJK, ..self }
        } else {
            self
        }
    }
}

/// Short overlay strings fit on the stack; longer strings use one allocation.
fn with_text_utf16<R>(text: &str, use_text: impl FnOnce(&[u16]) -> R) -> R {
    let mut short = [0u16; 128];
    if text.len() >= short.len() {
        let mut long = Vec::with_capacity(text.len() + 1);
        long.extend(text.encode_utf16().chain(Some(0)));
        return use_text(&long);
    }
    let mut count = 0;
    for unit in text.encode_utf16() {
        short[count] = unit;
        count += 1;
    }
    use_text(&short[..=count])
}

/// `a` running into `b` by `t` (0 to 1).
pub(in crate::panels) fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    let m = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * t.clamp(0.0, 1.0)).round() as u8;
    (m(a.0, b.0), m(a.1, b.1), m(a.2, b.2))
}

/// `colour` laid over the pixel `px` (blue, green, red, unused) by `alpha`.
fn over(px: &mut [u8], colour: Rgb, alpha: f32) {
    let a = alpha.clamp(0.0, 1.0);
    if a <= 0.0 {
        return;
    }
    let m = |old: u8, new: u8| (f32::from(old) + (f32::from(new) - f32::from(old)) * a).round() as u8;
    px[0] = m(px[0], colour.2);
    px[1] = m(px[1], colour.1);
    px[2] = m(px[2], colour.0);
    px[3] = 0xFF;
}

/// A picture in memory that GDI draws into: 32 bits a pixel (blue, green, red, unused), the
/// top row first.
pub(in crate::panels) struct Canvas {
    hdc: *mut c_void,
    bitmap: *mut c_void,
    old_bitmap: *mut c_void,
    bits: *mut u8,
    /// The fonts made for this picture, each once ([`Canvas::with_face`]).
    fonts: Vec<(Face, *mut c_void)>,
    pub(in crate::panels) width: u32,
    pub(in crate::panels) height: u32,
}

impl Canvas {
    pub(in crate::panels) fn new(width: u32, height: u32) -> Option<Canvas> {
        if width == 0 || height == 0 {
            return None;
        }
        // SAFETY: a device context and a bitmap of our own, freed in `drop`; the bitmap's
        // memory is `width * height * 4` bytes for as long as the bitmap lives.
        unsafe {
            let hdc = CreateCompatibleDC(std::ptr::null_mut());
            if hdc.is_null() {
                return None;
            }
            let info = BitmapInfo {
                header: BitmapInfoHeader {
                    size: std::mem::size_of::<BitmapInfoHeader>() as u32,
                    width: width as i32,
                    // Negative: the top row first.
                    height: -(height as i32),
                    planes: 1,
                    bit_count: 32,
                    compression: 0,
                    size_image: 0,
                    x_pels_per_meter: 0,
                    y_pels_per_meter: 0,
                    clr_used: 0,
                    clr_important: 0,
                },
                colors: [0],
            };
            let mut bits: *mut c_void = std::ptr::null_mut();
            let bitmap = CreateDIBSection(hdc, &info, 0, &mut bits, std::ptr::null_mut(), 0);
            if bitmap.is_null() || bits.is_null() {
                DeleteDC(hdc);
                return None;
            }
            let old_bitmap = SelectObject(hdc, bitmap);
            SetBkMode(hdc, TRANSPARENT);
            Some(Canvas { hdc, bitmap, old_bitmap, bits: bits.cast::<u8>(), fonts: Vec::new(), width, height })
        }
    }

    /// Its texels: blue, green, red, and one that says nothing.
    pub(in crate::panels) fn pixels(&self) -> &[u8] {
        // SAFETY: the bitmap's memory (`new`); GDI has finished what it was asked to draw.
        unsafe {
            GdiFlush();
            std::slice::from_raw_parts(self.bits, self.width as usize * self.height as usize * 4)
        }
    }

    fn pixels_mut(&mut self) -> &mut [u8] {
        // SAFETY: as `pixels`, and ours alone.
        unsafe {
            GdiFlush();
            std::slice::from_raw_parts_mut(self.bits, self.width as usize * self.height as usize * 4)
        }
    }

    pub(in crate::panels) fn clear(&mut self, (r, g, b): Rgb) {
        let px = [b, g, r, 0xFF];
        for chunk in self.pixels_mut().chunks_exact_mut(4) {
            chunk.copy_from_slice(&px);
        }
    }

    /// Fills the pixels from `(x0, y0)` to before `(x1, y1)`, as far as they lie in the picture.
    pub(in crate::panels) fn fill_rect(&mut self, x0: u32, y0: u32, x1: u32, y1: u32, (r, g, b): Rgb) {
        let (x0, x1) = (x0.min(self.width), x1.min(self.width));
        let (y0, y1) = (y0.min(self.height), y1.min(self.height));
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        let w = self.width as usize;
        let px = [b, g, r, 0xFF];
        let buf = self.pixels_mut();
        for y in y0..y1 {
            let row = y as usize * w * 4;
            for chunk in buf[row + x0 as usize * 4..row + x1 as usize * 4].chunks_exact_mut(4) {
                chunk.copy_from_slice(&px);
            }
        }
    }

    /// A border `thickness` wide round the picture's first `height` rows.
    pub(in crate::panels) fn stroke_border(&mut self, thickness: u32, height: u32, col: Rgb) {
        let t = thickness.max(1);
        let (w, h) = (self.width, height.min(self.height));
        self.fill_rect(0, 0, w, t, col);
        self.fill_rect(0, h.saturating_sub(t), w, h, col);
        self.fill_rect(0, 0, t, h, col);
        self.fill_rect(w.saturating_sub(t), 0, w, h, col);
    }

    /// A bar `bar_h` high along the top of the first `width` columns, `left`'s colour
    /// running into `right`'s.
    pub(in crate::panels) fn top_gradient_bar(&mut self, width: u32, bar_h: u32, left: Rgb, right: Rgb) {
        let w = width.min(self.width);
        let span = w.saturating_sub(1).max(1) as f32;
        let mix = |a: u8, b: u8, t: f32| (f32::from(a) + (f32::from(b) - f32::from(a)) * t).round() as u8;
        for x in 0..w {
            let t = x as f32 / span;
            self.fill_rect(x, 0, x + 1, bar_h, (mix(left.0, right.0, t), mix(left.1, right.1, t), mix(left.2, right.2, t)));
        }
    }

    /// The pixels from `x0` to `x1` and `y0` to `y1` (fractions of a pixel count, as far as
    /// they are covered), in a colour that runs from `left` to `right` across them and over
    /// what is there by `alpha_left` to `alpha_right`.
    #[allow(clippy::too_many_arguments)]
    pub(in crate::panels) fn shade(&mut self, (x0, y0, x1, y1): (f32, f32, f32, f32), left: Rgb, right: Rgb, alpha_left: f32, alpha_right: f32) {
        let (w, h) = (self.width as i32, self.height as i32);
        let span = (x1 - x0).max(1.0);
        let from = (x0.floor() as i32).max(0);
        // Each column's colour, and its alpha before the row's cover: the same in every row. (They
        // were worked out for each pixel: the box's ground alone is millions of them at 4K.)
        let columns: Vec<(Rgb, f32)> = (from..(x1.ceil() as i32).min(w))
            .map(|px| {
                let cover_x = ((px + 1) as f32).min(x1) - (px as f32).max(x0);
                let t = ((px as f32 + 0.5 - x0) / span).clamp(0.0, 1.0);
                (mix(left, right, t), (alpha_left + (alpha_right - alpha_left) * t) * cover_x.clamp(0.0, 1.0))
            })
            .collect();
        if columns.is_empty() {
            return;
        }
        // Where every pixel of a whole row is solid, the row's bytes, copied.
        let solid: Option<Vec<u8>> = columns
            .iter()
            .all(|&(_, alpha)| alpha >= 1.0)
            .then(|| columns.iter().flat_map(|&((r, g, b), _)| [b, g, r, 0xFF]).collect());
        let buf = self.pixels_mut();
        for py in (y0.floor() as i32).max(0)..(y1.ceil() as i32).min(h) {
            let cover_y = (((py + 1) as f32).min(y1) - (py as f32).max(y0)).clamp(0.0, 1.0);
            let at = (py * w + from) as usize * 4;
            let row = &mut buf[at..at + columns.len() * 4];
            match &solid {
                Some(solid) if cover_y >= 1.0 => row.copy_from_slice(solid),
                _ => {
                    for (px, &(colour, alpha)) in row.chunks_exact_mut(4).zip(&columns) {
                        over(px, colour, alpha * cover_y);
                    }
                }
            }
        }
    }

    /// A rectangle with rounded corners of `radius` and smoothed edges, filled with a colour
    /// that runs from `left` to `right` across it (or only its outline, `line` wide), over
    /// what is there by `alpha`. In pixels.
    #[allow(clippy::too_many_arguments)]
    pub(in crate::panels) fn round_rect(&mut self, (x0, y0, x1, y1): (f32, f32, f32, f32), radius: f32, left: Rgb, right: Rgb, alpha: f32, line: Option<f32>) {
        let (w, h) = (self.width as i32, self.height as i32);
        let r = radius.min((x1 - x0) / 2.0).min((y1 - y0) / 2.0).max(0.0);
        let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
        let (hx, hy) = ((x1 - x0) / 2.0 - r, (y1 - y0) / 2.0 - r);
        let span = (x1 - x0).max(1.0);
        let buf = self.pixels_mut();
        for py in ((y0.floor() as i32) - 1).max(0)..((y1.ceil() as i32) + 1).min(h) {
            for px in ((x0.floor() as i32) - 1).max(0)..((x1.ceil() as i32) + 1).min(w) {
                let (fx, fy) = (px as f32 + 0.5, py as f32 + 0.5);
                // How far outside the rounded rectangle the pixel's middle lies (negative: inside).
                let qx = (fx - cx).abs() - hx;
                let qy = (fy - cy).abs() - hy;
                let outside = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - r;
                let inside = (0.5 - outside).clamp(0.0, 1.0);
                let cover = match line {
                    None => inside,
                    Some(l) => inside * (0.5 + outside + l).clamp(0.0, 1.0),
                };
                if cover > 0.0 {
                    let t = ((fx - x0) / span).clamp(0.0, 1.0);
                    let at = (py * w + px) as usize * 4;
                    over(&mut buf[at..at + 4], mix(left, right, t), cover * alpha);
                }
            }
        }
    }

    /// How wide and how high `text` is in `face`, in pixels.
    pub(in crate::panels) fn text_size(&mut self, text: &str, face: Face) -> (i32, i32) {
        let utf16: Vec<u16> = if text.is_empty() { "Hg".encode_utf16().collect() } else { text.encode_utf16().collect() };
        // Measured in the face it is drawn in (Chinese text: a Chinese face).
        let size = self.with_face(face.for_text(text), |hdc| {
            let mut size = GdiSize { cx: 0, cy: 0 };
            // SAFETY: `utf16` holds the characters counted; room for the answer.
            unsafe { GetTextExtentPoint32W(hdc, utf16.as_ptr(), utf16.len() as i32, &mut size) };
            (size.cx, size.cy)
        });
        if text.is_empty() { (0, size.1) } else { size }
    }

    /// Draws `text` with its middle at height `mid`, its left edge (or, with `from_right`, its
    /// right edge) at `x`, without a shadow. How wide it is.
    pub(in crate::panels) fn text_mid(&mut self, x: i32, mid: i32, text: &str, face: Face, color: Rgb, from_right: bool) -> i32 {
        let (w, h) = self.text_size(text, face);
        let left = if from_right { x - w } else { x };
        self.text_from(left, mid - h / 2, text, face, color, 0, false);
        w
    }

    /// Runs `drawn` with `face` picked into the picture's device context.
    fn with_face<R>(&mut self, face: Face, drawn: impl FnOnce(*mut c_void) -> R) -> R {
        let font = self.font(face);
        // SAFETY: the picture's device context and a font of ours that lives as long as it does,
        // picked for the call; without a font the context's own draws.
        unsafe {
            let old = if font.is_null() { std::ptr::null_mut() } else { SelectObject(self.hdc, font) };
            let out = drawn(self.hdc);
            if !font.is_null() {
                SelectObject(self.hdc, old);
            }
            out
        }
    }

    /// `face`'s font, made at its first use in this picture: a menu has a hundred texts and more in
    /// a dozen faces, and a font was made and deleted for each. Null if Windows makes none.
    fn font(&mut self, face: Face) -> *mut c_void {
        if let Some(&(_, font)) = self.fonts.iter().find(|(f, _)| *f == face) {
            return font;
        }
        let (name, stand_in) = host_face(face.name, face.bold);
        let charset = if face.name == CJK { 134 } else { 0 }; // GB2312_CHARSET
        let px = face.px.max(SMALLEST);
        let width = if *stand_in && face.name == MONO { stand_in_width(name, px, face.bold) } else { 0 };
        // SAFETY: `name` is a terminated string that outlives the call; the font is ours, deleted
        // with the picture.
        let font = unsafe {
            CreateFontW(
                -(px as i32),
                width,
                0,
                0,
                weight_of(face.name, face.bold, *stand_in),
                0,
                0,
                0,
                charset,
                0,
                0,
                ANTIALIASED_QUALITY,
                0,
                name.as_ptr(),
            )
        };
        if !font.is_null() {
            self.fonts.push((face, font));
        }
        font
    }

    /// How wide `text` is in `face`, in pixels.
    pub(in crate::panels) fn text_width(&mut self, text: &str, face: Face) -> i32 {
        if text.is_empty() {
            return 0;
        }
        with_text_utf16(text, |utf16| self.with_face(face.for_text(text), |hdc| {
            let mut size = GdiSize { cx: 0, cy: 0 };
            // SAFETY: the count excludes the terminating NUL; size has room for the answer.
            unsafe { GetTextExtentPoint32W(hdc, utf16.as_ptr(), (utf16.len() - 1) as i32, &mut size) };
            size.cx
        }))
    }

    /// As much of `text` from its start as is at most `room` pixels wide in `face`.
    pub(in crate::panels) fn fitted<'a>(&mut self, text: &'a str, face: Face, room: i32) -> &'a str {
        if text.is_empty() || room <= 0 {
            return "";
        }
        let selected = face.for_text(text);
        let fit = with_text_utf16(text, |utf16| self.with_face(selected, |hdc| {
            let mut fit = 0;
            let mut size = GdiSize { cx: 0, cy: 0 };
            // SAFETY: the string is NUL-terminated and both outputs have room. Partial widths are not needed.
            unsafe {
                GetTextExtentExPointW(hdc, utf16.as_ptr(), (utf16.len() - 1) as i32, room, &mut fit, std::ptr::null_mut(), &mut size);
            }
            fit as usize
        }));
        let mut left = fit;
        let end = text.char_indices().find_map(|(at, c)| {
            let units = c.len_utf16();
            if units > left {
                return Some(at);
            }
            left -= units;
            None
        }).unwrap_or(text.len());
        let prefix = &text[..end];
        // Clipping can remove the last CJK character and change the face used to draw.
        if selected != face.for_text(prefix) {
            return self.fitted(prefix, face, room);
        }
        prefix
    }

    /// Draws `text` with its upper left corner at `(x, y)`, over a shadow `shadow` pixels
    /// down and to the right (0: none).
    pub(in crate::panels) fn text(&mut self, x: i32, y: i32, text: &str, face: Face, color: Rgb, shadow: i32) {
        self.text_from(x, y, text, face, color, shadow, false);
    }

    /// [`Canvas::text`], its upper right corner at `(right, y)`.
    pub(in crate::panels) fn text_right(&mut self, right: i32, y: i32, text: &str, face: Face, color: Rgb, shadow: i32) {
        self.text_from(right, y, text, face, color, shadow, true);
    }

    #[allow(clippy::too_many_arguments)]
    fn text_from(&mut self, x: i32, y: i32, text: &str, face: Face, color: Rgb, shadow: i32, from_right: bool) {
        if text.is_empty() {
            return;
        }
        with_text_utf16(text, |utf16| self.with_face(face.for_text(text), |hdc| {
            let count = (utf16.len() - 1) as i32;
            // SAFETY: the count excludes the terminating NUL; GDI clips to the picture.
            unsafe {
                let x = if from_right {
                    let mut size = GdiSize { cx: 0, cy: 0 };
                    GetTextExtentPoint32W(hdc, utf16.as_ptr(), count, &mut size);
                    x - size.cx
                } else {
                    x
                };
                if shadow > 0 {
                    SetTextColor(hdc, colorref(look::TEXT_SHADOW));
                    TextOutW(hdc, x + shadow, y + shadow, utf16.as_ptr(), count);
                }
                SetTextColor(hdc, colorref(color));
                TextOutW(hdc, x, y, utf16.as_ptr(), count);
            }
        }));
    }

    /// [`Canvas::text`] for a number that changes while it is looked at: every figure in a cell as wide as the widest of them
    /// ([`figures_out`]), so that none moves when another changes. With `from_right` its upper right corner is at `(x, y)`.
    /// How wide it is: the same for every number of as many figures.
    #[allow(clippy::too_many_arguments)]
    pub(in crate::panels) fn figures(&mut self, x: i32, y: i32, text: &str, face: Face, color: Rgb, shadow: i32, from_right: bool) -> i32 {
        if text.is_empty() {
            return 0;
        }
        with_text_utf16(text, |utf16| self.with_face(face.for_text(text), |hdc| {
            let units = &utf16[..utf16.len() - 1];
            let wide = figures_width(hdc, units);
            let x = if from_right { x - wide } else { x };
            if shadow > 0 {
                // SAFETY: the picture's own device context.
                unsafe { SetTextColor(hdc, colorref(look::TEXT_SHADOW)) };
                figures_out(hdc, x + shadow, y + shadow, units);
            }
            // SAFETY: as above.
            unsafe { SetTextColor(hdc, colorref(color)) };
            figures_out(hdc, x, y, units);
            wide
        }))
    }

    /// How wide [`Canvas::figures`] draws `text` in `face`.
    pub(in crate::panels) fn figures_width(&mut self, text: &str, face: Face) -> i32 {
        if text.is_empty() {
            return 0;
        }
        with_text_utf16(text, |utf16| self.with_face(face.for_text(text), |hdc| figures_width(hdc, &utf16[..utf16.len() - 1])))
    }

    /// The colour of the pixel at `(x, y)`.
    #[cfg(test)]
    pub(in crate::panels) fn pixel(&self, x: u32, y: u32) -> Rgb {
        let at = (y as usize * self.width as usize + x as usize) * 4;
        let px = &self.pixels()[at..at + 4];
        (px[2], px[1], px[0])
    }

    /// The picture as RGBA pixels for the overlay (`super::Painter`): every pixel solid but
    /// those of the box's ground (`ground`), which are `ground_alpha` solid.
    /// A square straight-alpha BGRA picture `side` pixels a side, scaled into
    /// `(x0, y0)`..`(x0 + size, y0 + size)` with corners rounded by `radius`; greyed and
    /// dimmed when `dim`.
    pub(in crate::panels) fn image(&mut self, bgra: &[u8], side: u32, (x0, y0, size): (f32, f32, f32), radius: f32, dim: bool) {
        if side == 0 || bgra.len() < (side * side * 4) as usize || size < 1.0 {
            return;
        }
        let (w, h) = (self.width as i32, self.height as i32);
        let (left, top) = (x0.floor().max(0.0) as i32, y0.floor().max(0.0) as i32);
        let (right, bottom) = (((x0 + size).ceil() as i32).min(w), ((y0 + size).ceil() as i32).min(h));
        let width = self.width as usize;
        let px = self.pixels_mut();
        let scale = side as f32 / size;
        for y in top..bottom {
            for x in left..right {
                let (cx, cy) = (x as f32 + 0.5 - x0, y as f32 + 0.5 - y0);
                if cx < 0.0 || cy < 0.0 || cx >= size || cy >= size {
                    continue;
                }
                // Rounded corners: coverage by the distance to the corner's circle.
                let dx = (radius - cx).max(cx - (size - radius)).max(0.0);
                let dy = (radius - cy).max(cy - (size - radius)).max(0.0);
                // Square corners (radius 0) cover every pixel fully; the formula alone gave 0.5.
                let edge = if radius <= 0.0 { 1.0 } else { (radius + 0.5 - (dx * dx + dy * dy).sqrt()).clamp(0.0, 1.0) };
                // Bilinear sample.
                let (u, v) = ((cx * scale - 0.5).max(0.0), (cy * scale - 0.5).max(0.0));
                let (u0, v0) = ((u as u32).min(side - 1), (v as u32).min(side - 1));
                let (u1, v1) = ((u0 + 1).min(side - 1), (v0 + 1).min(side - 1));
                let (fu, fv) = (u - u0 as f32, v - v0 as f32);
                let at = |uu: u32, vv: u32, c: usize| f32::from(bgra[((vv * side + uu) * 4) as usize + c]);
                let mut c = [0f32; 4];
                for (k, ck) in c.iter_mut().enumerate() {
                    let top = at(u0, v0, k) * (1.0 - fu) + at(u1, v0, k) * fu;
                    let low = at(u0, v1, k) * (1.0 - fu) + at(u1, v1, k) * fu;
                    *ck = top * (1.0 - fv) + low * fv;
                }
                let (mut b, mut g, mut r) = (c[0], c[1], c[2]);
                if dim {
                    let grey = 0.299 * r + 0.587 * g + 0.114 * b;
                    (r, g, b) = (grey * 0.55, grey * 0.55, grey * 0.55);
                }
                let alpha = c[3] / 255.0 * edge;
                if alpha <= 0.0 {
                    continue;
                }
                let i = (y as usize * width + x as usize) * 4;
                for (k, value) in [b, g, r].into_iter().enumerate() {
                    px[i + k] = (f32::from(px[i + k]) * (1.0 - alpha) + value * alpha).round().clamp(0.0, 255.0) as u8;
                }
            }
        }
    }

    /// Fills the whole canvas from `bgr` (3 bytes a pixel, the canvas's size).
    pub(in crate::panels) fn fill_bgr(&mut self, bgr: &[u8]) {
        let n = (self.width * self.height) as usize;
        if bgr.len() != n * 3 {
            return;
        }
        let px = self.pixels_mut();
        for (d, s) in px.chunks_exact_mut(4).zip(bgr.chunks_exact(3)) {
            d[..3].copy_from_slice(s);
        }
    }

    pub(in crate::panels) fn rgba(&self, ground: Rgb, ground_alpha: u8) -> Vec<[u8; 4]> {
        self.pixels()
            .chunks_exact(4)
            .map(|s| {
                let rgb = (s[2], s[1], s[0]);
                [rgb.0, rgb.1, rgb.2, if rgb == ground { ground_alpha } else { 0xFF }]
            })
            .collect()
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        // SAFETY: the objects `new` made, given back in the order they were taken, and the fonts,
        // none of them picked into the context between calls.
        unsafe {
            SelectObject(self.hdc, self.old_bitmap);
            DeleteObject(self.bitmap);
            DeleteDC(self.hdc);
            for &(_, font) in &self.fonts {
                DeleteObject(font);
            }
        }
    }
}

impl Shapes for Canvas {
    fn raw(&mut self) -> (&mut [u8], usize, usize) {
        let (width, height) = (self.width as usize, self.height as usize);
        (self.pixels_mut(), width, height)
    }
}

/// The texels of a canvas that is not this file's, to draw the look's shapes on: the pages' and the figures' (`paint::Canvas::texels`).
/// They lie in memory as a [`Canvas`]'s pixels do, blue lowest. (What is drawn sets their highest byte, which means nothing there.)
pub(in crate::panels) struct Texels<'a> {
    texels: &'a mut [u32],
    size: [usize; 2],
}

impl<'a> Texels<'a> {
    /// `texels` row by row for a picture of `size` (across, down); none if they are not as many as that.
    pub(in crate::panels) fn of(texels: &'a mut [u32], size: [usize; 2]) -> Option<Texels<'a>> {
        (texels.len() == size[0] * size[1]).then_some(Texels { texels, size })
    }
}

impl Shapes for Texels<'_> {
    fn raw(&mut self) -> (&mut [u8], usize, usize) {
        // SAFETY: the texels' own memory as bytes, four for each, which may lie anywhere a texel may; nobody else has it while this does.
        let bytes = unsafe { std::slice::from_raw_parts_mut(self.texels.as_mut_ptr().cast::<u8>(), self.texels.len() * 4) };
        (bytes, self.size[0], self.size[1])
    }
}

/// Left, top, right, bottom, in pixels and parts of them.
pub(in crate::panels) type Rect = (f32, f32, f32, f32);

/// A rectangle with round corners, to ask how far outside it a point lies.
#[derive(Clone, Copy)]
struct Round {
    middle: (f32, f32),
    /// From the middle to where the corners' circles have theirs.
    half: (f32, f32),
    radius: f32,
}

impl Round {
    fn of((x0, y0, x1, y1): Rect, radius: f32) -> Round {
        let radius = radius.min((x1 - x0) / 2.0).min((y1 - y0) / 2.0).max(0.0);
        Round { middle: ((x0 + x1) / 2.0, (y0 + y1) / 2.0), half: ((x1 - x0) / 2.0 - radius, (y1 - y0) / 2.0 - radius), radius }
    }

    /// How far outside it the point lies (below nought: inside).
    fn outside(&self, x: f32, y: f32) -> f32 {
        let (qx, qy) = ((x - self.middle.0).abs() - self.half.0, (y - self.middle.1).abs() - self.half.1);
        (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - self.radius
    }

    /// How much it covers of the pixel `(x, y)`; with `line`, how much its outline so wide does.
    fn cover(&self, x: i32, y: i32, line: Option<f32>) -> f32 {
        let outside = self.outside(x as f32 + 0.5, y as f32 + 0.5);
        let inside = (0.5 - outside).clamp(0.0, 1.0);
        line.map_or(inside, |line| inside * (0.5 + outside + line).clamp(0.0, 1.0))
    }
}

/// How wide the signature is when it is so high.
pub(in crate::panels) fn signature_width(high: f32) -> f32 {
    high * marca::F_WIDE / marca::HIGH
}

/// The shapes of the one look, on whatever has pixels: this file's [`Canvas`] and, as [`Texels`], the canvases of the pages and of the
/// figures. Measures are pixels and parts of them; `u` is how many pixels a unit is (a unit: a pixel on a picture 1080 lines high, which is
/// what the look's measures are said in). Lines are one pixel whatever the picture's size.
///
/// What is drawn lies over what is there, smoothed at its edges. Only what needs it is worked out for each pixel: the edges and the corners.
pub(in crate::panels) trait Shapes {
    /// The pixels drawn on, four bytes each (blue, green, red, one that means nothing), the top row first; how many across, how many down.
    fn raw(&mut self) -> (&mut [u8], usize, usize);

    /// A rectangle with corners rounded by `radius`, in a colour that runs down it from `top` to `bottom`, which it is after `run` of its
    /// height (1: at its lower edge; `top` and `bottom` alike: flat), over what is there by `alpha`. Each row's colour is worked out once.
    #[allow(clippy::too_many_arguments)]
    fn round_down(&mut self, rect: Rect, radius: f32, top: Rgb, bottom: Rgb, run: f32, alpha: f32) {
        let (x0, y0, x1, y1) = rect;
        if !(x1 > x0 && y1 > y0 && alpha > 0.0) {
            return;
        }
        let shape = Round::of(rect, radius);
        let (buf, w, h) = self.raw();
        let (w, h) = (w as i32, h as i32);
        let (xa, xb) = ((x0.floor() as i32 - 1).max(0), (x1.ceil() as i32 + 1).min(w));
        let (ya, yb) = ((y0.floor() as i32 - 1).max(0), (y1.ceil() as i32 + 1).min(h));
        if xa >= xb || ya >= yb {
            return;
        }
        // From `xl` to before `xr` a pixel is clear of both corners and both sides: a row is covered alike all along there.
        let xl = ((x0 + shape.radius).ceil() as i32 + 1).clamp(xa, xb);
        let xr = ((x1 - shape.radius).floor() as i32 - 1).clamp(xl, xb);
        let down = ((y1 - y0) * run.clamp(0.0, 1.0)).max(1.0);
        for py in ya..yb {
            let (r, g, b) = mix(top, bottom, (py as f32 + 0.5 - y0) / down);
            let row = (py * w) as usize * 4;
            let along = if xl < xr { shape.cover(xl, py, None) * alpha } else { 0.0 };
            if along >= 1.0 {
                buf[row + xl as usize * 4..row + xr as usize * 4].chunks_exact_mut(4).for_each(|px| px.copy_from_slice(&[b, g, r, 0xFF]));
            } else if along > 0.0 {
                buf[row + xl as usize * 4..row + xr as usize * 4].chunks_exact_mut(4).for_each(|px| over(px, (r, g, b), along));
            }
            for px in (xa..xl).chain(xr..xb) {
                let at = row + px as usize * 4;
                over(&mut buf[at..at + 4], (r, g, b), shape.cover(px, py, None) * alpha);
            }
        }
    }

    /// The same, flat or in a colour that runs across it from `left` to `right`: for what is small (a bar's fill, a progress).
    fn round_across(&mut self, rect: Rect, radius: f32, left: Rgb, right: Rgb, alpha: f32) {
        let (x0, y0, x1, y1) = rect;
        if !(x1 > x0 && y1 > y0 && alpha > 0.0) {
            return;
        }
        let shape = Round::of(rect, radius);
        let (buf, w, h) = self.raw();
        let (w, h) = (w as i32, h as i32);
        for py in (y0.floor() as i32 - 1).max(0)..(y1.ceil() as i32 + 1).min(h) {
            for px in (x0.floor() as i32 - 1).max(0)..(x1.ceil() as i32 + 1).min(w) {
                let at = (py * w + px) as usize * 4;
                over(&mut buf[at..at + 4], mix(left, right, (px as f32 + 0.5 - x0) / (x1 - x0).max(1.0)), shape.cover(px, py, None) * alpha);
            }
        }
    }

    /// The outline of such a rectangle, `line` wide inside its edge, in `colour` over what is there by `alpha`. Only the pixels along the
    /// edge are looked at, however large it is.
    fn rim(&mut self, rect: Rect, radius: f32, colour: Rgb, alpha: f32, line: f32) {
        let (x0, y0, x1, y1) = rect;
        if !(x1 > x0 && y1 > y0 && alpha > 0.0 && line > 0.0) {
            return;
        }
        let shape = Round::of(rect, radius);
        let (buf, w, h) = self.raw();
        let (w, h) = (w as i32, h as i32);
        let (xa, xb) = ((x0.floor() as i32 - 1).max(0), (x1.ceil() as i32 + 1).min(w));
        let (ya, yb) = ((y0.floor() as i32 - 1).max(0), (y1.ceil() as i32 + 1).min(h));
        if xa >= xb || ya >= yb {
            return;
        }
        // As in `round_down`, but clear of the line too; and the rows clear of the corners and of the top and bottom lines.
        let reach = shape.radius + line;
        let xl = ((x0 + reach).ceil() as i32 + 1).clamp(xa, xb);
        let xr = ((x1 - reach).floor() as i32 - 1).clamp(xl, xb);
        let (yt, yl) = ((y0 + reach).ceil() as i32 + 1, (y1 - reach).floor() as i32 - 1);
        // In such a row the line is at the two ends alone.
        let (el, er) = (((x0 + line).ceil() as i32 + 1).clamp(xa, xb), ((x1 - line).floor() as i32 - 1).clamp(xa, xb));
        for py in ya..yb {
            let row = (py * w) as usize * 4;
            let mut put = |px: i32, cover: f32| {
                let at = row + px as usize * 4;
                over(&mut buf[at..at + 4], colour, cover * alpha);
            };
            if py >= yt && py < yl {
                for px in (xa..el).chain(er.max(el)..xb) {
                    put(px, shape.cover(px, py, Some(line)));
                }
                continue;
            }
            let along = if xl < xr { shape.cover(xl, py, Some(line)) } else { 0.0 };
            for px in xa..xb {
                put(px, if px >= xl && px < xr { along } else { shape.cover(px, py, Some(line)) });
            }
        }
    }

    /// A panel of glass: its fill, a little lighter at the top, with corners rounded by `radius` (16 units in the look), the border of
    /// green around it and the light inside its top edge.
    fn glass(&mut self, rect: Rect, radius: f32) {
        self.round_down(rect, radius, look::GLASS_TOP, look::GLASS, look::GLASS_RUN, 1.0);
        self.glass_border(rect, radius);
    }

    /// The border of glass alone, around what is filled already: one pixel of green, and one of cold white inside the top edge between
    /// the two corners.
    fn glass_border(&mut self, rect: Rect, radius: f32) {
        let (x0, y0, x1, _) = rect;
        let corner = Round::of(rect, radius).radius;
        self.rim(rect, radius, look::GLASS_BORDER, look::part(look::GLASS_BORDER_COVERS), 1.0);
        self.round_down((x0 + corner, y0 + 1.0, x1 - corner, y0 + 2.0), 0.0, look::GLASS_BORDER_LIGHT, look::GLASS_BORDER_LIGHT, 1.0, look::part(look::GLASS_BORDER_LIGHT_COVERS));
    }

    /// A line one pixel thin from `x0` to `x1`, its top at `y`: between two rows, or two parts.
    fn separator(&mut self, x0: f32, x1: f32, y: f32) {
        self.round_down((x0, y, x1, y + 1.0), 0.0, look::SEPARATOR, look::SEPARATOR, 1.0, 1.0);
    }

    /// A pill: a rectangle whose ends are half circles, in `colour` over what is there by `alpha`.
    fn pill(&mut self, rect: Rect, colour: Rgb, alpha: f32) {
        self.round_down(rect, (rect.3 - rect.1) / 2.0, colour, colour, 1.0, alpha);
    }

    /// The pill of the chosen tab or category (32 units high in the look): cold white by a part, and its rim. Its text: `look::TEXT_MAIN`,
    /// SemiBold; the others': `look::TEXT_SECOND`.
    fn chosen_pill(&mut self, rect: Rect) {
        self.pill(rect, look::PILL, look::part(look::PILL_COVERS));
        self.rim(rect, (rect.3 - rect.1) / 2.0, look::PILL, look::part(look::PILL_RIM_COVERS), 1.0);
    }

    /// The first button: a pill of silver (36 units high in the look). Its text: `look::ON_PRIMARY`, SemiBold.
    fn first_button(&mut self, rect: Rect) {
        self.round_down(rect, (rect.3 - rect.1) / 2.0, look::PRIMARY_TOP, look::PRIMARY_BOTTOM, 1.0, 1.0);
    }

    /// Any other button: a pill's outline. Its text: `look::TEXT_MAIN`, SemiBold.
    fn button(&mut self, rect: Rect) {
        self.rim(rect, (rect.3 - rect.1) / 2.0, look::CONTROL_RIM, 1.0, 1.0);
    }

    /// The chosen row (44 units high in the look): its fill with corners of 8 units, and the accent's mark, 3 units by 20, at its left.
    fn chosen_row(&mut self, rect: Rect, u: f32) {
        let (x0, y0, _, y1) = rect;
        self.round_down(rect, 8.0 * u, look::SELECTION, look::SELECTION, 1.0, 1.0);
        let middle = (y0 + y1) / 2.0;
        self.round_down((x0, middle - 10.0 * u, x0 + 3.0 * u, middle + 10.0 * u), 1.5 * u, look::ACCENT, look::ACCENT, 1.0, 1.0);
    }

    /// Where the keys and the pad are: two pixels of the accent, two units outside what has them. `radius`: that of what has them.
    fn focus(&mut self, (x0, y0, x1, y1): Rect, radius: f32, u: f32) {
        let out = 2.0 * u + 2.0;
        self.rim((x0 - out, y0 - out, x1 + out, y1 + out), radius + out, look::ACCENT, 1.0, 2.0);
    }

    /// A knob so wide with its middle there, and around it (by `ring`, 0 to 1) the ring of one pixel that tells it from the accent under it.
    fn knob(&mut self, (x, y): (f32, f32), wide: f32, ring: f32) {
        let half = wide / 2.0;
        if ring > 0.0 {
            self.round_down((x - half - 1.0, y - half - 1.0, x + half + 1.0, y + half + 1.0), half + 1.0, look::KNOB_RING, look::KNOB_RING, 1.0, ring.min(1.0));
        }
        self.round_down((x - half, y - half, x + half, y + half), half, look::KNOB, look::KNOB, 1.0, 1.0);
    }

    /// A switch, 40 units by 22, its upper left corner at `(x0, y0)`. `on`: 0 off, 1 on, and between them on its way there.
    fn switch(&mut self, (x0, y0): (f32, f32), u: f32, on: f32) {
        let on = on.clamp(0.0, 1.0);
        let track = mix(look::TRACK, look::ACCENT, on);
        self.round_down((x0, y0, x0 + 40.0 * u, y0 + 22.0 * u), 11.0 * u, track, track, 1.0, 1.0);
        self.knob((x0 + (11.0 + 18.0 * on) * u, y0 + 11.0 * u), 16.0 * u, on);
    }

    /// A slider from `x0` to `x1`, its middle line at `y`: a track 4 units high, the accent up to the knob of 14. `at`: 0 to 1.
    fn slider(&mut self, (x0, x1, y): (f32, f32, f32), u: f32, at: f32) {
        let (half, knob) = (2.0 * u, 7.0 * u);
        let x = x0 + knob + (x1 - x0 - 2.0 * knob).max(0.0) * at.clamp(0.0, 1.0);
        self.round_down((x0, y - half, x1, y + half), half, look::TRACK, look::TRACK, 1.0, 1.0);
        self.round_down((x0, y - half, x, y + half), half, look::ACCENT, look::ACCENT, 1.0, 1.0);
        self.knob((x, y), 2.0 * knob, 1.0);
    }

    /// How far something is: a track 6 units high from `x0` to `x1`, its middle line at `y`, filled by `done` (0 to 1) in cold white that
    /// runs into the accent.
    fn progress(&mut self, (x0, x1, y): (f32, f32, f32), u: f32, done: f32) {
        let half = 3.0 * u;
        self.round_down((x0, y - half, x1, y + half), half, look::TRACK, look::TRACK, 1.0, 1.0);
        let to = x0 + (x1 - x0) * done.clamp(0.0, 1.0);
        if to > x0 {
            self.round_across((x0, y - half, to.max(x0 + 2.0 * half).min(x1), y + half), half, look::TEXT_MAIN, look::ACCENT, 1.0);
        }
    }

    /// A dot so wide with its middle there: what state something is in (8 units in a notice; the accent, a warning's or an error's colour).
    fn dot(&mut self, (x, y): (f32, f32), wide: f32, colour: Rgb) {
        let half = wide / 2.0;
        self.round_down((x - half, y - half, x + half, y + half), half, colour, colour, 1.0, 1.0);
    }

    /// The signature: the slanted F of two pieces, `high` pixels high and [`signature_width`] wide, its upper left corner at `(x0, y0)`: in
    /// `flat`, or (none) in the two colours of the brand.
    fn signature(&mut self, at: (f32, f32), high: f32, flat: Option<Rgb>) {
        self.brand(marca::F, at, high, flat);
    }

    /// Fruki's name as its mark has it, so high. How wide it is.
    fn brand_name(&mut self, at: (f32, f32), high: f32) -> f32 {
        self.brand(marca::NAME, at, high, None);
        high * marca::NAME_WIDE / marca::HIGH
    }

    fn brand(&mut self, pieces: &[marca::Piece], at: (f32, f32), high: f32, flat: Option<Rgb>) {
        if !(high >= 1.0) {
            return;
        }
        let (buf, w, h) = self.raw();
        marca::draw(pieces, at, high, (w, h), |x, y, second, covers| {
            let at = (y * w + x) * 4;
            let colour = flat.unwrap_or(if second { look::SIGNATURE_SECOND } else { look::SIGNATURE });
            over(&mut buf[at..at + 4], colour, covers);
        });
    }
}

/// Cuts the corners of a painted picture round, as [`super::Painter`] gives one (red, green, blue, and how much the pixel covers, the
/// colours not multiplied by it): outside a corner of `radius` nothing covers, and the edge is smoothed. For the menu's own outer shape.
pub(in crate::panels) fn round_out(px: &mut [[u8; 4]], (w, h): (u32, u32), radius: f32) {
    if px.len() != (w * h) as usize || radius <= 0.0 {
        return;
    }
    let shape = Round::of((0.0, 0.0, w as f32, h as f32), radius);
    let near = shape.radius.ceil() as u32 + 1;
    let ends = |n: u32| (0..n).filter(move |&at| at < near || at + near >= n);
    for y in ends(h) {
        for x in ends(w) {
            let cover = shape.cover(x as i32, y as i32, None);
            if cover < 1.0 {
                let p = &mut px[(y * w + x) as usize];
                p[3] = (f32::from(p[3]) * cover).round() as u8;
            }
        }
    }
}

/// The look's frame on a panel as it lies over a picture (`Pane`'s texels: blue lowest, then green, red, and how much the texel covers,
/// the colours multiplied by that): with `border`, the border of glass along its edge and the light inside its top edge; and its corners
/// cut round by `radius`. For a panel that is not drawn on a [`Canvas`]: the figures' sheet, a page. Only the texels along the edge are
/// looked at.
pub(in crate::panels) fn glass_frame(texels: &mut [u32], [w, h]: [u32; 2], radius: f32, border: bool) {
    if texels.len() != (w * h) as usize || w == 0 || h == 0 {
        return;
    }
    let shape = Round::of((0.0, 0.0, w as f32, h as f32), radius);
    // `colour` over a texel by `covers` (0 to 1), then all of it by `left` (what the corner leaves).
    let lay = |texel: &mut u32, (r, g, b): Rgb, covers: f32, left: f32| {
        let part = |shift: u32, new: u8| {
            let old = (*texel >> shift & 255) as f32;
            (((f32::from(new) * covers + old * (1.0 - covers)) * left).round() as u32).min(255) << shift
        };
        *texel = part(24, 255) | part(16, r) | part(8, g) | part(0, b);
    };
    let near = shape.radius.ceil() as u32 + 3;
    for y in 0..h {
        let row = (y * w) as usize;
        // The border runs along the panel's first and last three rows; the rounding reaches further, but only near the two sides.
        let whole = y < 3 || y + 3 >= h;
        let side = if y < near || y + near >= h { near } else { 3 };
        let (left, right) = if whole || side * 2 >= w { (w, w) } else { (side, w - side) };
        for x in (0..left).chain(right..w) {
            let outside = shape.outside(x as f32 + 0.5, y as f32 + 0.5);
            let inside = (0.5 - outside).clamp(0.0, 1.0);
            let line = if border { (1.5 + outside).clamp(0.0, 1.0) * look::part(look::GLASS_BORDER_COVERS) } else { 0.0 };
            if line > 0.0 || inside < 1.0 {
                lay(&mut texels[row + x as usize], look::GLASS_BORDER, line, inside);
            }
        }
    }
    if border && h > 2 {
        let corner = shape.radius.ceil() as u32;
        for x in corner..w.saturating_sub(corner) {
            lay(&mut texels[(w + x) as usize], look::GLASS_BORDER_LIGHT, look::part(look::GLASS_BORDER_LIGHT_COVERS), 1.0);
        }
    }
}

/// Seven rows of five dots, the leftmost the highest bit.
#[rustfmt::skip]
#[allow(unreachable_patterns, clippy::match_overlapping_arm)]
pub(in crate::panels) const fn glyph(c: u8) -> [u8; 7] {
    match c {
        b'0' => [0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110],
        b'1' => [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        b'2' => [0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111],
        b'3' => [0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110],
        b'4' => [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010],
        b'5' => [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110],
        b'6' => [0b00110, 0b01000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110],
        b'7' => [0b11111, 0b00001, 0b00010, 0b00010, 0b00100, 0b00100, 0b00100],
        b'8' => [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110],
        b'9' => [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b01100],
        b'A' => [0b00100, 0b01010, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001],
        b'B' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10001, 0b10001, 0b11110],
        b'C' => [0b01111, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b01111],
        b'D' => [0b11110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b11110],
        b'E' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111],
        b'F' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000],
        b'G' => [0b01111, 0b10000, 0b10000, 0b10011, 0b10001, 0b10001, 0b01111],
        b'H' => [0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        b'I' => [0b01110, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        b'J' => [0b00111, 0b00010, 0b00010, 0b00010, 0b00010, 0b10010, 0b01100],
        b'K' => [0b10001, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010, 0b10001],
        b'L' => [0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111],
        b'M' => [0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001],
        b'N' => [0b10001, 0b11001, 0b11001, 0b10101, 0b10011, 0b10011, 0b10001],
        b'O' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        b'P' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000],
        b'Q' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10101, 0b10010, 0b01101],
        b'R' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001],
        b'S' => [0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110],
        b'T' => [0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100],
        b'U' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        b'V' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100],
        b'W' => [0b10001, 0b10001, 0b10001, 0b10101, 0b10101, 0b11011, 0b10001],
        b'X' => [0b10001, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b10001],
        b'Y' => [0b10001, 0b10001, 0b01010, 0b00100, 0b00100, 0b00100, 0b00100],
        b'Z' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b11111],
        b'.' => [0, 0, 0, 0, 0, 0b01100, 0b01100],
        b'/' => [0b00001, 0b00010, 0b00010, 0b00100, 0b01000, 0b01000, 0b10000],
        b'%' => [0b11000, 0b11001, 0b00010, 0b00100, 0b01000, 0b10011, 0b00011],
        b'-' => [0, 0, 0, 0b11111, 0, 0, 0],
        // For the settings menu (menu.rs).
        b'>' => [0b01000, 0b00100, 0b00010, 0b00001, 0b00010, 0b00100, 0b01000],
        b'<' => [0b00010, 0b00100, 0b01000, 0b10000, 0b01000, 0b00100, 0b00010],
        b'*' => [0, 0b00100, 0b10101, 0b01110, 0b10101, 0b00100, 0],
        b':' => [0, 0b01100, 0b01100, 0, 0b01100, 0b01100, 0],
        b'_' => [0, 0, 0, 0, 0, 0, 0b11111],
        b'=' => [0, 0, 0b11111, 0, 0b11111, 0, 0],
        b'(' => [0b00010, 0b00100, 0b01000, 0b01000, 0b01000, 0b00100, 0b00010],
        b')' => [0b01000, 0b00100, 0b00010, 0b00010, 0b00010, 0b00100, 0b01000],
        b'+' => [0, 0b00100, 0b00100, 0b11111, 0b00100, 0b00100, 0],
        b',' => [0, 0, 0, 0, 0b01100, 0b00100, 0b01000],
        b'!' => [0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0, 0b00100],
        b'?' => [0b01110, 0b10001, 0b00001, 0b00010, 0b00100, 0, 0b00100],
        b' ' => [0; 7],
        _ => [0b11111, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b11111],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A picture of a canvas where pictures are asked for (`FRUKI_MOTOR_TEST_PICTURES`: the folder they go to); nothing otherwise.
    fn picture(name: &str, canvas: &Canvas) {
        let Some(folder) = std::env::var_os("FRUKI_MOTOR_TEST_PICTURES") else { return };
        let rgb: Vec<u8> = canvas.pixels().chunks_exact(4).flat_map(|px| [px[2], px[1], px[0]]).collect();
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(std::path::Path::new(&folder).join(name), crate::render::pictures::png([canvas.width, canvas.height], &rgb)).unwrap();
    }

    /// The columns with something drawn on `ground`: the first, and the one after the last.
    fn drawn(canvas: &Canvas, ground: Rgb) -> (u32, u32) {
        let columns: Vec<u32> = (0..canvas.width).filter(|&x| (0..canvas.height).any(|y| canvas.pixel(x, y) != ground)).collect();
        (columns[0], columns[columns.len() - 1] + 1)
    }

    #[test]
    fn the_panels_are_drawn_in_inter_and_its_heavier_cut_is_its_own() {
        assert!(inter(), "Windows did not take Inter");
        let name = |bold| String::from_utf16_lossy(&host_face(UI, bold).0).trim_end_matches('\0').to_owned();
        assert_eq!((name(false).as_str(), name(true).as_str()), ("Inter", "Inter SemiBold"));
        assert!(!host_face(UI, false).1 && !host_face(UI, true).1);
        assert_eq!(ui_family(false).map(|(name, weight)| (String::from_utf16_lossy(name), weight)), Some(("Inter\0".to_owned(), FW_NORMAL)));
        assert_eq!(ui_family(true).map(|(_, weight)| weight), Some(FW_SEMIBOLD));
        // What is drawn is each cut itself: a nought is 1292 of the em's 2048 wide in Regular and 1351 in SemiBold. (Regular made thicker by
        // Windows would be a pixel wider, not a twentieth.)
        let mut canvas = Canvas::new(8, 8).unwrap();
        let [regular, strong] = [false, true].map(|bold| canvas.text_width("0000000000", Face::ui(256, bold)) as f32 / 2560.0 * 2048.0);
        assert!((regular - 1292.0).abs() < 12.0 && (strong - 1351.0).abs() < 12.0, "{regular} {strong}");
        // Where Windows has no such face (Inter not taken: Wine), the next of the list is drawn, bold as it was, and nothing fails.
        let (name, stand_in) = installed(&["A face nobody has", UI_BEFORE[0], UI_BEFORE[1]]);
        assert!(stand_in && ["Bahnschrift\0", "Tahoma\0"].contains(&String::from_utf16_lossy(&name).as_str()));
        assert_eq!((weight_of(UI, true, true), weight_of(UI, false, true), weight_of(MONO, true, false)), (FW_BOLD, FW_NORMAL, FW_BOLD));
    }

    #[test]
    fn a_number_that_changes_moves_nothing_beside_it() {
        let mut canvas = Canvas::new(320, 64).unwrap();
        let (black, white) = ((0, 0, 0), (255, 255, 255));
        for face in [Face::ui(13, false), Face::ui(13, true), Face::ui(22, true)] {
            // As a text the two are not as wide as each other; as figures they are, whatever the figures.
            assert_ne!(canvas.text_width("111.1 fps", face), canvas.text_width("444.4 fps", face), "{face:?}");
            let wide = canvas.figures_width("111.1 fps", face);
            assert_eq!([canvas.figures_width("444.4 fps", face), canvas.figures_width("908.7 fps", face)], [wide; 2], "{face:?}");
            // Drawn: the bar after the number stays where it is, from the left and from the right. (As a text it does not.)
            let bar = |canvas: &mut Canvas, text: &str, figures: bool, from_right: bool| {
                canvas.clear(black);
                let x = if from_right { 300 } else { 10 };
                match (figures, from_right) {
                    (true, _) => _ = canvas.figures(x, 10, text, face, white, 0, from_right),
                    (false, false) => canvas.text(x, 10, text, face, white, 0),
                    (false, true) => canvas.text_right(x, 10, text, face, white, 0),
                }
                drawn(canvas, black)
            };
            assert_eq!(bar(&mut canvas, "111.1|", true, false).1, bar(&mut canvas, "444.4|", true, false).1, "{face:?}");
            assert_eq!(bar(&mut canvas, "111.1|", true, true).1, bar(&mut canvas, "444.4|", true, true).1, "{face:?}");
            assert_ne!(bar(&mut canvas, "111.1|", false, false).1, bar(&mut canvas, "444.4|", false, false).1, "{face:?}");
            // And it is as wide as it says, and ends where it is told to.
            let (from, to) = bar(&mut canvas, "888.8", true, true);
            assert!(to <= 300 && from as i32 >= 300 - canvas.figures_width("888.8", face), "{face:?} {from} {to}");
        }
        assert_eq!((canvas.figures_width("", Face::ui(13, false)), canvas.figures(10, 10, "", Face::ui(13, false), white, 0, false)), (0, 0));
    }

    /// What a shape must be, every pixel of it looked at.
    #[allow(clippy::too_many_arguments)]
    fn slowly(canvas: &mut Canvas, rect: Rect, radius: f32, top: Rgb, bottom: Rgb, run: f32, alpha: f32, line: Option<f32>) {
        let shape = Round::of(rect, radius);
        let down = ((rect.3 - rect.1) * run).max(1.0);
        let (buf, w, h) = canvas.raw();
        for y in 0..h {
            for x in 0..w {
                let at = (y * w + x) * 4;
                over(&mut buf[at..at + 4], mix(top, bottom, (y as f32 + 0.5 - rect.1) / down), shape.cover(x as i32, y as i32, line) * alpha);
            }
        }
    }

    #[test]
    fn a_large_shape_is_drawn_as_if_every_pixel_of_it_were_looked_at() {
        #[rustfmt::skip]
        let cases: [(Rect, f32); 8] = [
            ((10.0, 8.0, 150.0, 90.0), 16.0), ((10.3, 8.6, 149.5, 90.2), 12.0), ((-20.0, -10.0, 100.0, 60.0), 24.0), ((30.0, 30.0, 70.0, 52.0), 11.0),
            ((5.0, 5.0, 9.0, 60.0), 2.0), ((40.0, 20.0, 200.0, 140.0), 0.0), ((0.0, 0.0, 160.0, 100.0), 16.0), ((60.0, 40.0, 61.0, 41.0), 8.0),
        ];
        for (rect, radius) in cases {
            for alpha in [1.0, 0.6] {
                let (mut fast, mut slow) = (Canvas::new(160, 100).unwrap(), Canvas::new(160, 100).unwrap());
                fast.clear((96, 96, 96));
                slow.clear((96, 96, 96));
                fast.round_down(rect, radius, look::GLASS_TOP, look::GLASS, look::GLASS_RUN, alpha);
                slowly(&mut slow, rect, radius, look::GLASS_TOP, look::GLASS, look::GLASS_RUN, alpha, None);
                assert!(fast.pixels() == slow.pixels(), "filled: {rect:?} {radius} {alpha}");
                for line in [1.0, 2.0, 5.5] {
                    fast.rim(rect, radius, look::ACCENT, alpha, line);
                    slowly(&mut slow, rect, radius, look::ACCENT, look::ACCENT, 1.0, alpha, Some(line));
                    assert!(fast.pixels() == slow.pixels(), "its outline: {rect:?} {radius} {alpha} {line}");
                }
            }
        }
    }

    #[test]
    fn the_shapes_are_the_looks() {
        let mut canvas = Canvas::new(200, 120).unwrap();
        // Glass: lighter at the top, its own colour from two fifths down, the border on its edge and the light under it between the corners.
        canvas.clear((96, 96, 96));
        canvas.glass((0.0, 0.0, 200.0, 120.0), 16.0);
        let near = |a: Rgb, b: Rgb| a.0.abs_diff(b.0) <= 2 && a.1.abs_diff(b.1) <= 2 && a.2.abs_diff(b.2) <= 2;
        assert_eq!((canvas.pixel(0, 0), canvas.pixel(199, 119)), ((96, 96, 96), (96, 96, 96)), "nothing outside a corner");
        assert_eq!([canvas.pixel(100, 60), canvas.pixel(100, 118), canvas.pixel(2, 60)], [look::GLASS; 3]);
        assert!(near(canvas.pixel(100, 2), look::GLASS_TOP), "{:?}", canvas.pixel(100, 2));
        assert!(near(canvas.pixel(100, 119), look::GLASS_BORDER_ON_GLASS) && near(canvas.pixel(0, 60), look::GLASS_BORDER_ON_GLASS) && near(canvas.pixel(199, 60), look::GLASS_BORDER_ON_GLASS));
        let (top, light) = (canvas.pixel(100, 0), canvas.pixel(100, 1));
        assert!(top.2 > 120 && light.0 > look::GLASS_TOP.0 + 40 && canvas.pixel(8, 1) != light, "{top:?} {light:?}");
        // A switch: its knob at the left on the track's grey when off, at the right on the accent when on, a ring around it there.
        for (on, knob, track, colour) in [(0.0, 21, 39, look::TRACK), (1.0, 39, 21, look::ACCENT)] {
            canvas.clear(look::GLASS);
            canvas.switch((10.0, 10.0), 1.0, on);
            assert_eq!((canvas.pixel(knob, 21), canvas.pixel(track, 21), canvas.pixel(5, 5)), (look::KNOB, colour, look::GLASS), "{on}");
        }
        let ring = canvas.pixel(39, 12);
        assert!(ring.0.abs_diff(look::KNOB_RING.0) <= 4 && ring.1.abs_diff(look::KNOB_RING.1) <= 4, "{ring:?}");
        // A slider: the accent up to its knob, the track after it. A row chosen: its fill, and the mark at its left.
        canvas.clear(look::GLASS);
        canvas.slider((10.0, 190.0, 60.0), 1.0, 0.5);
        assert_eq!([canvas.pixel(40, 60), canvas.pixel(100, 60), canvas.pixel(160, 60), canvas.pixel(100, 50)], [look::ACCENT, look::KNOB, look::TRACK, look::GLASS]);
        canvas.clear(look::GLASS);
        canvas.chosen_row((10.0, 10.0, 190.0, 54.0), 1.0);
        assert_eq!([canvas.pixel(11, 32), canvas.pixel(100, 32), canvas.pixel(11, 14), canvas.pixel(10, 10)], [look::ACCENT, look::SELECTION, look::SELECTION, look::GLASS]);
        // The first button is silver from white down, and nothing of it is seen through.
        canvas.first_button((10.0, 60.0, 130.0, 96.0));
        assert!(near(canvas.pixel(70, 60), look::PRIMARY_TOP) && near(canvas.pixel(70, 95), look::PRIMARY_BOTTOM));
        // The chosen tab's pill is what the look says it is over glass.
        canvas.clear(look::GLASS);
        canvas.chosen_pill((10.0, 10.0, 110.0, 42.0));
        assert!(near(canvas.pixel(60, 26), look::PILL_ON_GLASS) && !look::seen_through(canvas.pixel(60, 26)), "{:?}", canvas.pixel(60, 26));
    }

    #[test]
    fn the_shapes_are_drawn_alike_on_texels_that_are_not_this_canvas() {
        let mut canvas = Canvas::new(64, 40).unwrap();
        canvas.clear(look::GLASS);
        let [r, g, b] = look::rgb(look::GLASS).map(u32::from);
        let mut texels = vec![r << 16 | g << 8 | b; 64 * 40];
        canvas.switch((8.0, 8.0), 1.0, 1.0);
        canvas.signature((2.0, 2.0), 30.0, None);
        let mut other = Texels::of(&mut texels, [64, 40]).unwrap();
        other.switch((8.0, 8.0), 1.0, 1.0);
        other.signature((2.0, 2.0), 30.0, None);
        assert!(canvas.pixels().chunks_exact(4).zip(&texels).all(|(px, t)| u32::from_le_bytes([px[0], px[1], px[2], 0]) == t & 0xff_ffff));
        assert!(texels.iter().any(|t| t & 0xff_ffff != r << 16 | g << 8 | b));
        assert!(Texels::of(&mut texels, [63, 40]).is_none());
    }

    #[test]
    fn the_signature_is_the_slanted_f_in_two_colours() {
        let (high, black) = (184.0, (0, 0, 0));
        assert_eq!(signature_width(high), 168.0);
        let mut canvas = Canvas::new(176, 192).unwrap();
        canvas.clear(black);
        canvas.signature((4.0, 4.0), high, None);
        // The upper arm and the foot in green, the lower arm in amber; right of the foot, and between the arms, nothing.
        assert_eq!([canvas.pixel(100, 20), canvas.pixel(20, 180), canvas.pixel(100, 96)], [look::SIGNATURE, look::SIGNATURE, look::SIGNATURE_SECOND]);
        assert_eq!([canvas.pixel(5, 5), canvas.pixel(120, 180), canvas.pixel(120, 60)], [black; 3]);
        // Its sides are where its width says.
        let (from, to) = drawn(&canvas, black);
        assert!(from.abs_diff(4) <= 1 && to.abs_diff(172) <= 1, "{from} {to}");
        // The name ends where it says, and nothing of the R's eye is filled.
        let mut name = Canvas::new(720, 192).unwrap();
        name.clear(black);
        let wide = name.brand_name((4.0, 4.0), high);
        let (from, to) = drawn(&name, black);
        assert!(from.abs_diff(4) <= 1 && to.abs_diff(4 + wide as u32) <= 1, "{from} {to} {wide}");
        assert_eq!(name.pixel(250, 64), black);
    }

    #[test]
    fn a_frame_of_glass_goes_around_a_panel_and_leaves_its_middle() {
        let [w, h] = [120u32, 80];
        let [r, g, b] = look::rgb(look::GLASS).map(u32::from);
        let at = |texels: &[u32], x: u32, y: u32| texels[(y * w + x) as usize];
        let colour = |t: u32| ((t >> 16 & 255) as u8, (t >> 8 & 255) as u8, (t & 255) as u8);
        let near = |a: Rgb, b: Rgb| a.0.abs_diff(b.0) <= 1 && a.1.abs_diff(b.1) <= 1 && a.2.abs_diff(b.2) <= 1;
        // A panel that covers all it lies on.
        let ground = 0xff00_0000 | r << 16 | g << 8 | b;
        let mut texels = vec![ground; (w * h) as usize];
        glass_frame(&mut texels, [w, h], 16.0, true);
        assert_eq!([at(&texels, 0, 0), at(&texels, 119, 0), at(&texels, 0, 79), at(&texels, 119, 79)], [0; 4], "nothing outside its corners");
        assert_eq!([at(&texels, 60, 40), at(&texels, 60, 2), at(&texels, 1, 40), at(&texels, 118, 40), at(&texels, 60, 78)], [ground; 5]);
        for (x, y) in [(60, 0), (0, 40), (119, 40), (60, 79)] {
            assert!(at(&texels, x, y) >> 24 == 255 && near(colour(at(&texels, x, y)), look::GLASS_BORDER_ON_GLASS), "{x} {y}: {:08x}", at(&texels, x, y));
        }
        assert!(near(colour(at(&texels, 60, 1)), look::GLASS_BORDER_LIGHT_ON_GLASS) && at(&texels, 8, 1) != at(&texels, 60, 1));
        let corner = at(&texels, 4, 4) >> 24;
        assert!(corner > 0 && corner < 255, "{corner}");
        // Its colours stay multiplied by what it covers: no part of a texel is more than that.
        assert!(texels.iter().all(|t| [16, 8, 0].iter().all(|shift| t >> shift & 255 <= t >> 24)));
        // One that lets half of the picture through: its border covers more than it does, and without one only the corners are cut.
        let half = 128 << 24 | (r * 128 / 255) << 16 | (g * 128 / 255) << 8 | b * 128 / 255;
        let mut texels = vec![half; (w * h) as usize];
        glass_frame(&mut texels, [w, h], 16.0, true);
        assert_eq!((at(&texels, 60, 0) >> 24, at(&texels, 60, 40), at(&texels, 0, 0)), (204, half, 0));
        let mut texels = vec![half; (w * h) as usize];
        glass_frame(&mut texels, [w, h], 16.0, false);
        assert_eq!((at(&texels, 60, 0), at(&texels, 0, 40), at(&texels, 60, 1), at(&texels, 0, 0)), (half, half, half, 0));
        // And the menu's own picture, which is not multiplied: only what its corners cover changes.
        let mut px = vec![[10, 20, 30, 200]; (w * h) as usize];
        round_out(&mut px, (w, h), 16.0);
        let at = |x: u32, y: u32| px[(y * w + x) as usize];
        assert_eq!([at(0, 0), at(119, 79), at(60, 0), at(60, 40), at(0, 40)], [[10, 20, 30, 0], [10, 20, 30, 0], [10, 20, 30, 200], [10, 20, 30, 200], [10, 20, 30, 200]]);
        assert!(at(4, 4)[3] > 0 && at(4, 4)[3] < 200);
    }

    /// A page as `panels/paint.rs` paints it (the figures' sheet has texels of the same kind) gets the look's corners and border from
    /// [`glass_frame`], once it is painted. With `FRUKI_MOTOR_TEST_PICTURES`: `look-page.png`, over a grey that stands for the game.
    #[test]
    fn a_page_that_is_not_drawn_on_this_canvas_gets_the_frame() {
        use crate::panels::page::{ACCENT, How, Page, QUIET, TEXT};
        let mut page = Page::wide(30.0);
        page.more(11.0);
        page.words([1.5, 1.2], [20.0, 2.0], "Fruki", How::of(TEXT).em(1.5).bold());
        page.words([1.5, 4.2], [27.0, 1.5], "Una página sencilla, con las esquinas y el borde de cristal.", How::of(QUIET));
        page.fill([1.5, 7.5], [8.0, 0.4], ACCENT);
        let ([w, h], mut texels) = crate::panels::paint::paint(&page, 16.0).unwrap();
        let before = texels.clone();
        glass_frame(&mut texels, [w, h], 16.0, true);
        let at = |texels: &[u32], x: u32, y: u32| texels[(y * w + x) as usize];
        assert_eq!((at(&texels, 0, 0), at(&texels, w - 1, h - 1), at(&texels, 3, 3)), (0, 0, 0), "the corners are the look's, rounder than the page's were");
        assert_ne!(at(&before, 3, 3), 0);
        assert!(at(&texels, w / 2, 0) >> 24 > at(&texels, w / 2, h / 2) >> 24, "the border covers more than the page does");
        assert_eq!(at(&texels, w / 2, h / 2), at(&before, w / 2, h / 2));
        let Some(folder) = std::env::var_os("FRUKI_MOTOR_TEST_PICTURES") else { return };
        let rgb: Vec<u8> = texels.iter().flat_map(|t| [16, 8, 0].map(|shift| ((t >> shift & 255) + 96 * (255 - (t >> 24)) / 255) as u8)).collect();
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(std::path::Path::new(&folder).join("look-page.png"), crate::render::pictures::png([w, h], &rgb)).unwrap();
    }

    /// Words on the sheet, in its units: where their left end (or their right one) and their middle line are. How wide they are.
    #[allow(clippy::too_many_arguments)]
    fn words(canvas: &mut Canvas, u: f32, (x, mid): (f32, f32), text: &str, size: f32, bold: bool, colour: Rgb, from_right: bool) -> f32 {
        let face = Face::ui((size * u).round() as u32, bold);
        canvas.text_mid((x * u).round() as i32, (mid * u).round() as i32, text, face, colour, from_right) as f32 / u
    }

    /// A number on the sheet, every figure in its cell: its right end and its middle line.
    fn number(canvas: &mut Canvas, u: f32, (right, mid): (f32, f32), text: &str, size: f32, bold: bool, colour: Rgb) {
        let face = Face::ui((size * u).round() as u32, bold);
        let high = canvas.text_size(text, face).1;
        canvas.figures((right * u).round() as i32, (mid * u).round() as i32 - high / 2, text, face, colour, 0, true);
    }

    /// The look on one sheet, `u` pixels to its unit: what a panel is drawn with, as a panel has it.
    fn sheet(u: f32) -> Canvas {
        let mut c = Canvas::new((1240.0 * u) as u32, (900.0 * u) as u32).unwrap();
        c.clear((96, 96, 96));
        let r = |x0: f32, y0: f32, x1: f32, y1: f32| (x0 * u, y0 * u, x1 * u, y1 * u);
        c.glass(r(24.0, 24.0, 1216.0, 876.0), 16.0 * u);

        // Its head: the signature, a title, whose it is.
        c.signature((48.0 * u, 46.0 * u), 28.0 * u, None);
        words(&mut c, u, (48.0 + signature_width(28.0) + 14.0, 60.0), "Ajustes", 24.0, true, look::TEXT_MAIN, false);
        words(&mut c, u, (1192.0, 60.0), "FRUKI", 12.0, true, look::TEXT_THIRD, true);

        // Tabs: the chosen one in its pill.
        let mut x = 48.0;
        for (i, tab) in ["Gráficos", "Pantalla", "Sonido", "Mandos", "Avanzado"].into_iter().enumerate() {
            let wide = c.text_width(tab, Face::ui((14.0 * u).round() as u32, i == 0)) as f32 / u;
            if i == 0 {
                c.chosen_pill(r(x, 92.0, x + wide + 32.0, 124.0));
            }
            words(&mut c, u, (x + 16.0, 108.0), tab, 14.0, i == 0, if i == 0 { look::TEXT_MAIN } else { look::TEXT_SECOND }, false);
            x += wide + 36.0;
        }
        c.separator(48.0 * u, 1192.0 * u, (136.0 * u).round());

        // Rows, the second chosen: switches, sliders, how far something is.
        let rows = ["Sincronización vertical", "Generación de fotogramas", "Escala de resolución", "Nitidez", "HDR", "Compilando sombreadores"];
        for (i, name) in rows.into_iter().enumerate() {
            let top = 148.0 + 44.0 * i as f32;
            let mid = top + 22.0;
            if i == 1 {
                c.chosen_row(r(48.0, top, 620.0, top + 44.0), u);
            } else if i > 2 {
                c.separator(64.0 * u, 604.0 * u, (top * u).round());
            }
            words(&mut c, u, (64.0, mid), name, 15.0, i == 1, look::TEXT_MAIN, false);
            match i {
                0 | 1 | 4 => c.switch((564.0 * u, (mid - 11.0) * u), u, [1.0, 0.0, 0.0, 0.0, 0.5][i]),
                2 | 3 => {
                    c.slider((340.0 * u, 540.0 * u, mid * u), u, if i == 2 { 0.72 } else { 0.0 });
                    number(&mut c, u, (604.0, mid), if i == 2 { "72 %" } else { "0 %" }, 14.0, false, look::TEXT_SECOND);
                }
                _ => {
                    c.progress((300.0 * u, 500.0 * u, mid * u), u, 0.43);
                    number(&mut c, u, (604.0, mid), "1284 / 3020", 13.0, false, look::TEXT_SECOND);
                }
            }
        }

        // Buttons: the first, another, and one the keys are on.
        let buttons = [("Aplicar", 48.0, 168.0), ("Restablecer", 184.0, 320.0), ("Cerrar", 344.0, 464.0)];
        for (i, (name, x0, x1)) in buttons.into_iter().enumerate() {
            let (rect, face) = (r(x0, 436.0, x1, 472.0), Face::ui((14.0 * u).round() as u32, true));
            if i == 0 { c.first_button(rect) } else { c.button(rect) }
            if i == 2 {
                c.focus(rect, 18.0 * u, u);
            }
            let wide = c.text_width(name, face) as f32 / u;
            words(&mut c, u, ((x0 + x1 - wide) / 2.0, 454.0), name, 14.0, true, if i == 0 { look::ON_PRIMARY } else { look::TEXT_MAIN }, false);
        }

        // What state something is in.
        let mut x = 54.0;
        for (colour, text) in [(look::ACCENT, "Activo"), (look::WARNING, "Caché de otra versión"), (look::ERROR, "Dispositivo perdido")] {
            c.dot((x * u, 506.0 * u), 8.0 * u, colour);
            x += 12.0 + words(&mut c, u, (x + 12.0, 506.0), text, 13.0, false, look::TEXT_SECOND, false) + 28.0;
        }

        // The colours, by their names.
        #[rustfmt::skip]
        let colours = [
            ("GLASS", look::GLASS), ("GLASS_TOP", look::GLASS_TOP), ("GLASS_LOW", look::GLASS_LOW), ("SELECTION", look::SELECTION), ("SEPARATOR", look::SEPARATOR),
            ("TRACK", look::TRACK), ("CONTROL_RIM", look::CONTROL_RIM), ("ACCENT", look::ACCENT), ("ACCENT_DEEP", look::ACCENT_DEEP), ("TEXT_MAIN", look::TEXT_MAIN),
            ("TEXT_SECOND", look::TEXT_SECOND), ("TEXT_THIRD", look::TEXT_THIRD), ("WARNING", look::WARNING), ("ERROR", look::ERROR), ("PRIMARY_TOP", look::PRIMARY_TOP),
            ("PRIMARY_BOTTOM", look::PRIMARY_BOTTOM), ("ON_PRIMARY", look::ON_PRIMARY), ("KNOB_RING", look::KNOB_RING), ("BORDER on glass", look::GLASS_BORDER_ON_GLASS), ("PILL on glass", look::PILL_ON_GLASS),
        ];
        for (i, (name, colour)) in colours.into_iter().enumerate() {
            let (x, y) = (660.0 + 107.0 * (i % 5) as f32, 148.0 + 62.0 * (i / 5) as f32);
            c.round_down(r(x, y, x + 98.0, y + 32.0), 8.0 * u, colour, colour, 1.0, 1.0);
            c.rim(r(x, y, x + 98.0, y + 32.0), 8.0 * u, look::CONTROL_RIM, 0.5, 1.0);
            words(&mut c, u, (x + 1.0, y + 43.0), name, 10.0, false, look::TEXT_THIRD, false);
        }

        // The signature at its sizes: at all of them.
        let mut x = 660.0;
        for high in [14.0, 20.0, 24.0, 32.0, 48.0, 96.0f32] {
            c.signature((x * u, (506.0 - high) * u), high * u, None);
            words(&mut c, u, (x, 518.0), &format!("{high}"), 10.0, false, look::TEXT_THIRD, false);
            x += signature_width(high) + 22.0;
        }
        c.separator(48.0 * u, 1192.0 * u, (536.0 * u).round());

        // Inter at the sizes a panel has, in both cuts; and the three texts on glass and on a chosen row.
        let mut y = 552.0;
        for size in [12.0, 13.0, 14.0, 16.0, 20.0f32] {
            for bold in [false, true] {
                words(&mut c, u, (48.0, y + size * 0.75), "Resolución 2560 × 1440 · DLSS Calidad · 0123456789", size, bold, look::TEXT_MAIN, false);
                y += (size * 1.5).round();
            }
        }
        c.chosen_row(r(48.0, 820.0, 620.0, 864.0), u);
        for (at, top) in [(64.0, 798.0), (64.0, 842.0)] {
            let mut x = at;
            for (text, colour) in [("Texto principal", look::TEXT_MAIN), ("Texto secundario", look::TEXT_SECOND), ("Texto terciario", look::TEXT_THIRD), ("Acento", look::ACCENT)] {
                x += words(&mut c, u, (x, top), text, 13.0, false, colour, false) + 24.0;
            }
        }

        // Two readings one over the other: as a text what follows the figures moves; as figures nothing does.
        let strong = Face::ui((26.0 * u).round() as u32, true);
        words(&mut c, u, (700.0, 558.0), "text(): 111.1 fps sobre 444.4 fps", 12.0, false, look::TEXT_THIRD, false);
        words(&mut c, u, (700.0, 640.0), "figures(): 111.1 fps sobre 444.4 fps", 12.0, false, look::TEXT_THIRD, false);
        for (reading, colour) in [("444.4 fps", look::ERROR), ("111.1 fps", look::ACCENT)] {
            c.text((700.0 * u) as i32, (572.0 * u) as i32, reading, strong, colour, 0);
            c.figures((700.0 * u) as i32, (654.0 * u) as i32, reading, strong, colour, 0, false);
        }
        // And a column of them as the monitor has it.
        for (i, (name, first, second)) in [("FPS", "144.0", "111.1"), ("Fotograma", "6.9 ms", "11.1 ms"), ("GPU", "71 %", "100 %"), ("VRAM", "7412 MB", "811 MB")].into_iter().enumerate() {
            let mid = 730.0 + 28.0 * i as f32;
            words(&mut c, u, (700.0, mid), name, 13.0, false, look::TEXT_SECOND, false);
            number(&mut c, u, (900.0, mid), first, 13.0, true, look::TEXT_MAIN);
            number(&mut c, u, (1020.0, mid), second, 13.0, true, look::TEXT_MAIN);
            if i > 0 {
                c.separator(700.0 * u, 1020.0 * u, ((mid - 14.0) * u).round());
            }
        }
        c
    }

    /// The look on a sheet, to be looked at: with `FRUKI_MOTOR_TEST_PICTURES=<folder>` it is written there, as `look-1080.png` (a pixel to the
    /// unit) and `look-2160.png` (two).
    #[test]
    fn the_look_on_a_sheet() {
        for (name, u) in [("look-1080.png", 1.0), ("look-2160.png", 2.0)] {
            let canvas = sheet(u);
            let at = |x: f32, y: f32| canvas.pixel((x * u) as u32, (y * u) as u32);
            assert_eq!((at(2.0, 2.0), at(30.0, 870.0), at(330.0, 214.0)), ((96, 96, 96), look::GLASS, look::SELECTION), "{name}");
            picture(name, &canvas);
        }
    }
}
