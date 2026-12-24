//! LarpSandwich's F9 panels as its v0.8.0 has them (`larp-gpu/src/overlay/painted`): one line with the frame rate, and the card with everything, each
//! from this renderer's own figures. What is not known has no line.
use super::canvas::{Align, Canvas, FIGURES};
use super::figures::Figures;

/// How much of the picture behind them the panels cover.
const OPACITY: f32 = 0.5;
const O_WHITE: [u8; 3] = [250, 248, 254];
const O_LABEL: [u8; 3] = [163, 161, 153];
const O_CYAN: [u8; 3] = [0, 220, 76];

/// The panel for a picture of this size: its size, and its texels (blue lowest, multiplied by how much they cover). `scale`: of the usual size.
pub(super) fn paint(f: &Figures, all: bool, name: &str, picture: [u32; 2], scale: f32) -> ([u32; 2], Vec<u32>) {
    let of = |scale: f32| if all { medium(f, name, picture, scale) } else { small(f, picture[1], scale) };
    let mut c = of(scale);
    // (Large ones shrink until they fit.)
    let fits = (0.94 * picture[0] as f32 / c.w as f32).min(0.94 * picture[1] as f32 / c.h as f32);
    if fits < 1.0 {
        c = of(scale * fits);
    }
    let size = [c.w.min(picture[0]), c.h.min(picture[1])];
    let texel = |p: &[u8]| u32::from(p[3]) << 24 | u32::from(p[0]) << 16 | u32::from(p[1]) << 8 | u32::from(p[2]);
    let rows = c.px.chunks_exact(4 * c.w as usize).take(size[1] as usize);
    (size, rows.flat_map(|row| row.chunks_exact(4).take(size[0] as usize).map(texel)).collect())
}

/// Pixels for each of the units the panels are laid out in: for a screen 941 high they are the same.
pub(super) fn pixels(height: u32) -> f32 {
    (height as f32 / 941.0).max(0.5)
}

/// The plum gradient under a premultiplied picture `w` wide.
fn shade(px: &mut [u8], w: u32, strength: f32) {
    const PLUM: [[f32; 3]; 4] = [[22.0, 10.0, 34.0], [44.0, 18.0, 56.0], [16.0, 8.0, 26.0], [32.0, 14.0, 44.0]];
    let rows = px.len() / (w as usize * 4).max(1);
    for (y, row) in px.chunks_exact_mut((w * 4) as usize).enumerate() {
        let fy = y as f32 / rows.max(2).saturating_sub(1) as f32;
        for (x, p) in row.chunks_exact_mut(4).enumerate() {
            let fx = x as f32 / w.max(2).saturating_sub(1) as f32;
            let a = f32::from(p[3]) / 255.0;
            let under = strength * (1.0 - a);
            for i in 0..3 {
                let top = PLUM[0][i] + (PLUM[1][i] - PLUM[0][i]) * fx;
                let bottom = PLUM[2][i] + (PLUM[3][i] - PLUM[2][i]) * fx;
                p[i] = (f32::from(p[i]) + under * (top + (bottom - top) * fy)).round().min(255.0) as u8;
            }
            p[3] = ((a + under) * 255.0).round() as u8;
        }
    }
}

