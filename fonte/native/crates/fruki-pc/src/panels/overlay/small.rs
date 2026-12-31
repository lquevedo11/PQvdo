//! The small panel, with what the base's says (its `overlay/painted/`), in the one look: a pill of dark glass that the game shows through, a border
//! of green, the mark and the engine's name, then how many frames a second (and how many with generated ones, in green), how long one
//! takes and the slowest hundredth of the last minute's. A number that changes moves nothing: each has the room of its longest.
use windows_sys::Win32::Graphics::Gdi::*;

use super::super::f1::overlay::dfont::{self, Shapes, Texels};
use super::super::page::Colour;
use super::super::paint::Canvas;
use super::draw::{theme, wide};
use crate::panels::theme as look;

/// It is laid out for a screen so many lines high.
const LINES: f32 = 941.0;
/// How high it is there, and the room at its two ends.
const HIGH: f32 = 34.0;
const PAD: [f32; 2] = [12.0, 15.0];
/// How high the S is, the engine's name, the figures, and what they are counted in.
const SIGN: f32 = 15.0;
const NAME: f32 = 14.5;
const FIGURE: f32 = 19.5;
const LABEL: f32 = 12.5;
/// The room between a figure and its label, and between two of such pairs.
const WITHIN: f32 = 4.5;
const BETWEEN: f32 = 13.0;
/// What stands beside the S.
const ENGINE: &str = "Fruki";
/// How strong the shade is if the player says nothing (`panel_opacity`, as [`super::Overlay`] hands it on), and how much of the game the
/// border covers then and above that: the look's 60 %. A weaker shade has a weaker border.
const USUAL: f32 = 0.72;
const BORDER: f32 = look::part(look::GLASS_BORDER_COVERS);

/// What it says.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Said {
    words: Vec<(String, Kind)>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Figure,
    /// ... of the pictures a second with generated ones.
    Shown,
    /// What the figure before it is counted in.
    Label,
    /// A label its figure follows.
    Before,
    /// ... that of the generated pictures.
    BeforeShown,
}

impl Said {
    /// `frame`, `slow`: milliseconds; `shown`: pictures a second, if some are generated; `detail`: more than how fast it is.
    pub(super) fn of(frame: Option<f32>, slow: Option<f32>, shown: Option<u32>, detail: bool) -> Said {
        let rate = |ms: f32| format!("{:.0}", 1000.0 / ms.max(0.001));
        let mut words = vec![(frame.map_or("-".into(), rate), Kind::Figure), ("FPS".into(), Kind::Label)];
        if let Some(n) = shown {
            words.extend([("FG".into(), Kind::BeforeShown), (n.to_string(), Kind::Shown)]);
        }
        if let Some(ms) = frame.filter(|_| detail) {
            words.extend([(format!("{ms:.1}"), Kind::Figure), ("ms".into(), Kind::Label)]);
        }
        if let Some(ms) = slow.filter(|_| detail) {
            words.extend([("1%".into(), Kind::Before), (rate(ms), Kind::Figure)]);
        }
        Said { words }
    }

