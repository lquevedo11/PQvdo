//! What the panels are drawn with: the one look's glass (`panels/theme.rs`) with its round corners and its border, boxes, the line of a graph,
//! and Windows' own letters, which are Inter's as the menu has them (`f1/overlay/dfont.rs`), at the sizes of the base's panels.
//!
//! All of it is worked out here, on the panels' thread, when a panel is painted anew: nothing of it is done for a frame.
use std::ptr::null_mut;

use windows_sys::Win32::Foundation::SIZE;
use windows_sys::Win32::Graphics::Gdi::*;

use super::super::f1::overlay::dfont::{self, Shapes, Texels};
use super::super::page::Colour;
use super::super::paint::Canvas;
use crate::panels::theme as look;

/// The look's colours as this canvas has them, by the look's own names.
pub(super) mod theme {
    use super::Colour;
    use crate::panels::theme::{self as look, rgb};
    /// Under a graph and under a bar.
    pub const GLASS_LOW: Colour = rgb(look::GLASS_LOW);
    pub const SEPARATOR: Colour = rgb(look::SEPARATOR);
    /// Green: on, ready, generated, a graph's line. And its deeper tone.
    pub const ACCENT: Colour = rgb(look::ACCENT);
    pub const ACCENT_DEEP: Colour = rgb(look::ACCENT_DEEP);
    pub const TRACK: Colour = rgb(look::TRACK);
    /// What is wrong, as light as the accent: never a fill.
    pub const WARNING: Colour = rgb(look::WARNING);
    pub const ERROR: Colour = rgb(look::ERROR);
    /// A value, the name beside it, and what matters less.
    pub const TEXT_MAIN: Colour = rgb(look::TEXT_MAIN);
    pub const TEXT_SECOND: Colour = rgb(look::TEXT_SECOND);
    pub const TEXT_THIRD: Colour = rgb(look::TEXT_THIRD);
    /// The mark, where it is in one colour.
    pub const SIGNATURE: Colour = rgb(look::SIGNATURE);
    /// Text on the accent.
    pub const ON_PRIMARY: Colour = rgb(look::ON_PRIMARY);
}

/// How much of the game a panel's glass covers where the player chose nothing: all of it, as it did before the look. These lie over every
/// frame of the game, and what is see-through can leave a trail with Streamline's frame generation.
pub(super) const COVERS: f32 = 1.0;
/// How round a panel's corners are, at 100 %: the look's sixteen lines of 1080.
pub(super) const ROUND: u32 = 14;

/// The scale of a box in percent for a picture so many lines high.
pub(super) fn scale_for(height: u32) -> u32 {
    (height * 117 / 1080).clamp(95, 275)
}

/// `base` texels (at 100 %) at `pct` percent.
pub(super) const fn s(base: u32, pct: u32) -> u32 {
    (base * pct + 50) / 100
}

/// The smallest text that can still be read, and the scale below which the room for a text does not shrink any more.
const SMALLEST: u32 = 8;
const LEAST_LAYOUT: u32 = 73;

pub(super) fn text_px(base: u32, pct: u32) -> u32 {
    s(base, pct).max(SMALLEST)
}

pub(super) fn layout_scale(pct: u32) -> u32 {
    pct.max(LEAST_LAYOUT)
}

/// How thick a bar's mark is, and the gap between two of its parts. (The look's own lines are one texel whatever the scale.)
pub(super) fn border(pct: u32) -> u32 {
    if pct < 200 { 1 } else { pct / 100 }
}

/// How far a text's shadow lies from it, where it has one.
pub(super) fn shadow(pct: u32) -> i32 {
    if pct < 220 { 1 } else { (pct / 110) as i32 }
}

fn texel([r, g, b]: Colour) -> u32 {
    u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b)
}

/// One texel running into another by `t` (0 to 1).
fn run(a: u32, b: u32, t: f32) -> u32 {
    let t = t.clamp(0.0, 1.0);
    let part = |shift: u32| {
        let (a, b) = ((a >> shift & 255) as f32, (b >> shift & 255) as f32);
        ((a + (b - a) * t).round() as u32) << shift
    };
    part(16) | part(8) | part(0)
}

pub(super) fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

/// How a text looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Face {
    /// Its height in texels.
    pub(super) px: u32,
    /// In the heavier cut.
    strong: bool,
    /// Texels more between two letters: the small capitals over a panel stand a little apart.
    spread: i32,
    /// Every figure in a cell as wide as the widest: a number that changes moves nothing beside it.
    figures: bool,
}

impl Face {
    pub(super) fn plain(px: u32) -> Face {
        Face { px, strong: false, spread: 0, figures: false }
    }

