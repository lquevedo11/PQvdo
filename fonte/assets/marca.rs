//! The mark of Fruki, for the window of the shaders and for the panels in the game (two workspaces: both take this file): the slanted F and
//! the slanted name, as pieces with straight sides in a box 46 high. A piece is in the first colour (green) or in the second (amber).

/// Points of a side after the other, before the slant; where two of a piece lie over each other there is a hole.
type Outline = &'static [(f32, f32)];
pub struct Piece {
    pub second: bool,
    outlines: &'static [Outline],
}

pub const HIGH: f32 = 46.0;
/// How far the top lies to the right of the foot.
const SLANT: f32 = 10.0;

/// The F alone: its lower arm is apart, and amber.
pub const F_WIDE: f32 = 42.0;
pub const F: &[Piece] = &[
    Piece { second: false, outlines: &[&[(0.0, 0.0), (32.0, 0.0), (32.0, 10.0), (10.5, 10.0), (10.5, 46.0), (0.0, 46.0)]] },
    Piece { second: true, outlines: &[&[(14.0, 18.0), (28.5, 18.0), (28.5, 28.0), (14.0, 28.0)]] },
];

/// The whole name: FRU, then KI in amber.
pub const NAME_WIDE: f32 = 176.0;
pub const NAME: &[Piece] = &[
    Piece {
        second: false,
        outlines: &[
            &[(0.0, 0.0), (32.0, 0.0), (32.0, 10.0), (10.5, 10.0), (10.5, 19.0), (28.0, 19.0), (28.0, 28.5), (10.5, 28.5), (10.5, 46.0), (0.0, 46.0)],
            &[(37.0, 0.0), (65.0, 0.0), (71.0, 6.0), (71.0, 23.0), (65.0, 29.0), (71.0, 46.0), (59.5, 46.0), (54.0, 30.0), (47.5, 30.0), (47.5, 46.0), (37.0, 46.0)],
            &[(47.5, 10.0), (47.5, 20.5), (60.5, 20.5), (60.5, 10.0)],
            &[(76.0, 0.0), (86.5, 0.0), (86.5, 36.0), (99.5, 36.0), (99.5, 0.0), (110.0, 0.0), (110.0, 40.0), (104.0, 46.0), (82.0, 46.0), (76.0, 40.0)],
        ],
    },
    Piece {
        second: true,
        outlines: &[
            &[(115.0, 0.0), (125.5, 0.0), (125.5, 17.5), (138.0, 0.0), (150.0, 0.0), (134.5, 21.5), (150.5, 46.0), (138.5, 46.0), (125.5, 25.5), (125.5, 46.0), (115.0, 46.0)],
            &[(155.5, 0.0), (166.0, 0.0), (166.0, 46.0), (155.5, 46.0)],
        ],
    },
];

/// Draws `pieces`, `high` pixels high with the upper left corner at `(x0, y0)`, on a picture `w` by `h`: `put` is given each pixel that has
/// something of a piece in it (across, down), whether the piece is in the second colour, and how much of the pixel it covers (0 to 1).
pub fn draw(pieces: &[Piece], (x0, y0): (f32, f32), high: f32, (w, h): (usize, usize), mut put: impl FnMut(usize, usize, bool, f32)) {
    /// How many lines are looked at in each row of pixels.
    const LINES: usize = 8;
    let scale = high / HIGH;
    let rows = y0.floor().max(0.0) as usize..((y0 + high).ceil().max(0.0) as usize).min(h);
    let (mut cover, mut crossed) = (vec![0f32; w], Vec::new());
    for piece in pieces {
        for py in rows.clone() {
            cover.fill(0.0);
            for line in 0..LINES {
                let y = (py as f32 + (line as f32 + 0.5) / LINES as f32 - y0) / scale;
                crossed.clear();
                for side in piece.outlines {
                    for (i, a) in side.iter().enumerate() {
                        let b = side[(i + 1) % side.len()];
                        if (a.1 <= y) != (b.1 <= y) {
                            let x = a.0 + (y - a.1) / (b.1 - a.1) * (b.0 - a.0);
                            crossed.push(x0 + (x + (HIGH - y) / HIGH * SLANT) * scale);
                        }
                    }
                }
                crossed.sort_by(f32::total_cmp);
                // Inside from one crossing to the next, outside to the one after.
                for inside in crossed.chunks_exact(2) {
                    let (from, to) = (inside[0].max(0.0), inside[1].min(w as f32));
                    for px in from as usize..(to.ceil().max(0.0) as usize).min(w) {
                        cover[px] += ((px as f32 + 1.0).min(to) - (px as f32).max(from)).max(0.0) / LINES as f32;
                    }
                }
            }
            for (px, &covers) in cover.iter().enumerate().filter(|(_, covers)| **covers > 0.0) {
                put(px, py, piece.second, covers.min(1.0));
            }
        }
    }
}
