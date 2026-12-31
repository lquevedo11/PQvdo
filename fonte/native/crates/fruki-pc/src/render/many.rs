//! Which programs the dispatches of a frame are, where a frame has very many (`docs/PC_RENDER.md`, "Very many dispatches").
//!
//! A frame has two to three thousand of them. In a few places, most of all where many people stand together, it has ten or seventeen thousand, and the card
//! takes a third longer. The other lines of the log give their number alone, so a player's log could not say what they are. Only the frame after one with
//! that many is looked at, and no more than one a minute: all others cost one look at a word for each dispatch.
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard};

/// From so many in a frame on.
const MANY: u64 = 6000;
/// So many frames between two that are looked at, and so many of those in a run.
const APART: u64 = 1800;
const MOST: u32 = 40;
/// Programs that are named.
const NAMED: usize = 40;

pub(super) static OURS: Many = Many::new();

/// The dispatches of one program.
struct Of {
    names: String,
    times: u32,
    /// How many of them say themselves of how many groups they are, and the groups of those.
    told: u32,
    groups: u64,
}

struct State {
    frames: u64,
    /// All dispatches so far.
    all: u64,
    /// The frame that was looked at last, and how many were.
    last: u64,
    looks: u32,
    seen: Option<HashMap<usize, Of>>,
}

pub(super) struct Many {
    /// The frame that is recorded now is looked at.
    counts: AtomicBool,
    state: Mutex<State>,
}

impl Many {
    const fn new() -> Many {
        Many { counts: AtomicBool::new(false), state: Mutex::new(State { frames: 0, all: 0, last: 0, looks: 0, seen: None }) }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(super) fn counts(&self) -> bool {
        self.counts.load(Relaxed)
    }

    /// A dispatch of the engine's program `object`; `groups`: how many, where the card is not the one to say it.
    pub(super) fn takes(&self, object: usize, groups: Option<[u32; 3]>, names: impl FnOnce() -> String) {
        if let Some(seen) = &mut self.state().seen {
            let of = seen.entry(object).or_insert_with(|| Of { names: names(), times: 0, told: 0, groups: 0 });
            of.times += 1;
            if let Some(groups) = groups {
                of.told += 1;
                of.groups += groups.iter().map(|&n| u64::from(n)).product::<u64>();
            }
        }
    }

    /// A frame is over, with `all` dispatches since the start.
    pub(super) fn frame(&self, all: u64) {
        if let Some(line) = self.over(all) {
            tracing::info!("PC renderer: {line}");
        }
    }

    fn over(&self, all: u64) -> Option<String> {
        let mut s = self.state();
        s.frames += 1;
        let had = all - std::mem::replace(&mut s.all, all).min(all);
        self.counts.store(false, Relaxed);
        if let Some(seen) = s.seen.take() {
            return Some(line(had, seen.into_values().collect()));
        }
        if had >= MANY && s.looks < MOST && (s.looks == 0 || s.frames - s.last >= APART) {
            (s.last, s.looks, s.seen) = (s.frames, s.looks + 1, Some(HashMap::new()));
            self.counts.store(true, Relaxed);
        }
        None
    }
}

fn line(had: u64, mut all: Vec<Of>) -> String {
    all.sort_by(|a, b| b.times.cmp(&a.times).then_with(|| a.names.cmp(&b.names)));
    let one = |of: &Of| {
        let groups = match of.told {
            0 => "by the card's own numbers".to_owned(),
            told => format!("{:.0} groups each", of.groups as f64 / f64::from(told)),
        };
        format!("{}x {} ({groups})", of.times, of.names)
    };
    let named: Vec<String> = all.iter().take(NAMED).map(one).collect();
    let others: u32 = all.iter().skip(NAMED).map(|of| of.times).sum();
    format!("very many dispatches: {had} in a frame, of {} programs: {}; {others} of the others", all.len(), named.join(", "))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A frame of `n` dispatches: every fourth by the card's own numbers, two programs in turn.
    fn frame(m: &Many, all: &mut u64, n: u64) -> Option<String> {
        for i in 0..n {
            if m.counts() {
                m.takes((i % 3 == 0) as usize, (i % 3 != 0).then_some([4, 2, 1]), || format!("cs={}", i % 3));
            }
        }
        *all += n;
        m.over(*all)
    }

    #[test]
    fn the_frame_after_one_with_very_many_is_looked_at_and_not_each() {
        let (m, mut all) = (Many::new(), 0);
        for _ in 0..5 {
            assert_eq!(frame(&m, &mut all, MANY - 1), None);
            assert!(!m.counts());
        }
        assert_eq!(frame(&m, &mut all, MANY), None);
        assert!(m.counts());
        assert_eq!(
            frame(&m, &mut all, 9000).as_deref(),
            Some("very many dispatches: 9000 in a frame, of 2 programs: 6000x cs=1 (8 groups each), 3000x cs=0 (by the card's own numbers); 0 of the others")
        );
        assert!(!m.counts());
        // (The one that was looked at is one of them.)
        for _ in 0..APART - 2 {
            assert_eq!(frame(&m, &mut all, MANY), None);
            assert!(!m.counts());
        }
        assert_eq!(frame(&m, &mut all, MANY), None);
        assert!(m.counts());
        assert!(frame(&m, &mut all, 10).is_some_and(|l| l.contains(": 10 in a frame")), "whatever that one has");
    }

    #[test]
    fn a_run_says_it_so_often_at_most() {
        let (m, mut all) = (Many::new(), 0);
        let said = (0..u64::from(MOST + 5) * APART).filter(|_| {
            all += MANY;
            m.over(all).is_some()
        });
        assert_eq!(said.count(), MOST as usize);
    }

    #[test]
    fn the_programs_beyond_the_first_ones_are_one_number() {
        let all = (0..NAMED as u32 + 2).map(|i| Of { names: format!("cs={i}"), times: 100 - i, told: 1, groups: 7 }).collect();
        let line = line(900, all);
        assert!(line.contains(": 100x cs=0 (7 groups each), 99x cs=1"), "{line}");
        assert!(line.ends_with(&format!("; {} of the others", 100 - NAMED as u32 + 99 - NAMED as u32)), "{line}");
    }
}
