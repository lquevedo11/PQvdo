//! Hair of strands one drawn pixel wide where DLSS makes the picture, and no blur over it close by.
//!
//! The engine draws no strand narrower than two pixels of its own picture, thins them out by an even pattern of dots, and blurs all hair behind its
//! upscaler, for the dots of that one. DLSS makes soft hair with small waves of it. So the two programs that do it (`emit/strands.rs` in the converter)
//! are told here how wide a strand is to be at least, as a part of those two pixels. For the engine's own upscaler, and FSR, all stays as the title
//! has it. Found out and measured by LarpSandwich Native (MochaMishu, GPL-3.0-or-later).
//!
//! The menu's `fine_hair` off (`FRUKI_MOTOR_PC_RENDER_HAIR=0` at the start): the title's own way with DLSS too.
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

/// One pixel of two.
const NARROW: f32 = 0.5;

static FINE: AtomicBool = AtomicBool::new(true);

/// Finer hair with DLSS, or the title's own: from the next draw on.
pub(crate) fn ask(on: bool) {
    FINE.store(on, Relaxed);
}

/// The word both programs ask for: nought is the title's own way.
pub(super) fn strands() -> u32 {
    word(FINE.load(Relaxed), super::upscaler::is_dlss())
}

fn word(fine: bool, dlss: bool) -> u32 {
    if dlss && fine { NARROW.to_bits() } else { 0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strands_are_narrow_with_dlss_alone_and_the_menu_brings_back_the_games() {
        assert_eq!(f32::from_bits(word(true, true)), 0.5);
        assert_eq!([word(true, false), word(false, true), word(false, false)], [0; 3]);
        assert!(FINE.load(Relaxed) && crate::rows::set("fine_hair", "0") && !FINE.load(Relaxed));
        assert!(crate::rows::set("fine_hair", "1") && FINE.load(Relaxed));
    }
}