    /// Its size and texels for a picture so many lines high, `scale` times as large as usual. The shade: how strong it is, and its colours at the
    /// corners (top left, top right, bottom left, bottom right).
    pub(super) fn paint(&self, pen: &mut Pen, height: u32, scale: f32, strength: f32, colours: &[Colour; 4]) -> ([u32; 2], Vec<u32>) {
        let (k, strength) = ((height as f32 / LINES).max(0.5) * scale, strength.clamp(0.0, 1.0));
        let high = (HIGH * k).ceil() as u32;
        // Every text stands on one line, the figures' middle on the pill's.
        let line = (high as f32 / 2.0 + FIGURE * k * 0.3635).round() as i32;
        let mut drawn = Vec::new();
        let sign = pen.sign(SIGN * k);
        let mut x = PAD[0] * k;
        drawn.push(([x.round() as i32, ((high as f32 - SIGN * k) / 2.0).round() as i32], sign, theme::SIGNATURE, NAME));
        x += dfont::signature_width(SIGN * k) + 7.0 * k;
        let name = pen.write(ENGINE, NAME * k, false, "");
        let named = name.wide;
        drawn.push(([x.round() as i32 - name.left, line - name.line], name, theme::TEXT_SECOND, NAME));
        x += named + 10.0 * k;
        // (A thin rule between who says it and what is said.)
        let rule = x.round() as u32;
        x += 1.0 + 7.0 * k - BETWEEN * k;
        let mut before = None;
        for (text, kind) in &self.words {
            let figure = matches!(kind, Kind::Figure | Kind::Shown);
            // (A figure and what it is counted in stand together, whichever comes first.)
            let within = matches!((before, kind), (Some(Kind::Figure | Kind::Shown), Kind::Label) | (Some(Kind::Before | Kind::BeforeShown), _));
            x += if within { WITHIN } else { BETWEEN } * k;
            before = Some(*kind);
            let colour = match kind {
                Kind::Figure => theme::TEXT_MAIN,
                Kind::Shown | Kind::BeforeShown => theme::ACCENT,
                Kind::Label | Kind::Before => theme::TEXT_SECOND,
            };
            // (The room of the longest a figure usually is: three figures, or two and a tenth.)
            let (size, room) = if figure { (FIGURE, if text.contains('.') { "00.0" } else { "000" }) } else { (LABEL, "") };
            let mask = pen.write(text, size * k, figure, room);
            let wide = mask.wide;
            drawn.push(([x.round() as i32 - mask.left, line - mask.line], mask, colour, size));
            x += wide;
        }
        let size = [(x + PAD[1] * k).ceil() as u32, high];
        let mut laid = Laid { size, texels: vec![[0; 4]; (size[0] * size[1]) as usize] };
        laid.fill([rule, (high as f32 * 0.31).round() as u32], [rule + 1, (high as f32 * 0.69).round() as u32], theme::TEXT_MAIN, 0.24);
        // (A dark halo, so that it can be read over a bright picture too; the stronger the shade, the less of it.)
        let halo = 1.0 - 0.6 * strength;
        for (at, mask, colour, size) in &drawn {
            const DARK: Colour = look::rgb(look::TEXT_SHADOW);
            let off = ((size * k) / 14.0).round().max(1.0) as i32;
            for (by, colour, covers) in [
                ([off, off], DARK, 0.7 * halo),
                ([off, 0], DARK, 0.45 * halo),
                ([0, off], DARK, 0.5 * halo),
                ([-off, 0], DARK, 0.3 * halo),
                ([0, -off], DARK, 0.25 * halo),
                ([0, 0], *colour, 1.0),
            ] {
                laid.put([at[0] + by[0], at[1] + by[1]], mask, colour, covers);
            }
        }
        laid.glass(strength, colours);
        (size, laid.texels.iter().map(|&[r, g, b, a]| u32::from_be_bytes([a, r, g, b])).collect())
    }
}

/// Texels: red, green, blue, all multiplied by the fourth, how much they cover.
struct Laid {
    size: [u32; 2],
    texels: Vec<[u8; 4]>,
}

impl Laid {
    fn put(&mut self, at: [i32; 2], mask: &Mask, [r, g, b]: Colour, covers: f32) {
        for (i, &m) in mask.covers.iter().enumerate().filter(|(_, m)| **m > 0) {
            let [x, y] = [at[0] + (i as u32 % mask.size[0]) as i32, at[1] + (i as u32 / mask.size[0]) as i32];
            if x < 0 || y < 0 || x >= self.size[0] as i32 || y >= self.size[1] as i32 {
                continue;
            }
            let a = covers * f32::from(m) / 255.0;
            let texel = &mut self.texels[y as usize * self.size[0] as usize + x as usize];
            for (old, new) in texel.iter_mut().zip([r, g, b, 255]) {
                *old = (f32::from(new) * a + f32::from(*old) * (1.0 - a)).round() as u8;
            }
        }
    }

    /// A box from one corner to before the other, in a colour that covers so much.
    fn fill(&mut self, [x0, y0]: [u32; 2], [x1, y1]: [u32; 2], [r, g, b]: Colour, covers: f32) {
        let [w, h] = self.size;
        for y in y0.min(h)..y1.min(h) {
            for x in x0.min(w)..x1.min(w) {
                self.texels[(y * w + x) as usize] = [r, g, b, 255].map(|part| (f32::from(part) * covers).round() as u8);
            }
        }
    }

