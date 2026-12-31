//! Words that come over the picture by themselves for a few seconds: an achievement, a picture taken.
use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use super::page::*;
use super::{Event, lock, paint, tell};

/// How long each is seen.
const STAYS: Duration = Duration::from_secs(6);
/// How long one is seen that says why the game may not go on: it can come while somebody waits for the game to begin and looks away.
const LASTS: Duration = Duration::from_secs(40);
/// How long what a key just did is seen.
const BRIEF: Duration = Duration::from_millis(1800);
/// So many may wait; what comes then is only in the log.
const MOST: usize = 16;

/// What one says: a line in small letters, and what it is about.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(super) struct Notice {
    /// (Nothing: only the text, and for a shorter time.)
    head: String,
    text: String,
    stays: Duration,
}

static WAITING: Mutex<VecDeque<Notice>> = Mutex::new(VecDeque::new());
static AT_ONCE: Mutex<Option<Notice>> = Mutex::new(None);

/// Shows it as soon as those before it have been seen. From any thread; it does not wait.
pub(crate) fn show(head: impl Into<String>, text: impl Into<String>) {
    put(Notice { head: head.into(), text: text.into(), stays: STAYS });
}

/// The same for what may keep the game from going on: it is seen for longer.
pub(crate) fn lasting(head: impl Into<String>, text: impl Into<String>) {
    put(Notice { head: head.into(), text: text.into(), stays: LASTS });
}

/// Whether one waits to be seen. (One may come before there is anybody to show it.)
pub(super) fn waits() -> bool {
    !lock(&WAITING).is_empty()
}

fn put(notice: Notice) {
    tracing::info!("notice: {}: {}", notice.head, notice.text);
    let mut waiting = lock(&WAITING);
    if waiting.len() < MOST {
        waiting.push_back(notice);
        drop(waiting);
        tell(Event::Changed);
    }
}

/// Shows what a key just did, at once and in the place of what is seen: that comes again afterwards, unless it was one of these.
pub(crate) fn brief(text: &str) {
    tracing::info!("notice: {text}");
    *lock(&AT_ONCE) = Some(Notice { head: String::new(), text: text.into(), stays: BRIEF });
    tell(Event::Changed);
}

/// The one that is seen, and until when.
#[derive(Default)]
pub(super) struct Notices {
    now: Option<(Notice, Instant)>,
}

impl Notices {
    pub(super) fn until(&self) -> Option<Instant> {
        self.now.as_ref().map(|&(_, until)| until)
    }

    /// Goes on to the next one when it is time. Whether another is seen now, or none any more.
    pub(super) fn turn(&mut self, now: Instant) -> bool {
        let at_once = lock(&AT_ONCE).take();
        let mut waiting = lock(&WAITING);
        if let Some(brief) = at_once {
            self.interrupt(brief, &mut waiting, now);
            return true;
        }
        self.turn_with(&mut waiting, now)
    }

    fn interrupt(&mut self, brief: Notice, waiting: &mut VecDeque<Notice>, now: Instant) {
        if let Some((seen, until)) = self.now.replace((brief, now + BRIEF))
            && !seen.head.is_empty()
            && now < until
        {
            waiting.push_front(seen);
        }
    }

    fn turn_with(&mut self, waiting: &mut VecDeque<Notice>, now: Instant) -> bool {
        if self.until().is_some_and(|until| now < until) {
            return false;
        }
        let before = self.now.take().is_some();
        self.now = waiting.pop_front().map(|notice| {
            let until = now + notice.stays;
            (notice, until)
        });
        before || self.now.is_some()
    }