    pub(super) fn strong(px: u32) -> Face {
        Face { strong: true, ..Face::plain(px) }
    }

    /// For the small capitals over a panel: heavier, and further apart.
    pub(super) fn title(px: u32) -> Face {
        Face { strong: true, spread: ((px * 14 + 50) / 100).max(1) as i32, ..Face::plain(px) }
    }

    /// For a number that changes.
    pub(super) fn figures(self) -> Face {
        Face { figures: true, ..self }
    }

    /// How far above its line a text's middle is: capitals and figures are so high (Inter's are 0.73 of its height).
    pub(super) fn middle(self) -> i32 {
        (self.px as f32 * 0.365).round() as i32
    }
}

/// Whether a text has letters that Inter has not (the Chinese ones, and the wide marks between them).
fn far_east(text: &str) -> bool {
    text.chars().any(|c| c >= '\u{2E80}')
}

/// A box that is drawn.
pub(super) struct Sheet {
    canvas: Canvas,
    pub(super) size: [u32; 2],
    /// The letters made so far: their height, whether they are heavier, whether they are the Far East's.
    fonts: Vec<(u32, bool, bool, HFONT)>,
    /// The colour of the ground in each row.
    rows: Vec<u32>,
    /// How far a text's shadow lies from it (0: it has none).
    pub(super) shade: i32,
}

impl Sheet {
    /// A box of the look's glass, a little lighter at its top. `shade`: how far every text's shadow lies from it (0: none), for a ground that
    /// lets much of the game through.
    pub(super) fn new(size: [u32; 2], shade: i32) -> Result<Sheet, String> {
        let mut canvas = Canvas::new(size.map(|n| n.max(1) as usize))?;
        // SAFETY: the canvas's own, which nobody else draws on.
        unsafe { SetTextAlign(canvas.dc(), TA_BASELINE) };
        let down = (size[1] as f32 * look::GLASS_RUN).max(1.0);
        let rows: Vec<u32> = (0..size[1].max(1))
            .map(|y| {
                let (r, g, b) = dfont::mix(look::GLASS_TOP, look::GLASS, (y as f32 + 0.5) / down);
                texel([r, g, b])
            })
            .collect();
        canvas.texels().chunks_exact_mut(size[0].max(1) as usize).zip(&rows).for_each(|(row, &colour)| row.fill(colour));
        Ok(Sheet { canvas, size, fonts: Vec::new(), rows, shade })
    }