    /// Lays the glass under it all: a pill, filled with the shade in the colours of its corners, the border of green along its edge and a
    /// little light inside its top. Outside of the pill there is nothing.
    fn glass(&mut self, strength: f32, colours: &[Colour; 4]) {
        let [w, h] = self.size;
        let (across, round) = (w as f32, h as f32 / 2.0);
        let edge = (strength / USUAL).min(1.0);
        // What lies under a texel, by so much: it shows where the texel does not cover yet.
        let under = |texel: &mut [u8; 4], colour: [f32; 3], covers: f32| {
            let add = covers * (1.0 - f32::from(texel[3]) / 255.0);
            for (part, colour) in texel.iter_mut().zip(colour) {
                *part = (f32::from(*part) + add * colour).round().min(255.0) as u8;
            }
            texel[3] = (f32::from(texel[3]) + add * 255.0).round().min(255.0) as u8;
        };
        let (line, light) = (look::rgb(look::GLASS_BORDER).map(f32::from), look::rgb(look::GLASS_BORDER_LIGHT).map(f32::from));
        for (i, texel) in self.texels.iter_mut().enumerate() {
            let [x, y] = [(i as u32 % w) as f32 + 0.5, (i as u32 / w) as f32 + 0.5];
            // How far outside of the pill the texel is: its ends are half circles.
            let beyond = (x - across / 2.0).abs() - (across / 2.0 - round);
            let outside = if beyond <= 0.0 { (y - round).abs() - round } else { (beyond * beyond + (y - round) * (y - round)).sqrt() - round };
            let inside = (0.5 - outside).clamp(0.0, 1.0);
            if inside <= 0.0 {
                *texel = [0; 4];
                continue;
            }
            under(texel, line, inside * (1.5 + outside).clamp(0.0, 1.0) * BORDER * edge);
            if beyond <= 0.0 && y > 1.0 && y < 2.0 {
                under(texel, light, look::part(look::GLASS_BORDER_LIGHT_COVERS) * edge);
            }
            let [fx, fy] = [x / across, y / h as f32];
            let shade = [0, 1, 2].map(|c| {
                let [a, b, d, e] = colours.map(|colour| f32::from(colour[c]));
                let (top, bottom) = (a + (b - a) * fx, d + (e - d) * fx);
                top + (bottom - top) * fy
            });
            under(texel, shade, strength * inside);
        }
    }
}

/// How much a text covers of each texel (0 to 255).
struct Mask {
    size: [u32; 2],
    covers: Vec<u8>,
    /// How far from its left edge the text begins, and how far below its top edge the line is that it stands on.
    left: i32,
    line: i32,
    /// How much room it takes.
    wide: f32,
}

/// Draws words larger than they are wanted and makes them smaller: Windows fits small letters to the texels, which leaves holes in words.
pub(super) struct Pen {
    canvas: Canvas,
    /// The letters made so far: how high, and whether they are the figures'.
    fonts: Vec<(u32, bool, HFONT)>,
}

impl Pen {
    const ROOM: [u32; 2] = [4096, 512];

    pub(super) fn new() -> Result<Pen, String> {
        Ok(Pen { canvas: Canvas::new(Self::ROOM.map(|n| n as usize))?, fonts: Vec::new() })
    }

    /// The signature, so high: the slanted F.
    fn sign(&mut self, high: f32) -> Mask {
        let size = [dfont::signature_width(high).ceil() as u32 + 1, high.ceil() as u32 + 1];
        let mut texels = vec![0u32; (size[0] * size[1]) as usize];
        if let Some(mut shapes) = Texels::of(&mut texels, size.map(|n| n as usize)) {
            shapes.signature((0.0, 0.0), high, Some((255, 255, 255)));
        }
        Mask { size, covers: texels.iter().map(|t| (t & 255) as u8).collect(), left: 0, line: 0, wide: dfont::signature_width(high) }
    }

