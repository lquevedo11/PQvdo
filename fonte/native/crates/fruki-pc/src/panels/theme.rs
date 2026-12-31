//! The colours of every panel of ours, said once: Fruki's look inside the game, which is its launcher's without the blur. Dark glass the game
//! shows through a little, a border of green one pixel wide, thin lines between the rows, and green for what is on, chosen or in progress.
//!
//! Each colour has the name of what it is for. The menu (`f1/overlay/dfont.rs`), the figures (`overlay/draw.rs`), the pages (`page.rs`) and the
//! achievements (`awards.rs`) take theirs from here, and none has a colour of its own.
//!
//! sRGB, 0 to 255 each, mixed as they are (not in linear light). Where a colour lies over what is under it by a part only, the part is beside
//! it (`..._COVERS`, 0 to 255).
//!
//! Three things to know before a colour is added or changed:
//! - The menu's ground lets the game through by what the player chose, and the menu knows its ground by its colour ([`seen_through`]). A new
//!   colour inside that box is see-through whether it was meant to be or not. The test below says for each of these which side it is on.
//! - With an HDR screen white is as bright as the player set paper white: [`PRIMARY_TOP`] is for the first button alone, [`TEXT_MAIN`] for text
//!   and knobs, and neither for anything large.
//! - What is see-through can leave a trail with Streamline's frame generation: nothing here is less solid than what it replaces but for what
//!   [`seen_through`] names.

/// A colour: red, green, blue.
pub(super) type Rgb = (u8, u8, u8);

/// A colour as the pages and the figures have it.
pub(super) const fn rgb((r, g, b): Rgb) -> [u8; 3] {
    [r, g, b]
}

/// How much of all a part of 255 is.
pub(super) const fn part(of: u8) -> f32 {
    of as f32 / 255.0
}

/// `top` over `under` by `covers` of 255: what a canvas that knows no parts shows where one of these lies over another.
pub(super) const fn over(top: Rgb, covers: u8, under: Rgb) -> Rgb {
    const fn one(top: u8, covers: u8, under: u8) -> u8 {
        ((top as u32 * covers as u32 + under as u32 * (255 - covers as u32) + 127) / 255) as u8
    }
    (one(top.0, covers, under.0), one(top.1, covers, under.1), one(top.2, covers, under.2))
}

// Glass: what a panel is filled with.

/// The fill of a panel, and how much of the game it covers where nobody chose (94 %).
pub(super) const GLASS: Rgb = (0x0B, 0x17, 0x18);
pub(super) const GLASS_COVERS: u8 = 0xF0;
/// The fill at a panel's top edge where it can run: from this down to [`GLASS`] over the first [`GLASS_RUN`] of the panel's height.
pub(super) const GLASS_TOP: Rgb = (0x10, 0x24, 0x26);
pub(super) const GLASS_RUN: f32 = 0.4;
/// Lower glass: a header, a foot, the ground of a graph, of a text box and of what opens over a panel.
pub(super) const GLASS_LOW: Rgb = (0x05, 0x0D, 0x0F);
/// The veil over the game under a page that takes the whole screen (55 %).
pub(super) const VEIL: Rgb = (0x02, 0x04, 0x05);
pub(super) const VEIL_COVERS: u8 = 0x8C;

// Lines.

/// The border of glass: one pixel of green around a panel (60 %).
pub(super) const GLASS_BORDER: Rgb = ACCENT;
pub(super) const GLASS_BORDER_COVERS: u8 = 0x99;
/// The light on a panel's top edge: one pixel of cold white just inside the border, between the two corners (25 %).
pub(super) const GLASS_BORDER_LIGHT: Rgb = TEXT_MAIN;
pub(super) const GLASS_BORDER_LIGHT_COVERS: u8 = 0x40;
/// The thin line between two rows or two parts: one pixel, straight.
pub(super) const SEPARATOR: Rgb = (0x2E, 0x4C, 0x4E);
/// The outline of a control, and of a button that is not the first.
pub(super) const CONTROL_RIM: Rgb = (0x5F, 0x90, 0x8E);

