//! The player's settings on a panel: where the choice stands, and what a key does to it. What it looks like is `look.rs`'s, and what comes of a change
//! is not done here: every key is answered with what is to be done ([`Act`]).
use std::time::{Duration, Instant};

use super::look::{Line, View};

/// A value stands for so long before it counts: whoever goes through many of them means the last one.
const RESTS: Duration = Duration::from_millis(450);

#[derive(Clone, PartialEq, Debug)]
pub(super) enum Is {
    /// One of several, and which. `usual`: the first is what it is if the player says nothing.
    One { of: Vec<String>, at: usize, usual: bool },
    /// A key, or a button of the mouse.
    Key(String),
    /// It does something when it is told to.
    Does,
    /// An environment variable says it.
    Fixed { value: String, by: &'static str },
}

#[derive(Clone, PartialEq, Debug)]
pub(super) struct Item {
    pub(super) key: &'static str,
    /// The heading it stands under.
    pub(super) section: &'static str,
    pub(super) label: &'static str,
    pub(super) about: String,
    /// What there is to say of when a change counts; nothing: at once.
    pub(super) when: Option<&'static str>,
    pub(super) is: Is,
}

/// One of the menu's pages.
#[derive(Clone, PartialEq, Debug)]
pub(super) struct Leaf {
    pub(super) name: &'static str,
    pub(super) items: Vec<Item>,
}

/// What the player wants of the menu.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Do {
    Up,
    Down,
    Left,
    Right,
    Enter,
    Back,
    LeafBefore,
    LeafAfter,
    /// The one the player is at as it was in the beginning; all of the page.
    Default,
    DefaultAll,
    Search,
}