    /// The letters so high, in Inter as the menu has it: the heavier cut for figures. Where Windows did not take Inter, those this panel had.
    fn letters(&mut self, high: u32, figure: bool) -> HFONT {
        if let Some(found) = self.fonts.iter().find(|f| (f.0, f.1) == (high, figure)) {
            return found.2;
        }
        let before = wide(if figure { "Bahnschrift SemiBold Condensed\0" } else { "Verdana\0" });
        let (name, weight) = dfont::ui_family(figure).unwrap_or((before.as_slice(), if figure { FW_SEMIBOLD } else { FW_NORMAL } as i32));
        // SAFETY: a plain creation; the name ends with a nought.
        let font = unsafe {
            let (set, precision, clip) = (DEFAULT_CHARSET as u32, OUT_TT_PRECIS as u32, CLIP_DEFAULT_PRECIS as u32);
            let family = u32::from(VARIABLE_PITCH | FF_SWISS);
            CreateFontW(-(high as i32), 0, 0, 0, weight, 0, 0, 0, set, precision, clip, ANTIALIASED_QUALITY as u32, family, name.as_ptr())
        };
        // (A panel has a handful of sizes; one that is made larger and smaller all the time does not keep them all.)
        if self.fonts.len() >= 12 {
            // SAFETY: made here, once each, and not chosen now.
            self.fonts.drain(..).for_each(|(.., font)| _ = unsafe { DeleteObject(font) });
        }
        self.fonts.push((high, figure, font));
        font
    }

    /// A text so high. `figure`: a number, every figure of it in a cell as wide as the widest, at the right end of the room that `room` would
    /// take (if that is more than its own).
    fn write(&mut self, text: &str, size: f32, figure: bool, room: &str) -> Mask {
        let size = size.round().max(1.0) as u32;
        let times = (Self::ROOM[1] / (size * 2)).clamp(1, 4);
        let font = self.letters(size * times, figure);
        let (text, room, dc) = (wide(text), wide(room), self.canvas.dc());
        // SAFETY: the canvas's own; the letters live as long as the pen, and are not chosen any more after this.
        let (own, all, rise, down) = unsafe {
            let before = SelectObject(dc, font);
            let mut said = TEXTMETRICW::default();
            GetTextMetricsW(dc, &mut said);
            let own = if figure { dfont::figures_width(dc, &text) } else { super::draw::width_of(dc, &text) };
            let all = if figure { own.max(dfont::figures_width(dc, &room)) } else { own };
            SelectObject(dc, before);
            (own.max(1) as u32, all.max(1) as u32, said.tmAscent.max(0) as u32, said.tmHeight.max(1) as u32)
        };
        // (The line the text stands on falls between two of the smaller texels, so that all words stand on the same.)
        let lead = (times - rise % times) % times;
        // A texel of room on the left and three on the right, for what reaches beyond the text's own.
        let [w, h] = [(all.div_ceil(times) + 4).min(Self::ROOM[0] / times), (lead + down).div_ceil(times).min(Self::ROOM[1] / times)];
        // (Only what is drawn on is wiped: the canvas is large.)
        self.canvas.texels().chunks_exact_mut(Self::ROOM[0] as usize).take((h * times) as usize).for_each(|row| row[..(w * times) as usize].fill(0));
        // SAFETY: as above; texts are as long as is said.
        unsafe {
            let before = SelectObject(dc, font);
            SetTextColor(dc, 0xff_ffff);
            let x = (times + all - own) as i32;
            if figure {
                dfont::figures_out(dc, x, lead as i32, &text);
            } else {
                TextOutW(dc, x, lead as i32, text.as_ptr(), text.len() as i32);
            }
            SelectObject(dc, before);
        }
        let mut sums = vec![0u32; (w * h) as usize];
        for (y, row) in self.canvas.texels().chunks_exact(Self::ROOM[0] as usize).take((h * times) as usize).enumerate() {
            for (x, &t) in row[..(w * times) as usize].iter().enumerate() {
                let covers = (t & 255).max(t >> 8 & 255).max(t >> 16 & 255);
                sums[y / times as usize * w as usize + x / times as usize] += covers;
            }
        }
        // (Thin strokes made smaller look faint: they are lifted a little.)
        let lifted = |sum: u32| ((sum as f32 / (times * times * 255) as f32).powf(0.8) * 255.0).round() as u8;
        Mask { size: [w, h], covers: sums.into_iter().map(lifted).collect(), left: 1, line: ((lead + rise) / times) as i32, wide: all as f32 / times as f32 }
    }
}

