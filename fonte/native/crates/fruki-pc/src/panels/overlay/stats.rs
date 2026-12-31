//! The medium panel and the whole one, with what the base's F3 says (its `overlay/dstats.rs`), in the one look: a slim card of dark glass with round corners and a
//! border of green, the mark and the engine's name on top, then names on the left and numbers on the right with thin lines between the
//! parts, how long the last frames took as a line, the graphs, and bars split into what they are made of, the largest first, each part named
//! on a line of its own below.
use super::super::page::Colour;
use super::super::words::say;
use super::draw::{COVERS, Face, ROUND, Sheet, border, layout_scale, s, shadow, text_px, theme};

pub(super) const GRAPHS: usize = 4;
/// Samples across a graph, the newest on the right.
pub(super) const HISTORY: usize = 240;
/// As many of the last frames as the line of their times has room for (the figures keep so many).
pub(super) const FRAMES: usize = 200;
const GRAPH_NAMES: [&str; GRAPHS] = ["FPS/60", "CPU", "RAM", "VRAM"];
/// What stands on top of it.
const TITLE: &str = "FRUKI";
const WIDTH: u32 = 272;
/// The short name of the small parts together.
pub(super) const OTHER: &str = "OTH";

/// A part of a bar: its short name and its whole one, how much it is, and its colour.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Piece {
    pub(super) short: &'static str,
    pub(super) name: &'static str,
    pub(super) amount: u64,
    pub(super) colour: Colour,
}

/// The tones of a bar's parts, from the first: green running into the dark. A part's tone says where it is in the bar, and nothing more.
const TONES: [Colour; 7] = [theme::ACCENT, [0x24, 0xC2, 0xAF], theme::ACCENT_DEEP, [0x1B, 0x8C, 0x80], [0x24, 0x74, 0x6D], [0x2C, 0x60, 0x5E], theme::TRACK];

/// The largest first; those below `least` together at the end. Each in the tone of its place.
pub(super) fn largest_first(all: &[Piece], least: u64) -> Vec<Piece> {
    let (mut out, small): (Vec<_>, Vec<_>) = all.iter().cloned().partition(|p| p.amount >= least);
    out.sort_by_key(|p| std::cmp::Reverse(p.amount));
    let amount = small.iter().map(|p| p.amount).sum();
    if amount > 0 {
        out.push(Piece { short: OTHER, name: "", amount, colour: theme::TEXT_THIRD });
    }
    toned(&mut out);
    out
}

/// Gives each part but the small ones together the tone of its place.
pub(super) fn toned(pieces: &mut [Piece]) {
    for (i, piece) in pieces.iter_mut().filter(|p| p.short != OTHER).enumerate() {
        piece.colour = TONES[i.min(TONES.len() - 1)];
    }
}

/// The colour a part has in a bar: its own there, or that of the small ones together.
pub(super) fn tone_in(bar: &[Piece], short: &str) -> Colour {
    bar.iter().find(|p| p.short == short).map_or(theme::TEXT_THIRD, |p| p.colour)
}

