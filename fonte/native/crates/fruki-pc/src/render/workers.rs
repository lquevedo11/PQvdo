//! How many threads compile the pipelines before play, as one choice from what the player wrote to the process that compiles. (`apps/fruki` has this very
//! file: both of the programs that start such a process mean the same by it.)

/// The variable that goes before the settings.
pub(crate) const ASKED_BY: &str = "FRUKI_MOTOR_PRELOAD_JOBS";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Workers {
    /// All of the processor's threads but two.
    #[default]
    Auto,
    Of(u32),
}

impl Workers {
    const MOST: u32 = 64;

    pub(crate) fn new(n: u32) -> Workers {
        if n == 0 { Workers::Auto } else { Workers::Of(n) }
    }

    /// As a player writes it. `None`: that is no choice.
    pub(crate) fn asked(text: &str) -> Option<Workers> {
        let text = text.trim();
        if text.eq_ignore_ascii_case("auto") {
            return Some(Workers::Auto);
        }
        text.parse().ok().filter(|n| *n <= Self::MOST).map(Workers::new)
    }

    /// The first of these that is a choice, and where it is from.
    pub(crate) fn chosen(from: impl IntoIterator<Item = (&'static str, Option<String>)>) -> (Workers, &'static str) {
        from.into_iter().find_map(|(whence, text)| Some((Workers::asked(&text?)?, whence))).unwrap_or((Workers::Auto, "the default"))
    }

    /// For the process that compiles (`FRUKI_MOTOR_PC_RENDER_COMPILE`). There `1` has always been what is `Auto` here, so a single one has a word.
    pub(crate) fn word(self) -> String {
        match self {
            Workers::Auto => "1".to_owned(),
            Workers::Of(1) => "one".to_owned(),
            Workers::Of(n) => n.to_string(),
        }
    }

    /// The other half of [`Self::word`]. `None`: nothing is to be compiled.
    pub(crate) fn of_word(word: &str) -> Option<Workers> {
        match word.trim() {
            "one" => Some(Workers::Of(1)),
            word => match word.parse().ok()? {
                0 => None,
                1 => Some(Workers::Auto),
                n => Some(Workers::Of(n)),
            },
        }
    }

    pub(crate) fn threads(self) -> usize {
        match self {
            Workers::Auto => std::thread::available_parallelism().map_or(4, |n| n.get().saturating_sub(2)).max(1),
            Workers::Of(n) => n as usize,
        }
    }
}

impl std::fmt::Display for Workers {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Workers::Auto => f.write_str("auto"),
            Workers::Of(n) => n.fmt(f),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_asked_for_comes_through_to_the_process_that_compiles() {
        let auto = Workers::Auto.threads();
        let asked = [None, Some(""), Some("default"), Some("auto"), Some("0"), Some("1"), Some("2"), Some("4"), Some("many"), Some("-1"), Some("65")];
        let want = [auto, auto, auto, auto, auto, 1, 2, 4, auto, auto, auto];
        for (text, want) in asked.into_iter().zip(want) {
            let (workers, _) = Workers::chosen([(ASKED_BY, text.map(str::to_owned))]);
            assert_eq!(Workers::of_word(&workers.word()).map(Workers::threads), Some(want), "{text:?}");
        }
        // What earlier versions said and understood.
        assert_eq!(["1", "one", "2", "8", "0", "what"].map(Workers::of_word), [Some(Workers::Auto), Some(Workers::Of(1)), Some(Workers::Of(2)), Some(Workers::Of(8)), None, None]);
    }

    #[test]
    fn what_is_no_choice_leaves_it_to_the_next() {
        let of = |first: &str, then: &str| Workers::chosen([("a", Some(first.to_owned())), ("b", Some(then.to_owned()))]);
        assert_eq!((of("1", "4"), of("auto", "4"), of("many", "4")), ((Workers::Of(1), "a"), (Workers::Auto, "a"), (Workers::Of(4), "b")));
        assert_eq!(of("default", ""), (Workers::Auto, "the default"));
    }
}
