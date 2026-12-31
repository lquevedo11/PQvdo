//! The achievements' page over the whole picture, as [`crate::achievements`] fills it. (the base's `overlay/hub.rs`, GPL-3.0-or-later.) Laid out on
//! 1920 x 1080 and scaled: the mark, the title and the tabs at the top; two cards of glass, eight rows a page on the left with a bar, the
//! chosen one on the right with its picture and all progress under it; and the buttons at the bottom. Behind it a picture
//! ([`set_background`]) under the look's veil, or deep black that runs down into the night's blue. In the one look's colours (`theme.rs`):
//! what is unlocked has the accent, and nothing has a colour for how rare it is.

use std::sync::{Arc, Mutex};

use super::f1::overlay::dfont::{Canvas, Face, Rgb, Shapes};
use super::awards_glyphs as glyphs;
use super::words::say;

/// One row of the list.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct HubRow {
    /// The achievement's index (id - 1), for its picture.
    pub(crate) index: usize,
    pub(crate) name: String,
    pub(crate) points: u32,
    /// The share of players who have it ("35.4%"), and whether that makes it rare.
    pub(crate) share: String,
    pub(crate) rare: bool,
    pub(crate) unlocked: bool,
    pub(crate) pinned: bool,
}

/// The selected achievement, on the right.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct HubDetail {
    /// The achievement's index (id - 1), for its picture.
    pub(crate) index: usize,
    pub(crate) name: String,
    pub(crate) description: String,
    /// "Unlocked" or "Locked".
    pub(crate) status: String,
    pub(crate) unlocked: bool,
    pub(crate) points: u32,
    /// "35.4% of players".
    pub(crate) share: String,
    /// The unlock date, or the percent reached while locked (may be empty).
    pub(crate) note: String,
}

/// What the hub shows, in the reader's language.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct HubView {
    pub(crate) title: String,
    pub(crate) tabs: Vec<String>,
    pub(crate) tab: usize,
    /// "54 achievements" (and the order, when it is not the title's) and "12 unlocked", over the list.
    pub(crate) count_left: String,
    pub(crate) count_right: String,
    /// The rows of the page shown, and which of them is selected.
    pub(crate) rows: Vec<HubRow>,
    pub(crate) selected: usize,
    /// The page shown and how many there are (the scroll bar).
    pub(crate) page: usize,
    pub(crate) pages: usize,
    /// "3 / 54" under the list, or the empty text.
    pub(crate) counter: String,
    pub(crate) empty: Option<String>,
    pub(crate) detail: Option<HubDetail>,
    pub(crate) progress_label: String,
    /// 0..=1.
    pub(crate) progress: f32,
    pub(crate) score: String,
    pub(crate) score_label: String,
    pub(crate) earned: String,
    pub(crate) earned_label: String,
    /// The footer: the captions of the order, of the primary action (pin/unpin) and of Back.
    pub(crate) sort: String,
    pub(crate) primary: Option<String>,
    pub(crate) back: String,
    /// Pad prompts (LB, RB, A, B) as Xbox or PlayStation buttons, or keys (Q, E, Enter, Esc).
    pub(crate) prompts: Prompts,
    /// A line under the list (a save failure), may be empty.
    pub(crate) note: String,
}

/// What the prompts show.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Prompts {
    #[default]
    Keys,
    Xbox,
    PlayStation,
}

/// The prompts the page uses; the first four have pictures.
#[derive(Clone, Copy)]
enum Button {
    Prev,
    Next,
    Select,
    Back,
    Sort,
}

/// How wide the cap of a key named so is.
fn key_width(key: &str) -> f32 {
    match key.chars().count() {
        0..=2 => 31.0,
        3..=5 => 48.0,
        _ => 62.0,
    }
}

impl Prompts {
    fn key(self, b: Button) -> &'static str {
        match b {
            Button::Prev => "Q",
            Button::Next => "E",
            Button::Select => "Enter",
            Button::Back => "Esc",
            Button::Sort => "Space",
        }
    }

    /// The button's picture, straight-alpha BGRA `glyphs::SIDE` square; none for keys and for Sort's.
    fn glyph(self, b: Button) -> Option<&'static [u8]> {
        static DECODED: std::sync::OnceLock<Vec<Vec<u8>>> = std::sync::OnceLock::new();
        let all = DECODED.get_or_init(|| {
            [glyphs::XB_LB, glyphs::XB_RB, glyphs::XB_A, glyphs::XB_B, glyphs::PS_LB, glyphs::PS_RB, glyphs::PS_A, glyphs::PS_B]
                .iter()
                .map(|rle| glyphs::decode(rle))
                .collect()
        });
        let set = match self {
            _ if matches!(b, Button::Sort) => return None,
            Prompts::Keys => return None,
            Prompts::Xbox => 0,
            Prompts::PlayStation => 4,
        };
        all.get(set + b as usize).map(Vec::as_slice)
    }
}

