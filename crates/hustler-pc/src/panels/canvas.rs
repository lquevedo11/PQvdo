// LarpSandwich's own F9 painter, as in its v0.8.0.
// Ported from the author's own panel (crates/darner-gpu/src/host/blend.rs, their Darner branch).
//! Our F3 panel as the user drew it: two translucent bars over the picture, Windows'
//! own fonts (Segoe UI, and a narrow Bahnschrift where asked for, smoothed), drawn into a premultiplied RGBA picture on the processor and
//! blended over the swap chain's buffer by a small pixel program (the panel of `hud.rs` used to
//! be copied over the picture, which cannot be translucent).

use std::cell::RefCell;

/// How much larger the figures (Bahnschrift) are drawn than the size asked.
pub(crate) const FIGURES: f32 = 1.18;

/// A premultiplied RGBA picture (bytes R, G, B, A).
pub(crate) struct Canvas {
    pub w: u32,
    pub h: u32,
    pub px: Vec<u8>,
    /// The face of the texts from here on.
    pub face: Face,
    /// The layout's scale (pixels a reference unit): figures up to 21 units are drawn larger.
    pub k: f32,
}

/// A text's face: Segoe UI, or Windows' own Bahnschrift, semibold and a little narrow (Segoe UI
/// where Windows has not got it).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) enum Face {
    #[default]
    Plain,
    Names,
}

impl Face {
    /// The name Windows knows it by, and gives back.
    fn name(self) -> &'static str {
        match self {
            // LarpSandwich: the launcher's font (Bahnschrift) for body text too, in place of Verdana.
            Face::Plain => "Bahnschrift",
            Face::Names => "Bahnschrift SemiBold Condensed",
        }
    }
}

/// Horizontal placement of a text.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Align {
    Left,
    Right,
}

impl Canvas {
    pub fn new(w: u32, h: u32) -> Canvas {
        Canvas {
            w,
            h,
            px: vec![0; (w * h * 4) as usize],
            face: Face::Plain,
            k: 1.0,
        }
    }

    /// `color` at `alpha` over what is there, at one pixel.
    fn put(&mut self, x: i32, y: i32, [r, g, b]: [u8; 3], alpha: f32) {
        if x < 0 || y < 0 || x >= self.w as i32 || y >= self.h as i32 || alpha <= 0.0 {
            return;
        }
        let a = alpha.min(1.0);
        let i = ((y as u32 * self.w + x as u32) * 4) as usize;
        let keep = 1.0 - a;
        let p = &mut self.px[i..i + 4];
        p[0] = (f32::from(r) * a + f32::from(p[0]) * keep).round() as u8;
        p[1] = (f32::from(g) * a + f32::from(p[1]) * keep).round() as u8;
        p[2] = (f32::from(b) * a + f32::from(p[2]) * keep).round() as u8;
        p[3] = (255.0 * a + f32::from(p[3]) * keep).round() as u8;
    }

    /// Signed distance inside a rounded box `[x0, y0, x0+w, y0+h]` with corner `r`.
    /// Negative values are inside; returns `0..1` anti-aliased coverage.
    #[inline]
    fn rbox_cov(px: f32, py: f32, x0: f32, y0: f32, w: f32, h: f32, r: f32) -> f32 {
        let r = r.min(w * 0.5).min(h * 0.5).max(0.0);
        let cx = x0 + w * 0.5;
        let cy = y0 + h * 0.5;
        let qx = (px - cx).abs() - (w * 0.5 - r);
        let qy = (py - cy).abs() - (h * 0.5 - r);
        let outside = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
        let inside = qx.max(qy).min(0.0);
        let dist = outside + inside - r;
        (0.5 - dist).clamp(0.0, 1.0)
    }