// Text.

/// Titles, names of rows, values, the figures.
pub(super) const TEXT_MAIN: Rgb = (0xF7, 0xFB, 0xFA);
/// Running text, a tab that is not chosen, a value that only informs, the small capitals over a part.
pub(super) const TEXT_SECOND: Rgb = (0xC4, 0xD5, 0xD3);
/// Help, the foot, legends: never the name of a row or its value.
pub(super) const TEXT_THIRD: Rgb = (0x94, 0xA9, 0xA7);
/// Under a text that lies over the game itself.
pub(super) const TEXT_SHADOW: Rgb = (0x02, 0x04, 0x05);

// The accent, and what is chosen.

/// Green: a switch that is on, the mark of the chosen row, a value being changed, progress, a graph's line, the focus. Also
/// "ready".
pub(super) const ACCENT: Rgb = (0x2D, 0xD9, 0xC4);
/// Its second tone: the far end of a bar, what is pressed.
pub(super) const ACCENT_DEEP: Rgb = (0x18, 0xAE, 0x9D);
/// The fill of the chosen row and of what the pointer is over.
pub(super) const SELECTION: Rgb = (0x0D, 0x3C, 0x38);
/// The pill of the chosen tab or category: green by 25 %, its rim by 40 %.
pub(super) const PILL: Rgb = ACCENT;
pub(super) const PILL_COVERS: u8 = 0x40;
pub(super) const PILL_RIM_COVERS: u8 = 0x66;

// The first button: green, with dark text.

pub(super) const PRIMARY_TOP: Rgb = (0x4B, 0xE8, 0xD4);
pub(super) const PRIMARY_BOTTOM: Rgb = (0x1C, 0xB9, 0xA7);
/// Text on the first button and on the accent.
pub(super) const ON_PRIMARY: Rgb = (0x02, 0x0A, 0x0A);

// Controls.

/// A track that is empty, a switch that is off.
pub(super) const TRACK: Rgb = (0x32, 0x52, 0x53);
/// The knob of a switch or a slider, and the ring of one pixel around it where it lies on the accent (there is no shadow).
pub(super) const KNOB: Rgb = TEXT_MAIN;
pub(super) const KNOB_RING: Rgb = (0x0D, 0x3C, 0x38);

// What is wrong: as light as the accent, so that it weighs no more. Never a fill; always with words or a mark beside it.

pub(super) const WARNING: Rgb = (0xF9, 0xB2, 0x3A);
pub(super) const ERROR: Rgb = (0xF2, 0xA0, 0xA8);

// The signature: the slanted F, and the name (`assets/marca.rs`), in the two colours of the brand.

pub(super) const SIGNATURE: Rgb = ACCENT;
pub(super) const SIGNATURE_SECOND: Rgb = WARNING;

// The same over glass, for a canvas that knows no parts.

pub(super) const GLASS_BORDER_ON_GLASS: Rgb = over(GLASS_BORDER, GLASS_BORDER_COVERS, GLASS);
#[cfg(test)]
pub(super) const GLASS_BORDER_LIGHT_ON_GLASS: Rgb = over(GLASS_BORDER_LIGHT, GLASS_BORDER_LIGHT_COVERS, GLASS);
#[cfg(test)]
pub(super) const PILL_ON_GLASS: Rgb = over(PILL, PILL_COVERS, GLASS);
#[cfg(test)]
pub(super) const PILL_RIM_ON_GLASS: Rgb = over(PILL, PILL_RIM_COVERS, GLASS);

// What the menu lets the game through.

/// The menu's ground is every colour between these two, the glass and its lighter top, [`SEEN_THROUGH_NEAR`] more either way in each of red,
/// green and blue (`f1/overlay/dmenu.rs`, `ground`): red 8 to 19, green 20 to 39, blue 21 to 41. The chosen row's fill lies outside of it.
pub(super) const SEEN_THROUGH: [Rgb; 2] = [GLASS, GLASS_TOP];
pub(super) const SEEN_THROUGH_NEAR: u8 = 3;

