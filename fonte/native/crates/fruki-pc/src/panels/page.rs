//! What a panel says and where: words, boxes and columns, measured in the height of its text. Nothing of texels or of Windows.

/// Red, green, blue.
pub(super) type Colour = [u8; 3];

// The one look's colours (`theme.rs`) by what a page writes with them.
use super::theme::{self as look, rgb};
pub(super) const GROUND: Colour = rgb(look::GLASS);
pub(super) const HEAD: Colour = rgb(look::GLASS_LOW);
pub(super) const LINE: Colour = rgb(look::SEPARATOR);
pub(super) const EDGE: Colour = rgb(look::GLASS_BORDER_ON_GLASS);
pub(super) const TEXT: Colour = rgb(look::TEXT_MAIN);
pub(super) const QUIET: Colour = rgb(look::TEXT_SECOND);
pub(super) const ACCENT: Colour = rgb(look::ACCENT);
pub(super) const VALUE: Colour = rgb(look::TEXT_MAIN);
pub(super) const GOOD: Colour = rgb(look::ACCENT);
pub(super) const WARN: Colour = rgb(look::WARNING);
pub(super) const BAD: Colour = rgb(look::ERROR);
/// Help and legends: never the name of a thing or its value.
pub(super) const FAINT: Colour = rgb(look::TEXT_THIRD);
/// The words on the first button, and the top of a window of ours.
pub(super) const INK: Colour = rgb(look::ON_PRIMARY);
/// A panel's ground at its top edge: from there it runs down to [`GROUND`].
pub(super) const GROUND_TOP: Colour = rgb(look::GLASS_TOP);

/// Where words stand in the room they have.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Side {
    Left,
    Middle,
    Right,
}

/// How words look.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) struct How {
    pub(super) colour: Colour,
    /// How much larger than the panel's text.
    pub(super) em: f32,
    pub(super) bold: bool,
    pub(super) side: Side,
    /// They go on in the next line. (Otherwise they are one line in the middle of their room, cut off where it ends.)
    pub(super) wrap: bool,
    /// Their letters stand a little apart: the small capitals over a part.
    pub(super) apart: bool,
}

impl How {
    pub(super) const fn of(colour: Colour) -> How {
        How { colour, em: 1.0, bold: false, side: Side::Left, wrap: false, apart: false }
    }

    pub(super) const fn apart(self) -> How {
        How { apart: true, ..self }
    }

    pub(super) const fn em(self, em: f32) -> How {
        How { em, ..self }
    }

    pub(super) const fn bold(self) -> How {
        How { bold: true, ..self }
    }

    pub(super) const fn at(self, side: Side) -> How {
        How { side, ..self }
    }

    pub(super) const fn wrap(self) -> How {
        How { wrap: true, ..self }
    }
}

/// The shapes of the one look (`theme.rs`), as the menu draws them.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Shape {
    /// A box with corners so round (in the height of the text), in a colour that lies over what is there by so much of all.
    Round(f32, Colour, f32),
    /// The first button: a pill of silver. Its words are [`INK`] and bold.
    First,
    /// A dot in the middle of its room: what state something is in.
    Dot(Colour),
    /// How far something is, of one: a thin track along the middle of its room, filled in cold white that runs into the accent.
    Progress(f32),
    /// The small S, as high as its room.
    Signature,
    /// A line one texel thin along the top of its room, whatever the size of the picture: between two parts.
    Line,
}

#[derive(Clone, Debug)]
pub(super) enum Mark {
    Box { at: [f32; 2], size: [f32; 2], colour: Colour },
    Shape { at: [f32; 2], size: [f32; 2], shape: Shape },
    Words { at: [f32; 2], size: [f32; 2], text: String, how: How },
    /// Numbers side by side, the last at the right, each as a column as high as it is large: one of `top` fills the room. Each of `lines` is a
    /// line across.
    Columns { at: [f32; 2], size: [f32; 2], numbers: Vec<f32>, top: f32, lines: Vec<f32>, colour: fn(f32) -> Colour },
}

/// How much a panel covers of the picture under it.
const COVERS: f32 = look::part(look::GLASS_COVERS);
/// How round a panel's corners are, in the height of its text (12 lines of 1080 where the text is 16 high).
const ROUND: f32 = 0.75;

/// A panel. (Boxes, shapes and columns lie in the order they were put there; words lie over all of them.)
#[derive(Clone, Debug, Default)]
pub(super) struct Page {
    pub(super) size: [f32; 2],
    pub(super) covers: f32,
    /// How round its corners are, in the height of its text.
    pub(super) round: f32,
    /// Its ground at the top edge and what that runs down to, which it is after so much of its height.
    pub(super) ground: ([Colour; 2], f32),
    pub(super) marks: Vec<Mark>,
}

impl Page {
    pub(super) fn wide(width: f32) -> Page {
        Page { size: [width, 0.0], covers: COVERS, round: ROUND, ground: ([GROUND_TOP, GROUND], look::GLASS_RUN), marks: Vec::new() }
    }

    /// A window of ours, over whatever there is: it covers all of it, deep black at its top that runs down into the night's blue.
    pub(super) fn window(size: [f32; 2]) -> Page {
        Page { size, covers: 1.0, round: 1.0, ground: ([INK, GROUND], 1.0), marks: Vec::new() }
    }

    /// Room as high as this below what there is: where it begins.
    pub(super) fn more(&mut self, height: f32) -> f32 {
        let y = self.size[1];
        self.size[1] += height;
        y
    }

    pub(super) fn fill(&mut self, at: [f32; 2], size: [f32; 2], colour: Colour) {
        self.marks.push(Mark::Box { at, size, colour });
    }

    pub(super) fn words(&mut self, at: [f32; 2], size: [f32; 2], text: impl Into<String>, how: How) {
        self.marks.push(Mark::Words { at, size, text: text.into(), how });
    }

    pub(super) fn shape(&mut self, at: [f32; 2], size: [f32; 2], shape: Shape) {
        self.marks.push(Mark::Shape { at, size, shape });
    }

    /// The head of a panel of ours: the mark and, in small capitals, whose it is. How wide the two are.
    pub(super) fn signed(&mut self, at: [f32; 2]) -> f32 {
        // (22 lines of 1080 high, 20 wide; the capitals 12.)
        const S: [f32; 2] = [1.26, 1.38];
        self.shape(at, S, Shape::Signature);
        self.words([at[0] + S[0] + 0.7, at[1]], [9.0, S[1]], "FRUKI", How::of(QUIET).em(0.72).bold().apart());
        S[0] + 0.7 + 9.0
    }

    /// A thin line across, `margin` from both sides.
    pub(super) fn rule(&mut self, margin: f32) {
        let y = self.more(0.06);
        self.fill([margin, y], [self.size[0] - 2.0 * margin, 0.06], LINE);
    }

    /// All words on it, for tests.
    #[cfg(test)]
    pub(super) fn text(&self) -> Vec<&str> {
        let words = |m| if let &Mark::Words { ref text, .. } = m { Some(text.as_str()) } else { None };
        self.marks.iter().filter_map(words).collect()
    }
}