    /// Solid vertical-gradient rounded rectangle `[x, y, w, h]`.
    #[allow(clippy::too_many_arguments)]
    pub fn rounded_vgrad(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r: f32,
        top: [u8; 3],
        bottom: [u8; 3],
        alpha: f32,
    ) {
        let xi0 = (x.floor() as i32 - 1).max(0);
        let yi0 = (y.floor() as i32 - 1).max(0);
        let xi1 = ((x + w).ceil() as i32 + 1).min(self.w as i32);
        let yi1 = ((y + h).ceil() as i32 + 1).min(self.h as i32);
        let denom = h.max(1.0);
        for py_i in yi0..yi1 {
            let py = py_i as f32 + 0.5;
            let t = ((py - y) / denom).clamp(0.0, 1.0);
            let col = [
                (f32::from(top[0]) + (f32::from(bottom[0]) - f32::from(top[0])) * t).round() as u8,
                (f32::from(top[1]) + (f32::from(bottom[1]) - f32::from(top[1])) * t).round() as u8,
                (f32::from(top[2]) + (f32::from(bottom[2]) - f32::from(top[2])) * t).round() as u8,
            ];
            for px_i in xi0..xi1 {
                let cov = Self::rbox_cov(px_i as f32 + 0.5, py, x, y, w, h, r);
                if cov > 0.0 {
                    self.put(px_i, py_i, col, alpha * cov);
                }
            }
        }
    }

    /// Solid rounded rectangle `[x, y, w, h]`.
    pub fn rounded_rect(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, color: [u8; 3], alpha: f32) {
        self.rounded_vgrad(x, y, w, h, r, color, color, alpha);
    }

    /// 1 px border around a rounded rectangle `[x, y, w, h]`.
    pub fn rounded_stroke(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, color: [u8; 3], alpha: f32) {
        let xi0 = (x.floor() as i32 - 1).max(0);
        let yi0 = (y.floor() as i32 - 1).max(0);
        let xi1 = ((x + w).ceil() as i32 + 1).min(self.w as i32);
        let yi1 = ((y + h).ceil() as i32 + 1).min(self.h as i32);
        for py_i in yi0..yi1 {
            let py = py_i as f32 + 0.5;
            for px_i in xi0..xi1 {
                let px = px_i as f32 + 0.5;
                let outer = Self::rbox_cov(px, py, x, y, w, h, r);
                let inner = Self::rbox_cov(px, py, x + 1.0, y + 1.0, (w - 2.0).max(0.0), (h - 2.0).max(0.0), (r - 1.0).max(0.0));
                let ring = (outer - inner).clamp(0.0, 1.0);
                if ring > 0.0 {
                    self.put(px_i, py_i, color, alpha * ring);
                }
            }
        }
    }

    /// Horizontal 3-stop sunset gradient clipped to the top `bar_h` pixels of rounded box `[x, y, w, h]`.
    #[allow(clippy::too_many_arguments)]
    pub fn top_accent_bar(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r: f32,
        bar_h: f32,
        c0: [u8; 3],
        c1: [u8; 3],
        c2: [u8; 3],
        alpha: f32,
    ) {
        let xi0 = (x.floor() as i32 - 1).max(0);
        let yi0 = (y.floor() as i32 - 1).max(0);
        let xi1 = ((x + w).ceil() as i32 + 1).min(self.w as i32);
        let yi1 = ((y + bar_h).ceil() as i32 + 1).min(self.h as i32);
        let denom = w.max(1.0);
        let lerp = |a: [u8; 3], b: [u8; 3], t: f32| -> [u8; 3] {
            [
                (f32::from(a[0]) + (f32::from(b[0]) - f32::from(a[0])) * t).round() as u8,
                (f32::from(a[1]) + (f32::from(b[1]) - f32::from(a[1])) * t).round() as u8,
                (f32::from(a[2]) + (f32::from(b[2]) - f32::from(a[2])) * t).round() as u8,
            ]
        };
        for py_i in yi0..yi1 {
            let py = py_i as f32 + 0.5;
            let bar_cov = ((y + bar_h) - py + 0.5).clamp(0.0, 1.0);
            if bar_cov <= 0.0 {
                continue;
            }
            for px_i in xi0..xi1 {
                let px = px_i as f32 + 0.5;
                let cov = Self::rbox_cov(px, py, x, y, w, h, r) * bar_cov;
                if cov > 0.0 {
                    let t = ((px - x) / denom).clamp(0.0, 1.0);
                    let col = if t < 0.5 { lerp(c0, c1, t * 2.0) } else { lerp(c1, c2, (t - 0.5) * 2.0) };
                    self.put(px_i, py_i, col, alpha * cov);
                }
            }
        }
    }