/// The background picture: width, height and BGR pixels.
type Picture = (u32, u32, Arc<Vec<u8>>);

static BACKGROUND: Mutex<Option<Picture>> = Mutex::new(None);
/// The background scaled to the last output size painted.
static SCALED: Mutex<Option<((u32, u32), Arc<Vec<u8>>)>> = Mutex::new(None);

/// Sets the page's background picture (`w` x `h` BGR).
pub(crate) fn set_background(w: u32, h: u32, bgr: Vec<u8>) {
    if w == 0 || h == 0 || bgr.len() != (w * h * 3) as usize {
        return;
    }
    *BACKGROUND.lock().unwrap_or_else(|e| e.into_inner()) = Some((w, h, Arc::new(bgr)));
    *SCALED.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// The background scaled to cover `w` x `h` (cut at the sides or top and bottom), once a size.
fn background_for(w: u32, h: u32) -> Option<Arc<Vec<u8>>> {
    let (sw, sh, src) = BACKGROUND.lock().unwrap_or_else(|e| e.into_inner()).clone()?;
    let mut scaled = SCALED.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((size, px)) = scaled.as_ref()
        && *size == (w, h)
    {
        return Some(px.clone());
    }
    let mut px = cover(&src, sw, sh, w, h);
    // The veil of a page that takes the whole screen lies over it, so that the cards and the words read on any picture: once for this size.
    for bgr in px.chunks_exact_mut(3) {
        let (r, g, b) = look::over(look::VEIL, look::VEIL_COVERS, (bgr[2], bgr[1], bgr[0]));
        bgr.copy_from_slice(&[b, g, r]);
    }
    let px = Arc::new(px);
    *scaled = Some(((w, h), px.clone()));
    Some(px)
}

/// `src` (`sw` x `sh` BGR) scaled, bilinear, to cover `w` x `h`, centred.
fn cover(src: &[u8], sw: u32, sh: u32, w: u32, h: u32) -> Vec<u8> {
    let s = (w as f32 / sw as f32).max(h as f32 / sh as f32);
    let (ox, oy) = ((sw as f32 * s - w as f32) / 2.0, (sh as f32 * s - h as f32) / 2.0);
    let mut out = vec![0u8; (w * h * 3) as usize];
    for y in 0..h {
        let v = ((y as f32 + 0.5 + oy) / s - 0.5).clamp(0.0, (sh - 1) as f32);
        let (v0, fv) = (v as u32, v.fract());
        let v1 = (v0 + 1).min(sh - 1);
        for x in 0..w {
            let u = ((x as f32 + 0.5 + ox) / s - 0.5).clamp(0.0, (sw - 1) as f32);
            let (u0, fu) = (u as u32, u.fract());
            let u1 = (u0 + 1).min(sw - 1);
            let at = |uu: u32, vv: u32, c: u32| f32::from(src[((vv * sw + uu) * 3 + c) as usize]);
            for c in 0..3 {
                let top = at(u0, v0, c) * (1.0 - fu) + at(u1, v0, c) * fu;
                let low = at(u0, v1, c) * (1.0 - fu) + at(u1, v1, c) * fu;
                out[((y * w + x) * 3 + c) as usize] = (top * (1.0 - fv) + low * fv).round() as u8;
            }
        }
    }
    out
}

/// The pictures, by index: `ICON_SIDE` square straight-alpha BGRA, set once read.
static ICONS: Mutex<Option<Arc<Vec<Option<Vec<u8>>>>>> = Mutex::new(None);
/// The pictures' side in pixels.
pub(crate) const ICON_SIDE: u32 = 128;

/// Sets the achievements' pictures (index = id - 1; `None` draws a mark instead).
pub(crate) fn set_icons(icons: Vec<Option<Vec<u8>>>) {
    *ICONS.lock().unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(icons));
}