/// Where the parts of a bar lie: a texel each at least, and none beyond the end.
fn spans(pieces: &[Piece], whole: u64, from: u32, to: u32) -> Vec<(u32, u32)> {
    let (across, whole, mut at) = (u64::from(to.saturating_sub(from)), whole.max(1), from);
    let mut span = |p: &Piece| {
        let end = (at + ((p.amount * across + whole / 2) / whole).max(1) as u32).min(to);
        (at < end).then(|| (std::mem::replace(&mut at, end), end))
    };
    pieces.iter().map_while(&mut span).collect()
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Row {
    /// A name and its number; `bold` alone: the first of them all, large; `small`: what matters less.
    Metric { label: &'static str, value: String, colour: Colour, bold: bool, small: bool },
    /// A part of the bar above it: a mark in its colour there, its name, and how much it is.
    Part { label: &'static str, value: String, colour: Colour },
    /// A name and its number over a bar that is filled so far (0 to 1); in a colour of what is wrong the bar has it too.
    Meter { label: &'static str, value: String, part: f32, colour: Colour },
    Line(String),
    Divider,
    /// How long the last frames took, the oldest first (milliseconds): a line across the panel.
    Trace(Vec<f32>),
    /// Parts side by side over `whole`, with a line at `mark`; `over`: what lies beyond that is too much.
    Bar { name: &'static str, pieces: Vec<Piece>, whole: u64, mark: u64, over: bool },
}

pub(super) fn metric(label: &'static str, value: String, colour: Colour) -> Row {
    Row::Metric { label, value, colour, bold: false, small: false }
}

pub(super) fn strong(label: &'static str, value: String, colour: Colour) -> Row {
    Row::Metric { label, value, colour, bold: true, small: false }
}

pub(super) fn small(label: &'static str, value: String, colour: Colour) -> Row {
    Row::Metric { label, value, colour, bold: false, small: true }
}

/// All that is on it.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Stats {
    pub(super) rows: Vec<Row>,
    /// The samples of each graph, the oldest first, 0 to 1.
    pub(super) graphs: Option<[Vec<f32>; GRAPHS]>,
    pub(super) below: Vec<Row>,
}

/// Its measures at a scale, in texels.
struct Measures {
    pct: u32,
    pad: u32,
    /// How high its head is, with the S and the engine's name; and where its rows begin, under the line below that.
    head: u32,
    top: u32,
    bottom: u32,
    step: u32,
    small_step: u32,
    /// The room of the first number, which is large.
    first: u32,
    /// The room of a line between two parts, and how far down in it the line is.
    divider: u32,
    divider_at: u32,
    graph: u32,
    gap: u32,
    /// How high the line of the frames' times is.
    trace: u32,
    /// The room on the left for the name of a graph or of a bar.
    name: u32,
}

impl Measures {
    fn of(pct: u32) -> Measures {
        let of = |base| s(base, layout_scale(pct));
        Measures {
            pct,
            pad: of(12),
            head: of(26),
            top: of(26) + of(7),
            bottom: of(9),
            step: of(15),
            small_step: of(13),
            first: of(26),
            divider: of(7),
            divider_at: of(3),
            graph: of(14),
            gap: of(4),
            trace: of(16),
            name: of(50),
        }
    }

    fn step(&self, row: &Row) -> u32 {
        match row {
            Row::Metric { bold: true, small: false, .. } => self.first,
            Row::Metric { small: false, .. } => self.step,
            Row::Metric { .. } | Row::Part { .. } | Row::Line(_) => self.small_step,
            Row::Meter { .. } => self.step + 2 * self.gap,
            Row::Divider => self.divider,
            Row::Trace(_) => self.trace + self.gap,
            Row::Bar { .. } => self.graph + self.gap,
        }
    }

    /// The air above one of the rows below the graphs: a bar that follows the lines of another stands a little apart from them.
    fn air(&self, rows: &[Row], i: usize) -> u32 {
        if i > 0 && matches!(rows[i], Row::Bar { .. }) { self.gap + self.gap / 2 } else { 0 }
    }
}

/// Its size at a scale.
fn size(of: &Stats, pct: u32) -> [u32; 2] {
    let m = Measures::of(pct);
    let rows = |rows: &[Row]| rows.iter().map(|r| m.step(r)).sum::<u32>();
    let more = of.graphs.is_some() || !of.below.is_empty();
    let line = if more && !of.rows.is_empty() { m.divider } else { 0 };
    let graphs = if of.graphs.is_some() { GRAPHS as u32 * (m.graph + m.gap) - if of.below.is_empty() { m.gap } else { 0 } } else { 0 };
    let air: u32 = (0..of.below.len()).map(|i| m.air(&of.below, i)).sum();
    [s(WIDTH, layout_scale(pct)), m.top + rows(&of.rows) + line + graphs + rows(&of.below) + air + m.bottom]
}

/// The scale and what of the panel there is room for: one that is too large (`usual`, `wanted`: percent) is made smaller until it fits, down to four
/// fifths of the usual one. After that what is lowest goes first: the rows below the graphs, the graphs, the rows.
pub(super) fn fit(of: &mut Stats, usual: u32, wanted: u32, room: [u32; 2]) -> u32 {
    let fits = |of: &Stats, pct| size(of, pct).iter().zip(room).all(|(&n, room)| n <= room);
    let (mut pct, least) = (wanted, usual * 4 / 5);
    while pct > least && !fits(of, pct) {
        pct = (pct - (pct / 20).max(1)).max(least);
    }
    while size(of, pct)[1] > room[1] {
        if of.below.pop().is_some() || of.graphs.take().is_some() {
            continue;
        }
        if of.rows.pop().is_none() {
            break;
        }
        while of.rows.last() == Some(&Row::Divider) {
            of.rows.pop();
        }
    }
    pct
}

/// It as texels; `see`: how much of the game its ground lets through where the look's glass would cover it (0 to 1).
pub(super) fn paint(of: &Stats, pct: u32, see: f32) -> Result<([u32; 2], Vec<u32>), String> {
    let size = size(of, pct);
    let (mut m, w, ground) = (Measures::of(pct), size[0], COVERS * (1.0 - see.clamp(0.0, 1.0)));
    // (Over a ground that covers nearly all, a shadow under the text only blurs it.)
    let mut c = Sheet::new(size, if ground < 0.8 { shadow(pct) } else { 0 })?;
    let (x0, x1) = (m.pad, w - m.pad);
    // (The names of the graphs and of the bars have the room of the longest of them: letters do not get as small as the rest does.)
    let bars = of.rows.iter().chain(&of.below).filter_map(|row| if let Row::Bar { name, .. } = row { Some(*name) } else { None });
    let longest = GRAPH_NAMES.into_iter().chain(bars).map(|name| c.width(&say(name), Face::plain(text_px(9, pct)))).max().unwrap_or(0);
    m.name = m.name.max(longest.max(0) as u32 + s(7, layout_scale(pct)));
    // The head: the signature, and the engine's name in small capitals.
    let sign = s(14, layout_scale(pct)) as f32;
    let signed = c.signature([x0 as f32, (m.head as f32 - sign) / 2.0], sign);
    let title = Face::title(text_px(10, pct));
    c.text([x0 as i32 + signed.ceil() as i32 + s(8, layout_scale(pct)) as i32, (m.head / 2) as i32 + title.middle()], TITLE, title, theme::TEXT_SECOND, false);
    if size[1] > m.top + m.bottom {
        c.line(x0, x1, m.head - 1);
    }
    let mut y = m.top;
    for row in &of.rows {
        draw(&mut c, row, y, &m);
        y += m.step(row);
    }
    if (of.graphs.is_some() || !of.below.is_empty()) && !of.rows.is_empty() {
        draw(&mut c, &Row::Divider, y, &m);
        y += m.divider;
    }
    for (samples, name) in of.graphs.iter().flatten().zip(GRAPH_NAMES) {
        named(&mut c, name, y, &m, theme::TEXT_SECOND);
        // (All of the history across it, however wide it is.)
        graph(&mut c, [x0 + m.name, y], [x1, y + m.graph], &m, HISTORY, |back| samples.len().checked_sub(1 + back).and_then(|k| samples.get(k)).copied());
        y += m.graph + m.gap;
    }
    for (i, row) in of.below.iter().enumerate() {
        y += m.air(&of.below, i);
        draw(&mut c, row, y, &m);
        y += m.step(row);
    }
    let texels = c.texels(ground, s(ROUND, layout_scale(pct)) as f32);
    Ok((size, texels))
}

/// The name of a graph or of a bar, on the left of it.
fn named(c: &mut Sheet, name: &str, y: u32, m: &Measures, colour: Colour) {
    let face = Face::plain(text_px(9, m.pct));
    c.text([m.pad as i32, (y + m.graph / 2) as i32 + face.middle()], &say(name), face, colour, false);
}

/// A graph in the box from one corner to before the other: a line through what `sample` says of each of the last `all` samples (how many
/// back from the newest, which is on the right; 0 to 1), over lower glass.
fn graph(c: &mut Sheet, from: [u32; 2], to: [u32; 2], m: &Measures, all: usize, sample: impl Fn(usize) -> Option<f32>) {
    c.fill(from, to, theme::GLASS_LOW);
    let across = to[0].saturating_sub(from[0]) as usize;
    let high: Vec<Option<f32>> = (0..across)
        .map(|dx| {
            // (Between two samples the line runs straight.)
            let back = (across - 1 - dx) as f32 * (all - 1) as f32 / (across.max(2) - 1) as f32;
            let (near, far) = (sample(back.floor() as usize)?, sample(back.floor() as usize + 1));
            Some(far.map_or(near, |far| near + (far - near) * back.fract()))
        })
        .collect();
    c.trace(from, to, &high, (m.pct as f32 / 100.0 * 1.2).max(1.0));
    c.round_off(from, to, s(3, layout_scale(m.pct)));
}

/// A value that is said in words, in the language shown: whether something is on, whose the upscaler is and what becomes of Ray Reconstruction.
fn worded(value: &str) -> String {
    if let Some((name, rays)) = value.split_once(" + RR ") {
        return format!("{} + RR {}", say(name), say(rays));
    }
    match value.strip_suffix(", no RR") {
        Some(name) => format!("{}{}", say(name), say(", no RR")),
        None => say(value).into_owned(),
    }
}

/// A value's number and what it is counted in, if it says so ("16.7 ms").
fn counted(value: &str) -> (&str, &str) {
    match value.split_once(' ') {
        Some((number, unit)) if value.starts_with(|c: char| c.is_ascii_digit()) => (number, unit.trim_start()),
        _ => (value, ""),
    }
}

fn draw(c: &mut Sheet, row: &Row, y: u32, m: &Measures) {
    let (line, x0, x1) = (border(m.pct), m.pad, c.size[0] - m.pad);
    let (left, right) = (x0 as i32, x1 as i32);
    let of = |base| s(base, layout_scale(m.pct));
    // A value at the right end, its unit smaller behind it. Where it begins.
    let value = |c: &mut Sheet, at: i32, value: &str, number: Face, unit: Face, colour: Colour, room: i32| {
        let value = worded(value);
        let (text, counted_in) = counted(&value);
        let counted_in = &*say(counted_in);
        let mut x = right;
        if !counted_in.is_empty() {
            let counted_in = c.fitted(counted_in, unit, room / 2);
            x -= c.text([x, at], counted_in, unit, if colour == theme::TEXT_MAIN { theme::TEXT_SECOND } else { colour }, true) + (number.px as i32 + 2) / 4;
        }
        let text = c.fitted(text, number, room - (right - x));
        x - c.text([x, at], text, number, colour, true)
    };
    match row {
        Row::Metric { label, value: says, colour, bold: true, small: false } => {
            // The first number: large, and its name on the same line.
            let (number, name) = (Face::strong(text_px(22, m.pct)).figures(), Face::plain(text_px(10, m.pct)));
            let at = (y + m.first / 2) as i32 + number.middle();
            let begins = value(c, at, says, number, name, *colour, right - left);
            let label = say(label);
            let label = c.fitted(&label, name, begins - left - of(6) as i32);
            c.text([left, at], label, name, theme::TEXT_SECOND, false);
        }
        Row::Metric { label, value: says, colour, bold, small } => {
            let (step, name, number, unit) = if *small {
                let number = if *bold { Face::strong(text_px(11, m.pct)) } else { Face::plain(text_px(11, m.pct)) };
                (m.small_step, Face::plain(text_px(9, m.pct)), number, Face::plain(text_px(9, m.pct)))
            } else {
                (m.step, Face::plain(text_px(10, m.pct)), Face::strong(text_px(12, m.pct)), Face::plain(text_px(9, m.pct)))
            };
            let at = (y + step / 2) as i32 + number.middle();
            let mut begins = value(c, at, says, number.figures(), unit, *colour, (right - left) * 2 / 3);
            // What is wrong has a dot before it: its colour alone does not say so.
            if [theme::WARNING, theme::ERROR].contains(colour) {
                let (wide, middle) = (of(5) as f32, (y + step / 2) as f32);
                begins -= of(5) as i32 + wide as i32;
                c.round([begins as f32, middle - wide / 2.0], [begins as f32 + wide, middle + wide / 2.0], wide / 2.0, *colour);
            }
            let label = say(label);
            let label = c.fitted(&label, name, begins - left - of(6) as i32);
            c.text([left, at], label, name, if *small && !*bold { theme::TEXT_THIRD } else { theme::TEXT_SECOND }, false);
        }
        Row::Part { label, value: says, colour } => {
            let (name, number) = (Face::plain(text_px(9, m.pct)), Face::plain(text_px(11, m.pct)).figures());
            let (at, middle, mark) = ((y + m.small_step / 2) as i32 + number.middle(), (y + m.small_step / 2) as f32, of(6) as f32);
            let begins = value(c, at, says, number, name, theme::TEXT_SECOND, (right - left) / 2);
            c.round([x0 as f32, middle - mark / 2.0], [x0 as f32 + mark, middle + mark / 2.0], mark / 4.0, *colour);
            let from = left + of(11) as i32;
            let label = say(label);
            let label = c.fitted(&label, name, begins - from - of(6) as i32);
            c.text([from, at], label, name, theme::TEXT_THIRD, false);
        }
        Row::Meter { label, value, part, colour } => {
            draw(c, &metric(label, value.clone(), *colour), y, m);
            let (top, low, from, to) = ((y + m.step) as f32, (y + m.step + m.gap) as f32, x0 as f32, x1 as f32);
            let (round, end) = ((low - top) / 2.0, from + (to - from) * part.clamp(0.0, 1.0));
            c.round([from, top], [to, low], round, theme::GLASS_LOW);
            // (Less than its two round ends is no bar.)
            if end - from >= low - top {
                c.round([from, top], [end, low], round, if *colour == theme::TEXT_MAIN { theme::ACCENT } else { *colour });
            }
        }
        Row::Line(text) => {
            let face = Face::plain(text_px(9, m.pct));
            let at = (y + m.small_step / 2) as i32 + face.middle();
            // (What a line is about stands first: "CPU", "RAM", "GPU".)
            match text.split_once(' ').filter(|(about, _)| about.len() <= 4) {
                Some((about, rest)) => {
                    let from = left + of(30) as i32;
                    c.text([left, at], about, face, theme::TEXT_SECOND, false);
                    let rest = c.fitted(rest, face, right - from);
                    c.text([from, at], rest, face, theme::TEXT_THIRD, false);
                }
                None => {
                    let text = c.fitted(text, face, right - left);
                    c.text([left, at], text, face, theme::TEXT_THIRD, false);
                }
            }
        }
        Row::Divider => c.line(x0, x1, y + m.divider_at),
        Row::Trace(frames) => {
            // (Twice what a frame takes is the top, or the longest of them.)
            let mean = frames.iter().sum::<f32>() / frames.len().max(1) as f32;
            let top = frames.iter().copied().fold(2.0 * mean, f32::max).max(0.001);
            graph(c, [x0, y], [x1, y + m.trace], m, FRAMES, |back| frames.len().checked_sub(1 + back).and_then(|k| frames.get(k)).map(|ms| ms / top));
        }
        Row::Bar { name, pieces, whole, mark, over } => {
            let whole = (*whole).max(1);
            let (from, low) = (x0 + m.name, y + m.graph);
            let at_mark = from + (mark.min(&whole) * u64::from(x1 - from) / whole) as u32;
            c.fill([from, y], [x1, low], theme::GLASS_LOW);
            let face = Face::strong(text_px(9, m.pct));
            // (What is written on a part of it needs no shadow, whatever the ground lets through: the part covers.)
            let shade = std::mem::take(&mut c.shade);
            for (piece, (at, end)) in pieces.iter().zip(spans(pieces, whole, from, x1)) {
                // (A line of the ground between two of them.)
                let end = if end - at > 2 { end - line } else { end };
                c.fill([at, y], [end, low], piece.colour);
                if c.width(piece.short, face) + 2 * of(3) as i32 <= (end.saturating_sub(at)) as i32 {
                    // (Dark on the light tones, light on the dark ones.)
                    let light = piece.colour.iter().map(|&part| u32::from(part)).sum::<u32>() > 360;
                    let ink = if light { theme::ON_PRIMARY } else { theme::TEXT_MAIN };
                    c.text([(at + of(3)) as i32, (y + m.graph / 2) as i32 + face.middle()], piece.short, face, ink, false);
                }
            }
            c.shade = shade;
            if *mark > 0 && (*over || *mark < whole) {
                // (The mark is the error's once the parts go beyond it, where that is too much.)
                let beyond = *over && pieces.iter().map(|p| p.amount).sum::<u64>() > *mark;
                c.fill([at_mark, y], [(at_mark + line).min(x1), low], if beyond { theme::ERROR } else { theme::TEXT_SECOND });
            }
            c.round_off([from, y], [x1, low], of(3));
            // (Its name is a warning if its parts are more than it is long.)
            let cut = pieces.iter().map(|p| p.amount).sum::<u64>() > whole;
            named(c, name, y, m, if cut { theme::ERROR } else { theme::TEXT_SECOND });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn piece(short: &'static str, amount: u64) -> Piece {
        Piece { short, name: short, amount, colour: theme::ACCENT }
    }

    #[test]
    fn a_bar_has_its_largest_part_first_and_the_small_ones_together() {
        let out = largest_first(&[piece("A", 600), piece("B", 9000), piece("C", 100), piece("D", 200)], 500);
        assert_eq!(out.iter().map(|p| (p.short, p.amount)).collect::<Vec<_>>(), [("B", 9000), ("A", 600), (OTHER, 300)]);
        // Each has the tone of its place, lighter than the next one's; the small ones together are none of the bar's.
        assert_eq!(out.iter().map(|p| p.colour).collect::<Vec<_>>(), [TONES[0], TONES[1], theme::TEXT_THIRD]);
        assert_eq!([tone_in(&out, "A"), tone_in(&out, "C")], [TONES[1], theme::TEXT_THIRD], "and a part that has no place of its own is with them");
        assert!(TONES.windows(2).all(|two| two[0].iter().map(|&c| u32::from(c)).sum::<u32>() > two[1].iter().map(|&c| u32::from(c)).sum::<u32>()));
        let parts = [piece("A", 30), piece("B", 20)];
        assert_eq!(spans(&parts, 100, 10, 110), [(10, 40), (40, 60)]);
        assert_eq!(spans(&parts, 40, 0, 40).last(), Some(&(30, 40)), "none goes beyond the end");
    }

    #[test]
    fn what_there_is_no_room_for_goes_from_below() {
        let row = || metric("FPS", "60".into(), theme::TEXT_MAIN);
        let all = Stats { rows: vec![row(); 10], graphs: Some(Default::default()), below: vec![Row::Line("a part".into()); 5] };
        // As large as is wanted if there is room; else smaller, but not smaller than usual.
        let mut of = all.clone();
        assert_eq!((fit(&mut of, 100, 200, [2000, 2000]), &of), (200, &all));
        let pct = fit(&mut of, 100, 200, [2000, size(&all, 150)[1]]);
        assert!((130..=150).contains(&pct) && of == all, "{pct}");
        // A little smaller than usual rather than without a part of it.
        let pct = fit(&mut of, 100, 200, [2000, size(&all, 90)[1]]);
        assert!((85..=90).contains(&pct) && of == all, "{pct}");
        assert_eq!(fit(&mut of, 100, 200, [2000, size(&all, 80)[1] - 1]), 80);
        assert_eq!((of.rows.len(), of.graphs.is_some(), of.below.len()), (10, true, 4));
        let mut long = Stats { rows: vec![row(), Row::Divider, row()], ..all };
        // (Room for the first of them, and for half of the line after it.)
        let room = size(&Stats { rows: vec![row()], ..Stats::default() }, 80)[1] + 3;
        fit(&mut long, 100, 100, [2000, room]);
        assert_eq!((long.rows.len(), long.graphs.is_some(), long.below.len()), (1, false, 0), "and no line is the last");
    }

    #[test]
    fn a_number_is_told_from_what_it_is_counted_in() {
        let all = ["16.7 ms", "8.6/11.0 GB", "2560×1440  HDR", "12 µs a frame", "64 °C", "41%", "-", "Series X", "On + boost", "1704×960"];
        let told = [("16.7", "ms"), ("8.6/11.0", "GB"), ("2560×1440", "HDR"), ("12", "µs a frame"), ("64", "°C"), ("41%", ""), ("-", ""), ("Series X", ""), ("On + boost", ""), ("1704×960", "")];
        assert_eq!(all.map(counted), told);
    }

    #[test]
    fn a_box_is_as_large_as_is_said_and_covers_what_is_under_it() {
        let bar = Row::Bar { name: "Frame", pieces: largest_first(&[piece("A", 20), piece("B", 13)], 1), whole: 50, mark: 33, over: true };
        let rows = vec![strong("FPS", "30.0".into(), theme::TEXT_MAIN), Row::Trace(vec![33.0, 34.0, 60.0, 33.0]), metric("Shaders", "12 queued".into(), theme::WARNING), Row::Meter { label: "GPU", value: "97%".into(), part: 0.97, colour: theme::TEXT_MAIN }];
        let of = Stats { rows, graphs: Some([const { Vec::new() }; GRAPHS]), below: vec![bar, Row::Part { label: "A", value: "20 ms".into(), colour: TONES[0] }] };
        let (at, texels) = paint(&of, 117, 0.0).unwrap();
        assert_eq!((at, texels.len()), (size(&of, 117), (at[0] * at[1]) as usize));
        let [w, h] = at;
        let round = s(ROUND, 117);
        let inside = |i: usize| {
            let (x, y) = (i as u32 % w, i as u32 / w);
            (x.min(w - 1 - x) >= round || y.min(h - 1 - y) >= round) && x.min(w - 1 - x) >= 2 && y.min(h - 1 - y) >= 2
        };
        // It covers what is under it: its ground as the look's glass does, all that is on it wholly. But for its corners, which are cut round.
        let glass = (COVERS * 255.0).round() as u32;
        assert!(texels.iter().enumerate().all(|(i, t)| !inside(i) || [glass, 255].contains(&(t >> 24))));
        assert_eq!([texels[0], texels[w as usize - 1], texels[texels.len() - 1]], [0; 3], "nothing outside its corners");
        // Its border is the look's green over glass, and so is the dot before what is wrong the warning's.
        let part = |t: u32| [t >> 16 & 255, t >> 8 & 255, t & 255].map(|c| c as u8);
        let near = |a: Colour, b: Colour| a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 2);
        let border = crate::panels::theme::rgb(crate::panels::theme::over(crate::panels::theme::GLASS_BORDER, crate::panels::theme::GLASS_BORDER_COVERS, crate::panels::theme::GLASS));
        assert!(near(part(texels[(h / 2 * w) as usize]), border), "{:?}", part(texels[(h / 2 * w) as usize]));
        for colour in [theme::WARNING, theme::TEXT_MAIN, theme::ACCENT, TONES[0], TONES[1]] {
            assert!(texels.iter().any(|&t| part(t) == colour), "{colour:?} is on it");
        }
        // Its ground alone lets something through, by what the look and the player say together; all else covers as before.
        // (By so little that the text has no shadow yet, which would be new texels.)
        let (_, half) = paint(&of, 117, 0.1).unwrap();
        let through = (COVERS * (1.0 - 0.1) * 255.0).round() as u32;
        let grounds = half.iter().enumerate().filter(|(i, t)| inside(*i) && *t >> 24 == through).count();
        assert!(grounds > (w * h / 2) as usize, "{grounds} of {}", w * h);
        for (i, (&full, &half)) in texels.iter().zip(&half).enumerate().filter(|(i, _)| inside(*i)) {
            if half >> 24 == through {
                // (Multiplied by how much it covers.)
                assert_eq!(full >> 24, glass, "{i}");
                assert!(part(half).iter().zip(part(full)).all(|(&h, f)| u32::from(h).abs_diff(u32::from(f) * through / glass) <= 1), "{i}: {half:08x} of {full:08x}");
            } else {
                assert_eq!(half, full, "{i}");
            }
        }
    }
}