impl Drop for Pen {
    fn drop(&mut self) {
        // SAFETY: made here, once each, and not chosen any more.
        self.fonts.iter().for_each(|&(.., font)| _ = unsafe { DeleteObject(font) });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_says_what_is_known() {
        let words = |said: Said| said.words.into_iter().map(|w| w.0).collect::<Vec<_>>().join(" ");
        assert_eq!(words(Said::of(Some(16.7), Some(20.0), None, true)), "60 FPS 16.7 ms 1% 50");
        assert_eq!(words(Said::of(Some(16.7), None, Some(118), true)), "60 FPS FG 118 16.7 ms");
        assert_eq!(words(Said::of(Some(16.7), Some(20.0), None, false)), "60 FPS");
        assert_eq!(words(Said::of(None, None, None, true)), "- FPS");
    }

    #[test]
    fn its_shade_is_light_and_its_words_are_not() {
        let said = Said::of(Some(16.7), Some(20.0), None, true);
        let mut pen = Pen::new().unwrap();
        let ([w, h], texels) = said.paint(&mut pen, 1080, 1.0, 0.45, &[[0; 3]; 4]);
        assert_eq!((h, texels.len()), (40, (w * h) as usize));
        let at = |x: u32, y: u32| texels[(y * w + x) as usize];
        // It is a pill: nothing in its corners, the shade inside of it, and a border along its edge that covers more than the shade.
        assert_eq!([at(0, 0), at(w - 1, 0), at(0, h - 1), at(w - 1, h - 1)], [0; 4]);
        assert_eq!(at(6, h / 2), 115 << 24, "black, multiplied by how much it covers");
        assert!(at(w / 2, 0) >> 24 > 150 && at(w / 2, h - 1) >> 24 > 150, "{:08x}", at(w / 2, 0));
        let white = 0xff00_0000 | u32::from_be_bytes([0, theme::TEXT_MAIN[0], theme::TEXT_MAIN[1], theme::TEXT_MAIN[2]]);
        assert!(texels.iter().filter(|&&t| t == white).count() > 50, "the figures are white");
        // Every colour is multiplied by how much its texel covers.
        assert!(texels.iter().all(|t| [16, 8, 0].iter().all(|shift| t >> shift & 255 <= t >> 24)));
        let (large, _) = said.paint(&mut pen, 1080, 2.0, 0.45, &[[0; 3]; 4]);
        assert!(large[1] == 79 || large[1] == 78, "{large:?}");
        // Without a shade there is no border either: the words alone.
        let (_, bare) = said.paint(&mut pen, 1080, 1.0, 0.0, &[[0; 3]; 4]);
        assert_eq!((bare[(w / 2) as usize], bare[(h / 2 * w + 6) as usize]), (0, 0));
    }

    #[test]
    fn a_number_that_changes_moves_nothing() {
        let mut pen = Pen::new().unwrap();
        let mut size = |frame: f32, slow: f32, shown| Said::of(Some(frame), Some(slow), shown, true).paint(&mut pen, 1080, 1.0, 0.45, &[[0; 3]; 4]).0;
        // (111 a second and 9.0 ms each, 71 and 14.1: other figures, and as many or fewer of them.)
        assert_eq!(size(9.0, 9.9, None), size(14.1, 25.0, None));
        assert_eq!(size(9.0, 9.9, Some(222)), size(14.1, 25.0, Some(71)));
        assert!(size(9.0, 9.9, Some(222))[0] > size(9.0, 9.9, None)[0]);
        // What is generated is told from what the engine draws by its colour. (The mark has it too, in both.)
        let accent = 0xff00_0000 | u32::from_be_bytes([0, theme::ACCENT[0], theme::ACCENT[1], theme::ACCENT[2]]);
        let mut count = |shown| Said::of(Some(16.7), None, shown, true).paint(&mut pen, 1080, 1.0, 0.45, &[[0; 3]; 4]).1.iter().filter(|&&t| t == accent).count();
        assert!(count(Some(118)) > count(None) + 50, "{} {}", count(Some(118)), count(None));
    }
}