fn icons() -> Option<Arc<Vec<Option<Vec<u8>>>>> {
    ICONS.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// How high the pad's buttons are beside the tabs and in the foot, a little over the keys.
const TAB_PAD: f32 = 27.0;
const FOOT_PAD: f32 = 30.0;
const GRID: (f32, f32) = (1920.0, 1080.0);
// The one look's colours (`theme.rs`), by what this page writes with them.
use super::theme as look;
const FG: Rgb = look::TEXT_MAIN;
const MUTED: Rgb = look::TEXT_SECOND;
/// Legends and what only informs.
const THIRD: Rgb = look::TEXT_THIRD;
const ACCENT: Rgb = look::ACCENT;
const INK: Rgb = look::ON_PRIMARY;
const TRACK: Rgb = look::TRACK;
/// Without a picture behind it: from the page's top to its bottom.
const GROUND: [Rgb; 2] = [look::VEIL, look::GLASS_LOW];

/// Where the grid lands on the output: scale and offset.
#[derive(Clone, Copy)]
struct Fit {
    s: f32,
    x: f32,
    y: f32,
}

impl Fit {
    fn new(w: u32, h: u32) -> Fit {
        let s = (w as f32 / GRID.0).min(h as f32 / GRID.1);
        Fit { s, x: (w as f32 - GRID.0 * s) / 2.0, y: (h as f32 - GRID.1 * s) / 2.0 }
    }

    fn px(self, v: f32) -> f32 {
        v * self.s
    }

    fn at(self, x: f32, y: f32) -> (i32, i32) {
        ((self.x + x * self.s).round() as i32, (self.y + y * self.s).round() as i32)
    }

    fn rect(self, x: f32, y: f32, w: f32, h: f32) -> (f32, f32, f32, f32) {
        let (x0, y0) = (self.x + x * self.s, self.y + y * self.s);
        (x0, y0, x0 + w * self.s, y0 + h * self.s)
    }

    fn face(self, size: f32, bold: bool) -> Face {
        Face::ui((size * self.s).round().max(9.0) as u32, bold)
    }
}

struct Paint {
    c: Canvas,
    f: Fit,
}

impl Paint {
    fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, radius: f32, col: Rgb, alpha: f32) {
        let r = self.f.rect(x, y, w, h);
        let radius = self.f.px(radius);
        self.c.round_rect(r, radius, col, col, alpha, None);
    }

    /// A box on the grid, on whole pixels: a straight edge is sharp.
    fn whole(&self, x: f32, y: f32, w: f32, h: f32) -> (f32, f32, f32, f32) {
        let (x0, y0, x1, y1) = self.f.rect(x, y, w, h);
        (x0.round(), y0.round(), x1.round(), y1.round())
    }

    /// A card of glass over what is behind the page: the look's fill, which covers it wholly (and so is laid a row at a time), its border and the light inside its top edge.
    fn card(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let (r, radius) = (self.whole(x, y, w, h), self.f.px(16.0));
        self.c.round_down(r, radius, look::GLASS_TOP, look::GLASS, look::GLASS_RUN, 1.0);
        self.c.glass_border(r, radius);
    }

    /// A thin line across, one pixel whatever the picture's size.
    fn line(&mut self, x: f32, y: f32, w: f32) {
        let (x0, y0, x1, _) = self.whole(x, y, w, 1.0);
        self.c.separator(x0, x1, y0);
    }

    /// Text in a box: left, centred or right; shrunk (then cut) to fit its width; centred
    /// in the box's height.
    /// The picture of achievement `index` in a square box, or `false` when there is none.
    fn picture(&mut self, icons: Option<&[Option<Vec<u8>>]>, index: usize, x: f32, y: f32, size: f32, radius: f32, dim: bool) -> bool {
        let Some(Some(bgra)) = icons.and_then(|i| i.get(index)) else { return false };
        let (x0, y0, x1, _) = self.f.rect(x, y, size, size);
        self.c.image(bgra, ICON_SIDE, (x0, y0, x1 - x0), self.f.px(radius), dim);
        true
    }

    fn text(&mut self, s: &str, x: f32, y: f32, w: f32, h: f32, size: f32, col: Rgb, bold: bool, align: Align) {
        if s.is_empty() {
            return;
        }
        let room = self.f.px(w) as i32;
        let mut face = self.f.face(size, bold);
        let width = self.c.text_width(s, face);
        if width > room && width > 0 {
            face = self.f.face((size * room as f32 / width as f32).max(12.0), bold);
        }
        let s = self.c.fitted(s, face, room).to_owned();
        let (tw, th) = self.c.text_size(&s, face);
        let (left, top) = self.f.at(x, y);
        let ty = top + (self.f.px(h) as i32 - th) / 2;
        let tx = match align {
            Align::Left => left,
            Align::Centre => left + (room - tw) / 2,
            Align::Right => left + room - tw,
        };
        self.c.text(tx, ty, &s, face, col, 0);
    }

    /// Text wrapped on words into `lines` lines at most, centred.
    fn wrapped(&mut self, s: &str, x: f32, y: f32, w: f32, line_h: f32, lines: usize, size: f32, col: Rgb) {
        let face = self.f.face(size, false);
        let room = self.f.px(w) as i32;
        let mut out: Vec<String> = Vec::new();
        let mut line = String::new();
        for word in s.split_whitespace() {
            let tried = if line.is_empty() { word.to_owned() } else { format!("{line} {word}") };
            if self.c.text_width(&tried, face) <= room || line.is_empty() {
                line = tried;
            } else {
                out.push(std::mem::replace(&mut line, word.to_owned()));
            }
        }
        if !line.is_empty() {
            out.push(line);
        }
        if out.len() > lines {
            out.truncate(lines);
            if let Some(last) = out.last_mut() {
                last.push('…');
            }
        }
        for (i, l) in out.iter().enumerate() {
            self.text(l, x, y + i as f32 * line_h, w, line_h, size, col, false, Align::Centre);
        }
    }

    /// Prompt `b` with its left edge at `x`, centred on `mid`: the pad's button
    /// picture `pad` high, or a key cap `key_h` high. Returns its width.
    fn prompt(&mut self, prompts: Prompts, b: Button, x: f32, mid: f32, pad: f32, key_h: f32) -> f32 {
        if let Some(bgra) = prompts.glyph(b) {
            let (x0, y0, x1, _) = self.f.rect(x, mid - pad / 2.0, pad, pad);
            self.c.image(bgra, glyphs::SIDE, (x0, y0, x1 - x0), 0.0, false);
            return pad;
        }
        if prompts != Prompts::Keys {
            self.left_button(prompts, x, mid, pad);
            return pad;
        }
        let key = say(prompts.key(b));
        let w = key_width(&key);
        self.badge(x, mid - key_h / 2.0, w, key_h, &key);
        w
    }

    /// The left of a pad's four buttons (X, or the square), drawn to match the pictures of the others: a light disc with a dark mark.
    fn left_button(&mut self, prompts: Prompts, x: f32, mid: f32, side: f32) {
        let (light, dark) = (look::KNOB, INK);
        self.rect(x, mid - side / 2.0, side, side, side / 2.0, light, 1.0);
        if prompts == Prompts::Xbox {
            return self.text("X", x, mid - side / 2.0, side, side, side * 0.72, dark, true, Align::Centre);
        }
        let (edge, line) = (side * 0.46, side * 0.09);
        let at = |inset: f32| (x + (side - edge) / 2.0 + inset, mid - edge / 2.0 + inset, edge - 2.0 * inset);
        for (inset, col) in [(0.0, dark), (line, light)] {
            let (x, y, w) = at(inset);
            self.rect(x, y, w, w, 0.0, col, 1.0);
        }
    }

    /// A key cap with its name: lower glass with a control's outline.
    fn badge(&mut self, x: f32, y: f32, w: f32, h: f32, key: &str) {
        let (r, radius) = (self.whole(x, y, w, h), self.f.px(6.0));
        self.c.round_down(r, radius, look::GLASS_LOW, look::GLASS_LOW, 1.0, 1.0);
        self.c.rim(r, radius, look::CONTROL_RIM, 1.0, 1.0);
        let size = if key.chars().count() > 2 { 12.0 } else { 15.0 };
        self.text(key, x + 2.0, y, w - 4.0, h, size, FG, true, Align::Centre);
    }
}