/// What comes of it.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(super) enum Act {
    /// A setting gets another value: which one of [`Is::One`].
    Set { key: &'static str, to: usize },
    /// A control gets a key; none: it has none any more.
    Bind { key: &'static str, to: Option<u8> },
    /// An [`Is::Does`] was told to.
    Told(&'static str),
    /// The next key is for a control, whatever it is; or not any more.
    Listen(bool),
    Close,
}

const ESCAPE: u8 = 0x1b;
const DELETE: u8 = 0x2e;
const BACKSPACE: u8 = 0x08;

pub(super) struct Menu {
    leaves: Vec<Leaf>,
    leaf: usize,
    /// For each leaf the item the player is at.
    places: Vec<usize>,
    /// What is looked for, and which of the found the player is at.
    search: Option<(String, usize)>,
    /// The list of values is open: which of them the player is at.
    choosing: Option<usize>,
    /// Whether the page is to be as it was in the beginning.
    asking: bool,
    /// The item the player is at has got another value, and nobody knows of it yet: since when.
    changed: Option<Instant>,
    listening: bool,
    /// What there is to say of the last change, and whether it went wrong.
    said: Option<(String, bool)>,
    /// The player has a pad in hand.
    pub(super) pad: bool,
}

impl Menu {
    pub(super) fn new(leaves: Vec<Leaf>) -> Menu {
        let places = vec![0; leaves.len()];
        Menu { leaves, leaf: 0, places, search: None, choosing: None, asking: false, changed: None, listening: false, said: None, pad: false }
    }

    /// The page with this name first.
    pub(super) fn turn_to(&mut self, name: &str) {
        self.leaf = self.leaves.iter().position(|leaf| leaf.name == name).unwrap_or(0);
    }

    /// The page the player is at.
    pub(super) fn name(&self) -> &'static str {
        self.leaves.get(self.leaf).map_or("", |leaf| leaf.name)
    }

    /// The settings as they are by now. The player stays where they are.
    pub(super) fn renew(&mut self, leaves: Vec<Leaf>) {
        self.places.resize(leaves.len(), 0);
        self.leaves = leaves;
        self.leaf = self.leaf.min(self.leaves.len().saturating_sub(1));
        for (leaf, at) in self.leaves.iter().zip(&mut self.places) {
            *at = (*at).min(leaf.items.len().saturating_sub(1));
        }
        self.changed = None;
    }

    /// How it went with a change.
    pub(super) fn went(&mut self, key: &str, how: Result<(), String>) {
        let label = self.leaves.iter().flat_map(|leaf| &leaf.items).find(|item| item.key == key).map_or("", |item| item.label);
        let here = self.item().filter(|item| item.key == key).map(|item| item.when.unwrap_or_default());
        self.said = match (how, here) {
            (Err(why), _) => Some((format!("{label}: {why}"), true)),
            (Ok(()), Some(when)) => Some((format!("Salvo. {when}").trim_end().to_owned(), false)),
            // (The player has gone on already.)
            (Ok(()), None) => return,
        };
    }

    /// Something is wrong that the player should know of.
    pub(super) fn tells(&mut self, wrong: String) {
        self.said = Some((wrong, true));
    }

    /// The next key is for a control.
    pub(super) fn listens(&self) -> bool {
        self.listening
    }

    /// The items there are to go through now, by leaf and place in it: the page's, or what was found.
    fn list(&self) -> Vec<(usize, usize)> {
        let of = |l: usize| self.leaves[l].items.len();
        let Some((text, _)) = &self.search else {
            return if self.leaf < self.leaves.len() { (0..of(self.leaf)).map(|i| (self.leaf, i)).collect() } else { Vec::new() };
        };
        let words: Vec<_> = text.split_whitespace().map(str::to_ascii_lowercase).collect();
        if words.is_empty() {
            return Vec::new();
        }
        let all = (0..self.leaves.len()).flat_map(|l| (0..of(l)).map(move |i| (l, i)));
        all.filter(|&(l, i)| {
            let (leaf, item) = (&self.leaves[l], &self.leaves[l].items[i]);
            let text = format!("{} {} {} {}", item.label, item.key.replace('_', " "), item.section, leaf.name).to_ascii_lowercase();
            words.iter().all(|word| text.contains(word.as_str()))
        })
        .collect()
    }

    fn at(&self) -> usize {
        match &self.search {
            Some((_, at)) => *at,
            None => self.places.get(self.leaf).copied().unwrap_or(0),
        }
    }

    fn put(&mut self, to: usize) {
        match &mut self.search {
            Some((_, at)) => *at = to,
            None => self.places.get_mut(self.leaf).into_iter().for_each(|at| *at = to),
        }
    }

    fn item(&mut self) -> Option<&mut Item> {
        let &(leaf, i) = self.list().get(self.at())?;
        self.leaves[leaf].items.get_mut(i)
    }

    /// The value that nobody knows of yet, if it has stood long enough.
    pub(super) fn due(&mut self, now: Instant) -> Option<Act> {
        self.changed.filter(|&since| now.saturating_duration_since(since) >= RESTS)?;
        self.settle()
    }

    /// ... or at once.
    pub(super) fn settle(&mut self) -> Option<Act> {
        self.changed.take()?;
        let item = self.item()?;
        if let Is::One { at, .. } = item.is { Some(Act::Set { key: item.key, to: at }) } else { None }
    }

    /// A key while something is looked for: whether it is part of that.
    pub(super) fn types(&mut self, vk: u8) -> (bool, Option<Act>) {
        if self.choosing.is_some() || self.asking || self.search.is_none() || !(vk == BACKSPACE || vk == b' ' || vk.is_ascii_alphanumeric()) {
            return (false, None);
        }
        let act = self.settle();
        if let Some((text, at)) = &mut self.search {
            match vk {
                BACKSPACE => _ = text.pop(),
                _ if text.len() < 24 => text.push(char::from(vk).to_ascii_lowercase()),
                _ => {}
            }
            *at = 0;
        }
        self.said = None;
        (true, act)
    }

    pub(super) fn act(&mut self, what: Do, now: Instant) -> Vec<Act> {
        let mut acts = Vec::new();
        self.said = None;
        if self.asking {
            match what {
                Do::Enter => {
                    self.asking = false;
                    let items = self.leaves.get(self.leaf).into_iter().flat_map(|leaf| &leaf.items);
                    acts.extend(items.filter(|item| matches!(item.is, Is::One { at: 1.., usual: true, .. })).map(|item| Act::Set { key: item.key, to: 0 }));
                }
                Do::Back => self.asking = false,
                _ => {}
            }
            return acts;
        }
        if let Some(at) = self.choosing {
            let Some(Item { key, is: Is::One { of, at: is, .. }, .. }) = self.item() else {
                self.choosing = None;
                return acts;
            };
            let n = of.len();
            match what {
                Do::Up => self.choosing = Some((at + n - 1) % n),
                Do::Down => self.choosing = Some((at + 1) % n),
                Do::Enter => {
                    *is = at;
                    acts.push(Act::Set { key, to: at });
                    (self.choosing, self.changed) = (None, None);
                }
                Do::Back => self.choosing = None,
                _ => {}
            }
            return acts;
        }
        if !matches!(what, Do::Left | Do::Right) {
            acts.extend(self.settle());
        }
        let n = self.list().len().max(1);
        match what {
            Do::Up => self.put((self.at() + n - 1) % n),
            Do::Down => self.put((self.at() + 1) % n),
            // (Out of the search it goes back to the page it was begun on.)
            Do::LeafBefore | Do::LeafAfter | Do::Back | Do::Search if self.search.is_some() => self.search = None,
            Do::LeafBefore | Do::LeafAfter => {
                let n = self.leaves.len().max(1);
                self.leaf = (self.leaf + if what == Do::LeafAfter { 1 } else { n - 1 }) % n;
            }
            Do::Search => self.search = Some((String::new(), 0)),
            Do::Back => acts.push(Act::Close),
            Do::DefaultAll => self.asking = self.search.is_none(),
            Do::Left | Do::Right | Do::Enter | Do::Default => acts.extend(self.turn(what, now)),
        }
        acts
    }

    /// Something is done to the item the player is at.
    fn turn(&mut self, what: Do, now: Instant) -> Option<Act> {
        let item = self.item()?;
        let key = item.key;
        match &mut item.is {
            Is::One { at, usual, .. } if what == Do::Default => {
                if *usual && *at != 0 {
                    *at = 0;
                    return Some(Act::Set { key, to: 0 });
                }
                None
            }
            Is::One { of, at, .. } if what == Do::Enter && of.len() > 2 => {
                self.choosing = Some(*at);
                None
            }
            Is::One { of, at, .. } => {
                let n = of.len().max(1);
                *at = (*at + if what == Do::Left { n - 1 } else { 1 }) % n;
                self.changed = Some(now);
                None
            }
            Is::Key(_) if what == Do::Enter => {
                self.listening = true;
                Some(Act::Listen(true))
            }
            Is::Does if what == Do::Enter => Some(Act::Told(key)),
            Is::Fixed { by, .. } => {
                let said = format!("{by} foi definida na abertura e vale; aqui não muda.");
                self.said = Some((said, true));
                None
            }
            Is::Key(_) | Is::Does => None,
        }
    }

    /// The key that was waited for: a key's or a mouse button's number.
    pub(super) fn heard(&mut self, vk: u8) -> Vec<Act> {
        self.listening = false;
        let mut acts = vec![Act::Listen(false)];
        match (self.item().map(|item| item.key), vk) {
            (_, ESCAPE) => self.said = Some(("Fica como estava.".into(), false)),
            (Some(key), DELETE) => acts.push(Act::Bind { key, to: None }),
            (Some(key), vk) => acts.push(Act::Bind { key, to: Some(vk) }),
            (None, _) => {}
        }
        acts
    }

    /// The menu as it is to be seen.
    pub(super) fn view(&self) -> View {
        let (list, at) = (self.list(), self.at());
        let mut v = View {
            tabs: self.leaves.iter().map(|leaf| leaf.name).collect(),
            tab: self.leaf,
            choosing: self.choosing,
            said: self.said.clone(),
            search: self.search.as_ref().map(|s| s.0.clone()),
            ask_reset: self.asking,
            pad: self.pad,
            ..View::default()
        };
        let mut under = "";
        for (n, &(leaf, i)) in list.iter().enumerate() {
            let item = &self.leaves[leaf].items[i];
            if item.section != under {
                under = item.section;
                v.lines.push(Line::Heading(under.to_uppercase()));
            }
            if n == at {
                v.picked = v.lines.len();
            }
            let (value, count) = match &item.is {
                _ if n == at && self.listening => ("aperte uma tecla".into(), None),
                Is::One { of, at, .. } => (of.get(*at).cloned().unwrap_or_default(), (of.len() > 1).then_some((*at, of.len()))),
                Is::Key(key) => (key.clone(), None),
                Is::Does => ("Enter".into(), None),
                Is::Fixed { value, .. } => (value.clone(), None),
            };
            let pending = n == at && self.changed.is_some();
            v.lines.push(Line::Row { label: item.label.into(), value, count, dim: matches!(item.is, Is::Fixed { .. }), pending });
        }
        let Some(item) = list.get(at).map(|&(leaf, i)| &self.leaves[leaf].items[i]) else { return v };
        (v.help_title, v.help_text) = (item.label.into(), item.about.clone());
        match &item.is {
            Is::One { of, at, .. } => v.options = of.iter().enumerate().map(|(i, text)| (text.clone(), i == *at)).collect(),
            Is::Key(_) if self.listening => v.notes.push("Aperte uma tecla ou um botão do mouse.\tEsc deixa como estava, Delete tira a tecla.".into()),
            Is::Key(_) => v.notes.push("\tEnter e depois a tecla ou o botão novo.".into()),
            Is::Fixed { by, .. } => v.notes.push(format!("{by}\tfoi definida na abertura e vale.")),
            Is::Does => {}
        }
        v.notes.extend(item.when.map(str::to_owned));
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(key: &'static str, is: Is) -> Item {
        Item { key, section: "All", label: key, about: format!("about {key}"), when: None, is }
    }

    fn one(key: &'static str, n: usize) -> Item {
        item(key, Is::One { of: (0..n).map(|i| format!("{key}{i}")).collect(), at: 0, usual: true })
    }

    fn menu() -> Menu {
        let keys = vec![item("Jump", Is::Key("Space".into())), item("back", Is::Does), item("set", Is::Fixed { value: "on".into(), by: "LARP_SET" })];
        let many: Vec<Item> = ["a", "b", "c", "d"].into_iter().map(|k| one(k, 3)).collect();
        Menu::new(vec![Leaf { name: "Picture", items: many }, Leaf { name: "Keys", items: keys }])
    }

    /// The row the player is at: its label and its value.
    fn row(m: &Menu) -> (String, String) {
        let v = m.view();
        match v.lines.get(v.picked) {
            Some(Line::Row { label, value, .. }) => (label.clone(), value.clone()),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_value_counts_once_it_stands_or_the_player_goes_on() {
        let (mut m, t) = (menu(), Instant::now());
        let later = |ms| t + Duration::from_millis(ms);
        assert_eq!(m.act(Do::Right, t), []);
        assert_eq!(m.act(Do::Right, later(200)), []);
        assert!(m.changed.is_some() && row(&m).1 == "a2");
        assert_eq!(m.due(later(400)), None, "not that long since the last key");
        assert_eq!(m.due(later(700)), Some(Act::Set { key: "a", to: 2 }));
        assert_eq!((m.due(later(9000)), m.changed.is_some()), (None, false));
        // Round and round; and whoever goes on has made up their mind.
        assert_eq!(m.act(Do::Right, later(1000)), []);
        assert_eq!(m.act(Do::Left, later(1100)), []);
        assert_eq!(m.act(Do::Down, later(1200)), [Act::Set { key: "a", to: 2 }]);
        assert_eq!(m.act(Do::Left, later(1300)), []);
        assert_eq!(m.act(Do::Back, later(1400)), [Act::Set { key: "b", to: 2 }, Act::Close]);
        assert_eq!(m.act(Do::LeafAfter, later(1500)), []);
    }

    #[test]
    fn a_value_is_taken_from_the_list() {
        let (mut m, t) = (menu(), Instant::now());
        assert_eq!(m.act(Do::Enter, t), []);
        assert_eq!((m.view().choosing, m.view().options.len()), (Some(0), 3));
        m.act(Do::Up, t);
        assert_eq!(m.act(Do::Enter, t), [Act::Set { key: "a", to: 2 }]);
        assert_eq!((m.view().choosing, row(&m).1.as_str()), (None, "a2"));
        // Left again it stays, and the menu is still open.
        m.act(Do::Enter, t);
        m.act(Do::Down, t);
        assert_eq!((m.act(Do::Back, t), row(&m).1.as_str()), (vec![], "a2"));
        assert_eq!(m.act(Do::Default, t), [Act::Set { key: "a", to: 0 }]);
        assert_eq!(m.act(Do::Default, t), []);
    }

    #[test]
    fn a_page_goes_back_to_the_beginning_once_it_is_said_twice() {
        let (mut m, t) = (menu(), Instant::now());
        for i in [0, 2] {
            let Is::One { at, .. } = &mut m.leaves[0].items[i].is else { panic!() };
            *at = 1;
        }
        assert_eq!(m.act(Do::DefaultAll, t), []);
        assert!(m.view().ask_reset);
        assert_eq!(m.act(Do::Back, t), []);
        m.act(Do::DefaultAll, t);
        assert_eq!(m.act(Do::Enter, t), [Act::Set { key: "a", to: 0 }, Act::Set { key: "c", to: 0 }]);
        assert!(!m.view().ask_reset);
    }

    #[test]
    fn what_is_looked_for_is_found_on_every_page() {
        let (mut m, t) = (menu(), Instant::now());
        assert_eq!(m.types(b'J'), (false, None), "nobody looks for anything yet");
        m.act(Do::Right, t);
        assert_eq!(m.act(Do::Search, t), [Act::Set { key: "a", to: 1 }]);
        assert!(m.view().lines.is_empty() && m.act(Do::Down, t).is_empty() && m.act(Do::Right, t).is_empty());
        "JUM".bytes().for_each(|c| _ = m.types(c));
        assert_eq!(row(&m).0, "Jump");
        assert_eq!(m.act(Do::Enter, t), [Act::Listen(true)]);
        assert_eq!(m.heard(b'E')[1], Act::Bind { key: "Jump", to: Some(b'E') });
        (0..3).for_each(|_| _ = m.types(BACKSPACE));
        "PICTURE".bytes().for_each(|c| _ = m.types(c));
        assert_eq!(m.view().lines.len(), 5);
        assert_eq!(m.act(Do::Back, t), [], "that only ends the search");
        assert!(m.view().search.is_none() && row(&m).0 == "a");
    }

    #[test]
    fn the_first_follows_the_last() {
        let (mut m, t) = (menu(), Instant::now());
        m.act(Do::Up, t);
        assert_eq!(row(&m).0, "d");
        // Fewer of them: nobody stands beside the page.
        let mut fewer = menu().leaves;
        fewer[0].items.truncate(3);
        m.renew(fewer);
        assert_eq!(row(&m).0, "c");
        m.act(Do::Down, t);
        assert_eq!(row(&m).0, "a");
        m.renew(Vec::new());
        assert!(m.item().is_none() && m.act(Do::Down, t).is_empty() && m.act(Do::Right, t).is_empty());
        m.view();
    }

    #[test]
    fn a_control_gets_the_next_key() {
        let (mut m, t) = (menu(), Instant::now());
        m.act(Do::LeafAfter, t);
        assert_eq!(m.act(Do::Right, t), [], "only Enter begins that");
        assert_eq!(m.act(Do::Enter, t), [Act::Listen(true)]);
        assert!(m.listens() && row(&m).1 == "aperte uma tecla");
        assert_eq!(m.heard(b'E'), [Act::Listen(false), Act::Bind { key: "Jump", to: Some(b'E') }]);
        assert!(!m.listens());
        m.act(Do::Enter, t);
        assert_eq!(m.heard(DELETE), [Act::Listen(false), Act::Bind { key: "Jump", to: None }]);
        m.act(Do::Enter, t);
        assert_eq!(m.heard(ESCAPE), [Act::Listen(false)]);
        m.act(Do::Down, t);
        assert_eq!(m.act(Do::Enter, t), [Act::Told("back")]);
        // What the environment says stays.
        m.act(Do::Down, t);
        assert_eq!(m.act(Do::Right, t), []);
        assert!(m.changed.is_none() && m.view().said.is_some_and(|(said, wrong)| wrong && said.contains("LARP_SET")));
        // The one that does something is told by Enter alone, and the last page is followed by the first.
        m.act(Do::Up, t);
        assert_eq!(m.act(Do::Left, t), []);
        m.act(Do::LeafAfter, t);
        assert_eq!(m.item().unwrap().key, "a");
    }

    #[test]
    fn what_went_wrong_is_said_until_the_next_key() {
        let (mut m, t) = (menu(), Instant::now());
        let said = |m: &Menu| m.view().said.map(|s| s.0);
        m.leaves[0].items[0].when = Some("from the next start on");
        assert!(m.view().notes.contains(&"from the next start on".to_owned()));
        m.went("a", Err("the disk is full".into()));
        assert_eq!(said(&m).as_deref(), Some("a: the disk is full"));
        m.act(Do::Down, t);
        assert_eq!(said(&m), None);
        // It went well: that is said where the player is, not of what they have left.
        m.went("a", Ok(()));
        assert!(m.said.is_none());
        m.went("b", Ok(()));
        assert_eq!(said(&m).as_deref(), Some("Salvo."));
        m.act(Do::Up, t);
        m.went("a", Ok(()));
        assert_eq!(said(&m).as_deref(), Some("Salvo. from the next start on"));
    }
}
