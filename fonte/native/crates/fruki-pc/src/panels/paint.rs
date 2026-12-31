//! A page as texels. Windows draws the words (GDI, in the panels' own letters); the shapes and the frame are the one look's
//! (`f1/overlay/dfont.rs`, `Shapes`); the rest is done here.
use std::ptr::null_mut;

use windows_sys::Win32::Foundation::{RECT, SIZE};
use windows_sys::Win32::Graphics::Gdi::*;

use super::f1::overlay::dfont::{Shapes, Texels, glass_frame, ui_family};
use super::page::{Colour, How, Mark, Page, Shape, Side};
use super::theme as look;

/// Texels with room for words of Windows'.
pub(super) struct Canvas {
    dc: HDC,
    bitmap: HBITMAP,
    before: HGDIOBJ,
    texels: *mut u32,
    size: [usize; 2],
    /// The letters used so far: their height, whether they are bold.
    fonts: Vec<(i32, bool, HFONT)>,
}

impl Canvas {
    pub(super) fn new(size: [usize; 2]) -> Result<Canvas, String> {
        // SAFETY: plain creations; whatever one of them made goes with the canvas.
        unsafe {
            let dc = CreateCompatibleDC(null_mut());
            let mut canvas = Canvas { dc, bitmap: null_mut(), before: null_mut(), texels: null_mut(), size, fonts: Vec::new() };
            let mut info: BITMAPINFO = std::mem::zeroed();
            info.bmiHeader = BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: size[0] as i32,
                // (Upside down for Windows: the first row is the top one.)
                biHeight: -(size[1] as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..std::mem::zeroed()
            };
            let mut at = null_mut();
            canvas.bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut at, null_mut(), 0);
            if dc.is_null() || canvas.bitmap.is_null() || at.is_null() {
                return Err(format!("Windows has no room for a panel of {}x{}", size[0], size[1]));
            }
            canvas.texels = at.cast();
            canvas.before = SelectObject(dc, canvas.bitmap);
            SetBkMode(dc, TRANSPARENT as i32);
            Ok(canvas)
        }
    }

    /// What Windows calls it.
    pub(super) fn dc(&self) -> HDC {
        self.dc
    }

    /// Its texels, once Windows has drawn what it was asked for.
    pub(super) fn texels(&mut self) -> &mut [u32] {
        // SAFETY: the bitmap's own memory, four bytes a texel; nobody else has it.
        unsafe {
            GdiFlush();
            std::slice::from_raw_parts_mut(self.texels, self.size[0] * self.size[1])
        }
    }

    /// Fills what of a box lies on the canvas; from one corner to the other.
    fn fill(&mut self, from: [f32; 2], to: [f32; 2], colour: Colour) {
        let size = self.size;
        let span = |i: usize| {
            let n = size[i];
            let [a, b] = [from[i], to[i]].map(|v| v.round().clamp(0.0, n as f32) as usize);
            // (However thin it is, it is seen.)
            (a.min(n.saturating_sub(1)), if b > a { b } else { (a + 1).min(n) })
        };
        let ((left, right), (top, bottom)) = (span(0), span(1));
        for row in self.texels().chunks_exact_mut(size[0]).take(bottom).skip(top) {
            row[left..right].fill(texel(colour));
        }
    }

    fn font(&mut self, height: i32, bold: bool) -> HFONT {
        if let Some(&(.., font)) = self.fonts.iter().find(|f| (f.0, f.1) == (height, bold)) {
            return font;
        }
        // The panels' letters (Inter, which the program has with it); where Windows does not draw them, its own.
        let own: Vec<u16> = "Segoe UI\0".encode_utf16().collect();
        let (name, weight) = ui_family(bold).unwrap_or((own.as_slice(), if bold { FW_SEMIBOLD } else { FW_NORMAL } as i32));
        // SAFETY: a plain creation; the name ends with a nought.
        let font = unsafe {
            let (set, precision, clip) = (DEFAULT_CHARSET as u32, OUT_TT_PRECIS as u32, CLIP_DEFAULT_PRECIS as u32);
            CreateFontW(-height, 0, 0, 0, weight, 0, 0, 0, set, precision, clip, ANTIALIASED_QUALITY as u32, u32::from(DEFAULT_PITCH), name.as_ptr())
        };
        self.fonts.push((height, bold, font));
        font
    }

    /// Draws on its texels with the look's shapes.
    fn shapes(&mut self, draw: impl FnOnce(&mut Texels)) {
        let size = self.size;
        if let Some(mut texels) = Texels::of(self.texels(), size) {
            draw(&mut texels);
        }
    }

    fn words(&mut self, from: [f32; 2], to: [f32; 2], text: &str, height: f32, how: &How) {
        // (No words: nothing to draw. Windows reads where they would be all the same, and there is nothing there.)
        if text.is_empty() {
            return;
        }
        let height = (height.round() as i32).max(1);
        let font = self.font(height, how.bold);
        // (Two texels where the letters are twelve high.)
        let apart = if how.apart { (height as f32 / 6.0).round() as i32 } else { 0 };
        let wide: Vec<u16> = text.encode_utf16().collect();
        let mut room = RECT { left: from[0].round() as i32, top: from[1].round() as i32, right: to[0].round() as i32, bottom: to[1].round() as i32 };
        let side = match how.side {
            Side::Left => DT_LEFT,
            Side::Middle => DT_CENTER,
            Side::Right => DT_RIGHT,
        };
        let lines = if how.wrap { DT_WORDBREAK | DT_EDITCONTROL } else { DT_SINGLELINE | DT_VCENTER };
        let [r, g, b] = how.colour.map(u32::from);
        // SAFETY: the canvas's own; the text is as long as is said.
        unsafe {
            let before = SelectObject(self.dc, font);
            SetTextColor(self.dc, r | g << 8 | b << 16);
            SetTextCharacterExtra(self.dc, apart);
            DrawTextW(self.dc, wide.as_ptr(), wide.len() as i32, &mut room, side | lines | DT_NOPREFIX | DT_END_ELLIPSIS);
            SetTextCharacterExtra(self.dc, 0);
            SelectObject(self.dc, before);
        }
    }
}

