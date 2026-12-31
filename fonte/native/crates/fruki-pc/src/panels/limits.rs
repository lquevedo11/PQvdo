//! What limits the frames (F2), and what the player can do about it. From the base's overlay (`overlay/display.rs`, `advice`).
use super::figures::Figures;
use super::page::*;
use super::paint;
use super::words::{say, with};

/// What is known besides the figures.
#[derive(Clone, Copy, Default, Debug)]
pub(super) struct Also {
    /// So many frames a second are wanted at the most.
    pub(super) most: Option<u32>,
    /// Because the screen shows no more, and the player wants it so.
    pub(super) for_screen: bool,
    /// What Windows can still promise: memory and page file.
    pub(super) promise: Option<u64>,
    /// Milliseconds Reflex holds each frame back, if it is on.
    pub(super) reflex: Option<f32>,
    /// The memory runs slower than it is made for.
    pub(super) slow_memory: Option<(u16, u16)>,
}

impl Also {
    pub(super) fn now() -> Also {
        use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
        // SAFETY: a question with a structure that says how large it is.
        let promise = unsafe {
            let mut all: MEMORYSTATUSEX = std::mem::zeroed();
            all.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
            (GlobalMemoryStatusEx(&mut all) != 0).then_some(all.ullAvailPageFile)
        };
        Also { most: crate::render::frames::most(), for_screen: crate::render::frames::screen_holds(), promise, reflex: crate::render::reflex::holds(), slow_memory: crate::advice::slow_memory() }
    }
}

/// Each thing, and what helps, the gravest first.
fn causes(f: &Figures, also: &Also) -> Vec<(String, String)> {
    /// The card counts as busy all the time from here on (percent).
    const BUSY: f32 = 93.0;
    /// From here on a frame is hardly longer than the card's work in it.
    const NEARLY: f32 = 80.0;
    /// Held back for so much of a frame, the processor has time left: it is the card that is waited for.
    const HELD: f32 = 0.25;
    let whole = |n: f32| format!("{n:.0}");
    let mut all: Vec<(String, &str)> = Vec::new();
    let Some(frame) = f.frame.filter(|&ms| ms > 0.0) else { return Vec::new() };
    if let Some(left) = also.promise.filter(|&left| left < 2 << 30) {
        all.push((with("Windows has only {} GB of memory left to give", &[&format!("{:.1}", left as f64 / f64::from(1 << 30))]), "Close other programs, or make room for the page file"));
    }
    let most = also.most.filter(|&most| 1000.0 / frame >= 0.95 * most as f32);
    if f.waiting > 0 {
        all.push((with("Pipelines are being made ({})", &[&f.waiting]), "It passes by itself"));
    }
    match (most, f.card) {
        (Some(most), _) if also.for_screen => {
            all.push((with("The screen's rate: {} real frames a second", &[&most]), "A lower frame generation, or \"Stay under the screen's rate\" off"));
        }
        (Some(most), _) => all.push((with("The limit of {} frames a second", &[&most]), "Set a higher limit")),
        (None, Some(busy)) if busy >= BUSY => all.push((with("The graphics card, busy {}%", &[&whole(busy)]), "A lower render size or upscaler mode, or less ray tracing")),
        (None, Some(busy)) if busy >= NEARLY && also.reflex.is_some_and(|ms| ms >= HELD * frame) => {
            let held = also.reflex.unwrap_or_default();
            all.push((with("The graphics card, busy {}%: Reflex holds each frame back {} ms for it", &[&whole(busy), &whole(held)]), "A lower render size or upscaler mode, or less ray tracing"));
        }
        (None, Some(busy)) if busy >= NEARLY => {
            all.push((with("The graphics card and the processor: the card is busy {}%", &[&whole(busy)]), "A lower render size helps a little, frame generation more"));
        }
        (None, Some(busy)) if f.waiting == 0 => {
            all.push((with("The processor: the card is busy only {}%", &[&whole(busy)]), "Frame generation, or fewer programs beside the game; a lower render size will not help"));
        }
        _ => {}
    }
    // (What only stays on the card for later goes as soon as anything needs the room.)
    if let Some([has, may]) = f.card_memory.filter(|&[has, may]| may > 0 && has.saturating_sub(f.card_later) >= may / 100 * 97) {
        let [has, may] = [has, may].map(|n| format!("{:.1}", n as f64 / f64::from(1 << 30)));
        all.push((with("The card's memory is nearly full ({} of {} GB)", &[&has, &may]), "Lower textures, a higher memory limit, or close what else uses the card"));
    }
    if let Some((runs, made_for)) = also.slow_memory {
        all.push((with("The memory runs at {} MT/s and is made for {}", &[&runs, &made_for]), "Turn on XMP or EXPO in the BIOS"));
    }
    all.into_iter().map(|(what, helps)| (what, say(helps).into_owned())).collect()
}