/// One line: the rate (and how many are shown with generated ones), the time, the slowest hundredth.
fn small(f: &Figures, height: u32, scale: f32) -> Canvas {
    let k = pixels(height) * scale;
    let frame = f.frame.filter(|&ms| ms > 0.0);
    let mut parts: Vec<(String, i32, [u8; 3])> = vec![
        (frame.map_or("-".into(), |ms| format!("{:.0}", 1000.0 / ms)), 600, O_WHITE),
        ("FPS".into(), 400, O_LABEL),
    ];
    if let Some((_, shown)) = f.shown {
        parts.push(("FG".into(), 400, O_LABEL));
        parts.push((format!("{shown:.0}"), 600, O_CYAN));
    }
    parts.push((frame.map_or("-".into(), |ms| format!("{ms:.1}")), 600, O_WHITE));
    parts.push(("ms".into(), 400, O_LABEL));
    if let Some([slow, ..]) = f.slow.filter(|_| f.last.len() >= 100) {
        parts.push(("1%".into(), 400, O_LABEL));
        parts.push((format!("{:.0}", 1000.0 / slow), 600, O_WHITE));
    }
    let size = 18.0;
    let pad = 14.0;
    let gaps: Vec<f32> = parts
        .iter()
        .enumerate()
        .map(|(i, p)| {
            if i == 0 {
                0.0
            } else if p.1 == 600
                && parts[i - 1].1 == 400
                && parts[i - 1].0 != "FG"
                && parts[i - 1].0 != "1%"
            {
                14.0
            } else {
                6.0
            }
        })
        .collect();
    // Drawn on a wide picture first, then cut to what it took: the same room at both ends.
    let h = ((16.0 + 18.0) * k).ceil() as u32;
    let mut c = Canvas::new((1400.0 * k).ceil() as u32, h);
    c.k = k;
    let mut x = pad;
    for (i, (t, weight, colour)) in parts.iter().enumerate() {
        x += gaps[i];
        // (Each text's middle on the box's: the figures are drawn larger than the size asked,
        // `canvas::FIGURES`, and Bahnschrift sits a little lower in its cell.)
        let (drawn, lift) = if *weight >= 600 {
            (size * FIGURES, 1.5)
        } else {
            (size, 0.0)
        };
        let mid = (8.0 + 9.0) - lift;
        x += c.text(
            x * k,
            (mid - drawn * 0.62) * k,
            size * k,
            *weight,
            *colour,
            1.0,
            Align::Left,
            t,
        ) / k;
    }
    let w = (((x + pad) * k).ceil() as u32).min(c.w);
    let mut out = Canvas::new(w, h);
    out.k = k;
    for row in 0..h {
        let from = (row * c.w * 4) as usize;
        let to = (row * w * 4) as usize;
        out.px[to..to + (w * 4) as usize].copy_from_slice(&c.px[from..from + (w * 4) as usize]);
    }
    shade(&mut out.px, w, 0.9 * OPACITY);
    out
}

// Vice City theme palette (matched to the classic F9 card)
const BG_TOP: [u8; 3] = [14, 15, 14];
const BG_BOT: [u8; 3] = [5, 5, 5];
const CARD_BORDER: [u8; 3] = [74, 74, 72];

const FLAG_GREEN: [u8; 3] = [0, 220, 76];
const FLAG_RED: [u8; 3] = [255, 53, 36];
const FLAG_YELLOW: [u8; 3] = [252, 196, 35];

const TEXT_WHITE: [u8; 3] = [246, 244, 252];
const TEXT_MUTED: [u8; 3] = [178, 176, 168];
const TEXT_DIM: [u8; 3] = [128, 127, 120];
const ACCENT_MINT: [u8; 3] = [61, 220, 132];
const ACCENT_CYAN: [u8; 3] = [252, 196, 35];
const ACCENT_ALERT: [u8; 3] = [255, 96, 128];

const FG_PILL_BG: [u8; 3] = [8, 48, 22];
const FG_PILL_BORDER: [u8; 3] = [0, 220, 76];

const GRAPH_BG: [u8; 3] = [14, 9, 24];
const GRAPH_BORDER: [u8; 3] = [96, 76, 130];
const BAR_TOP: [u8; 3] = [66, 218, 255];
const BAR_BOT: [u8; 3] = [148, 92, 246];
const BAR_HITCH_TOP: [u8; 3] = [255, 86, 160];
const BAR_HITCH_BOT: [u8; 3] = [192, 54, 128];

const DIVIDER: [u8; 3] = [150, 128, 182];

fn gb(bytes: u64) -> f64 {
    bytes as f64 / f64::from(1u32 << 30)
}

fn fmt_draws(draws: u64) -> String {
    if draws >= 1000 {
        format!("{:.1}k draws", draws as f64 / 1000.0)
    } else {
        format!("{draws} draws")
    }
}

fn fmt_ms(ms: f32) -> String {
    if ms < 99.95 {
        format!("{ms:.1} ms")
    } else {
        format!("{ms:.0} ms")
    }
}