/// Says how wide words are in the panels' letters, before a page is painted.
struct Ruler(Canvas, HFONT);

impl Ruler {
    /// The height it measures at: high enough that a letter's width is not rounded much.
    const HIGH: i32 = 64;

    fn new(bold: bool) -> Option<Ruler> {
        let mut canvas = Canvas::new([1, 1]).ok()?;
        let font = canvas.font(Ruler::HIGH, bold);
        Some(Ruler(canvas, font))
    }

    /// In the height of the letters. (A little more than Windows says: at each height it rounds the letters' widths anew.)
    fn width(&self, text: &str) -> f32 {
        if text.is_empty() {
            return 0.0;
        }
        let wide: Vec<u16> = text.encode_utf16().collect();
        let mut size = SIZE { cx: 0, cy: 0 };
        // SAFETY: the canvas's own; the text is as long as is said, and there is room for the answer.
        unsafe {
            let before = SelectObject(self.0.dc, self.1);
            GetTextExtentPoint32W(self.0.dc, wide.as_ptr(), wide.len() as i32, &mut size);
            SelectObject(self.0.dc, before);
        }
        size.cx as f32 / Ruler::HIGH as f32 * 1.04
    }
}

/// This thread's ruler for plain or for bold letters: made when it is first asked for, and kept, so that measuring makes nothing anew.
fn ruled<R>(bold: bool, with: impl FnOnce(Option<&Ruler>) -> R) -> R {
    use std::cell::OnceCell;
    thread_local! {
        static RULERS: [OnceCell<Option<Ruler>>; 2] = const { [OnceCell::new(), OnceCell::new()] };
    }
    RULERS.with(|rulers| with(rulers[usize::from(bold)].get_or_init(|| Ruler::new(bold)).as_ref()))
}

/// How wide words are in the panels' letters, in the height of those: for a page that is as wide as what it says.
pub(super) fn width(text: &str, bold: bool) -> f32 {
    ruled(bold, |ruler| ruler.map_or(0.6 * text.chars().count() as f32, |ruler| ruler.width(text)))
}

/// The words in lines no wider than `room` (in the height of their letters), each broken where a word ends: for a page that makes as much
/// room as its words need, and says itself where each line ends (Windows would break them anew for every size of the letters).
pub(super) fn lines(text: &str, bold: bool, room: f32) -> Vec<String> {
    ruled(bold, |ruler| {
        let Some(ruler) = ruler else { return vec![text.into()] };
        let mut lines: Vec<String> = Vec::new();
        for word in text.split_whitespace() {
            match lines.last_mut() {
                Some(line) if ruler.width(&format!("{line} {word}")) <= room => *line = format!("{line} {word}"),
                _ => lines.push(word.into()),
            }
        }
        lines
    })
}