    /// The look's shapes, on these texels.
    fn shapes(&mut self) -> Option<Texels<'_>> {
        Texels::of(self.canvas.texels(), self.size.map(|n| n.max(1) as usize))
    }

    /// From one corner to before the other, as far as it lies in the box.
    pub(super) fn fill(&mut self, [x0, y0]: [u32; 2], [x1, y1]: [u32; 2], colour: Colour) {
        let [w, h] = self.size;
        let (x0, x1, y0, y1) = (x0.min(w) as usize, x1.min(w) as usize, y0.min(h) as usize, y1.min(h) as usize);
        if x0 < x1 && y0 < y1 {
            self.canvas.texels().chunks_exact_mut(w as usize).take(y1).skip(y0).for_each(|row| row[x0..x1].fill(texel(colour)));
        }
    }

    /// A thin line between two rows or two parts: one texel, whatever the scale.
    pub(super) fn line(&mut self, x0: u32, x1: u32, y: u32) {
        self.fill([x0, y], [x1, y + 1], theme::SEPARATOR);
    }

    /// A rectangle with round corners, smoothed: a mark, a dot (as round as it is high).
    pub(super) fn round(&mut self, [x0, y0]: [f32; 2], [x1, y1]: [f32; 2], radius: f32, [r, g, b]: Colour) {
        if let Some(mut shapes) = self.shapes() {
            shapes.round_down((x0, y0, x1, y1), radius, (r, g, b), (r, g, b), 1.0, 1.0);
        }
    }

    /// The signature, the slanted F, so high and with its upper left corner there. How wide it is.
    pub(super) fn signature(&mut self, [x, y]: [f32; 2], high: f32) -> f32 {
        if let Some(mut shapes) = self.shapes() {
            shapes.signature((x, y), high, None);
        }
        dfont::signature_width(high)
    }

    /// Cuts the corners of what was drawn in a box back to the ground, smoothed: the ends of a bar, of a graph.
    pub(super) fn round_off(&mut self, [x0, y0]: [u32; 2], [x1, y1]: [u32; 2], radius: u32) {
        let [w, h] = self.size;
        let (x1, y1) = (x1.min(w), y1.min(h));
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        let n = radius.min((x1 - x0) / 2).min((y1 - y0) / 2);
        let (r, texels) = (n as f32, self.canvas.texels());
        for dy in 0..n {
            for dx in 0..n {
                let (far_x, far_y) = (r - dx as f32 - 0.5, r - dy as f32 - 0.5);
                let covers = (0.5 - ((far_x * far_x + far_y * far_y).sqrt() - r)).clamp(0.0, 1.0);
                if covers >= 1.0 {
                    continue;
                }
                for (x, y) in [(x0 + dx, y0 + dy), (x1 - 1 - dx, y0 + dy), (x0 + dx, y1 - 1 - dy), (x1 - 1 - dx, y1 - 1 - dy)] {
                    let at = &mut texels[(y * w + x) as usize];
                    *at = run(self.rows[y as usize], *at, covers);
                }
            }
        }
    }

    /// The line of a graph over the box from one corner to before the other, which is filled already: for each column how high the line is
    /// there (0 at the bottom to 1; none: nothing yet), `thick` texels thick and smoothed, and under it a tint that fades towards the bottom.
    pub(super) fn trace(&mut self, [x0, y0]: [u32; 2], [x1, y1]: [u32; 2], high: &[Option<f32>], thick: f32) {
        let [w, h] = self.size;
        let (x1, y1) = (x1.min(w), y1.min(h));
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        let (rows, line) = ((y1 - y0) as f32, texel(theme::ACCENT));
        // (Each row's tint is worked out once.)
        let tints: Vec<u32> = (0..y1 - y0).map(|row| run(texel(theme::GLASS_LOW), line, 0.30 - 0.24 * (row as f32 + 0.5) / rows)).collect();
        // Where the line's middle is in a column, in texels from the box's top.
        let middle = |value: f32| thick / 2.0 + (1.0 - value.clamp(0.0, 1.0)) * (rows - thick).max(0.0);
        let texels = self.canvas.texels();
        for (i, x) in (x0..x1).enumerate() {
            let Some(here) = high.get(i).copied().flatten().map(middle) else { continue };
            // (It reaches half the way to the columns beside it, so that it is one line however steep.)
            let beside = |i: Option<usize>| i.and_then(|i| high.get(i).copied().flatten()).map_or(here, |value| (middle(value) + here) / 2.0);
            let (left, right) = (beside(i.checked_sub(1)), beside(Some(i + 1)));
            let (top, bottom) = (here.min(left).min(right) - thick / 2.0, here.max(left).max(right) + thick / 2.0);
            for row in top.floor().max(0.0) as u32..y1 - y0 {
                let at = &mut texels[((y0 + row) * w + x) as usize];
                let covers = (bottom.min(row as f32 + 1.0) - top.max(row as f32)).clamp(0.0, 1.0);
                let under = if row as f32 + 0.5 > here { tints[row as usize] } else { *at };
                *at = run(under, line, covers);
            }
        }
    }

    /// Runs `with` while the letters of `face` for `text` are chosen.
    fn chosen<R>(&mut self, face: Face, text: &str, with: impl FnOnce(HDC) -> R) -> R {
        let far = far_east(text);
        let font = match self.fonts.iter().find(|f| (f.0, f.1, f.2) == (face.px, face.strong, far)) {
            Some(f) => f.3,
            None => {
                // The menu's own letters. For Chinese, Windows' (Inter has none); and where Windows did not take Inter (a PC that is none
                // of Windows'), the letters this panel had before, which are all as wide as each other.
                let (east, before) = (wide("Microsoft YaHei UI\0"), wide("Consolas\0"));
                let heavy = if face.strong { FW_BOLD } else { FW_NORMAL } as i32;
                let (name, weight, set, family) = match dfont::ui_family(face.strong) {
                    _ if far => (east.as_slice(), heavy, GB2312_CHARSET, VARIABLE_PITCH | FF_SWISS),
                    Some((name, weight)) => (name, weight, DEFAULT_CHARSET, VARIABLE_PITCH | FF_SWISS),
                    None => (before.as_slice(), heavy, ANSI_CHARSET, FIXED_PITCH | FF_MODERN),
                };
                // SAFETY: a plain creation; the name ends with a nought.
                let font = unsafe { CreateFontW(-(face.px as i32), 0, 0, 0, weight, 0, 0, 0, u32::from(set), 0, 0, ANTIALIASED_QUALITY as u32, u32::from(family), name.as_ptr()) };
                self.fonts.push((face.px, face.strong, far, font));
                font
            }
        };
        let dc = self.canvas.dc();
        // SAFETY: the canvas's own; the letters live as long as the sheet, and are not chosen any more after this.
        unsafe {
            let before = SelectObject(dc, font);
            SetTextCharacterExtra(dc, face.spread);
            let done = with(dc);
            SetTextCharacterExtra(dc, 0);
            SelectObject(dc, before);
            done
        }
    }

    pub(super) fn width(&mut self, text: &str, face: Face) -> i32 {
        let units = wide(text);
        self.chosen(face, text, |dc| width(dc, &units, face))
    }

    /// As much of a text from its beginning as fits.
    pub(super) fn fitted<'a>(&mut self, text: &'a str, face: Face, room: i32) -> &'a str {
        let units = wide(text);
        let (mut fits, mut size) = (0, SIZE::default());
        // SAFETY: the text is as long as is said; there is room for the answers.
        self.chosen(face, text, |dc| unsafe { GetTextExtentExPointW(dc, units.as_ptr(), units.len() as i32, room.max(0), &mut fits, null_mut(), &mut size) });
        let mut left = fits.max(0) as usize;
        let end = text.char_indices().find(|(_, c)| {
            let fits = c.len_utf16() <= left;
            left = left.saturating_sub(c.len_utf16());
            !fits
        });
        let mut fitted = &text[..end.map_or(text.len(), |(at, _)| at)];
        // (Figures in their cells are wider than Windows says.)
        while face.figures && !fitted.is_empty() && self.width(fitted, face) > room {
            fitted = &fitted[..fitted.char_indices().next_back().map_or(0, |(at, _)| at)];
        }
        fitted
    }

    /// A text standing on the line through `y` with its left end at `x`, or (`from_right`) its right one. How wide it is.
    pub(super) fn text(&mut self, [x, y]: [i32; 2], text: &str, face: Face, colour: Colour, from_right: bool) -> i32 {
        let (units, shade) = (wide(text), self.shade);
        self.chosen(face, text, |dc| {
            let wide = width(dc, &units, face);
            let x = if from_right { x - wide } else { x };
            let put = |by: i32, [r, g, b]: Colour| {
                // SAFETY: the canvas's own; the text is as long as is said, and Windows draws nothing outside of the canvas.
                unsafe {
                    SetTextColor(dc, u32::from(r) | u32::from(g) << 8 | u32::from(b) << 16);
                    if face.figures {
                        dfont::figures_out(dc, x + by, y + by, &units);
                    } else {
                        TextOutW(dc, x + by, y + by, units.as_ptr(), units.len() as i32);
                    }
                }
            };
            if shade > 0 {
                put(shade, look::rgb(look::TEXT_SHADOW));
            }
            put(0, colour);
            wide
        })
    }

    /// The box as [`super::Pane`] has it: its ground covers so much (0 to 1) and all else wholly; then the look's frame around it, the
    /// corners cut round by `radius` and the border of glass.
    pub(super) fn texels(&mut self, ground: f32, radius: f32) -> Vec<u32> {
        self.texels_of(self.size[0], ground, radius)
    }

    /// ... its left part alone, so wide: for what is drawn before it is known how wide it gets.
    pub(super) fn texels_of(&mut self, wide: u32, ground: f32, radius: f32) -> Vec<u32> {
        let wide = wide.min(self.size[0]);
        let covers = (ground.clamp(0.0, 1.0) * 255.0).round() as u32;
        let part = |shift: u32, of: u32| ((of >> shift & 255) * covers + 127) / 255 << shift;
        let mut out = Vec::with_capacity(self.rows.len() * wide as usize);
        // The ground is known by its colour, which each row has its own of.
        for (row, &plain) in self.canvas.texels().chunks_exact(self.size[0].max(1) as usize).zip(&self.rows) {
            let laid = covers << 24 | part(16, plain) | part(8, plain) | part(0, plain);
            out.extend(row[..wide as usize].iter().map(|&t| if t & 0xff_ffff == plain { laid } else { t | 0xff00_0000 }));
        }
        dfont::glass_frame(&mut out, [wide, self.size[1]], radius, true);
        out
    }
}

/// How wide a text is in the letters chosen now.
pub(super) fn width_of(dc: HDC, text: &[u16]) -> i32 {
    let mut size = SIZE::default();
    // SAFETY: the text is as long as is said, and there is room for the answer.
    unsafe { GetTextExtentPoint32W(dc, text.as_ptr(), text.len() as i32, &mut size) };
    size.cx
}

/// ... as `face` has it drawn.
fn width(dc: HDC, text: &[u16], face: Face) -> i32 {
    if face.figures {
        return dfont::figures_width(dc, text);
    }
    // (Windows counts the room after the last letter too.)
    width_of(dc, text) - if text.is_empty() { 0 } else { face.spread }
}

impl Drop for Sheet {
    fn drop(&mut self) {
        // SAFETY: made here, once each, and not chosen any more.
        self.fonts.iter().for_each(|&(.., font)| _ = unsafe { DeleteObject(font) });
    }
}