/// The card: everything.
fn medium(f: &Figures, name: &str, [width, height]: [u32; 2], scale: f32) -> Canvas {
    let k = pixels(height) * scale;
    let card_w = 248.0;
    let pad = 10.0;
    let inner_w = card_w - pad * 2.0;

    let row_h = 14.0;
    let graph_h = 28.0;
    let rows = |some: &[bool]| some.iter().filter(|&&there| there).count() as f32 * row_h;
    let mut card_h = 8.0 + 14.0; // the top, the card's name
    card_h += if f.upscaler.is_some() { 13.5 } else { 2.0 };
    card_h += 1.0 + 28.0 + graph_h + 7.0; // the rate, the graph
    card_h += 6.0 + row_h * 3.0; // AVG fps / 1% low / MAX fps
    card_h += 3.0 + 6.0;
    card_h += rows(&[f.card.is_some(), f.processor.is_some(), f.memory.is_some(), f.card_memory.is_some()]);
    card_h += if f.card_memory.is_some() { 5.0 + 6.0 } else { 0.0 };
    if f.delay.is_some() || f.waiting > 0 {
        card_h += 2.0 + 6.0 + rows(&[f.delay.is_some(), f.waiting > 0]);
    }
    card_h += 6.0;

    let cw = (card_w * k).ceil() as u32;
    let ch = (card_h * k).ceil() as u32;
    let mut c = Canvas::new(cw, ch);
    c.k = k;

    let bg_alpha = 0.72 + 0.24 * OPACITY;
    c.rounded_vgrad(0.0, 0.0, card_w * k, card_h * k, 8.5 * k, BG_TOP, BG_BOT, bg_alpha);
    c.rounded_stroke(0.0, 0.0, card_w * k, card_h * k, 8.5 * k, CARD_BORDER, 0.28);
    c.top_accent_bar(
        0.0,
        0.0,
        card_w * k,
        card_h * k,
        8.5 * k,
        2.5 * k,
        FLAG_GREEN,
        FLAG_RED,
        FLAG_YELLOW,
        0.96,
    );

    let lx = pad * k;
    let rx = (card_w - pad) * k;
    let mut y = 8.0;

    // 1. Header: GPU name + Output resolution
    c.text_clean(lx, y * k, 10.0 * k, 600, TEXT_WHITE, 0.96, Align::Left, name);
    let res_text = format!("{width}x{height}");
    c.text_clean(rx, y * k, 9.5 * k, 400, TEXT_MUTED, 0.86, Align::Right, &res_text);
    y += 14.0;

    if let Some(upscaler) = &f.upscaler {
        c.text_clean(lx, y * k, 9.5 * k, 600, ACCENT_MINT, 0.98, Align::Left, upscaler);
        y += 13.5;
    } else {
        y += 2.0;
    }

    // 2. Hero FPS Row
    y += 1.0;
    let hero_y = (y - 1.0) * k;
    let hero_size = 24.0 * k;
    let frame = f.frame.filter(|&ms| ms > 0.0);
    let fps_str = frame.map_or("-".into(), |ms| format!("{:.0}", 1000.0 / ms));
    let (fps_ink_w, fps_ink_left, hero_top, hero_h) = c.measure_text_ink(hero_size, 700, &fps_str);
    c.text_clean(lx, hero_y, hero_size, 700, TEXT_WHITE, 1.0, Align::Left, &fps_str);
    let hero_mid_y = hero_y + hero_top + hero_h * 0.5;
    let mut hx = lx + fps_ink_left + fps_ink_w + 6.5 * k;
    if let Some((_, shown)) = f.shown {
        let fg_text = format!("FG {shown:.0}");
        let fg_size = 10.5 * k;
        let (fg_w, fg_left, fg_top, fg_h) = c.measure_text_ink(fg_size, 600, &fg_text);
        let pad_x = 6.5 * k;
        let pad_y = 3.5 * k;
        let pill_w = fg_w + pad_x * 2.0;
        let pill_h = fg_h + pad_y * 2.0;
        let pill_y = hero_mid_y - pill_h * 0.5;
        c.rounded_rect(hx, pill_y, pill_w, pill_h, pill_h * 0.5, FG_PILL_BG, 0.9);
        c.rounded_stroke(hx, pill_y, pill_w, pill_h, pill_h * 0.5, FG_PILL_BORDER, 0.85);
        c.text_clean(
            hx + pad_x - fg_left,
            pill_y + pad_y - fg_top,
            fg_size,
            600,
            ACCENT_MINT,
            1.0,
            Align::Left,
            &fg_text,
        );
        hx += pill_w + 5.5 * k;
    }
    let (_, _, fps_lbl_top, fps_lbl_h) = c.measure_text_ink(9.5 * k, 400, "FPS");
    c.text_clean(
        hx,
        hero_mid_y - (fps_lbl_top + fps_lbl_h * 0.5),
        9.5 * k,
        400,
        TEXT_MUTED,
        0.9,
        Align::Left,
        "FPS",
    );

    if let Some(ms) = frame {
        let (_, _, ms_u_top, ms_u_h) = c.measure_text_ink(9.5 * k, 400, "ms");
        let ms_unit_w = c.text_clean(
            rx,
            hero_mid_y - (ms_u_top + ms_u_h * 0.5),
            9.5 * k,
            400,
            TEXT_MUTED,
            0.9,
            Align::Right,
            "ms",
        );
        let ms_val = format!("{ms:.1}");
        let (_, _, mv_top, mv_h) = c.measure_text_ink(13.5 * k, 600, &ms_val);
        c.text_clean(
            rx - ms_unit_w - 3.5 * k,
            hero_mid_y - (mv_top + mv_h * 0.5),
            13.5 * k,
            600,
            ACCENT_CYAN,
            1.0,
            Align::Right,
            &ms_val,
        );
    }
    y += 28.0;

    // 3. Frame-Time Bar Graph
    let gx = lx;
    let gy = y * k;
    let gw = inner_w * k;
    let gh = graph_h * k;
    c.rounded_rect(gx, gy, gw, gh, 4.0 * k, GRAPH_BG, 0.82);
    c.rounded_stroke(gx, gy, gw, gh, 4.0 * k, GRAPH_BORDER, 0.35);
    if !f.last.is_empty() {
        let mut sorted = f.last.clone();
        sorted.sort_by(f32::total_cmp);
        let median = sorted.get(sorted.len() / 2).copied().unwrap_or(0.0);
        let longest = sorted.last().copied().unwrap_or(0.0);
        let top = longest.max(1000.0 / 30.0);

        let inset = 3.0 * k;
        let plot_w = (gw - inset * 2.0).max(1.0);
        let plot_h = (gh - inset * 2.0).max(1.0);
        let max_bars = ((plot_w / (2.5 * k)).floor() as usize).clamp(16, 120);
        let start = f.last.len().saturating_sub(max_bars);
        let slice = &f.last[start..];
        let step = plot_w / max_bars as f32;
        let bar_w = (step * 0.68).max(1.0);
        let x_offset = (max_bars - slice.len()) as f32 * step;

        for (i, &ms) in slice.iter().enumerate() {
            let frac = (ms / top).clamp(0.08, 1.0);
            let bh = (plot_h * frac).max(1.5);
            let bx = gx + inset + x_offset + i as f32 * step;
            let by = gy + gh - inset - bh;
            let hitch = median > 0.0 && ms > 1.5 * median;
            let (bt, bb) = if hitch { (BAR_HITCH_TOP, BAR_HITCH_BOT) } else { (BAR_TOP, BAR_BOT) };
            c.vgrad_rect(bx, by, bar_w, bh, bt, bb, 0.96);
        }
    }
    y += graph_h + 7.0;

    // 4. Rolling 60s AVG fps / 1% low / MAX fps
    c.hline(lx, y * k, inner_w * k, DIVIDER, 0.16);
    y += 6.0;

    let fps_col_x = rx - 48.0 * k;
    let mut draw_stat_row = |label: &str, ms_opt: Option<f32>| {
        c.text_clean(lx, y * k, 9.5 * k, 400, TEXT_MUTED, 0.92, Align::Left, label);
        match ms_opt {
            Some(ms) if ms > 0.0 => {
                let rate = format!("{:.0} fps", 1000.0 / ms);
                c.text_clean(fps_col_x, y * k, 9.5 * k, 600, TEXT_WHITE, 0.96, Align::Right, &rate);
                c.text_clean(rx, y * k, 9.5 * k, 600, ACCENT_CYAN, 0.96, Align::Right, &fmt_ms(ms));
            }
            _ => {
                c.text_clean(fps_col_x, y * k, 9.5 * k, 400, TEXT_DIM, 0.8, Align::Right, "--");
                c.text_clean(rx, y * k, 9.5 * k, 400, TEXT_DIM, 0.8, Align::Right, "--");
            }
        }
        y += row_h;
    };
    let counted = f.last.len() >= 100;
    draw_stat_row("Média", f.average.filter(|_| counted));
    draw_stat_row("1% low", f.slow.map(|s| s[0]).filter(|_| counted));
    draw_stat_row("Máximo", f.fast.filter(|_| counted));

    // 5. Hardware & Memory Section
    y += 3.0;
    c.hline(lx, y * k, inner_w * k, DIVIDER, 0.16);
    y += 6.0;

    let mut row = |c: &mut Canvas, what: &str, value: &str, colour: [u8; 3], beside: Option<&str>| {
        c.text_clean(lx, y * k, 9.5 * k, 400, TEXT_MUTED, 0.92, Align::Left, what);
        let wide = beside.map_or(0.0, |text| c.text_clean(rx, y * k, 9.5 * k, 400, TEXT_MUTED, 0.88, Align::Right, text) + 6.0 * k);
        c.text_clean(rx - wide, y * k, 9.5 * k, 600, colour, 0.96, Align::Right, value);
        y += row_h;
        y
    };
    if let Some(busy) = f.card {
        row(&mut c, "GPU", &format!("{busy:.0}%"), ACCENT_CYAN, None);
    }
    if let Some([game, _]) = f.processor {
        row(&mut c, "CPU", &format!("{game:.0}%"), ACCENT_MINT, (f.draws > 0).then(|| fmt_draws(f.draws)).as_deref());
    }
    if let Some([has, free]) = f.memory {
        let colour = if free < 1 << 30 { ACCENT_ALERT } else { TEXT_WHITE };
        row(&mut c, "RAM", &format!("{:.1} GB", gb(has)), colour, Some(&format!("{:.1} livre", gb(free))));
    }
    if let Some([has, may]) = f.card_memory {
        // (Beyond what Windows gives the game, the card's memory is swapped, and frames stop for it.)
        let colour = if has > may { ACCENT_ALERT } else { ACCENT_CYAN };
        let y = row(&mut c, "VRAM", &format!("{:.1} / {:.1} GB", gb(has), gb(may)), colour, None);
        let whole = has.max(may).max(1) as f32;
        let mark = (has > may).then_some(may as f32 / whole);
        c.segmented_pill(lx, y * k, inner_w * k, 5.0 * k, &[(has as f32 / whole, colour)], [22, 16, 36], 0.85, mark);
    }
    if f.card_memory.is_some() {
        y += 5.0 + 6.0;
    }

    if f.delay.is_some() || f.waiting > 0 {
        y += 2.0;
        c.hline(lx, y * k, inner_w * k, DIVIDER, 0.16);
        y += 6.0;
    }
    if let Some(delay) = &f.delay {
        c.text_clean(lx, y * k, 9.5 * k, 400, TEXT_MUTED, 0.92, Align::Left, "Atraso");
        c.text_clean(rx, y * k, 9.5 * k, 600, ACCENT_CYAN, 0.96, Align::Right, delay);
        y += row_h;
    }
    if f.waiting > 0 {
        c.text_clean(lx, y * k, 9.0 * k, 400, ACCENT_CORAL_WARN, 0.95, Align::Left, "compilando");
        c.text_clean(rx, y * k, 9.0 * k, 600, ACCENT_CORAL_WARN, 0.95, Align::Right, &format!("{} pipelines", f.waiting));
    }
    c
}