#[derive(Clone, Copy)]
enum Align {
    Left,
    Centre,
    Right,
}

/// The tabs' left edges and widths on the grid.
fn tab_boxes(n: usize) -> Vec<(f32, f32)> {
    let mut x = 92.0;
    (0..n)
        .map(|_| {
            let b = (x, 180.0);
            x += 186.0;
            b
        })
        .collect()
}

fn background(p: &mut Paint) {
    let (w, h) = (p.c.width, p.c.height);
    if let Some(bgr) = background_for(w, h) {
        p.c.fill_bgr(&bgr);
        return;
    }
    // (Each row's colour is worked out once.)
    p.c.round_down((0.0, 0.0, w as f32, h as f32), 0.0, GROUND[0], GROUND[1], 1.0, 1.0);
}

/// The page for a picture of that size; none on one too small to read it.
pub(super) fn paint(v: &HubView, [w, h]: [u32; 2]) -> Option<super::Pane> {
    let f = Fit::new(w, h);
    if f.s < 0.3 {
        return None;
    }
    let mut p = Paint { c: Canvas::new(w, h)?, f };
    p.c.clear(GROUND[1]);
    background(&mut p);
    let icons = icons();
    let icons = icons.as_deref().map(Vec::as_slice);
    // (A unit of the look is a pixel of the grid.)
    let u = f.s;

    // The head: the mark, the title, and whose page it is; under it the tabs, the chosen one in its pill.
    let (sx, sy, ..) = p.whole(47.0, 31.0, 0.0, 0.0);
    p.c.signature((sx, sy), f.px(40.0), None);
    p.text(&v.title, 100.0, 25.0, 1000.0, 54.0, 34.0, FG, true, Align::Left);
    p.text("FRUKI", 1573.0, 38.0, 300.0, 28.0, 13.0, THIRD, true, Align::Right);
    p.prompt(v.prompts, Button::Prev, 45.0, 116.5, TAB_PAD, 23.0);
    let boxes = tab_boxes(v.tabs.len());
    for (i, (label, &(x, tw))) in v.tabs.iter().zip(&boxes).enumerate() {
        let active = i == v.tab;
        if active {
            let pill = p.whole(x, 100.0, tw, 33.0);
            p.c.chosen_pill(pill);
        }
        p.text(label, x + 14.0, 100.0, tw - 28.0, 33.0, 18.0, if active { FG } else { MUTED }, true, Align::Centre);
    }
    let after = boxes.last().map_or(92.0, |&(x, tw)| x + tw + 12.0);
    p.prompt(v.prompts, Button::Next, after, 116.5, TAB_PAD, 23.0);

    // The list, on its card.
    p.card(31.0, 158.0, 812.0, 846.0);
    p.text(&v.count_left, 59.0, 174.0, 448.0, 34.0, 19.0, FG, true, Align::Left);
    p.text(&v.count_right, 500.0, 174.0, 294.0, 34.0, 17.0, MUTED, false, Align::Right);
    if let Some(empty) = &v.empty {
        p.text(empty, 59.0, 221.0, 735.0, 78.0, 22.0, MUTED, false, Align::Left);
    }
    for (slot, row) in v.rows.iter().enumerate() {
        let y = 221.0 + slot as f32 * 84.0;
        let selected = slot == v.selected;
        if selected {
            let chosen = p.whole(47.0, y, 759.0, 78.0);
            p.c.chosen_row(chosen, u);
        } else if slot + 1 != v.selected && slot + 1 < v.rows.len() {
            // A thin line under it, but not beside the chosen one.
            p.line(63.0, y + 81.0, 731.0);
        }
        // Where its picture is: a tile of lower glass; without one, a mark that has the accent once it is unlocked.
        p.rect(63.0, y + 13.0, 52.0, 52.0, 8.0, look::GLASS_LOW, 1.0);
        if !p.picture(icons, row.index, 63.0, y + 13.0, 52.0, 8.0, !row.unlocked) {
            p.rect(77.0, y + 27.0, 24.0, 24.0, 12.0, if row.unlocked { ACCENT } else { TRACK }, 1.0);
        }
        p.text(&row.name, 132.0, y, 519.0, 78.0, 22.0, if row.unlocked || selected { FG } else { MUTED }, true, Align::Left);
        if row.pinned {
            p.rect(664.0, y + 34.0, 10.0, 10.0, 5.0, MUTED, 1.0);
        }
        p.text(if row.unlocked { "✓" } else { "•" }, 695.0, y, 30.0, 78.0, 21.0, if row.unlocked { ACCENT } else { THIRD }, true, Align::Centre);
        p.text(&format!("{} G", row.points), 733.0, y + 10.0, 56.0, 32.0, 19.0, MUTED, false, Align::Right);
        // (How rare it is has no colour of its own: the rare ones are written heavier.)
        p.text(&row.share, 733.0, y + 41.0, 56.0, 26.0, 16.0, if row.rare { FG } else { THIRD }, row.rare, Align::Right);
    }
    if v.pages > 1 {
        p.rect(823.0, 221.0, 4.0, 666.0, 2.0, TRACK, 1.0);
        let thumb = (666.0 / v.pages as f32).max(36.0);
        let offset = (666.0 - thumb) * v.page as f32 / (v.pages - 1).max(1) as f32;
        p.rect(823.0, 221.0 + offset, 4.0, thumb, 2.0, look::CONTROL_RIM, 1.0);
    }
    p.text(&v.counter, 59.0, 916.0, 500.0, 40.0, 19.0, MUTED, false, Align::Left);
    if !v.note.is_empty() {
        // (Something went wrong: the warning's colour, with its dot.)
        let (x, y, ..) = p.f.rect(64.0, 973.0, 0.0, 0.0);
        p.c.dot((x, y), f.px(8.0), look::WARNING);
        p.text(&v.note, 78.0, 959.0, 716.0, 28.0, 17.0, look::WARNING, false, Align::Left);
    }

    // The chosen one, on the other card: its picture in a frame, its name, what it is for, and whether it is unlocked.
    p.card(877.0, 158.0, 1012.0, 846.0);
    if let Some(d) = &v.detail {
        let (frame, radius) = (p.whole(1254.0, 212.0, 260.0, 260.0), f.px(16.0));
        p.c.round_down(frame, radius, look::GLASS_LOW, look::GLASS_LOW, 1.0, 1.0);
        p.c.rim(frame, radius, look::SEPARATOR, 1.0, 1.0);
        if !p.picture(icons, d.index, 1266.0, 224.0, 236.0, 8.0, !d.unlocked) {
            let ink = if d.unlocked { INK } else { FG };
            p.rect(1324.0, 282.0, 120.0, 120.0, 60.0, if d.unlocked { ACCENT } else { TRACK }, 1.0);
            p.text(&format!("{}", d.points), 1324.0, 312.0, 120.0, 40.0, 38.0, ink, true, Align::Centre);
            p.text("G", 1324.0, 350.0, 120.0, 26.0, 20.0, ink, true, Align::Centre);
        }
        p.text(&d.name, 909.0, 488.0, 950.0, 56.0, 32.0, FG, true, Align::Centre);
        p.wrapped(&d.description, 915.0, 548.0, 938.0, 32.0, 2, 22.0, MUTED);
        let status = format!("{} {}    {} G    {}", if d.unlocked { "✓" } else { "•" }, d.status, d.points, d.share);
        p.text(&status, 909.0, 626.0, 950.0, 40.0, 20.0, if d.unlocked { ACCENT } else { MUTED }, true, Align::Centre);
        p.text(&d.note, 909.0, 668.0, 950.0, 34.0, 17.0, THIRD, false, Align::Centre);
    }

    // Under a thin line all progress and the gamerscore.
    p.line(908.0, 734.0, 950.0);
    p.text(&v.progress_label, 908.0, 758.0, 800.0, 46.0, 24.0, FG, true, Align::Left);
    p.text(&format!("{:.0}%", v.progress * 100.0), 1714.0, 758.0, 144.0, 46.0, 24.0, ACCENT, true, Align::Right);
    let (x0, y, x1, _) = p.f.rect(908.0, 825.0, 950.0, 0.0);
    p.c.progress((x0, x1, y), u, v.progress);
    p.rect(910.0, 870.0, 29.0, 29.0, 14.5, ACCENT, 1.0);
    p.rect(912.0, 872.0, 25.0, 25.0, 12.5, look::GLASS_LOW, 1.0);
    p.text("G", 910.0, 869.0, 29.0, 30.0, 17.0, ACCENT, true, Align::Centre);
    p.text(&v.score, 949.0, 858.0, 291.0, 54.0, 30.0, FG, true, Align::Left);
    p.text(&v.score_label, 908.0, 912.0, 332.0, 30.0, 17.0, THIRD, false, Align::Left);
    p.text(&v.earned, 1250.0, 858.0, 332.0, 54.0, 30.0, FG, true, Align::Left);
    p.text(&v.earned_label, 1250.0, 912.0, 332.0, 30.0, 17.0, THIRD, false, Align::Left);

    // The footer, right-aligned, each key before what it does as in the menu's foot: [badge] [primary]   [badge] [back].
    let mut right = 1889.0;
    let mut item = |p: &mut Paint, caption: &str, b: Button| {
        let bw = if v.prompts == Prompts::Keys { key_width(&say(v.prompts.key(b))) } else { 42.0 };
        let face = p.f.face(20.0, true);
        let tw = (p.c.text_width(caption, face) as f32 / p.f.s).ceil().clamp(1.0, 480.0) + 4.0;
        let bx = right - tw - 11.0 - bw;
        p.prompt(v.prompts, b, bx, 1040.0, FOOT_PAD, 29.0);
        p.text(caption, right - tw, 1040.0 - 21.0, tw, 42.0, 20.0, FG, true, Align::Left);
        right = bx - 24.0;
    };
    item(&mut p, &v.back, Button::Back);
    if let Some(primary) = &v.primary {
        item(&mut p, primary, Button::Select);
    }
    item(&mut p, &v.sort, Button::Sort);
    let texel = |[r, g, b, a]: [u8; 4]| u32::from_le_bytes([b, g, r, a]);
    Some(super::Pane { at: [0, 0], size: [w, h], texels: p.c.rgba(GROUND[1], 0xFF).into_iter().map(texel).collect() })
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_grid_fits_inside_any_output_and_is_centred() {
        let f = super::Fit::new(2560, 1440);
        assert!((f.s - 4.0 / 3.0).abs() < 1e-5 && f.x.abs() < 1e-3 && f.y.abs() < 1e-3);
        let wide = super::Fit::new(3440, 1440);
        assert!((wide.s - 4.0 / 3.0).abs() < 1e-5);
        assert!((wide.x - (3440.0 - 2560.0) / 2.0).abs() < 1e-3);
    }

    #[test]
    fn the_background_covers_the_output_and_keeps_its_middle() {
        // 4 x 2, left half black, right half white, onto 2 x 2: cut at the sides.
        let mut src = vec![0u8; 4 * 2 * 3];
        for y in 0..2 {
            for x in 2..4 {
                for c in 0..3 {
                    src[(y * 4 + x) * 3 + c] = 255;
                }
            }
        }
        let out = super::cover(&src, 4, 2, 2, 2);
        assert_eq!(out.len(), 2 * 2 * 3);
        assert!(out[0] < 128 && out[3] > 128, "{out:?}");
    }

    #[test]
    fn pad_prompts_have_pictures_and_keys_none() {
        use super::{Button, Prompts};
        for b in [Button::Prev, Button::Next, Button::Select, Button::Back] {
            assert!(Prompts::Xbox.glyph(b).is_some() && Prompts::PlayStation.glyph(b).is_some());
            assert!(Prompts::Keys.glyph(b).is_none());
        }
        assert!([Prompts::Keys, Prompts::Xbox, Prompts::PlayStation].iter().all(|p| p.glyph(Button::Sort).is_none()), "drawn, not another button's picture");
        assert_ne!(Prompts::Xbox.glyph(Button::Select), Prompts::PlayStation.glyph(Button::Select));
    }

    #[test]
    fn five_tabs_fit_left_of_the_chosen_ones_picture() {
        let b = super::tab_boxes(5);
        assert_eq!(b.len(), 5);
        assert!(b[4].0 + b[4].1 + 12.0 + super::TAB_PAD < 1254.0);
    }

    #[test]
    fn the_page_covers_the_picture() {
        let view = super::HubView {
            title: "Achievements".into(),
            tabs: ["All", "Unlocked", "Locked", "Pinned"].map(String::from).to_vec(),
            tab: 1,
            count_left: "54".into(),
            count_right: "1".into(),
            rows: vec![super::HubRow { index: 0, name: "One".into(), points: 5, share: "0.6%".into(), rare: true, unlocked: true, pinned: true }],
            selected: 0,
            page: 0,
            pages: 2,
            counter: "1 / 54".into(),
            empty: None,
            detail: None,
            progress_label: "Progress".into(),
            progress: 0.5,
            score: "5 / 1000".into(),
            score_label: String::new(),
            earned: "1 / 54".into(),
            earned_label: String::new(),
            sort: "Sort".into(),
            primary: Some("Pin".into()),
            back: "Back".into(),
            prompts: super::Prompts::Xbox,
            note: String::new(),
        };
        let pane = super::paint(&view, [1280, 720]).expect("a page");
        assert_eq!((pane.at, pane.size, pane.texels.len()), ([0, 0], [1280, 720], 1280 * 720));
        assert!(pane.texels.iter().all(|t| t >> 24 == 0xFF), "nothing of the game shows through");
        let colour = |(r, g, b): super::Rgb| u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b);
        let at = |x: usize, y: usize| pane.texels[y * 1280 + x] & 0xFF_FFFF;
        assert_eq!(at(35, 173), colour(super::look::SELECTION), "the chosen row");
        assert_eq!(at(32, 173), colour(super::look::ACCENT), "its mark");
        // Nothing on it has a colour that is not the look's: no pink, and nothing brighter than the look's white but the pad's pictures.
        let pink = |t: u32| (t >> 16 & 255) > (t >> 8 & 255) + 24 && (t & 255) > (t >> 8 & 255) + 8;
        assert_eq!(pane.texels.iter().filter(|&&t| pink(t)).count(), 0);
        assert!(super::paint(&view, [320, 200]).is_none());
    }

    /// With `FRUKI_MOTOR_TEST_PICTURES` the page is written there, to be looked at: a full list with the chosen one beside it, in English and
    /// Spanish, 1080 and 2160 lines high, and the chosen one's card by itself.
    #[test]
    fn the_page_is_painted_in_the_look() {
        use crate::panels::f1::i18n::text;
        crate::panels::paint::tests::pictured(|language, lines, _| {
            let name = |i: usize| text(&format!("achievements.{:02}.name", i + 1)).to_owned();
            let rows: Vec<super::HubRow> = (0..8)
                .map(|i| super::HubRow { index: i, name: name(i), points: [5, 10, 20, 40][i % 4], share: format!("{:.1}%", 71.3 / (i as f32 * 2.7 + 1.0)), rare: i > 5, unlocked: i % 3 != 1, pinned: i == 2 })
                .collect();
            let tabs = ["all", "unlocked", "locked", "pinned", "rare"].map(|k| text(&format!("achievements.hub.{k}")).to_owned()).to_vec();
            let detail = super::HubDetail {
                index: 2,
                name: name(2),
                description: text("achievements.03.desc").to_owned(),
                status: text("achievements.hub.unlocked_one").to_owned(),
                unlocked: true,
                points: 20,
                share: text("achievements.hub.share").replace("{0}", "11.1%"),
                note: text("achievements.unlocked_on").replace("{0}", "2026-12-26"),
            };
            let mut view = super::HubView {
                title: text("achievements.title").to_owned(),
                tabs,
                tab: 0,
                count_left: text("achievements.hub.count").replace("{0}", "54"),
                count_right: text("achievements.hub.count_unlocked").replace("{0}", "36"),
                rows,
                selected: 2,
                page: 0,
                pages: 7,
                counter: "3 / 54".into(),
                empty: None,
                detail: Some(detail),
                progress_label: text("achievements.hub.progress").to_owned(),
                progress: 36.0 / 54.0,
                score: "640 / 1000".into(),
                score_label: text("achievements.hub.gamerscore").to_owned(),
                earned: "36 / 54".into(),
                earned_label: text("achievements.hub.unlocked").to_owned(),
                sort: text("achievements.hub.sort").to_owned(),
                primary: Some(text("achievements.hub.unpin").to_owned()),
                back: text("achievements.hub.back").to_owned(),
                prompts: super::Prompts::Keys,
                note: String::new(),
            };
            let [w, h] = [lines * 16 / 9, lines];
            let pane = super::paint(&view, [w, h]).expect("a page");
            crate::panels::paint::tests::picture(&format!("logros-lista-{language}-{lines}"), pane.size, &pane.texels, 0);
            // The chosen one's card by itself, as large as it is.
            let s = lines as f32 / 1080.0;
            let (x0, y0, cw, ch) = ((861.0 * s) as u32, (142.0 * s) as u32, (1044.0 * s) as u32, (878.0 * s) as u32);
            let card: Vec<u32> = (0..ch).flat_map(|y| pane.texels[((y0 + y) * w + x0) as usize..][..cw as usize].iter().copied()).collect();
            crate::panels::paint::tests::picture(&format!("logros-ficha-{language}-{lines}"), [cw, ch], &card, 0);
            // With a pad, one that is locked chosen, and something that went wrong.
            (view.prompts, view.selected, view.note) = (super::Prompts::Xbox, 1, text("achievements.hub.pins_not_saved").to_owned());
            let locked = super::HubDetail { index: 1, name: name(1), description: text("achievements.02.desc").to_owned(), status: text("achievements.hub.locked_one").to_owned(), unlocked: false, points: 10, share: text("achievements.hub.share").replace("{0}", "19.3%"), note: "40%".into() };
            view.detail = Some(locked);
            let pane = super::paint(&view, [w, h]).expect("a page");
            crate::panels::paint::tests::picture(&format!("logros-mando-{language}-{lines}"), pane.size, &pane.texels, 0);
        });
    }
}