/// A card of glass: the mark, the question and the frames a second at its head; under a thin line each cause in the main text, with a
/// dot before it (the gravest in the accent), and under it in the second text what helps. Either goes on in the next line when it is long.
pub(super) fn page(f: &Figures, also: &Also) -> Page {
    const WIDTH: f32 = 34.0;
    const MARGIN: f32 = 1.3;
    const INSIDE: f32 = WIDTH - 2.0 * MARGIN;
    /// From the left of a cause's dot to its words; how much smaller what helps is written; how high a line of each is.
    const IN: f32 = 1.2;
    const HELPS: f32 = 0.9;
    const ROW: f32 = 1.3;
    let mut p = Page::wide(WIDTH);
    p.more(0.85);
    let y = p.more(1.4);
    let rate = f.frame.filter(|&ms| ms > 0.0).map_or("- FPS".into(), |ms| format!("{:.0} FPS   {ms:.1} ms", 1000.0 / ms));
    p.shape([MARGIN, y], [1.26, 1.38], Shape::Signature);
    p.words([MARGIN + 2.0, y], [INSIDE - 2.0, 1.4], say("What limits the frames"), How::of(TEXT).em(1.05).bold());
    p.words([MARGIN, y], [INSIDE, 1.4], rate, How::of(QUIET).at(Side::Right));
    // A thin line with room above and below it: under the head, and between two causes.
    let line = |p: &mut Page| {
        p.more(0.7);
        let y = p.more(0.7);
        p.shape([MARGIN, y], [INSIDE, 0.1], Shape::Line);
    };
    let causes = causes(f, also);
    if causes.is_empty() {
        line(&mut p);
        let y = p.more(ROW);
        p.words([MARGIN, y], [INSIDE, ROW], say("Not known yet"), How::of(QUIET));
    }
    for (i, (what, helps)) in causes.into_iter().enumerate() {
        line(&mut p);
        p.shape([MARGIN + 0.1, p.size[1]], [0.45, ROW - 0.1], Shape::Dot(if i == 0 { ACCENT } else { FAINT }));
        // (Where a line ends is said here: the panel is as high as its words need, whatever the size of its letters.)
        for words in paint::lines(&what, true, INSIDE - IN) {
            let y = p.more(ROW);
            p.words([MARGIN + IN, y], [INSIDE - IN, ROW], words, How::of(TEXT).bold());
        }
        p.more(0.15);
        for words in paint::lines(&helps, false, (INSIDE - IN) / HELPS) {
            let y = p.more(ROW * HELPS);
            p.words([MARGIN + IN, y], [INSIDE - IN, ROW * HELPS], words, How::of(QUIET).em(HELPS));
        }
    }
    p.more(0.8);
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_limit_is_named() {
        fruki_core::i18n::in_english(the_limit_is_named_in_english);
    }

    fn the_limit_is_named_in_english() {
        let first = |f: &Figures, also: &Also| causes(f, also).first().map(|(what, _)| what.clone()).unwrap_or_default();
        let f = Figures { frame: Some(20.0), card: Some(98.0), ..Figures::default() };
        assert!(first(&f, &Also::default()).starts_with("The graphics card"));
        assert!(first(&Figures { card: Some(60.0), ..f.clone() }, &Also::default()).starts_with("The processor"));
        assert!(first(&Figures { card: Some(88.0), ..f.clone() }, &Also::default()).starts_with("The graphics card and the processor"));
        let nearly = Figures { card: Some(88.0), ..f.clone() };
        assert!(first(&nearly, &Also { reflex: Some(12.0), ..Also::default() }).starts_with("The graphics card, busy 88%: Reflex holds"));
        assert!(first(&nearly, &Also { reflex: Some(1.0), ..Also::default() }).starts_with("The graphics card and the processor"));
        assert!(first(&f, &Also { most: Some(50), ..Also::default() }).starts_with("The limit of 50"));
        assert!(first(&f, &Also { most: Some(50), for_screen: true, ..Also::default() }).starts_with("The screen's rate: 50"));
        assert!(first(&f, &Also { most: Some(60), ..Also::default() }).starts_with("The graphics card"));
        assert!(first(&f, &Also { promise: Some(1 << 30), ..Also::default() }).starts_with("Windows has only 1.0 GB"));
        let full = Figures { waiting: 3, card_memory: Some([98, 100].map(|n| n << 26)), ..f };
        let all = causes(&full, &Also::default());
        assert_eq!((all.len(), all[0].0.as_str()), (3, "Pipelines are being made (3)"));
        assert_eq!(causes(&Figures { card_later: 2 << 26, ..full }, &Also::default()).len(), 2, "two of the hundred only stay for later");
        // (Without a frame nothing is known.)
        assert!(page(&Figures::default(), &Also::default()).text().contains(&"Not known yet"));
    }

    /// Each cause stands before what helps against it, the gravest with the accent's dot; one that is long has a line more. (With
    /// `FRUKI_MOTOR_TEST_PICTURES` the panel is written there, to be looked at, in the languages its words are in.)
    #[test]
    fn each_cause_stands_before_what_helps() {
        let f = Figures { frame: Some(20.0), card: Some(88.0), waiting: 3, card_memory: Some([98, 100].map(|n| n << 26)), ..Figures::default() };
        let also = Also { reflex: Some(12.0), slow_memory: Some((2133, 3600)), ..Also::default() };
        let all = page(&f, &also);
        let (causes, text) = (causes(&f, &also), all.text());
        assert_eq!(causes.len(), 4);
        // All of it is there, in its order, whatever lines it is broken into.
        let said: Vec<&str> = causes.iter().flat_map(|(what, helps)| [what.as_str(), helps.as_str()]).collect();
        assert_eq!(text[2..].join(" "), said.join(" "));
        let dots: Vec<Colour> = all.marks.iter().filter_map(|m| if let Mark::Shape { shape: Shape::Dot(colour), .. } = m { Some(*colour) } else { None }).collect();
        assert_eq!(dots, [ACCENT, FAINT, FAINT, FAINT]);
        // The long one goes on in the next line, and no line is wider than the room it has.
        assert!(!text.contains(&causes[1].0.as_str()) && text.contains(&causes[0].0.as_str()));
        let fits = |m: &Mark| if let Mark::Words { text, how, size, .. } = m { how.em * paint::width(text, how.bold) <= size[0] } else { true };
        assert!(all.marks.iter().all(fits), "{text:?}");
        let short = page(&Figures { frame: Some(20.0), card: Some(98.0), ..Figures::default() }, &Also::default());
        assert!(short.size[1] < all.size[1]);
        paint::tests::pictured(|language, lines, em| {
            // (Painted anew: their words are in the language shown.)
            let short = page(&Figures { frame: Some(20.0), card: Some(98.0), ..Figures::default() }, &Also::default());
            for (name, page) in [("causas", &page(&f, &also)), ("una", &short), ("nada", &page(&Figures::default(), &Also::default()))] {
                let (size, texels) = paint::paint(page, em).unwrap();
                paint::tests::picture(&format!("f2-{name}-{language}-{lines}"), size, &texels, 24);
            }
        });
    }
}