impl Drop for Canvas {
    fn drop(&mut self) {
        // SAFETY: what it made, once; nothing of it is chosen any more when it goes.
        unsafe {
            if !self.before.is_null() {
                SelectObject(self.dc, self.before);
            }
            self.fonts.iter().for_each(|&(.., font)| _ = DeleteObject(font));
            if !self.bitmap.is_null() {
                DeleteObject(self.bitmap);
            }
            if !self.dc.is_null() {
                DeleteDC(self.dc);
            }
        }
    }
}

fn texel([r, g, b]: Colour) -> u32 {
    u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b)
}

/// The page with text `em` texels high: its size, and its texels as [`super::Pane`] has them.
pub(super) fn paint(page: &Page, em: f32) -> Result<([u32; 2], Vec<u32>), String> {
    let size = page.size.map(|n| (n * em).ceil().clamp(1.0, 8192.0) as usize);
    let mut canvas = Canvas::new(size)?;
    let rgb = |[r, g, b]: Colour| (r, g, b);
    // The ground runs down from its top; each row's colour is worked out once.
    let ([top, bottom], run) = page.ground;
    canvas.shapes(|s| s.round_down((0.0, 0.0, size[0] as f32, size[1] as f32), 0.0, rgb(top), rgb(bottom), run, 1.0));
    let px = |at: [f32; 2]| at.map(|n| n * em);
    let far = |at: [f32; 2], size: [f32; 2]| [(at[0] + size[0]) * em, (at[1] + size[1]) * em];
    // A unit of the look: a line of a picture 1080 high, on which a panel's text is 16 of them.
    let u = em / 16.0;
    for mark in &page.marks {
        match *mark {
            Mark::Box { at, size, colour } => canvas.fill(px(at), far(at, size), colour),
            Mark::Shape { at, size, shape } => {
                // (On whole texels, so that a straight edge is sharp.)
                let ([x0, y0], [x1, y1]) = (px(at).map(f32::round), far(at, size).map(f32::round));
                let (rect, middle) = ((x0, y0, x1, y1), ((x0 + x1) / 2.0, (y0 + y1) / 2.0));
                canvas.shapes(|s| match shape {
                    Shape::Round(round, colour, covers) => s.round_down(rect, round * em, rgb(colour), rgb(colour), 1.0, covers),
                    Shape::First => s.first_button(rect),
                    Shape::Dot(colour) => s.dot(middle, (x1 - x0).min(y1 - y0), rgb(colour)),
                    Shape::Progress(done) => s.progress((x0, x1, middle.1), u, done),
                    // (Flat while it is small, in the launcher's metal from 32 units on.)
                    Shape::Signature => s.signature((x0, y0), y1 - y0, None),
                    Shape::Line => s.separator(x0, x1, y0),
                });
            }
            Mark::Columns { at, size, ref numbers, top, ref lines, colour } => {
                let ([left, up], [right, down]) = (px(at), far(at, size));
                let height = |n: f32| (n / top).clamp(0.0, 1.0) * (down - up);
                let each = (right - left) / numbers.len().max(1) as f32;
                for (i, &n) in numbers.iter().enumerate() {
                    let x = left + each * i as f32;
                    canvas.fill([x, down - height(n)], [x + each, down], colour(n));
                }
                for &n in lines {
                    let y = down - height(n);
                    canvas.fill([left, y], [right, y], super::page::EDGE);
                }
            }
            Mark::Words { .. } => {}
        }
    }
    for mark in &page.marks {
        if let Mark::Words { at, size, text, how } = mark {
            canvas.words(px(*at), far(*at, *size), text, em * how.em, how);
        }
    }
    let mut texels = canvas.texels().to_vec();
    texels.iter_mut().for_each(|t| *t = laid(*t, page.covers));
    // The look's frame: the border of glass, the light inside its top edge, and nothing outside the round corners.
    let size = size.map(|n| n as u32);
    glass_frame(&mut texels, size, page.round * em, true);
    Ok((size, texels))
}