    /// Vertical gradient axis-aligned rectangle `[x, y, w, h]`.
    pub fn vgrad_rect(&mut self, x: f32, y: f32, w: f32, h: f32, top: [u8; 3], bottom: [u8; 3], alpha: f32) {
        let xi0 = x.floor().max(0.0) as i32;
        let yi0 = y.floor().max(0.0) as i32;
        let xi1 = (x + w).ceil().min(self.w as f32) as i32;
        let yi1 = (y + h).ceil().min(self.h as f32) as i32;
        let denom = h.max(1.0);
        for py_i in yi0..yi1 {
            let py = py_i as f32 + 0.5;
            let yc = ((py + 0.5).min(y + h) - (py - 0.5).max(y)).clamp(0.0, 1.0);
            let t = ((py - y) / denom).clamp(0.0, 1.0);
            let col = [
                (f32::from(top[0]) + (f32::from(bottom[0]) - f32::from(top[0])) * t).round() as u8,
                (f32::from(top[1]) + (f32::from(bottom[1]) - f32::from(top[1])) * t).round() as u8,
                (f32::from(top[2]) + (f32::from(bottom[2]) - f32::from(top[2])) * t).round() as u8,
            ];
            for px_i in xi0..xi1 {
                let px = px_i as f32 + 0.5;
                let xc = ((px + 0.5).min(x + w) - (px - 0.5).max(x)).clamp(0.0, 1.0);
                let cov = xc * yc;
                if cov > 0.0 {
                    self.put(px_i, py_i, col, alpha * cov);
                }
            }
        }
    }

    /// Solid axis-aligned rectangle `[x, y, w, h]`.
    pub fn fill_rect(&mut self, x: f32, y: f32, w: f32, h: f32, color: [u8; 3], alpha: f32) {
        self.vgrad_rect(x, y, w, h, color, color, alpha);
    }

    /// Horizontal divider line.
    pub fn hline(&mut self, x: f32, y: f32, w: f32, color: [u8; 3], alpha: f32) {
        self.fill_rect(x, y, w, 1.0, color, alpha);
    }

    /// Segmented progress bar clipped inside a rounded pill `[x, y, w, h]`.
    pub fn segmented_pill(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        segments: &[(f32, [u8; 3])],
        track: [u8; 3],
        track_alpha: f32,
        mark_frac: Option<f32>,
    ) {
        let r = h * 0.5;
        let xi0 = (x.floor() as i32 - 1).max(0);
        let yi0 = (y.floor() as i32 - 1).max(0);
        let xi1 = ((x + w).ceil() as i32 + 1).min(self.w as i32);
        let yi1 = ((y + h).ceil() as i32 + 1).min(self.h as i32);
        for py_i in yi0..yi1 {
            let py = py_i as f32 + 0.5;
            for px_i in xi0..xi1 {
                let px = px_i as f32 + 0.5;
                let cov = Self::rbox_cov(px, py, x, y, w, h, r);
                if cov <= 0.0 {
                    continue;
                }
                let fx = ((px - x) / w.max(1.0)).clamp(0.0, 1.0);
                let mut acc = 0.0f32;
                let mut seg_col = None;
                for &(frac, col) in segments {
                    if frac <= 0.0 {
                        continue;
                    }
                    let next = acc + frac;
                    if fx >= acc && fx < next {
                        seg_col = Some(col);
                        break;
                    }
                    acc = next;
                }
                match seg_col {
                    Some(col) => self.put(px_i, py_i, col, 0.95 * cov),
                    None => self.put(px_i, py_i, track, track_alpha * cov),
                }
            }
        }
        if let Some(mf) = mark_frac {
            let mx = x + w * mf.clamp(0.0, 1.0);
            self.fill_rect((mx - 1.0).max(x), y - 2.0, 2.0, h + 4.0, [255, 255, 255], 0.92);
        }
    }