const ACCENT_CORAL_WARN: [u8; 3] = [255, 148, 92];

#[cfg(test)]
mod tests {
    use super::*;

    fn figures() -> Figures {
        let mut f = Figures::of_frames(&[vec![20.0; 300], vec![45.0], vec![21.0; 40]].concat());
        f.card = Some(97.4);
        f.card_memory = Some([8 << 30, 11 << 30]);
        f.processor = Some([41.6, 55.0]);
        f.memory = Some([13 << 30, 9 << 30]);
        f.upscaler = Some("DLSS RR".into());
        f.shown = Some((2, 96.0));
        f.delay = Some("61 ms   Reflex on".into());
        f.draws = 7116;
        f.waiting = 12;
        f
    }

    #[test]
    fn the_card_grows_with_what_is_known_and_fits() {
        let picture = [2560, 1440];
        let (few, _) = paint(&Figures::default(), true, "RTX 5070", picture, 1.0);
        let (all, texels) = paint(&figures(), true, "RTX 5070", picture, 1.0);
        assert!(all[0] == few[0] && all[1] > few[1] + 100, "{few:?} {all:?}");
        assert_eq!((texels.len(), texels[0]), ((all[0] * all[1]) as usize, 0), "its corners are round");
        assert!(texels[texels.len() / 2] >> 24 > 150);
        // No colour is more than what covers.
        assert!(texels.iter().all(|t| [16, 8, 0].iter().all(|s| t >> s & 0xff <= t >> 24)));
        let (large, _) = paint(&figures(), true, "RTX 5070", [1280, 720], 4.0);
        assert!(large[1] <= 720, "{large:?}");
        let (line, _) = paint(&figures(), false, "", picture, 1.0);
        assert!(line[1] < 60 && line[0] > 200, "{line:?}");
        paint(&Figures::default(), false, "", picture, 1.0);
        if let Some(to) = std::env::var_os("HUSTLER_PANEL_PICTURES") {
            for all in [false, true] {
                let (size, texels) = paint(&figures(), all, "RTX 5070", picture, 1.0);
                super::super::picture(&std::path::Path::new(&to).join(format!("f9-{all}.bmp")), size, &texels);
            }
        }
    }
}