    /// A card of glass as wide as what it says: a dot for what kind it is, what it is about in small letters, and the line itself. What a
    /// key did is a pill of one line. (It comes and goes at once: fading would mean painting it anew many times a second.)
    pub(super) fn page(&self) -> Option<Page> {
        /// From the sides to what is in it; how wide the dot is (8 lines of 1080), and from the dot to the words.
        const MARGIN: f32 = 1.2;
        const DOT: f32 = 0.5;
        const GAP: f32 = 0.65;
        /// How much smaller what it is about is written.
        const HEAD: f32 = 0.8;
        let (notice, _) = self.now.as_ref()?;
        let left = MARGIN + DOT + GAP;
        let needs = (HEAD * paint::width(&notice.head, true)).max(paint::width(&notice.text, false));
        let wide = (left + needs + MARGIN + 0.2).clamp(8.0, 46.0);
        let room = wide - left - MARGIN;
        let mut p = Page::wide(wide);
        // What may keep the game from going on has the warning's colour; all else the accent.
        let dot = Shape::Dot(if notice.stays == LASTS { WARN } else { ACCENT });
        if notice.head.is_empty() {
            let y = p.more(2.3);
            p.round = 1.15;
            p.shape([MARGIN, y], [DOT, 2.3], dot);
            p.words([left, y], [room, 2.3], &*notice.text, How::of(TEXT));
            return Some(p);
        }
        p.more(0.6);
        let y = p.more(1.25);
        p.shape([MARGIN, y], [DOT, 1.25], dot);
        p.words([left, y], [room, 1.25], &*notice.head, How::of(QUIET).em(HEAD).bold());
        let y = p.more(1.5);
        p.words([left, y], [room, 1.5], &*notice.text, How::of(TEXT));
        p.more(0.7);
        Some(p)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_after_the_other_each_for_its_time() {
        let of = |text: &str| Notice { head: "head".into(), text: text.into(), stays: STAYS };
        let mut waiting = VecDeque::from([of("first"), of("second")]);
        let (mut notices, t) = (Notices::default(), Instant::now());
        assert!(notices.page().is_none());
        assert!(notices.turn_with(&mut waiting, t));
        assert_eq!(notices.page().unwrap().text(), ["head", "first"]);
        assert!(!notices.turn_with(&mut waiting, t + STAYS / 2));
        assert!(notices.turn_with(&mut waiting, t + STAYS));
        assert_eq!(notices.page().unwrap().text(), ["head", "second"]);
        assert!(notices.turn_with(&mut waiting, t + 2 * STAYS));
        assert!(notices.page().is_none() && !notices.turn_with(&mut waiting, t + 3 * STAYS));
        // One that matters more is still there when others would be gone.
        waiting.push_back(Notice { stays: LASTS, ..of("third") });
        assert!(notices.turn_with(&mut waiting, t + 4 * STAYS));
        assert!(!notices.turn_with(&mut waiting, t + 6 * STAYS) && notices.page().unwrap().text() == ["head", "third"]);
        assert!(notices.turn_with(&mut waiting, t + 4 * STAYS + LASTS) && notices.page().is_none());
    }

    #[test]
    fn what_a_key_did_is_seen_at_once_and_the_last_of_it_only() {
        let of = |head: &str, text: &str| Notice { head: head.into(), text: text.into(), stays: if head.is_empty() { BRIEF } else { STAYS } };
        let mut waiting = VecDeque::from([of("head", "first")]);
        let (mut notices, t) = (Notices::default(), Instant::now());
        notices.turn_with(&mut waiting, t);
        notices.interrupt(of("", "on"), &mut waiting, t + STAYS / 2);
        notices.interrupt(of("", "off"), &mut waiting, t + STAYS / 2);
        assert_eq!(notices.page().unwrap().text(), ["off"]);
        assert!(!notices.turn_with(&mut waiting, t + STAYS / 2 + BRIEF / 2));
        assert!(notices.turn_with(&mut waiting, t + STAYS / 2 + BRIEF));
        assert_eq!(notices.page().unwrap().text(), ["head", "first"]);
    }

    /// Each kind has its dot, and the card is as wide as what it says, within what a picture has room for. (With `FRUKI_MOTOR_TEST_PICTURES`
    /// they are written there, to be looked at.)
    #[test]
    fn each_kind_has_its_dot_and_is_as_wide_as_what_it_says() {
        let seen = |head: &str, text: &str, stays| Notices { now: Some((Notice { head: head.into(), text: text.into(), stays }, Instant::now())) }.page().unwrap();
        let dot = |p: &Page| p.marks.iter().find_map(|m| if let Mark::Shape { shape: Shape::Dot(colour), .. } = m { Some(*colour) } else { None });
        let (short, long) = (seen("Screenshot", "one.png", STAYS), seen("Screenshot", "a picture with a far longer name than that.png", STAYS));
        assert_eq!([dot(&short), dot(&seen("Damaged game file", "It may hang.", LASTS)), dot(&seen("", "on", BRIEF))], [Some(ACCENT), Some(WARN), Some(ACCENT)]);
        assert!(short.size[0] < long.size[0] && seen("", &"long ".repeat(60), BRIEF).size[0] <= 46.0, "{} {}", short.size[0], long.size[0]);
        assert!(seen("", "on", BRIEF).size[1] < short.size[1], "what a key did is one line");
        paint::tests::pictured(|language, lines, em| {
            let spanish = language == "es";
            let kinds = [
                ("logro", seen(crate::panels::f1::i18n::text("achievements.unlocked"), "Welcome to Vice City \u{b7} 20 G", STAYS)),
                ("captura", seen(if spanish { "Captura" } else { "Screenshot" }, "Fruki 2026-12-26 21.14.07.png", STAYS)),
                ("aviso", seen(if spanish { "Memoria" } else { "Memory" }, if spanish { "A Windows casi no le queda. Cierra otros programas o amplía el archivo de paginación." } else { "Windows has almost none left to give. Close other programs or make the page file larger." }, LASTS)),
                ("tecla", seen("", if spanish { "Generación de fotogramas: activada" } else { "Frame generation: on" }, BRIEF)),
            ];
            for (name, page) in kinds {
                let (size, texels) = paint::paint(&page, em).unwrap();
                paint::tests::picture(&format!("aviso-{name}-{language}-{lines}"), size, &texels, 24);
            }
        });
    }
}