    /// Resolves cached rasterization `(w, h, mask)` and Bahnschrift vertical offset for `text`.
    fn resolve_text(
        &self,
        size: f32,
        weight: i32,
        text: &str,
    ) -> Option<(std::rc::Rc<(u32, u32, Vec<u8>)>, f32)> {
        // (Bahnschrift's condensed figures look smaller than Verdana's labels at one size.)
        let eff_size = if weight >= 600 && size <= 18.0 * self.k {
            size * FIGURES
        } else {
            size
        };
        let face = if weight >= 600 { Face::Names } else { self.face };
        let found = GDI.with(|g| {
            let mut g = g.borrow_mut();
            let g = g.get_or_insert_with(Gdi::new);
            // (As the settings menu: figures and headings in Bahnschrift, the rest in Verdana.)
            g.choose(face);
            g.cached(eff_size, weight, text)
        })?;
        // (Bahnschrift's letters sit higher in their cell: the same middle as Segoe UI's.)
        let lower = if narrow_here(face) { eff_size * 0.08 } else { 0.0 };
        Some((found, lower))
    }

    /// Returns pixel-exact lit ink bounds `(ink_w, ink_left, ink_top_from_y, ink_h)` for `text`.
    pub fn measure_text_ink(&self, size: f32, weight: i32, text: &str) -> (f32, f32, f32, f32) {
        let Some((found, lower)) = self.resolve_text(size, weight, text) else {
            return (0.0, 0.0, 0.0, 0.0);
        };
        let (w, h, mask) = (found.0, found.1, &found.2);
        let mut bounds: Option<(u32, u32, u32, u32)> = None;
        for yy in 0..h {
            let row = (yy * w) as usize;
            for xx in 0..w {
                if mask[row + xx as usize] > 16 {
                    bounds = Some(match bounds {
                        None => (xx, xx, yy, yy),
                        Some((x0, x1, y0, y1)) => (x0.min(xx), x1.max(xx), y0.min(yy), y1.max(yy)),
                    });
                }
            }
        }
        match bounds {
            Some((min_x, max_x, min_y, max_y)) => (
                (max_x - min_x + 1) as f32,
                min_x as f32,
                lower + min_y as f32,
                (max_y - min_y + 1) as f32,
            ),
            None => (w.saturating_sub(4) as f32, 0.0, lower, h as f32),
        }
    }

    /// `text` drawn in the card's font without a heavy black border (subtle drop shadow only).
    #[allow(clippy::too_many_arguments)]
    pub fn text_clean(
        &mut self,
        x: f32,
        y: f32,
        size: f32,
        weight: i32,
        color: [u8; 3],
        alpha: f32,
        align: Align,
        text: &str,
    ) -> f32 {
        self.text_with_halo(x, y, size, weight, color, alpha, align, text, false)
    }

    /// `text` in Segoe UI of `size` pixels and `weight` (400 normal, 600 semibold, 700 bold),
    /// its cell's top at `y`; returns its width.
    #[allow(clippy::too_many_arguments)]
    pub fn text(
        &mut self,
        x: f32,
        y: f32,
        size: f32,
        weight: i32,
        color: [u8; 3],
        alpha: f32,
        align: Align,
        text: &str,
    ) -> f32 {
        self.text_with_halo(x, y, size, weight, color, alpha, align, text, true)
    }