/// Whether the menu takes this colour for its ground: the game shows through it by what the player chose (10 % if nothing).
pub(super) const fn seen_through((r, g, b): Rgb) -> bool {
    const fn near(c: u8, from: u8, to: u8) -> bool {
        from.saturating_sub(SEEN_THROUGH_NEAR) <= c && c <= to.saturating_add(SEEN_THROUGH_NEAR)
    }
    let [from, to] = SEEN_THROUGH;
    near(r, from.0, to.0) && near(g, from.1, to.1) && near(b, from.2, to.2)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How much brighter one is than the other, as WCAG counts it (1 to 21).
    fn apart(a: Rgb, b: Rgb) -> f32 {
        let light = |(r, g, b): Rgb| {
            let lin = |c: u8| {
                let c = f32::from(c) / 255.0;
                if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
            };
            0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b)
        };
        let (a, b) = (light(a), light(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    const FILLS: [(&str, Rgb); 4] = [("GLASS", GLASS), ("GLASS_TOP", GLASS_TOP), ("GLASS_LOW", GLASS_LOW), ("SELECTION", SELECTION)];

    #[test]
    fn every_text_reads_on_every_fill() {
        let texts = [("TEXT_MAIN", TEXT_MAIN), ("TEXT_SECOND", TEXT_SECOND), ("TEXT_THIRD", TEXT_THIRD), ("ACCENT", ACCENT), ("WARNING", WARNING), ("ERROR", ERROR)];
        for (fill, under) in FILLS {
            for (name, text) in texts {
                assert!(apart(text, under) >= 4.5, "{name} on {fill}: {:.2}", apart(text, under));
            }
            // An outline is seen (3 at least); a line between rows is there and no more than that.
            assert!(apart(CONTROL_RIM, under) >= 3.0, "CONTROL_RIM on {fill}: {:.2}", apart(CONTROL_RIM, under));
            assert!((1.2..=3.0).contains(&apart(SEPARATOR, under)), "SEPARATOR on {fill}: {:.2}", apart(SEPARATOR, under));
        }
        for (name, under) in [("ACCENT", ACCENT), ("ACCENT_DEEP", ACCENT_DEEP), ("PRIMARY_TOP", PRIMARY_TOP), ("PRIMARY_BOTTOM", PRIMARY_BOTTOM)] {
            assert!(apart(ON_PRIMARY, under) >= 7.0, "ON_PRIMARY on {name}: {:.2}", apart(ON_PRIMARY, under));
        }
        // (The menu still writes on the accent in its ground's colour.)
        assert!(apart(GLASS, ACCENT_DEEP) >= 4.5, "{:.2}", apart(GLASS, ACCENT_DEEP));
    }

    /// The box is the one the look was made for, the ground is in it wherever it runs, and nothing else is: no part of a panel lets the game
    /// through by chance, and the ground does not stop doing so.
    #[test]
    fn the_ground_alone_is_seen_through() {
        let [from, to] = SEEN_THROUGH;
        let edge = |c: u8, by: i16| (i16::from(c) + by) as u8;
        assert_eq!([edge(from.0, -3), edge(to.0, 3), edge(from.1, -3), edge(to.1, 3), edge(from.2, -3), edge(to.2, 3)], [8, 19, 20, 39, 21, 41]);
        // The ground, flat or running down from its top.
        for step in 0..=255u8 {
            let at = over(GLASS_TOP, step, GLASS);
            assert!(seen_through(at), "the ground at {step} of 255 from its top: {at:?}");
        }
        assert!(seen_through(GLASS) && seen_through(GLASS_TOP));
        // All else covers the game wholly.
        let solid = [
            ("SELECTION", SELECTION),
            ("KNOB_RING", KNOB_RING),
            ("GLASS_LOW", GLASS_LOW),
            ("VEIL", VEIL),
            ("SEPARATOR", SEPARATOR),
            ("CONTROL_RIM", CONTROL_RIM),
            ("TRACK", TRACK),
            ("TEXT_MAIN", TEXT_MAIN),
            ("TEXT_SECOND", TEXT_SECOND),
            ("TEXT_THIRD", TEXT_THIRD),
            ("TEXT_SHADOW", TEXT_SHADOW),
            ("ACCENT", ACCENT),
            ("ACCENT_DEEP", ACCENT_DEEP),
            ("PRIMARY_TOP", PRIMARY_TOP),
            ("PRIMARY_BOTTOM", PRIMARY_BOTTOM),
            ("ON_PRIMARY", ON_PRIMARY),
            ("WARNING", WARNING),
            ("ERROR", ERROR),
            ("SIGNATURE", SIGNATURE),
            ("GLASS_BORDER_ON_GLASS", GLASS_BORDER_ON_GLASS),
            ("GLASS_BORDER_LIGHT_ON_GLASS", GLASS_BORDER_LIGHT_ON_GLASS),
            ("PILL_ON_GLASS", PILL_ON_GLASS),
            ("PILL_RIM_ON_GLASS", PILL_RIM_ON_GLASS),
            ("the pill on the ground's top", over(PILL, PILL_COVERS, GLASS_TOP)),
            ("the pill on lower glass", over(PILL, PILL_COVERS, GLASS_LOW)),
            ("the border on the ground's top", over(GLASS_BORDER, GLASS_BORDER_COVERS, GLASS_TOP)),
        ];
        for (name, colour) in solid {
            assert!(!seen_through(colour), "{name} {colour:?} would let the game through");
        }
        // Lower glass is the nearest of them: three of red, seven of green.
        assert_eq!((GLASS_LOW.0 + 3, GLASS_LOW.1 + 7), (8, 20));
    }

    /// What lies thinly over the ground is the ground still, to the menu, and a thin wash over lower glass can pass for it: the parts (of 255)
    /// between which each is seen through. Whoever lays a wash looks here which side of them it is on. (A hover of 9 % white and the pill's
    /// 15 % cover; 5 % of the accent over the ground does not.)
    #[test]
    fn a_thin_wash_can_pass_for_the_ground() {
        let seen = |top: Rgb, under: Rgb| -> Option<(u8, u8)> {
            let all: Vec<u8> = (0..=255u8).filter(|&covers| seen_through(over(top, covers, under))).collect();
            assert!(all.windows(2).all(|two| two[1] == two[0] + 1), "one stretch");
            Some((*all.first()?, *all.last()?))
        };
        assert_eq!([seen(TEXT_MAIN, GLASS), seen(ACCENT, GLASS), seen(ACCENT_DEEP, GLASS), seen(CONTROL_RIM, GLASS)], [Some((0, 9)), Some((0, 21)), Some((0, 27)), Some((0, 25))]);
        assert_eq!([seen(SEPARATOR, GLASS), seen(TRACK, GLASS)], [Some((0, 61)), Some((0, 55))], "a line or a track is drawn whole, not as a wash");
        assert_eq!([seen(TEXT_MAIN, GLASS_LOW), seen(ACCENT, GLASS_LOW), seen(ACCENT_DEEP, GLASS_LOW)], [Some((7, 15)), Some((16, 33)), Some((34, 41))]);
        for covers in [22, PILL_COVERS, PILL_RIM_COVERS, GLASS_BORDER_LIGHT_COVERS, GLASS_BORDER_COVERS] {
            assert!(!seen_through(over(TEXT_MAIN, covers, GLASS)) && !seen_through(over(TEXT_MAIN, covers, GLASS_LOW)), "{covers}");
        }
        // The chosen tab and the tab under the pointer, which are green.
        for covers in [23, PILL_COVERS, PILL_RIM_COVERS] {
            assert!(!seen_through(over(PILL, covers, GLASS)) && !seen_through(over(PILL, covers, GLASS_TOP)), "{covers}");
        }
    }
}
