//! Whether other programs hold much of the card's memory, and a word to the player about it.
//!
//! Windows shares the card's memory out: usually a game may have nine tenths of it. With a program beside it that keeps gigabytes there (one that runs
//! a language model, say) it was one tenth, and nothing said why the game had a few frames a second.
use std::sync::Mutex;

use super::card;

/// With less than so many hundredths of the card for the game, others hold much of it. (Of 555 sessions one PC was under this for longer than a moment.)
const LITTLE: u64 = 60;
/// What a game may usually have.
const USUAL: u64 = 90;
/// A card with less memory than this shares the PC's, and what Windows says of its own means little.
const OWN: u64 = 3 << 30;

/// What was seen so far.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Seen {
    Nothing,
    Enough,
    Little,
    Told,
}

/// The card has `memory` bytes, and Windows gives the game `room` of them: how many the others have, when it is time to say so. Once, and at once if it
/// is so from the beginning; later only when it stays so, as it may be little for a moment.
fn look(seen: &mut Seen, memory: u64, room: u64) -> Option<u64> {
    if memory < OWN || *seen == Seen::Told {
        return None;
    }
    if room >= memory / 100 * LITTLE {
        *seen = Seen::Enough;
        return None;
    }
    if *seen == Seen::Enough {
        *seen = Seen::Little;
        return None;
    }
    *seen = Seen::Told;
    Some(memory / 100 * USUAL - room)
}

/// Some seconds of play are over.
pub(super) fn looked_at() {
    static SEEN: Mutex<Seen> = Mutex::new(Seen::Nothing);
    // (Of memory that is the PC's everybody has some.)
    let Some((memory, [_, room])) = card::get().filter(|card| !card.shared).map(|card| card.memory).zip(card::given()) else { return };
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(taken) = look(&mut seen, memory, room) {
        drop(seen);
        tracing::warn!("PC renderer: other programs have about {} MiB of the card's {}, and Windows gives the game {}", taken >> 20, memory >> 20, room >> 20);
        let gigabytes = format!("{:.1}", taken as f64 / (1u64 << 30) as f64);
        crate::panels::others_hold(&gigabytes);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIB: u64 = 1 << 20;

    #[test]
    fn a_program_that_holds_the_card_is_told_of_once() {
        // From the start, as it was: 1574 of 12256 MiB for the game.
        let mut seen = Seen::Nothing;
        let taken = look(&mut seen, 12256 * MIB, 1574 * MIB).expect("told at once") / MIB;
        assert!((9400..9500).contains(&taken), "{taken}");
        assert!((0..5).all(|_| look(&mut seen, 12256 * MIB, 1574 * MIB).is_none()), "once");
        // Later: not for a moment, but when it stays so.
        let mut seen = Seen::Nothing;
        let rooms = [9046, 4121, 9046, 9046, 4121];
        assert!(rooms.iter().all(|room| look(&mut seen, 10051 * MIB, room * MIB).is_none()));
        assert!(look(&mut seen, 10051 * MIB, 4121 * MIB).is_some());
    }

    #[test]
    fn what_is_usual_is_not_told_of() {
        // The least of all others: a card for laptops with 72 of 100, one of 4 GB with 81. And a card without memory of its own.
        for (memory, room) in [(11944, 8600), (3935, 3187), (24564, 23028), (512, 100)] {
            let mut seen = Seen::Nothing;
            assert!((0..4).all(|_| look(&mut seen, memory * MIB, room * MIB).is_none()), "{room} of {memory}");
        }
    }
}