    #[allow(clippy::too_many_arguments)]
    fn text_with_halo(
        &mut self,
        x: f32,
        y: f32,
        size: f32,
        weight: i32,
        color: [u8; 3],
        alpha: f32,
        align: Align,
        text: &str,
        heavy_halo: bool,
    ) -> f32 {
        let Some((found, lower)) = self.resolve_text(size, weight, text) else {
            return 0.0;
        };
        let (w, h, mask) = (found.0, found.1, &found.2);
        let ink_w = w.saturating_sub(4) as f32;
        let x0 = match align {
            Align::Left => x,
            Align::Right => x - ink_w,
        }
        .round() as i32;
        let y0 = (y + lower).round() as i32;
        let off = (size / 14.0).round().max(1.0) as i32;
        let passes: &[(i32, i32, [u8; 3], f32)] = if heavy_halo {
            &[
                (off, off, [0u8, 0, 0], 0.80 * alpha),
                (off, 0, [0u8, 0, 0], 0.55 * alpha),
                (0, off, [0u8, 0, 0], 0.55 * alpha),
                (-off, 0, [0u8, 0, 0], 0.30 * alpha),
                (0, -off, [0u8, 0, 0], 0.30 * alpha),
                (0, 0, color, alpha),
            ]
        } else {
            &[(1, 1, [0u8, 0, 0], 0.32 * alpha), (0, 0, color, alpha)]
        };
        for &(dx, dy, c, a) in passes {
            for yy in 0..h {
                for xx in 0..w {
                    let m = mask[(yy * w + xx) as usize];
                    if m > 0 {
                        self.put(
                            x0 + xx as i32 + dx,
                            y0 + yy as i32 + dy,
                            c,
                            a * f32::from(m) / 255.0,
                        );
                    }
                }
            }
        }
        if heavy_halo { w as f32 } else { ink_w }
    }
}

/// Whether this thread's GDI draws `face` in one of Bahnschrift's.
fn narrow_here(face: Face) -> bool {
    face != Face::Plain
        && GDI.with(|g| {
            g.borrow()
                .as_ref()
                .is_some_and(|g| g.found.get(&face) == Some(&true))
        })
}

fn is_digit(unit: u16) -> bool {
    (u16::from(b'0')..=u16::from(b'9')).contains(&unit)
}

/// Whether a text is laid out digit by digit: Segoe UI's semibold digits differ in width (its
/// regular and bold ones do not). (Not with a surrogate pair, which must not be split.)
fn tabular(weight: i32, wide: &[u16]) -> bool {
    weight == 600
        && wide.iter().any(|&u| is_digit(u))
        && !wide.iter().any(|u| (0xD800..0xE000).contains(u))
}

thread_local! {
    static GDI: RefCell<Option<Gdi>> = const { RefCell::new(None) };
}

/// A memory device context with a 32-bit picture to draw text into, and the fonts made so far.
struct Gdi {
    dc: windows_sys::Win32::Graphics::Gdi::HDC,
    bits: *mut u8,
    bitmap: windows_sys::Win32::Graphics::Gdi::HBITMAP,
    bw: u32,
    bh: u32,
    fonts: Vec<((Face, u32, i32), windows_sys::Win32::Graphics::Gdi::HFONT)>,
    /// The face of the texts now, and which of the narrow ones Windows has (each asked once).
    face: Face,
    found: std::collections::HashMap<Face, bool>,
    /// Texts drawn before (labels repeat every picture; numbers often do).
    cache: std::collections::HashMap<(Face, u32, i32, String), std::rc::Rc<(u32, u32, Vec<u8>)>>,
}

impl Drop for Gdi {
    /// The painting thread ends with its panel: what it made is given back.
    fn drop(&mut self) {
        use windows_sys::Win32::Graphics::Gdi::{DeleteDC, DeleteObject};
        // SAFETY: our DC, deleted first so that nothing of ours is selected into a live one,
        // then the bitmap and the fonts we made; none is used after.
        unsafe {
            DeleteDC(self.dc);
            DeleteObject(self.bitmap);
            for &(_, font) in &self.fonts {
                DeleteObject(font);
            }
        }
    }
}

