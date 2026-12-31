//! What the engine's contexts put into their pages of the frames' memory (`docs/PC_RENDER.md`, "Without Resizable BAR").
//!
//! The engine only writes there, so nothing of it says when it is done with something. But whoever records has a page of his own and takes room
//! from its end downwards, and the card reads none of it before the segment is submitted. So what lies between where he was at the last segment's
//! end and where he is now goes to the card with the segment's lists. A page he left on the way counts until then too: he may take the next one before he
//! has written what he took from the last.
//!
//! After Mandy (MoonEyes, 793839d1), GPL-3.0-or-later.

/// Where the engine's block for a list has the place in the page, down to which it is taken.
pub(super) const PLACE: usize = 0x90;

#[derive(Default)]
pub(super) struct Filled {
    /// Where the page begins; and everything from `to` to its end is with the card, or in `before`. (Both 0: there is no page yet.)
    from: usize,
    to: usize,
    before: Vec<(usize, usize)>,
}

impl Filled {
    /// He was at `place` in his page and has another, with room for `bytes` from `from` on.
    pub(super) fn page(&mut self, place: usize, from: usize, bytes: usize) {
        self.until(place);
        (self.from, self.to) = (from, from + bytes);
    }

    /// The segment ends, with him at `place`: every stretch (its address, its bytes) that was filled since the last one did.
    pub(super) fn ends(&mut self, place: usize) -> impl Iterator<Item = (usize, usize)> + '_ {
        self.until(place);
        self.before.drain(..)
    }

    fn until(&mut self, place: usize) {
        // (Anything else is no place in this page.)
        if (self.from..self.to).contains(&place) {
            self.before.push((place, self.to - place));
            self.to = place;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_taken_since_the_last_segment_comes_once_with_the_pages_left_on_the_way() {
        let mut f = Filled::default();
        let ends = |f: &mut Filled, place| f.ends(place).collect::<Vec<_>>();
        // No page yet, whatever stands in the block.
        assert_eq!(ends(&mut f, 0x5000), []);
        f.page(0, 0x1_0000, 0x1_0000);
        assert_eq!(ends(&mut f, 0x1_f000), [(0x1_f000, 0x1000)]);
        assert_eq!(ends(&mut f, 0x1_f000), []);
        // Two more pages in one segment; the second one is full to its beginning.
        f.page(0x1_0100, 0x6_0000, 0x2_0000);
        f.page(0x6_0000, 0x8_0000, 0x2_0000);
        assert_eq!(ends(&mut f, 0x9_ff00), [(0x1_0100, 0xef00), (0x6_0000, 0x2_0000), (0x9_ff00, 0x100)]);
        // What is no place in the page changes nothing.
        assert_eq!(ends(&mut f, 0x7_fff0), []);
        assert_eq!(ends(&mut f, 0xf0_0000), []);
        assert_eq!(ends(&mut f, 0x9_fe00), [(0x9_fe00, 0x100)]);
    }
}