/// A texel of the panel as it lies over the picture: its colours multiplied by how much of that it covers.
fn laid(t: u32, covers: f32) -> u32 {
    let part = |shift: u32| ((t >> shift & 255) as f32 * covers).round() as u32;
    ((covers * 255.0).round() as u32) << 24 | part(16) << 16 | part(8) << 8 | part(0)
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::panels::page::{ACCENT, EDGE, GOOD, GROUND, TEXT, WARN};

    /// For the tests of the pages, to look at what they paint. With `FRUKI_MOTOR_TEST_PICTURES` (a folder) `each` is called for English,
    /// Spanish and German, and for a picture 1080 and one 2160 lines high: the language, the lines, and how high a panel's text is there. Without
    /// it nothing happens, and no language is changed.
    pub(in crate::panels) fn pictured(mut each: impl FnMut(&str, u32, f32)) {
        if std::env::var_os("FRUKI_MOTOR_TEST_PICTURES").is_none() {
            return;
        }
        for language in ["en", "es", "de"] {
            crate::panels::f1::i18n::set_language(Some(language));
            for lines in [1080, 2160] {
                each(language, lines, lines as f32 / 64.0);
            }
        }
        crate::panels::f1::i18n::set_language(Some("en"));
    }

    /// A painted panel as `<name>.png` in that folder, over a grey that stands for the game, with so much of that around it.
    pub(in crate::panels) fn picture(name: &str, [w, h]: [u32; 2], texels: &[u32], around: u32) {
        let Some(folder) = std::env::var_os("FRUKI_MOTOR_TEST_PICTURES") else { return };
        let (wide, high) = (w + 2 * around, h + 2 * around);
        let mut rgb = vec![96u8; (wide * high * 3) as usize];
        for (i, t) in texels.iter().enumerate() {
            let at = (((i as u32 / w + around) * wide + i as u32 % w + around) * 3) as usize;
            for (c, shift) in [16, 8, 0].into_iter().enumerate() {
                rgb[at + c] = ((t >> shift & 255) + 96 * (255 - (t >> 24)) / 255).min(255) as u8;
            }
        }
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(std::path::Path::new(&folder).join(format!("{name}.png")), crate::render::pictures::png([wide, high], &rgb)).unwrap();
    }

    /// A page whose ground is one colour all the way down, so that what lies on it can be told from it.
    fn flat(width: f32) -> Page {
        Page { ground: ([GROUND; 2], 1.0), ..Page::wide(width) }
    }

    #[test]
    fn a_page_becomes_texels_that_lie_over_a_picture() {
        let mut page = flat(20.0);
        page.more(10.0);
        page.fill([1.0, 1.0], [4.0, 2.0], ACCENT);
        page.words([6.0, 1.0], [12.0, 2.0], "Settings", How::of(TEXT).em(1.5).bold());
        page.words([6.0, 5.0], [12.0, 1.0], "in the middle", How::of(TEXT).at(Side::Middle));
        // (Words that say nothing are not drawn, and do no harm.)
        page.words([6.0, 3.2], [12.0, 1.6], "", How::of(TEXT));
        let numbers = vec![1.0, 2.0, 4.0, 40.0];
        page.marks.push(Mark::Columns { at: [1.0, 5.0], size: [4.0, 4.0], numbers, top: 4.0, lines: vec![3.0], colour: |n| if n > 3.0 { WARN } else { GOOD } });
        let ([w, h], texels) = paint(&page, 10.0).unwrap();
        assert_eq!(([w, h], texels.len()), ([200, 100], 20_000));
        let at = |x: usize, y: usize| texels[y * 200 + x];
        let over = |c: Colour| laid(texel(c), page.covers);
        assert_eq!(over([255, 255, 255]), 0xf0f0_f0f0, "the colours are multiplied by how much it covers");
        assert_eq!((at(100, 2), at(30, 20), at(9, 20), at(50, 20)), (over(GROUND), over(ACCENT), over(GROUND), over(GROUND)));
        // Columns: a quarter, a half, all, and no higher than all; the line lies over them.
        let column = |x: usize| (50..90).filter(|&y| at(x, y) != over(GROUND) && at(x, y) != over(EDGE)).count();
        assert_eq!([15, 25, 35, 45].map(column), [10, 20, 39, 39]);
        assert_eq!([at(15, 60), at(35, 60)], [over(EDGE); 2]);
        assert_eq!((at(15, 85), at(35, 85), at(45, 55)), (over(GOOD), over(WARN), over(WARN)));
        // The corner is round, with nothing outside; along the edge the border of glass, which covers more than the panel does.
        assert_eq!((at(0, 0), at(199, 99)), (0, 0));
        assert_eq!((at(100, 2) >> 24, at(100, 50) >> 24), (240, 240));
        assert!(at(100, 0) >> 24 > 240 && at(100, 99) >> 24 > 240 && at(0, 50) >> 24 > 240);
        assert_ne!(at(100, 0), at(100, 2));
        // Words are drawn where they are to be, and nowhere else.
        let drawn = |xs: std::ops::Range<usize>, ys: std::ops::Range<usize>| ys.flat_map(|y| xs.clone().map(move |x| (x, y))).filter(|&(x, y)| at(x, y) != over(GROUND)).count();
        assert!(drawn(60..180, 10..30) > 100);
        assert_eq!(drawn(60..180, 32..48), 0);
        let (left, right) = (drawn(60..80, 50..60), drawn(160..180, 50..60));
        assert!(drawn(80..160, 50..60) > 50 && left == 0 && right == 0, "{left} {right}");
    }

    #[test]
    fn a_long_text_goes_on_in_the_next_line_or_is_cut_off() {
        let text = "a text that is far longer than the room there is for it on this panel";
        let rows = |how: How| {
            let mut page = flat(12.0);
            page.more(8.0);
            page.words([1.0, 1.0], [10.0, 6.0], text, how);
            let ([w, _], texels) = paint(&page, 20.0).unwrap();
            let ground = laid(texel(GROUND), page.covers);
            let ink: Vec<_> = texels.chunks(w as usize).map(|row| row[10..row.len() - 10].iter().any(|&t| t != ground)).collect();
            // (The edge above and below is a row of its own.)
            let from = 4;
            ink[from..ink.len() - 4].windows(2).filter(|w| !w[0] && w[1]).count()
        };
        assert_eq!(rows(How::of(TEXT)), 1);
        assert!(rows(How::of(TEXT).wrap()) >= 3);
    }

    /// The ground of a panel runs down from its top, a window's from deep black; and the look's shapes lie where the page says.
    #[test]
    fn a_page_wears_the_look() {
        let mut page = Page::wide(20.0);
        page.more(10.0);
        page.shape([1.0, 1.0], [6.0, 2.0], Shape::First);
        page.shape([8.0, 1.0], [1.0, 1.0], Shape::Dot(WARN));
        page.shape([1.0, 5.0], [18.0, 1.0], Shape::Progress(0.5));
        page.shape([1.0, 7.0], [18.0, 0.1], Shape::Line);
        page.shape([10.0, 1.0], [1.5, 1.5], Shape::Signature);
        let ([w, _], texels) = paint(&page, 20.0).unwrap();
        let at = |x: usize, y: usize| texels[y * w as usize + x] & 0xFF_FFFF;
        let over = |c: Colour| laid(texel(c), page.covers) & 0xFF_FFFF;
        assert_eq!(at(390, 190), over(GROUND));
        assert!(at(390, 3) & 255 > at(390, 190) & 255, "lighter at its top");
        // The first button is green; the dot is its colour; the bar is filled as far as it is; the line is one texel thin.
        assert!([0, 8].iter().all(|shift| at(80, 40) >> shift & 255 > 170), "{:06x}", at(80, 40));
        assert_eq!(at(170, 30), over(WARN));
        assert_eq!((at(300, 110), at(300, 104)), (over(look::rgb(look::TRACK)), over(GROUND)));
        assert!(at(100, 110) != over(look::rgb(look::TRACK)) && at(100, 110) != over(GROUND));
        assert_eq!((at(200, 140), at(200, 141)), (over(look::rgb(look::SEPARATOR)), over(GROUND)));
        assert!((20..50).flat_map(|y| (200..230).map(move |x| (x, y))).any(|(x, y)| at(x, y) == over(look::rgb(look::SIGNATURE))));
        // A window of ours covers all that is under it.
        let mut window = Page::window([20.0, 10.0]);
        window.shape([1.0, 1.0], [2.0, 2.0], Shape::Signature);
        let ([w, h], texels) = paint(&window, 16.0).unwrap();
        let at = |x: u32, y: u32| texels[(y * w + x) as usize];
        assert_eq!((at(w / 2, h / 2) >> 24, at(0, 0), at(w - 1, h - 1)), (255, 0, 0));
        assert!((at(w / 2, 3) & 255) < (at(w / 2, h - 3) & 255), "deep black at its top, the night's blue below");
    }
}