impl Gdi {
    fn new() -> Gdi {
        use windows_sys::Win32::Graphics::Gdi::*;
        let (bw, bh) = (4096u32, 512u32);
        // SAFETY: a memory DC and a DIB section of our own, selected into it for the run.
        unsafe {
            let dc = CreateCompatibleDC(std::ptr::null_mut());
            let mut bi: BITMAPINFO = std::mem::zeroed();
            bi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
            bi.bmiHeader.biWidth = bw as i32;
            bi.bmiHeader.biHeight = -(bh as i32);
            bi.bmiHeader.biPlanes = 1;
            bi.bmiHeader.biBitCount = 32;
            bi.bmiHeader.biCompression = BI_RGB;
            let mut bits = std::ptr::null_mut();
            let bmp = CreateDIBSection(dc, &bi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
            SelectObject(dc, bmp);
            SetBkMode(dc, TRANSPARENT as i32);
            SetTextColor(dc, 0x00FF_FFFF);
            Gdi {
                dc,
                bits: bits.cast(),
                bitmap: bmp,
                bw,
                bh,
                fonts: Vec::new(),
                face: Face::Plain,
                found: std::collections::HashMap::new(),
                cache: std::collections::HashMap::new(),
            }
        }
    }

    /// The face for the texts from here on: `face` if Windows gives it (it gives another for a
    /// name it has not got, which is asked back), else Segoe UI.
    fn choose(&mut self, face: Face) {
        use windows_sys::Win32::Graphics::Gdi::GetTextFaceW;
        if face != Face::Plain && !self.found.contains_key(&face) {
            self.face = face;
            self.font(20.0, 400);
            let mut name = [0u16; 64];
            // SAFETY: our DC, with the font just selected; the buffer and its length.
            let n = unsafe { GetTextFaceW(self.dc, name.len() as i32, name.as_mut_ptr()) };
            let got = String::from_utf16_lossy(&name[..(n.max(0) as usize).min(name.len())]);
            self.found
                .insert(face, got.trim_end_matches('\0') == face.name());
        }
        let here = self.found.get(&face) == Some(&true);
        self.face = if here { face } else { Face::Plain };
    }

    fn font(&mut self, size: f32, weight: i32) {
        use windows_sys::Win32::Graphics::Gdi::*;
        let key = (self.face, size.round() as u32, weight);
        let font = match self.fonts.iter().find(|f| f.0 == key) {
            Some(f) => f.1,
            None => {
                let face: Vec<u16> = self.face.name().encode_utf16().chain([0]).collect();
                // SAFETY: a plain font creation; kept for the run.
                let f = unsafe {
                    CreateFontW(
                        -(key.1 as i32),
                        0,
                        0,
                        0,
                        weight,
                        0,
                        0,
                        0,
                        u32::from(DEFAULT_CHARSET),
                        u32::from(OUT_TT_PRECIS),
                        u32::from(CLIP_DEFAULT_PRECIS),
                        u32::from(ANTIALIASED_QUALITY),
                        u32::from(VARIABLE_PITCH | FF_SWISS),
                        face.as_ptr(),
                    )
                };
                self.fonts.push((key, f));
                f
            }
        };
        // SAFETY: our DC and a font of ours.
        unsafe { SelectObject(self.dc, font) };
    }

    /// How many times as large a text of `size` is drawn before it is brought down: GDI fits
    /// small letters to the pixels, which opened holes in words ("Tem p"); drawn large and
    /// averaged down they keep their shapes. Less for a text too tall for the picture.
    fn times(&self, size: f32) -> u32 {
        (self.bh / (size.round().max(1.0) as u32 * 2)).clamp(1, 4)
    }

    /// Where each character of `wide` goes in the font selected when every digit takes the same
    /// room (a narrower one in its middle), and the whole width: a live figure
    /// keeps its size and place as it changes.
    fn places(&self, wide: &[u16]) -> (Vec<i32>, u32) {
        use windows_sys::Win32::Graphics::Gdi::GetTextExtentPoint32W;
        let width = |unit: u16| {
            let mut sz = windows_sys::Win32::Foundation::SIZE::default();
            // SAFETY: our DC; one character.
            unsafe { GetTextExtentPoint32W(self.dc, &unit, 1, &mut sz) };
            sz.cx.max(0)
        };
        let cell = (u16::from(b'0')..=u16::from(b'9'))
            .map(width)
            .max()
            .unwrap_or(0);
        let mut x = 0;
        let places = wide
            .iter()
            .map(|&unit| {
                let own = width(unit);
                let room = if is_digit(unit) { cell } else { own };
                let at = x + (room - own) / 2;
                x += room;
                at
            })
            .collect();
        (places, x.max(0) as u32)
    }

    /// [`Gdi::draw`], kept: a text drawn before is not drawn again.
    fn cached(
        &mut self,
        size: f32,
        weight: i32,
        text: &str,
    ) -> Option<std::rc::Rc<(u32, u32, Vec<u8>)>> {
        let key = (
            self.face,
            (size * 4.0).round() as u32,
            weight,
            text.to_owned(),
        );
        if let Some(found) = self.cache.get(&key) {
            return Some(found.clone());
        }
        if self.cache.len() > 2000 {
            self.cache.clear();
        }
        let made = std::rc::Rc::new(self.draw(size, weight, text)?);
        self.cache.insert(key, made.clone());
        Some(made)
    }

    /// The text's coverage, one byte a pixel: (width, height, mask).
    fn draw(&mut self, size: f32, weight: i32, text: &str) -> Option<(u32, u32, Vec<u8>)> {
        use windows_sys::Win32::Graphics::Gdi::*;
        if self.dc.is_null() || self.bits.is_null() || text.is_empty() {
            return None;
        }
        let times = self.times(size);
        self.font(size.round() * times as f32, weight);
        let wide: Vec<u16> = text.encode_utf16().collect();
        let mut sz = windows_sys::Win32::Foundation::SIZE::default();
        // SAFETY: our DC, its DIB's memory (bw x bh x 4 bytes), the string and its length.
        unsafe {
            GetTextExtentPoint32W(self.dc, wide.as_ptr(), wide.len() as i32, &mut sz);
            let places =
                (self.face == Face::Plain && tabular(weight, &wide)).then(|| self.places(&wide));
            if let Some((_, total)) = &places {
                sz.cx = *total as i32;
            }
            // The picture's size once brought down (a little room right and under for what
            // reaches past the text's own), and the large one that gives it.
            let (w, h) = (
                ((sz.cx.max(1) as u32).div_ceil(times) + 4).min(self.bw / times),
                ((sz.cy.max(1) as u32).div_ceil(times) + 2).min(self.bh / times),
            );
            let (lw, lh) = (w * times, h * times);
            for row in 0..lh {
                std::ptr::write_bytes(
                    self.bits.add((row * self.bw * 4) as usize),
                    0,
                    (lw * 4) as usize,
                );
            }
            if let Some((places, _)) = &places {
                for (unit, &at) in wide.iter().zip(places) {
                    TextOutW(self.dc, at, 0, unit, 1);
                }
            } else {
                TextOutW(self.dc, 0, 0, wide.as_ptr(), wide.len() as i32);
            }
            GdiFlush();
            let mut sum = vec![0u32; (w * h) as usize];
            for row in 0..lh {
                for col in 0..lw {
                    let p = self.bits.add(((row * self.bw + col) * 4) as usize);
                    let cover = (*p).max(*p.add(1)).max(*p.add(2));
                    sum[((row / times) * w + col / times) as usize] += u32::from(cover);
                }
            }
            // (Thin strokes averaged down look faint: lifted a little.)
            let whole = (times * times * 255) as f32;
            let mask = sum
                .iter()
                .map(|&v| ((v as f32 / whole).powf(0.8) * 255.0).round() as u8)
                .collect();
            Some((w, h, mask))
        }
    }
}
