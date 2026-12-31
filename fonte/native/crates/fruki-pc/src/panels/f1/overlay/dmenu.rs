//! The settings menu (F1) in the look every panel wears (`panels::theme`): a box of dark glass, a
//! little lighter at its top, its corners round and the border of glass around it; at its head
//! the mark, whose menu it is, the search and the switch that shows every row; the tabs
//! across, the one shown in a pill of lighter glass and Q and E in their caps at either end; the
//! rows of the tab on the left with a thin line between them, the row picked on the selection's
//! fill with the accent around it, a switch for what is off or on, a slider for a value on a
//! scale and `< value >` for the rest; beside them what the row picked is and does, the values it
//! takes with the current one marked; the note, the keys and the way to the tools at the foot.
//! (Where each part sits and what a click on it does are the base's, its `host/menu.rs`.)
//!
//! What the box shows comes from the menu's own state (`fruki-hle`'s settings, which keeps
//! the rows, their values and the keys) as a [`MenuView`]; this file only lays it out and
//! paints it ([`super::dfont`]) into a picture the overlay blends over the middle of the
//! picture ([`super::show_painted`]).

use std::sync::Mutex;

use super::dfont::{Canvas, Face, Rgb, Shapes, layout_scale, mix, round_out, ui_scale};
use crate::panels::theme as look;
use crate::panels::words::say;

/// What a value is, for its colour (the base's `value_colour`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    /// On, shown, a frame-generation factor.
    On,
    /// Off, none, the default left as it is: quieter.
    Off,
    /// A choice of the picture's size, console or preset.
    Choice,
    /// Anything else.
    Plain,
}

/// A tag beside a row's value: good or a fact (the accent), a warning, bad, or quiet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Good,
    Warn,
    Bad,
    Info,
    Quiet,
}

fn mark_colour(mark: Mark) -> Rgb {
    match mark {
        Mark::Good | Mark::Info => look::ACCENT,
        Mark::Warn => look::WARNING,
        Mark::Bad => look::ERROR,
        Mark::Quiet => look::TEXT_THIRD,
    }
}

/// Beside the values: what the game runs at now (a big figure, a line under it, and how full
/// the card's memory is, with its line).
#[derive(Clone, Debug, PartialEq)]
pub struct Live {
    pub title: String,
    pub figure: String,
    pub line: String,
    pub memory: Option<f32>,
    /// What the game needs of it leaves hardly any room.
    pub memory_full: bool,
    pub memory_line: String,
}

/// Beside the values: the rows changed that wait for a restart, and how to restart.
#[derive(Clone, Debug, PartialEq)]
pub struct Waiting {
    pub title: String,
    pub rows: Vec<String>,
    pub how: String,
}

/// A line of the list.
#[derive(Clone, Debug, PartialEq)]
pub enum MenuRow {
    /// A section's name over its rows.
    Heading(String),
    /// A setting: its name, its value and the value's tone, a switch when it is off or on
    /// (`toggle`), its place among its values (from 1) otherwise; `pending`: changed, taking
    /// effect at the next start (a `*` after its name, as the base marks a changed row); `dim`:
    /// it does nothing as the rest stand, or is fixed elsewhere.
    Setting {
        label: String,
        value: String,
        tone: Tone,
        toggle: Option<bool>,
        place: Option<(usize, usize)>,
        pending: bool,
        dim: bool,
        /// Tags between the name and the value (untested, restart, a key used twice...).
        tags: Vec<(String, Mark)>,
        /// How it is drawn: as any setting, or as a button.
        kind: RowKind,
        /// Where its value lies on its scale, 0 to 1, when its values are numbers in order: drawn as a slider.
        slide: Option<f32>,
    },
}

/// How a [`MenuRow::Setting`] is drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RowKind {
    #[default]
    Plain,
    /// Done rather than set: its value is a button.
    Action,
}

/// A place on the action bar under the list. The triggers on the left ([`ActionBar::menus`],
/// by index) open a menu upward; the right group is the design's fixed one: the zip link,
/// CLOSE, and the save button's main part act at once, its chevron opens a menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BarSpot {
    Menu(usize),
    Zip,
    Close,
    Save,
    /// The save button's chevron: its menu (restart, close the game).
    SaveMore,
}

impl BarSpot {
    /// The places of a bar with `menus` triggers, left to right: the order Left and Right
    /// move in.
    pub fn order(menus: usize) -> Vec<BarSpot> {
        (0..menus).map(BarSpot::Menu).chain([BarSpot::Zip, BarSpot::Close, BarSpot::Save, BarSpot::SaveMore]).collect()
    }

    /// Whether it opens a menu rather than acting.
    pub fn opens_menu(self) -> bool {
        matches!(self, BarSpot::Menu(_) | BarSpot::SaveMore)
    }
}

/// A trigger on the bar's left: its label in bold, after an optional plain prefix (the
/// profile trigger's "PROFILE" before the name playing).
#[derive(Clone, Debug, PartialEq)]
pub struct Trigger {
    pub prefix: Option<String>,
    pub label: String,
}

/// How an entry of a bar menu is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryLook {
    Plain,
    /// Amber: it undoes the player's choices.
    Warn,
    /// A profile: the dot marks the one playing.
    Radio(bool),
    /// Lined up with the profiles' names under them (ADD PROFILE).
    UnderRadios,
}

/// A line of a bar menu.
#[derive(Clone, Debug, PartialEq)]
pub enum BarLine {
    /// An entry: its label, a hint at its right (may be empty) and its look.
    Entry { label: String, hint: String, look: EntryLook },
    Divider,
}

/// The menu open over the list, from the bar place `from`.
#[derive(Clone, Debug, PartialEq)]
pub struct BarMenu {
    pub from: BarSpot,
    pub header: Option<String>,
    pub lines: Vec<BarLine>,
    /// Which of `lines` has the keyboard's (or the mouse's) focus.
    pub focus: Option<usize>,
    /// The panel's least width in units (wider when an entry needs it).
    pub min_width: f32,
}

/// The action bar under the list: its labels, the place with the focus, the menu open.
#[derive(Clone, Debug, PartialEq)]
pub struct ActionBar {
    /// The triggers on the left, in order ([`BarSpot::Menu`] indexes them).
    pub menus: Vec<Trigger>,
    pub zip: String,
    pub close: String,
    pub save: String,
    pub focus: Option<BarSpot>,
    pub open: Option<BarMenu>,
    /// The Save data menu among [`ActionBar::menus`]: a button of the simple footer too.
    pub save_data: Option<usize>,
}

/// The reset question over the box: its title, its text, and the two answers.
#[derive(Clone, Debug, PartialEq)]
pub struct Question {
    pub title: String,
    pub text: String,
    pub yes: String,
    pub no: String,
}

/// The text box over the box: what it is for, the text typed, the keyboard's keys (five
/// lines of ten, then a line of five two wide), the key the pad is on, and how to work it.
#[derive(Clone, Debug, PartialEq)]
pub struct TextBox {
    pub title: String,
    pub text: String,
    pub keys: Vec<String>,
    pub at: usize,
    pub hint: String,
}

/// What the box shows.
#[derive(Clone, Debug, PartialEq)]
pub struct MenuView {
    /// The key or pad button the foot's Tools link names (T, View, Create).
    pub tools_key: &'static str,
    /// What that key does there: Tools (T), or Expert mode (a pad's View).
    pub tools_label: String,
    pub scale:u32,
    pub phase:u8,
    pub preview:bool,
    pub graph:Vec<[f32;3]>,
    pub compact:bool,
    /// The box as a column down the left edge (F1 > Display and info > Menu > Menu layout):
    /// narrow and the output's full height, the description under the list.
    pub dock: bool,
    /// The column against the right edge instead.
    pub dock_right: bool,
    pub shortcut: Option<Hit>,
    pub expert: bool,
    pub expert_label: String,
    pub optimize_label: String,
    pub presets: Option<(usize, Vec<String>)>,
    pub title: String,
    /// How the box closes and what the keys do, right of the title.
    pub hint: String,
    pub tabs: Vec<String>,
    pub tab: usize,
    /// The tab under the mouse, lit as a desktop tab is on hover.
    pub hover_tab: Option<usize>,
    /// The list's first row as the menu left it (none: from the picked row), and whether the
    /// picked row may be off it (the wheel scrolled the page, not the selection).
    pub top: Option<(usize, bool)>,
    pub rows: Vec<MenuRow>,
    /// Which of `rows` is picked.
    pub picked: usize,
    /// Beside the list: the row picked, what it does, the values it takes (each with whether
    /// it is the current one), and notes (a note's part after a tab is plain help).
    pub about_title: String,
    pub about: String,
    pub values: Vec<(String, bool)>,
    /// The value the cursor is on while one is chosen from the list (Enter opened it).
    pub choosing: Option<usize>,
    pub notes: Vec<String>,
    /// The note at the foot (what a change did, or that a restart is wanted).
    pub note: String,
    /// The build, as the F3 panel names it.
    pub build: String,
    pub question: Option<Question>,
    /// The text box (F1's typing), over everything while it is open.
    pub text_box: Option<TextBox>,
    /// How much of the box's ground the game shows through, in percent.
    pub see: u8,
    /// The text's own scale (1 the reference).
    pub text: f32,
    /// The QUICK tab: its first `quick` settings drawn as cards, three a line, over the list.
    pub quick: usize,
    /// The search box right of the title: the words typed (none: closed, `search_hint` shown).
    pub search: Option<String>,
    pub search_hint: String,
    /// Under the values beside the list.
    pub live: Option<Live>,
    pub waiting: Option<Waiting>,
    /// The keys in the boxes at either end of the tabs ("Q" and "E", "LB" and "RB", "L1" and
    /// "R1": the device last used).
    pub prev_key: String,
    pub next_key: String,
    /// The picked QUICK card is taken: its value shows its arrows (left and right change it).
    pub editing: bool,
    /// The action bar under the list (none: the list runs to the foot).
    pub bar: Option<ActionBar>,
}

/// The box in units: its size, the list (its left and right, the first row's top, a row's
/// height and how many rows show), and the description beside it.
const BOX_W: f32 = 1180.0;
const BOX_H: f32 = 700.0;
const LIST_LEFT: f32 = 24.0;
const LIST_RIGHT: f32 = 760.0;
const LIST_TOP: f32 = 136.0;
const ROW_H: f32 = 44.0;
const ROWS: usize = 11;
/// The rows shown over the action bar, and the bar's top: 22 under the tenth row and 20
/// over the foot's line, as the design puts it (one line always, so the box never grows).
const ROWS_OVER_BAR: usize = 10;
const BAR_TOP: f32 = 598.0;
const ABOUT_LEFT: f32 = 800.0;
const FOOT_LINE: f32 = 652.0;
/// The middle of the foot's text.
const FOOT_TEXT: f32 = 674.0;


/// The action bar's measures in units (the design's px on a 1200 px panel, near enough the
/// box's 1180): its height, the room between its places, between the save button's two
/// parts, a pill's padding left and right of its label and the chevron (8 by 5) with its gap.
const BAR_H: f32 = 34.0;
const BAR_GAP: f32 = 10.0;
const SPLIT_GAP: f32 = 1.5;
const CHEVRON_W: f32 = 8.0;
/// A tab's room past its name (its pill's ends), how much of the pill's light a tab under the mouse has, and how much of its colour
/// the line around a tag.
const TAB_MARGIN: f32 = 26.0;
const HOVER: f32 = 0.08;
const TAG_RIM: f32 = 0.55;
/// A bar menu: its room over the bar, padding, an entry's height and inner padding, a
/// divider's height (1 and 5 above and under), the header's, the profiles' dot and the gap
/// after it.
const MENU_OFFSET: f32 = 8.0;
const MENU_PAD: f32 = 6.0;
const ENTRY_H: f32 = 34.0;
const ENTRY_PAD: f32 = 12.0;
const DIVIDER_H: f32 = 11.0;
const HEADER_H: f32 = 26.0;
const DOT: f32 = 6.0;
const DOT_GAP: f32 = 9.0;

/// The scale and size of the box for a picture `height` lines high: pixels a unit (1 at 1080
/// lines), and the box's width and height.
fn layout(height: u32) -> (f32, u32, u32) {
    let k = layout_scale(ui_scale(height.max(1))) as f32 / 117.0;
    (k, (BOX_W * k).round() as u32, (BOX_H * k).round() as u32)
}

/// The column's width in units (about 30% of a 16:9 output at the default size).
const DOCK_W: f32 = 560.0;
/// How far the column's search row moves the tabs and the list down.
const DOCK_SEARCH: f32 = 40.0;

/// Where the box's parts sit, in units: the middle box (the constants above) or the column.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Geo {
    dock: bool,
    w: f32,
    h: f32,
    list_right: f32,
    list_top: f32,
    rows: usize,
    rows_over_bar: usize,
    /// The bar's line (the right group's in the column), and the menus' line.
    bar_top: f32,
    menus_top: f32,
    about_left: f32,
    about_top: f32,
    foot_line: f32,
    foot_text: f32,
    /// How far the tabs and everything under them move down.
    shift: f32,
}

impl Geo {
    fn boxed() -> Self {
        Geo {
            dock: false,
            w: BOX_W,
            h: BOX_H,
            list_right: LIST_RIGHT,
            list_top: LIST_TOP,
            rows: ROWS,
            rows_over_bar: ROWS_OVER_BAR,
            bar_top: BAR_TOP,
            menus_top: BAR_TOP,
            about_left: ABOUT_LEFT,
            about_top: 140.0,
            foot_line: FOOT_LINE,
            foot_text: FOOT_TEXT,
            shift: 0.0,
        }
    }

    /// The column for an output `out_h` units high: the search on its own row, the list over
    /// the description, the bar on two lines over the foot.
    fn docked(out_h: f32) -> Self {
        let h = out_h.max(BOX_H);
        // No foot line: the note sits over the buttons, the Tools link beside the
        // lower line's buttons, so the foot is two lines (anth_iv, 12-17).
        let foot_line = h;
        let bar_top = h - 52.0;
        let menus_top = bar_top - 44.0;
        let list_top = LIST_TOP + DOCK_SEARCH;
        // The list takes a little over half of what is between the tabs and the bar.
        let room = menus_top - 12.0 - list_top;
        let rows = ((room * 0.55 / ROW_H).floor() as usize).max(4);
        Geo {
            dock: true,
            w: DOCK_W,
            h,
            list_right: DOCK_W - 40.0,
            list_top,
            rows,
            rows_over_bar: rows,
            bar_top,
            menus_top,
            about_left: LIST_LEFT,
            about_top: list_top + rows as f32 * ROW_H + 24.0,
            foot_line,
            foot_text: foot_line + 22.0,
            shift: DOCK_SEARCH,
        }
    }
}

/// The column's rows when the box last painted was the column (0: the middle box).
static DOCK_ROWS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// The first row shown of `total` so that `at` shows, with a row of context under it when
/// there is one, `shown` rows at once.
fn first_shown(at: usize, total: usize, shown: usize) -> usize {
    if total <= shown {
        0
    } else {
        (at + 2).saturating_sub(shown).min(total - shown)
    }
}

/// The list's first row: where the menu left it while the picked row is on it (hovering a
/// row, or the wheel, never moves the list), else the least move that shows the picked row.
pub fn list_top(top: Option<(usize, bool)>, at: Option<usize>, total: usize, shown: usize) -> usize {
    let most = total.saturating_sub(shown);
    // The bar has the focus (no row picked): the list stays where it is.
    let Some(at) = at else { return top.map_or(0, |(t, _)| t.min(most)) };
    match top {
        None => first_shown(at, total, shown),
        Some((t, free)) => {
            let t = t.min(most);
            if free || (at >= t && at < t + shown) {
                t
            } else if at < t {
                at
            } else {
                first_shown(at, total, shown)
            }
        }
    }
}

/// How many list rows a box shows: fewer when the action bar sits under the list.
pub fn rows_shown(has_bar: bool) -> usize {
    match DOCK_ROWS.load(std::sync::atomic::Ordering::Relaxed) {
        0 => if has_bar { ROWS_OVER_BAR } else { ROWS },
        rows => rows,
    }
}

/// The list as last painted: its tab, first row, rows in all and rows shown.
pub fn painted_list() -> Option<(usize, usize, usize, usize)> {
    LAST.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|h| h.list)
}

/// What lies under a point of the box (a click): a tab, a row of [`MenuView::rows`] (and
/// whether on its arrow that steps back), an answer to the reset question, a place on the
/// action bar, an entry (of [`BarMenu::lines`]) of the menu open, or anything else while a
/// menu is open (which only closes it).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    More,
    Optimize,
    Expert,
    Search,
    Preset(usize),
    Tab(usize),
    /// A row: `back` on its left arrow, `tag` on the tags before its value.
    Row { row: usize, back: bool, tag: bool },
    Answer(bool),
    /// A key of the text box's keyboard.
    Key(usize),
    Bar(BarSpot),
    Entry(usize),
    OffMenu,
}

/// Where the parts of the box last painted are, in pixels of the output, and the output's
/// size: what a click is tested against ([`hit_at`]).
#[derive(Clone, Debug, Default, PartialEq)]
struct Hits {
    output: (u32, u32),
    /// The box's place in the output (its upper left corner), as the overlay puts a picture
    /// in the middle.
    at: (u32, u32),
    window:Option<[u32;4]>,
    shortcuts: Vec<(Hit, [u32; 4])>,
    tabs: Vec<(usize, [u32; 4])>,
    /// Each row: its rect, its left arrow's span and its tags' span (x, from the box's left).
    rows: Vec<(usize, [u32; 4], Option<(u32, u32)>, Option<(u32, u32)>)>,
    answers: Vec<(bool, [u32; 4])>,
    /// The text box's keys; while it is open nothing else takes a click.
    keys: Vec<(usize, [u32; 4])>,
    typing: bool,
    /// The list: its tab, first row, rows in all and rows shown ([`painted_list`]).
    list: (usize, usize, usize, usize),
    /// The action bar's places, the open menu's entries (by line) and the menu's panel.
    bar: Vec<(BarSpot, [u32; 4])>,
    entries: Vec<(usize, [u32; 4])>,
    menu: Option<[u32; 4]>,
}

static LAST: Mutex<Option<Hits>> = Mutex::new(None);

/// Keeps `hits` as the places clicks are tested against ([`hit_at`]).
fn keep_places(hits: Hits) {
    *LAST.lock().unwrap_or_else(|e| e.into_inner()) = Some(hits);
}

fn inside(r: [u32; 4], (x, y): (u32, u32)) -> bool {
    x >= r[0] && x < r[2] && y >= r[1] && y < r[3]
}

/// The size of the output the menu was last painted for: what the mouse's place in the window
/// is scaled to. None before the first painting.
pub fn painted_output() -> Option<(u32, u32)> {
    LAST.lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .map(|h| h.output)
}

/// What of the box last painted lies at `(x, y)` in the output's pixels.
pub fn hit_at(point: (u32, u32)) -> Option<Hit> {
    LAST.lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()?
        .hit(point)
}

impl Hits {
    fn hit(&self, (x, y): (u32, u32)) -> Option<Hit> {
        let h = self;
        let Some(at) = x.checked_sub(h.at.0).zip(y.checked_sub(h.at.1)) else {
            return h.menu.map(|_| Hit::OffMenu);
        };
        if h.typing {
            return h.keys.iter().find(|(_, r)| inside(*r, at)).map(|(k, _)| Hit::Key(*k));
        }
        if let Some((yes, _)) = h.answers.iter().find(|(_, r)| inside(*r, at)) {
            return Some(Hit::Answer(*yes));
        }
        if !h.answers.is_empty() {
            // The question takes every click while it stands.
            return None;
        }
        // An open menu sits over the list and takes its clicks first; its trigger still
        // answers (a second click closes it, another trigger's opens that one instead), and
        // anywhere else only closes it.
        if let Some(menu) = h.menu {
            if let Some((line, _)) = h.entries.iter().find(|(_, r)| inside(*r, at)) {
                return Some(Hit::Entry(*line));
            }
            if inside(menu, at) {
                return None;
            }
            // The simple footer's triggers answer like the bar's.
            if let Some((hit, _)) = h.shortcuts.iter().find(|(hit, r)| matches!(hit, Hit::Bar(_)) && inside(*r, at)) {
                return Some(*hit);
            }
            return Some(h.bar.iter().find(|(_, r)| inside(*r, at)).map_or(Hit::OffMenu, |(spot, _)| Hit::Bar(*spot)));
        }
        if let Some((hit, _)) = h.shortcuts.iter().find(|(_, r)| inside(*r, at)) {
            return Some(*hit);
        }
        if let Some((spot, _)) = h.bar.iter().find(|(_, r)| inside(*r, at)) {
            return Some(Hit::Bar(*spot));
        }
        if let Some((tab, _)) = h.tabs.iter().find(|(_, r)| inside(*r, at)) {
            return Some(Hit::Tab(*tab));
        }
        let (row, _, back, tag) = h.rows.iter().find(|(_, r, _, _)| inside(*r, at))?;
        Some(Hit::Row {
            row: *row,
            back: back.is_some_and(|(l, r)| at.0 >= l && at.0 < r),
            tag: tag.is_some_and(|(l, r)| at.0 >= l && at.0 < r),
        })
    }
}

/// Forgets where the box was (it is closed): no click lands on it.
pub fn forget() {
    *LAST.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// The colour of a value of `tone`.
fn tone_colour(tone: Tone) -> Rgb {
    match tone {
        Tone::Off => look::TEXT_SECOND,
        Tone::On | Tone::Choice | Tone::Plain => look::TEXT_MAIN,
    }
}

/// `text` broken into lines at most `room` pixels wide in `face`: its words, and each Chinese
/// character on its own (Chinese has no spaces between words).
fn wrapped(c: &mut Canvas, text: &str, face: Face, room: i32) -> Vec<String> {
    let wide = |ch: char| {
        ('\u{3000}'..='\u{9fff}').contains(&ch) || ('\u{ff00}'..='\u{ffef}').contains(&ch)
    };
    let mut pieces: Vec<(String, bool)> = Vec::new();
    for word in text.split_whitespace() {
        let mut spaced = true;
        let mut run = String::new();
        for ch in word.chars() {
            if wide(ch) {
                if !run.is_empty() {
                    pieces.push((std::mem::take(&mut run), spaced));
                    spaced = false;
                }
                pieces.push((ch.to_string(), spaced));
                spaced = false;
            } else {
                run.push(ch);
            }
        }
        if !run.is_empty() {
            pieces.push((run, spaced));
        }
    }
    let mut lines = Vec::new();
    let mut line = String::new();
    for (mut word, spaced) in pieces {
        // A word wider than the room by itself (an address) goes on over as many lines as it needs: nothing of it is lost past the edge.
        while !word.is_empty() && c.text_width(&word, face) > room {
            let fits = c.fitted(&word, face, room).len().max(word.chars().next().map_or(1, char::len_utf8));
            if !line.is_empty() {
                lines.push(std::mem::take(&mut line));
            }
            lines.push(word[..fits].to_owned());
            word = word[fits..].to_owned();
        }
        let tried = match (line.is_empty(), spaced) {
            (true, _) => word.clone(),
            (false, true) => format!("{line} {word}"),
            (false, false) => format!("{line}{word}"),
        };
        if !line.is_empty() && c.text_width(&tried, face) > room {
            lines.push(std::mem::replace(&mut line, word));
        } else {
            line = tried;
        }
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

/// `text` as it is when it is at most `room` pixels wide in `face`, else cut short and ended
/// with "\u{2026}".
/// `text` split at a space into a first line that fits `room` (as many words as fit) and the
/// rest; a single word too long is cut where it fills the line.
fn two_lines(c: &mut Canvas, text: &str, face: Face, room: i32) -> (String, String) {
    let words: Vec<&str> = text.split(' ').collect();
    let mut first = String::new();
    for (n, word) in words.iter().enumerate() {
        let tried = if first.is_empty() { (*word).to_owned() } else { format!("{first} {word}") };
        if c.text_size(&tried, face).0 > room {
            if first.is_empty() {
                // At least one character, so that the rest gets shorter.
                let end = c.fitted(word, face, room).len().max(word.chars().next().map_or(0, char::len_utf8));
                return (word[..end].to_owned(), format!("{}{}", &word[end..], words[n + 1..].iter().map(|w| format!(" {w}")).collect::<String>()));
            }
            return (first, words[n..].join(" "));
        }
        first = tried;
    }
    (first, String::new())
}

fn cut(c: &mut Canvas, text: &str, face: Face, room: i32) -> String {
    if c.text_width(text, face) <= room {
        return text.to_owned();
    }
    let mark = c.text_width("\u{2026}", face);
    let mut keep = c.fitted(text, face, room - mark).trim_end();
    loop {
        let shown = format!("{keep}\u{2026}");
        if c.text_width(&shown, face) <= room {
            return shown;
        }
        match keep.char_indices().next_back() {
            Some((at, _)) => keep = keep[..at].trim_end(),
            None => return String::new(),
        }
    }
}

/// The action bar laid out: each place's left and right in units, the faces of its labels,
/// and the zip link's label as drawn.
struct BarPlaces {
    /// Each place: its left and right, and its line's top.
    spots: Vec<(BarSpot, f32, f32, f32)>,
    bold: Face,
    plain: Face,
    zip: String,
    /// The box's width (a menu stays inside it).
    box_w: f32,
}

impl BarPlaces {
    fn of(&self, spot: BarSpot) -> (f32, f32) {
        self.spots.iter().find(|s| s.0 == spot).map_or((0.0, 0.0), |s| (s.1, s.2))
    }

    /// The top of `spot`'s line.
    fn top_of(&self, spot: BarSpot) -> f32 {
        self.spots.iter().find(|s| s.0 == spot).map_or(BAR_TOP, |s| s.3)
    }
}

/// Lays `bar` out on one line under the list, at scale `k` with the text at `text` times its
/// size: the triggers from the left, the zip link, CLOSE and the save button from the
/// right. The bar never wraps (a second line ran into the foot and the NOW card), so a large
/// text or long words take a smaller face first, as the tabs do, and only past the smallest
/// is the zip link's label cut. Measured with `c`'s fonts only (any canvas will do).
fn place_bar(c: &mut Canvas, bar: &ActionBar, text: f32, k: f32, g: &Geo) -> BarPlaces {
    let room = g.w - 2.0 * LIST_LEFT;
    let mut size = 13.0 * text.clamp(0.8, 1.6);
    loop {
        let face = |bold: bool| Face::ui(((size * k).round() as u32).max(8), bold);
        let (bold, plain) = (face(true), face(false));
        let mut wide = |text: &str, face: Face| c.text_width(text, face) as f32 / k;
        // A trigger: 17 left of its label, 15 right of the chevron, 9 between.
        let trigger = |label: f32| 17.0 + label + 9.0 + CHEVRON_W + 15.0;
        let mut widths: Vec<(BarSpot, f32)> = Vec::with_capacity(bar.menus.len() + 4);
        for (i, menu) in bar.menus.iter().enumerate() {
            let label = match &menu.prefix {
                Some(prefix) => wide(prefix, plain) + 5.0 + wide(&menu.label, bold),
                None => wide(&menu.label, bold),
            };
            widths.push((BarSpot::Menu(i), trigger(label)));
        }
        // The right group starts at the zip link.
        let zip_at = widths.len();
        widths.extend([
            (BarSpot::Zip, 12.0 + wide(&bar.zip, plain)),
            (BarSpot::Close, 32.0 + wide(&bar.close, bold)),
            (BarSpot::Save, 34.0 + wide(&bar.save, bold)),
            (BarSpot::SaveMore, 11.0 + CHEVRON_W + 14.0),
        ]);
        // A gap of 10 between each two neighbours (the flexible one between the groups at
        // least that), but the split's between the save button's two parts.
        let gaps = (widths.len() - 2) as f32 * BAR_GAP + SPLIT_GAP;
        // The column puts the two groups on two lines: the wider one must fit.
        let need = if g.dock {
            let left = widths[..zip_at].iter().map(|w| w.1).sum::<f32>() + zip_at.saturating_sub(1) as f32 * BAR_GAP;
            let right = widths[zip_at..].iter().map(|w| w.1).sum::<f32>() + 2.0 * BAR_GAP + SPLIT_GAP;
            left.max(right)
        } else {
            widths.iter().map(|w| w.1).sum::<f32>() + gaps
        };
        if need > room && size > 9.0 {
            size -= 0.5;
            continue;
        }
        let mut zip = bar.zip.clone();
        if need > room {
            let keep = widths[zip_at].1 - 12.0 - (need - room);
            zip = cut(c, &bar.zip, plain, (keep * k) as i32);
            widths[zip_at].1 = 12.0 + c.text_width(&zip, plain) as f32 / k;
        }
        let mut spots = Vec::with_capacity(widths.len());
        let mut x = LIST_LEFT;
        for &(spot, w) in &widths[..zip_at] {
            spots.push((spot, x, x + w, g.menus_top));
            x += w + BAR_GAP;
        }
        let mut x = g.w - LIST_LEFT;
        for &(spot, w) in widths[zip_at..].iter().rev() {
            spots.push((spot, x - w, x, g.bar_top));
            x -= w + if spot == BarSpot::SaveMore { SPLIT_GAP } else { BAR_GAP };
        }
        spots.sort_by(|a, b| a.3.total_cmp(&b.3).then(a.1.total_cmp(&b.1)));
        return BarPlaces { spots, bold, plain, zip, box_w: g.w };
    }
}

/// How round the box's corners are, in units (the look's 16).
const RADIUS: f32 = 16.0;

/// How much the veil covers of the box under a question or the text box. (By this much no colour of the box is its ground any more, the chosen
/// row's fill least of all: the game shows through none of it meanwhile.)
const UNDER_DIALOG: f32 = 0.65;

/// A straight stroke from `a` to `b`, `wide` thick with round ends and smoothed, in `colour` over what is there by `alpha`; in pixels.
/// For the small marks no letter draws well (a chevron). Only the pixels around it are looked at.
fn stroke(c: &mut Canvas, a: (f32, f32), b: (f32, f32), wide: f32, colour: Rgb, alpha: f32) {
    let half = wide / 2.0;
    let (buf, w, h) = c.raw();
    let span = |from: f32, to: f32, most: usize| {
        (((from.min(to) - half - 1.0).floor().max(0.0) as usize).min(most), ((from.max(to) + half + 2.0).ceil().max(0.0) as usize).min(most))
    };
    let ((x0, x1), (y0, y1)) = (span(a.0, b.0, w), span(a.1, b.1, h));
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let long = (dx * dx + dy * dy).max(1e-6);
    for py in y0..y1 {
        for px in x0..x1 {
            let (fx, fy) = (px as f32 + 0.5 - a.0, py as f32 + 0.5 - a.1);
            let t = ((fx * dx + fy * dy) / long).clamp(0.0, 1.0);
            let far = ((fx - t * dx).powi(2) + (fy - t * dy).powi(2)).sqrt();
            let cover = (half + 0.5 - far).clamp(0.0, 1.0) * alpha;
            if cover > 0.0 {
                let at = (py * w + px) * 4;
                for (byte, new) in buf[at..at + 3].iter_mut().zip([colour.2, colour.1, colour.0]) {
                    *byte = (f32::from(*byte) + (f32::from(new) - f32::from(*byte)) * cover).round() as u8;
                }
            }
        }
    }
}

/// A chevron `size` across its open end with its middle at `at`, pointing where `to` does ((1, 0): right; (0, -1): up); in pixels.
fn chevron(c: &mut Canvas, at: (f32, f32), size: f32, to: (f32, f32), wide: f32, colour: Rgb) {
    let tip = (at.0 + to.0 * size / 4.0, at.1 + to.1 * size / 4.0);
    for side in [-1.0, 1.0] {
        let back = (at.0 - to.0 * size / 4.0 - to.1 * side * size / 2.0, at.1 - to.1 * size / 4.0 + to.0 * side * size / 2.0);
        stroke(c, back, tip, wide, colour, 1.0);
    }
}

/// `text` letter by letter with `gap` more pixels between them, its left end at `x` and its middle at height `mid`: the small capitals
/// over a part (GDI spaces letters by whole pixels alone, and not by itself). How wide it is.
fn spaced(c: &mut Canvas, x: i32, mid: i32, text: &str, face: Face, colour: Rgb, gap: i32) -> i32 {
    let mut at = x;
    let mut letter = [0u8; 4];
    for ch in text.chars() {
        at += c.text_mid(at, mid, ch.encode_utf8(&mut letter), face, colour, false) + gap;
    }
    (at - x - gap).max(0)
}

/// A key's cap: lower glass with the controls' outline, the key's name in its middle; in pixels.
fn keycap(c: &mut Canvas, cap: (f32, f32, f32, f32), key: &str, face: Face, radius: f32) {
    c.round_down(cap, radius, look::GLASS_LOW, look::GLASS_LOW, 1.0, 1.0);
    c.rim(cap, radius, look::CONTROL_RIM, 1.0, 1.0);
    let wide = c.text_size(key, face).0;
    c.text_mid(((cap.0 + cap.2) / 2.0).round() as i32 - wide / 2, ((cap.1 + cap.3) / 2.0).round() as i32, key, face, look::TEXT_SECOND, false);
}

/// The faces of a key in its cap and of the word beside it, and how many pixels a unit is.
type Legend = (Face, Face, f32);

/// How wide [`key_and_word`] draws them: the cap (never narrower than it is high), 7 units, the word.
fn key_and_word_width(c: &mut Canvas, (key, word): (&str, &str), (cap_face, word_face, k): Legend) -> i32 {
    (c.text_size(key, cap_face).0 + (12.0 * k).round() as i32).max((20.0 * k).round() as i32) + (7.0 * k).round() as i32 + c.text_width(word, word_face)
}

/// A key in its cap and beside it what it does, the cap's left end at `x` and their middle at height `mid` (pixels).
fn key_and_word(c: &mut Canvas, x: i32, mid: i32, (key, word): (&str, &str), legend: Legend, colour: Rgb) {
    let (cap_face, word_face, k) = legend;
    let wide = key_and_word_width(c, (key, word), legend);
    let cap = wide - c.text_width(word, word_face) - (7.0 * k).round() as i32;
    let half = (10.0 * k).round();
    keycap(c, (x as f32, mid as f32 - half, (x + cap) as f32, mid as f32 + half), key, cap_face, 5.0 * k);
    c.text_mid(x + wide, mid, word, word_face, colour, true);
}

/// Any button but the first, in pixels: a pill of lower glass, which lets nothing of the game through, and the controls' outline.
fn plain_button(c: &mut Canvas, rect: (f32, f32, f32, f32)) {
    c.pill(rect, look::GLASS_LOW, 1.0);
    c.button(rect);
}

/// A switch (40 units by 22) with its upper left corner at `at`, in units; of a row that does nothing as the rest stand, faint.
fn switch_at(c: &mut Canvas, at: (f32, f32), k: f32, on: bool, dim: bool) {
    let (x0, y0) = (at.0 * k, at.1 * k);
    if !dim {
        return c.switch((x0, y0), k, if on { 1.0 } else { 0.0 });
    }
    let track = if on { mix(look::TRACK, look::ACCENT, 0.35) } else { look::SEPARATOR };
    c.pill((x0, y0, x0 + 40.0 * k, y0 + 22.0 * k), track, 1.0);
    c.dot((x0 + if on { 29.0 } else { 11.0 } * k, y0 + 11.0 * k), 16.0 * k, look::TEXT_THIRD);
}

/// A pill cut in two: rounded at the left end only (`left_end`) or the right only, in `colour`; in pixels. (One of the save button's two
/// parts, where the keys are on it.)
fn half_pill(c: &mut Canvas, (x0, y0, x1, y1): (f32, f32, f32, f32), left_end: bool, colour: Rgb) {
    let r = (y1 - y0) / 2.0;
    if left_end {
        c.round_rect((x0, y0, x0 + 2.0 * r, y1), r, colour, colour, 1.0, None);
        c.shade((x0 + r, y0, x1, y1), colour, colour, 1.0, 1.0);
    } else {
        c.round_rect((x1 - 2.0 * r, y0, x1, y1), r, colour, colour, 1.0, None);
        c.shade((x0, y0, x1 - r, y1), colour, colour, 1.0, 1.0);
    }
}

/// The save button, in pixels: its two parts (`save` and the chevron's, `more`) are one pill of silver with a line between them; the part
/// the keys are on (`lit`) is the accent's, the one whose menu is open (`open`) its deeper tone. `label` at `label_x`.
#[allow(clippy::too_many_arguments)]
fn save_button(c: &mut Canvas, save: (f32, f32, f32, f32), more: (f32, f32, f32, f32), label: &str, label_x: i32, face: Face, k: f32, lit: Option<BarSpot>, open: Option<BarSpot>) {
    c.first_button((save.0, save.1, more.2, more.3));
    for (spot, part, left_end) in [(BarSpot::Save, save, true), (BarSpot::SaveMore, more, false)] {
        if lit == Some(spot) {
            half_pill(c, part, left_end, look::ACCENT);
        } else if open == Some(spot) {
            half_pill(c, part, left_end, look::ACCENT_DEEP);
        }
    }
    let line = ((save.2 + more.0) / 2.0).floor();
    c.round_down((line, save.1 + 7.0 * k, line + 1.0, save.3 - 7.0 * k), 0.0, look::ON_PRIMARY, look::ON_PRIMARY, 1.0, 0.3);
    let mid = ((save.1 + save.3) / 2.0).round() as i32;
    c.text_mid(label_x, mid, label, face, look::ON_PRIMARY, false);
    chevron(c, ((more.0 + more.2) / 2.0 - 1.5 * k, (more.1 + more.3) / 2.0), CHEVRON_W * k, (0.0, -1.0), (1.75 * k).max(1.0), look::ON_PRIMARY);
}

/// Paints the action bar where `places` put it, and keeps where its places are.
fn draw_bar(c: &mut Canvas, bar: &ActionBar, places: &BarPlaces, k: f32, hits: &mut Hits) {
    let p = |x: f32| x * k;
    let open = bar.open.as_ref().map(|m| m.from);
    // The place the keys are on is filled with the accent, dark words on it (an outline alone could not be told from the rest); one
    // whose menu is open has the chosen tab's pill.
    let on = |spot: BarSpot| bar.focus == Some(spot);
    let ink = |spot: BarSpot| if on(spot) { look::ON_PRIMARY } else { look::TEXT_MAIN };
    for &(spot, x0, x1, y0) in &places.spots {
        let y1 = y0 + BAR_H;
        let mid = p(y0 + BAR_H / 2.0).round() as i32;
        hits.bar.push((spot, [p(x0).round() as u32, p(y0).round() as u32, p(x1).round() as u32, p(y1).round() as u32]));
        let rect = (p(x0), p(y0), p(x1), p(y1));
        match spot {
            BarSpot::Menu(i) => {
                let Some(menu) = bar.menus.get(i) else { continue };
                if on(spot) {
                    c.pill(rect, look::ACCENT, 1.0);
                } else if open == Some(spot) {
                    c.chosen_pill(rect);
                } else {
                    plain_button(c, rect);
                }
                let mut x = p(x0 + 17.0).round() as i32;
                if let Some(prefix) = &menu.prefix {
                    let prefix_ink = if on(spot) { look::ON_PRIMARY } else { look::TEXT_THIRD };
                    x += c.text_mid(x, mid, prefix, places.plain, prefix_ink, false) + p(5.0).round() as i32;
                }
                c.text_mid(x, mid, &menu.label, places.bold, ink(spot), false);
                chevron(c, (p(x1 - 15.0 - CHEVRON_W / 2.0), p(y0 + BAR_H / 2.0)), p(CHEVRON_W), (0.0, -1.0), p(1.75).max(1.0), ink(spot));
            }
            BarSpot::Zip => {
                if on(spot) {
                    c.pill(rect, look::ACCENT, 1.0);
                }
                let ink = if on(spot) { look::ON_PRIMARY } else { look::TEXT_SECOND };
                let left = p(x0 + 6.0).round();
                let w = c.text_mid(left as i32, mid, &places.zip, places.plain, ink, false);
                // A link: a line under it.
                let under = (mid as f32 + places.plain.px as f32 * 0.45 + p(2.0)).round();
                c.round_down((left, under, left + w as f32, under + 1.0), 0.0, ink, ink, 1.0, 1.0);
            }
            BarSpot::Close => {
                if on(spot) {
                    c.pill(rect, look::ACCENT, 1.0);
                } else {
                    plain_button(c, rect);
                }
                c.text_mid(p(x0 + 16.0).round() as i32, mid, &bar.close, places.bold, ink(spot), false);
            }
            BarSpot::Save => {
                let (m0, m1) = places.of(BarSpot::SaveMore);
                save_button(c, rect, (p(m0), p(y0), p(m1), p(y1)), &bar.save, p(x0 + 19.0).round() as i32, places.bold, k, bar.focus, open);
            }
            // (Drawn with the save button.)
            BarSpot::SaveMore => {}
        }
    }
}

/// The open menu's panel in units (left, top, right, bottom) and where each of its lines
/// starts: over its trigger, left edges lined up (the save menu's right edge with the save
/// button's), `MENU_OFFSET` over the bar, as wide as its widest entry and at least its
/// `min_width`.
fn place_menu(c: &mut Canvas, menu: &BarMenu, places: &BarPlaces, faces: (Face, Face, Face), k: f32) -> ((f32, f32, f32, f32), Vec<f32>) {
    let (entry, hint, header) = faces;
    let least = menu.min_width;
    let mut wide = |text: &str, face: Face| c.text_width(text, face) as f32 / k;
    let mut inner = menu.header.as_deref().map_or(0.0, |h| 2.0 * ENTRY_PAD + wide(h, header));
    for line in &menu.lines {
        if let BarLine::Entry { label, hint: said, look } = line {
            let indent = if matches!(look, EntryLook::Radio(_) | EntryLook::UnderRadios) { DOT + DOT_GAP } else { 0.0 };
            let right = if said.is_empty() { 0.0 } else { 24.0 + wide(said, hint) };
            inner = inner.max(2.0 * ENTRY_PAD + indent + wide(label, entry) + right);
        }
    }
    let width = (inner + 2.0 * MENU_PAD).max(least).min(places.box_w - 16.0);
    let mut tops = Vec::with_capacity(menu.lines.len());
    let mut y = MENU_PAD + if menu.header.is_some() { HEADER_H } else { 0.0 };
    for line in &menu.lines {
        tops.push(y);
        y += if matches!(line, BarLine::Divider) { DIVIDER_H } else { ENTRY_H };
    }
    let height = y + MENU_PAD;
    let (tx0, tx1) = places.of(menu.from);
    let x0 = if menu.from == BarSpot::SaveMore { tx1 - width } else { tx0 };
    let x0 = x0.clamp(8.0, places.box_w - 8.0 - width);
    // Over the bar's top line (the column's menus' line).
    let bottom = places.spots.iter().map(|s| s.3).fold(places.top_of(menu.from), f32::min) - MENU_OFFSET;
    let top = bottom - height;
    (
        (x0, top, x0 + width, bottom),
        tops.into_iter().map(|t| top + t).collect(),
    )
}

/// A bar menu's faces at the text's scale: its entries, their hints and its header.
fn menu_faces(text: f32, k: f32) -> (Face, Face, Face) {
    let face = |size: f32| Face::ui(((size * text.clamp(0.8, 1.6) * k).round() as u32).max(8), false);
    (face(13.0), face(12.0), face(11.0))
}

/// Paints the open menu over everything under it, and keeps where its entries are.
fn draw_menu(c: &mut Canvas, menu: &BarMenu, places: &BarPlaces, text: f32, k: f32, hits: &mut Hits) {
    let p = |x: f32| x * k;
    let (entry, hint, header) = menu_faces(text, k);
    let ((x0, y0, x1, y1), tops) = place_menu(c, menu, places, (entry, hint, header), k);
    let rect = |a: f32, b: f32, cc: f32, d: f32| [p(a).round() as u32, p(b).round() as u32, p(cc).round() as u32, p(d).round() as u32];
    hits.menu = Some(rect(x0, y0, x1, y1));
    // Lower glass with the border of glass: it lies over the list, and lets through nothing of it or of the game.
    let panel = (p(x0), p(y0), p(x1), p(y1));
    c.round_down(panel, p(12.0), look::GLASS_LOW, look::GLASS_LOW, 1.0, 1.0);
    c.rim(panel, p(12.0), look::GLASS_BORDER, look::part(look::GLASS_BORDER_COVERS), 1.0);
    if let Some(title) = &menu.header {
        let mid = p(y0 + MENU_PAD + 6.0 + (HEADER_H - 10.0) / 2.0).round() as i32;
        c.text_mid(p(x0 + MENU_PAD + ENTRY_PAD).round() as i32, mid, title, header, look::TEXT_THIRD, false);
    }
    let (ex0, ex1) = (x0 + MENU_PAD, x1 - MENU_PAD);
    for (n, (line, &top)) in menu.lines.iter().zip(&tops).enumerate() {
        let BarLine::Entry { label, hint: said, look: kind } = line else {
            c.separator(p(ex0 + 6.0), p(ex1 - 6.0), p(top + 5.0).round());
            continue;
        };
        hits.entries.push((n, rect(ex0, top, ex1, top + ENTRY_H)));
        let mid = p(top + ENTRY_H / 2.0).round() as i32;
        let warn = *kind == EntryLook::Warn;
        if menu.focus == Some(n) {
            c.round_down((p(ex0), p(top), p(ex1), p(top + ENTRY_H)), p(8.0), look::SELECTION, look::SELECTION, 1.0, 1.0);
        }
        let mut x = ex0 + ENTRY_PAD;
        match kind {
            EntryLook::Radio(on) => {
                if *on {
                    c.dot((p(x + DOT / 2.0), p(top + ENTRY_H / 2.0)), p(DOT), look::ACCENT);
                }
                x += DOT + DOT_GAP;
            }
            EntryLook::UnderRadios => x += DOT + DOT_GAP,
            EntryLook::Plain | EntryLook::Warn => {}
        }
        c.text_mid(p(x).round() as i32, mid, label, entry, if warn { look::WARNING } else { look::TEXT_MAIN }, false);
        if !said.is_empty() {
            c.text_mid(p(ex1 - ENTRY_PAD).round() as i32, mid, said, hint, look::TEXT_THIRD, true);
        }
    }
}

/// The box's picture laid out for a picture `height` lines high, on an output `out_h` pixels high (the column takes its whole height).
fn render_in(v: &MenuView, height: u32, out_h: u32) -> Option<(Canvas, Hits)> {
    let (k, width, box_h) = layout(height);
    let g = if v.dock { Geo::docked(out_h as f32 / k) } else { Geo::boxed() };
    DOCK_ROWS.store(if g.dock { g.rows } else { 0 }, std::sync::atomic::Ordering::Relaxed);
    let (width, box_h) = if g.dock { ((g.w * k).round() as u32, out_h.max(1)) } else { (width, box_h) };
    let rect = |x0: f32, y0: f32, x1: f32, y1: f32| {
        [
            (x0 * k).round().max(0.0) as u32,
            (y0 * k).round().max(0.0) as u32,
            (x1 * k).round() as u32,
            (y1 * k).round() as u32,
        ]
    };
    let p = |x: f32| x * k;
    let px = |x: f32| (x * k).round() as i32;
    let font = |size: f32, bold: bool| {
        Face::ui(
            ((size * v.text.clamp(0.8, 1.6) * k).round() as u32).max(8),
            bold,
        )
    };
    let mut c = Canvas::new(width, box_h)?;
    let mut hits = Hits::default();
    let (w, h) = (g.w, g.h);
    // How thick a mark's strokes are (a chevron's).
    let thin = p(1.75).max(1.0);

    // The ground: glass, a little lighter at its top, and the border of glass around it. (Its corners are cut round when it is painted,
    // `paint_scaled`.) The column stands against the screen's edges: its border is a line along its other side.
    let (pw, ph) = (c.width as f32, c.height as f32);
    c.round_down((0.0, 0.0, pw, ph), 0.0, look::GLASS_TOP, look::GLASS, look::GLASS_RUN, 1.0);
    if g.dock {
        let x = if v.dock_right { 0.0 } else { pw - 1.0 };
        c.round_down((x, 0.0, x + 1.0, ph), 0.0, look::GLASS_BORDER, look::GLASS_BORDER, 1.0, look::part(look::GLASS_BORDER_COVERS));
    } else {
        c.glass_border((0.0, 0.0, pw, ph), p(RADIUS));
    }

    // The head. At its right, the switch that shows every row.
    let head_mid = 44.0;
    let switch = w - 76.0;
    let caption = font(14.0, true);
    let label = cut(&mut c, &v.expert_label, caption, px(135.0));
    let tw = c.text_mid(px(switch - 12.0), px(head_mid), &label, caption, look::TEXT_SECOND, true);
    c.switch((p(switch), p(head_mid - 11.0)), k, if v.expert { 1.0 } else { 0.0 });
    if v.shortcut == Some(Hit::Expert) {
        // A pad's focus on the switch.
        c.focus((p(switch), p(head_mid - 11.0), p(switch + 40.0), p(head_mid + 11.0)), p(11.0), k);
    }
    let end = px(switch - 34.0) - tw;
    hits.shortcuts.push((Hit::Expert, rect(end as f32 / k + 20.0, 26.0, w - 26.0, 62.0)));

    // At its left the brand: the name, under it whose it is; beside it the build, where there is room for it.
    let brand = c.brand_name((p(LIST_LEFT + 4.0), p(head_mid - 21.0)), p(24.0));
    let whose = spaced(&mut c, px(LIST_LEFT + 4.0), px(head_mid + 15.0), "For Padre Quevedo", font(12.0, false), look::TEXT_SECOND, p(1.5).round() as i32);
    let mut title_end = px(LIST_LEFT + 4.0) + (brand.ceil() as i32).max(whose);
    let build_face = font(12.0, false);
    if title_end + px(12.0) + c.text_width(&v.build, build_face) <= end - px(12.0) {
        title_end += px(12.0);
        title_end += c.text_mid(title_end, px(head_mid), &v.build, build_face, look::TEXT_THIRD, false);
    }

    // The search box right of that: what was typed, or how to open it.
    let (sx0, sx1, sy0, sy1) = if g.dock {
        // The column: the search under the title, across the column.
        (px(LIST_LEFT), px(w - LIST_LEFT), px(72.0), px(104.0))
    } else {
        let from = title_end + px(24.0);
        (from, (from + px(280.0)).min(end - px(16.0)).max(from + px(96.0)), px(28.0), px(60.0))
    };
    let searching = v.search.is_some();
    let field = (sx0 as f32, sy0 as f32, sx1 as f32, sy1 as f32);
    c.pill(field, look::GLASS_LOW, 1.0);
    c.rim(field, (sy1 - sy0) as f32 / 2.0, if searching { look::ACCENT } else { look::CONTROL_RIM }, 1.0, 1.0);
    let search_face = font(14.0, false);
    let (said, ink) = match &v.search {
        Some(words) => (format!("{words}|"), look::TEXT_MAIN),
        None => (v.search_hint.clone(), look::TEXT_THIRD),
    };
    let said = cut(&mut c, &said, search_face, sx1 - sx0 - px(32.0));
    c.text_mid(sx0 + px(16.0), (sy0 + sy1) / 2, &said, search_face, ink, false);
    hits.shortcuts.push((Hit::Search, [sx0 as u32, sy0 as u32, sx1 as u32, sy1 as u32]));

    // The tabs, the one shown in its pill; the keys that step through them in their caps at either end.
    let (tab_top, tab_bottom) = (78.0 + g.shift, 112.0 + g.shift);
    let tab_mid = px((tab_top + tab_bottom) / 2.0);
    let n = v.tabs.len().max(1);
    let key_face = font(12.0, true);
    for (x0, key, to) in [
        (30.0, v.prev_key.as_str(), (v.tab.min(n - 1) + n - 1) % n),
        (w - 60.0, v.next_key.as_str(), (v.tab.min(n - 1) + 1) % n),
    ] {
        hits.tabs
            .push((to, rect(x0, tab_top, x0 + 30.0, tab_bottom)));
        keycap(&mut c, (p(x0), p(tab_top + 6.0), p(x0 + 30.0), p(tab_bottom - 6.0)), key, key_face, p(6.0));
    }
    let (first, last) = (70.0, w - 70.0);
    // The column has no room for every tab: a run of up to four neighbours in the
    // strip's own style, the one shown among them (anth_iv, 12-17), between Q and E.
    let only = g.dock.then(|| v.tab.min(n - 1));
    let slots: Vec<usize> = match only {
        Some(at) => {
            // Three neighbours at most, so that their titles stay large (anth_iv, 12-17).
            let face = font(16.0, true);
            let mut need = |i: usize| c.text_size(&v.tabs[i], face).0 as f32 / k + TAB_MARGIN;
            (1..=n.min(3))
                .rev()
                .map(|count| {
                    let start = at.saturating_sub(if count >= 3 { 1 } else { 0 }).min(n - count);
                    (start..start + count).collect::<Vec<usize>>()
                })
                .find(|run| run.iter().map(|&i| need(i)).sum::<f32>() <= last - first)
                .unwrap_or_else(|| vec![at])
        }
        None => Vec::new(),
    };
    let slot_of = |i: usize| slots.iter().position(|&s| s == i);
    // Each tab as wide as its name and a margin, the room left shared out; the
    // face a step smaller while the names do not fit (the base's ten tabs keep
    // their whole names), and a name cut only at the smallest step.
    let mut size: f32 = if only.is_some() { 18.0 } else if n > 10 { 13.0 } else { 17.0 };
    // (Many tabs stand closer, so that more of their names is left.)
    let margin = if n > 10 { 12.0 } else { TAB_MARGIN };
    let (face, mut widths) = loop {
        let face = font(size, true);
        let widths: Vec<f32> = v.tabs.iter().enumerate()
            .map(|(i, t)| if only.is_some() && slot_of(i).is_none() { 0.0 } else { c.text_size(t, face).0 as f32 / k + margin })
            .collect();
        if widths.iter().sum::<f32>() <= last - first || size <= 11.0 {
            break (face, widths);
        }
        size -= 1.0;
    };
    let total: f32 = widths.iter().sum();
    if total <= last - first {
        let shown = if only.is_some() { slots.len().max(1) } else { n };
        let more = (last - first - total) / shown as f32;
        widths.iter_mut().filter(|w| **w > 0.0).for_each(|w| *w += more);
    } else {
        // More than the strip holds: the longest names give way, down to a width that leaves room for all (a short name stays whole).
        let (mut least, mut most) = (0.0, last - first);
        for _ in 0..20 {
            let cap = (least + most) / 2.0;
            if widths.iter().map(|w| w.min(cap)).sum::<f32>() > last - first { most = cap } else { least = cap }
        }
        widths.iter_mut().for_each(|w| *w = w.min(least));
    }
    let mut x = first;
    for (i, name) in v.tabs.iter().enumerate() {
        let (x0, x1) = (x, x + widths[i]);
        x = x1;
        if only.is_some() && slot_of(i).is_none() {
            continue;
        }
        hits.tabs.push((i, rect(x0, tab_top, x1, tab_bottom)));
        let name = cut(&mut c, name, face, px(x1 - x0 - 8.0));
        let tw = c.text_size(&name, face).0;
        let centre = px((x0 + x1) / 2.0) - tw / 2;
        // The pill is the name's own, as far as its tab's room goes.
        let reach = (tw as f32 / 2.0 + p(14.0)).min(p((x1 - x0) / 2.0 - 1.0));
        let pill = (p((x0 + x1) / 2.0) - reach, p(tab_top + 1.0), p((x0 + x1) / 2.0) + reach, p(tab_bottom - 1.0));
        if i == v.tab {
            c.chosen_pill(pill);
            c.text_mid(centre, tab_mid, &name, face, look::TEXT_MAIN, false);
        } else {
            let over = v.hover_tab == Some(i);
            if over {
                c.pill(pill, look::PILL, HOVER);
            }
            c.text_mid(centre, tab_mid, &name, face, if over { look::TEXT_MAIN } else { look::TEXT_SECOND }, false);
        }
    }
    c.separator(p(LIST_LEFT), p(w - LIST_LEFT), p(124.0 + g.shift).round());

    // The list: the rows, fewer over the action bar.
    let listed: Vec<usize> = (0..v.rows.len()).collect();
    let shown = if v.bar.is_some() { g.rows_over_bar } else { g.rows };
    // The QUICK tab's cards: its first settings, three a line, over the rest of the list.
    let cards: Vec<usize> = listed
        .iter()
        .copied()
        .filter(|&i| matches!(v.rows[i], MenuRow::Setting { .. }))
        .take(v.quick)
        .collect();
    // The heading over the cards is the cards' own: not a line of the list.
    let last_card = cards.last().copied();
    let listed: Vec<usize> = listed
        .into_iter()
        .filter(|&i| !cards.contains(&i) && !(last_card.is_some_and(|c| i < c) && matches!(v.rows[i], MenuRow::Heading(_))))
        .collect();
    // More than two lines of cards: shorter ones, so that four lines fit.
    let compact = cards.len() > 6;
    let card_h: f32 = if compact { 84.0 } else { 104.0 };
    const CARD_GAP: f32 = 10.0;
    let card_lines = cards.len().div_ceil(3);
    let cards_h = card_lines as f32 * (card_h + CARD_GAP);
    let list_top_at = g.list_top + cards_h;
    let shown = if cards.is_empty() {
        shown
    } else {
        shown.saturating_sub((cards_h / ROW_H).ceil() as usize).max(1)
    };
    let tag_face = font(12.0, false);
    // One size for all of them: the largest at which each value fits its card.
    let card_room = px((g.list_right - LIST_LEFT - 2.0 * CARD_GAP) / 3.0 - 28.0);
    let card_size = [22.0, 20.0, 18.5, 17.0].into_iter().find(|&size| {
        let face = font(size, true);
        cards.iter().all(|&i| match &v.rows[i] {
            MenuRow::Setting { value, toggle: None, .. } => c.text_size(value, face).0 <= card_room,
            _ => true,
        })
    });
    for (n, &i) in cards.iter().enumerate() {
        let MenuRow::Setting { label, value, tone, toggle, tags, dim, .. } = &v.rows[i] else {
            continue;
        };
        let cw = (g.list_right - LIST_LEFT - 2.0 * CARD_GAP) / 3.0;
        let x0 = LIST_LEFT + (n % 3) as f32 * (cw + CARD_GAP);
        let y0 = g.list_top + (n / 3) as f32 * (card_h + CARD_GAP);
        let (x1, y1) = (x0 + cw, y0 + card_h);
        let picked = v.picked == i;
        // A card: lower glass; the one picked has the chosen row's fill and the accent around it.
        let card = (p(x0), p(y0), p(x1), p(y1));
        let fill = if picked { look::SELECTION } else { look::GLASS_LOW };
        c.round_down(card, p(10.0), fill, fill, 1.0, 1.0);
        c.rim(card, p(10.0), if picked { look::ACCENT } else { look::SEPARATOR }, 1.0, 1.0);
        let small = font(14.0, false);
        let name = cut(&mut c, label, small, px(cw - 28.0));
        c.text_mid(px(x0 + 14.0), px(y0 + if compact { 18.0 } else { 20.0 }), &name, small, if *dim { look::TEXT_THIRD } else { look::TEXT_SECOND }, false);
        // Taken (left and right change it): the value in the accent, an arrow either side of it.
        let taken = picked && v.editing && toggle.is_none();
        let colour = if *dim { look::TEXT_THIRD } else if taken { look::ACCENT } else { tone_colour(*tone) };
        let value_mid = y0 + if compact { 48.0 } else { 52.0 };
        // What is off or on has its switch at the card's right.
        if let Some(on) = toggle {
            switch_at(&mut c, (x1 - 54.0, value_mid - 11.0), k, *on, *dim);
        }
        let (lead, trail) = if taken { (18.0, 18.0) } else if toggle.is_some() { (0.0, 50.0) } else { (0.0, 0.0) };
        let value_x = px(x0 + 14.0 + lead);
        // As large as fits on one line; else two lines, smaller (cut only past that).
        let room = px(cw - 28.0 - lead - trail);
        let one = [card_size.unwrap_or(22.0), 20.0, 18.5, 17.0].into_iter().map(|size| font(size, true)).find(|&face| c.text_size(value, face).0 <= room);
        let value_end = match one {
            Some(face) => value_x + c.text_mid(value_x, px(value_mid), value, face, colour, false),
            None => {
                let face = font(17.0, true);
                let (first, second) = two_lines(&mut c, value, face, room);
                c.text_mid(value_x, px(y0 + 43.0), &first, face, colour, false);
                let second = cut(&mut c, &second, face, room);
                c.text_mid(value_x, px(y0 + 64.0), &second, face, colour, false);
                value_x + room
            }
        };
        if taken {
            chevron(&mut c, (p(x0 + 14.0 + 5.0), p(value_mid)), p(9.0), (-1.0, 0.0), thin, colour);
            chevron(&mut c, (value_end as f32 + p(12.0), p(value_mid)), p(9.0), (1.0, 0.0), thin, colour);
        }
        let mut tx = px(x0 + 14.0);
        for (word, mark) in tags.iter().take(2) {
            let tw = c.text_size(word, tag_face).0 + px(16.0);
            if tx + tw > px(x1 - 10.0) {
                break;
            }
            let (ty0, ty1) = (px(y0 + 74.0), px(y0 + 94.0));
            c.rim((tx as f32, ty0 as f32, (tx + tw) as f32, ty1 as f32), (ty1 - ty0) as f32 / 2.0, mark_colour(*mark), TAG_RIM, 1.0);
            c.text_mid(tx + px(8.0), (ty0 + ty1) / 2, word, tag_face, mark_colour(*mark), false);
            tx += tw + px(6.0);
        }
        hits.rows.push((i, rect(x0, y0, x1, y1), None, None));
    }
    let total = listed.len();
    let picked_at = listed.iter().position(|&i| i == v.picked);
    let top_row = list_top(v.top, picked_at, total, shown);
    hits.list = (v.tab, top_row, total, shown);
    let (label_face, value_face) = (font(18.0, false), font(18.0, true));
    for (slot, (i, row)) in listed
        .iter()
        .map(|&i| (i, &v.rows[i]))
        .skip(top_row)
        .take(shown)
        .enumerate()
    {
        let top = list_top_at + slot as f32 * ROW_H;
        let mid = px(top + ROW_H / 2.0);
        let picked = v.picked == i;
        // The line under a row, a little in from its ends. The row over the one picked has none: that one's fill ends it.
        let under = (picked_at != Some(top_row + slot + 1)).then(|| p(top + ROW_H).round() - 1.0);
        let (label, value, tone, toggle, place, pending, dim, tags, kind, slide) = match row {
            MenuRow::Heading(name) => {
                let primary = i == 0 && v.presets.is_some();
                if primary {
                    // The page's own name, and beside it the button that sets everything to what the PC can take.
                    let focused = v.shortcut == Some(Hit::Optimize);
                    // (As wide as its words, where they are longer than in English.)
                    let face = font(14.0, true);
                    let wide = (c.text_size(&v.optimize_label, face).0 as f32 / k + 32.0).clamp(160.0, 280.0);
                    let x = g.list_right - wide;
                    let button = (p(x), p(top + 3.0), p(g.list_right), p(top + 37.0));
                    if focused {
                        c.pill(button, look::ACCENT, 1.0);
                    } else {
                        plain_button(&mut c, button);
                    }
                    let label = cut(&mut c, &v.optimize_label, face, px(wide - 24.0));
                    let left = px(x + wide / 2.0) - c.text_size(&label, face).0 / 2;
                    c.text_mid(left, px(top + 20.0), &label, face, if focused { look::ON_PRIMARY } else { look::TEXT_MAIN }, false);
                    hits.shortcuts.push((Hit::Optimize, rect(x, top, g.list_right, top + ROW_H)));
                    let face = font(22.0, true);
                    let name = cut(&mut c, name, face, px(x - LIST_LEFT - 32.0));
                    c.text_mid(px(LIST_LEFT + 16.0), px(top + 20.0), &name, face, look::TEXT_MAIN, false);
                } else {
                    // A section: its name in small capitals, a line under it.
                    spaced(&mut c, px(LIST_LEFT + 16.0), px(top + ROW_H / 2.0 + 7.0), &name.to_uppercase(), font(12.5, true), look::TEXT_SECOND, p(1.5).round() as i32);
                    if let Some(y) = under {
                        c.separator(p(LIST_LEFT + 16.0), p(g.list_right - 16.0), y);
                    }
                }
                continue;
            }
            MenuRow::Setting {
                label,
                value,
                tone,
                toggle,
                place,
                pending,
                dim,
                tags,
                kind,
                slide,
            } => (label, value, *tone, *toggle, *place, *pending, *dim, tags, *kind, *slide),
        };
        if i == 1 && let Some((selected, names)) = &v.presets && !names.is_empty() {
            // The presets: one strip of lower glass, the one that counts in the chosen tab's pill.
            let strip = (p(LIST_LEFT), p(top + 3.0), p(g.list_right), p(top + ROW_H - 3.0));
            c.pill(strip, look::GLASS_LOW, 1.0);
            c.rim(strip, p(ROW_H / 2.0 - 3.0), look::SEPARATOR, 1.0, 1.0);
            if picked {
                c.focus(strip, p(ROW_H / 2.0 - 3.0), k);
            }
            let span = g.list_right - LIST_LEFT - 8.0;
            // Each as wide as its name, in a smaller face while they do not all fit; past the smallest they give way by as much as each has.
            let mut size = 14.0;
            let (face, widths, spare) = loop {
                let face = font(size, true);
                let widths: Vec<f32> = names.iter().map(|n| c.text_size(n, face).0 as f32 / k + 20.0).collect();
                let spare = span - widths.iter().sum::<f32>();
                if spare >= 0.0 || size <= 11.0 {
                    break (face, widths, spare);
                }
                size -= 0.5;
            };
            let mut edge = LIST_LEFT + 4.0;
            for (index, name) in names.iter().enumerate() {
                let unit = if spare < 0.0 { widths[index] * span / (span - spare) }
                    else { widths[index] + spare / names.len() as f32 };
                let x = edge;
                edge += unit;
                let active = index == *selected;
                if active {
                    c.chosen_pill((p(x), p(top + 7.0), p(x + unit), p(top + ROW_H - 7.0)));
                }
                let name = cut(&mut c, name, face, px(unit - 12.0));
                let left = px(x + unit / 2.0) - c.text_size(&name, face).0 / 2;
                c.text_mid(left, mid, &name, face, if active { look::TEXT_MAIN } else { look::TEXT_SECOND }, false);
                hits.shortcuts.push((Hit::Preset(index), rect(x, top, x + unit, top + ROW_H)));
            }
            continue;
        }
        if picked {
            c.chosen_row((p(LIST_LEFT), p(top + 1.0), p(g.list_right), p(top + ROW_H - 1.0)), k);
        } else if let Some(y) = under {
            c.separator(p(LIST_LEFT + 16.0), p(g.list_right - 16.0), y);
        }
        let ink = if dim { look::TEXT_THIRD } else { look::TEXT_MAIN };
        // Its value is being chosen from the list beside it: in the accent.
        let choosing = picked && v.choosing.is_some();
        let colour = if dim { look::TEXT_THIRD } else if choosing { look::ACCENT } else { tone_colour(tone) };
        let label_x = px(LIST_LEFT + 16.0);
        let right = g.list_right - 16.0;
        let mut back = None;
        let value_left = match toggle {
            Some(on) => {
                let x0 = right - 40.0;
                switch_at(&mut c, (x0, top + ROW_H / 2.0 - 11.0), k, on, dim);
                px(x0 - 12.0) - c.text_mid(px(x0 - 12.0), mid, value, value_face, colour, true)
            }
            None if kind == RowKind::Action => {
                // A button: the word in a pill, the accent's while the row is picked.
                let word_face = font(13.0, true);
                let tw = c.text_size(value, word_face).0 as f32 / k + 28.0;
                let (x0, x1) = (right - tw, right);
                let pill = (p(x0), p(top + ROW_H / 2.0 - 13.0), p(x1), p(top + ROW_H / 2.0 + 13.0));
                if value.is_empty() {
                    // (A row that only goes back: nothing to press.)
                } else if picked && !dim {
                    c.pill(pill, look::ACCENT, 1.0);
                } else {
                    c.pill(pill, look::GLASS_LOW, 1.0);
                    c.rim(pill, p(13.0), if dim { look::SEPARATOR } else { look::CONTROL_RIM }, 1.0, 1.0);
                }
                let ink = if dim { look::TEXT_THIRD } else if picked { look::ON_PRIMARY } else { look::TEXT_MAIN };
                c.text_mid(px(x1 - 14.0), mid, value, word_face, ink, true);
                px(x0)
            }
            None => {
                // The arrows that step it back and on.
                let arrow = if dim { look::SEPARATOR } else if choosing { look::ACCENT } else if picked { look::TEXT_MAIN } else { look::CONTROL_RIM };
                chevron(&mut c, (p(right - 5.0), p(top + ROW_H / 2.0)), p(9.0), (1.0, 0.0), thin, arrow);
                back = Some(((p(right - 40.0)) as u32, (p(right - 14.0)) as u32));
                // A row that opens a page or does something has no value to step through: the one arrow says where it leads.
                let opens = matches!(value.trim(), "" | ">" | "\u{203a}");
                if !opens {
                    chevron(&mut c, (p(right - 31.0), p(top + ROW_H / 2.0)), p(9.0), (-1.0, 0.0), thin, arrow);
                }
                let mut end = px(right - 48.0);
                let shown = if opens { String::new() } else { cut(&mut c, value, value_face, px(if g.dock { 220.0 } else if v.expert { 330.0 } else { 405.0 })) };
                match slide.filter(|_| !dim && !g.dock) {
                    Some(at) => {
                        // A value on a scale: where it lies on it, the value in a column of its own right of that.
                        let column = (c.text_size(&shown, value_face).0 as f32 / k + 16.0).max(72.0);
                        c.text_mid(end, mid, &shown, value_face, colour, true);
                        let x1 = right - 48.0 - column;
                        c.slider((p(x1 - 112.0), p(x1), p(top + ROW_H / 2.0)), k, at);
                        px(x1 - 112.0)
                    }
                    None => {
                        if let Some((at, of)) = place {
                            let count = format!("{at}/{of}");
                            end -= c.text_mid(end, mid, &count, font(12.0, false), look::TEXT_THIRD, true) + px(12.0);
                        }
                        end - c.text_mid(end, mid, &shown, value_face, colour, true)
                    }
                }
            }
        };
        // The tags, right to left before the value.
        let mut value_left = value_left;
        let mut tag_span: Option<(u32, u32)> = None;
        for (word, mark) in tags.iter().rev() {
            let tw = c.text_size(word, tag_face).0 + px(16.0);
            let x1 = value_left - px(10.0);
            let x0 = x1 - tw;
            if x0 < label_x + px(160.0) {
                break;
            }
            let (ty0, ty1) = (px(top + ROW_H / 2.0 - 10.0), px(top + ROW_H / 2.0 + 10.0));
            c.rim((x0 as f32, ty0 as f32, x1 as f32, ty1 as f32), (ty1 - ty0) as f32 / 2.0, mark_colour(*mark), TAG_RIM, 1.0);
            c.text_mid(x0 + px(8.0), mid, word, tag_face, mark_colour(*mark), false);
            tag_span = Some((x0.max(0) as u32, tag_span.map_or(x1.max(0) as u32, |(_, r)| r)));
            value_left = x0;
        }
        let room = value_left - px(16.0) - label_x;
        let name = if pending {
            format!("{label} *")
        } else {
            label.clone()
        };
        let name = cut(&mut c, &name, label_face, room);
        c.text_mid(label_x, mid, &name, label_face, ink, false);
        hits.rows
            .push((i, rect(LIST_LEFT, top, g.list_right, top + ROW_H), back, tag_span));
    }
    // A thin scroll bar when not every row fits.
    if total > shown {
        let (top, height) = (list_top_at, shown as f32 * ROW_H);
        c.pill((p(g.list_right + 7.0), p(top), p(g.list_right + 9.0), p(top + height)), look::SEPARATOR, 1.0);
        let part = height * shown as f32 / total as f32;
        let at = top + height * top_row as f32 / total as f32;
        c.pill((p(g.list_right + 6.0), p(at), p(g.list_right + 10.0), p(at + part)), look::TEXT_THIRD, 1.0);
    }

    // Beside the list: what the row picked is and does.
    let right = px(w - 36.0);
    let left = px(g.about_left);
    // The description stops above the bar.
    let mut floor = if g.dock {
        // The column: over the note's line above the buttons.
        px(g.menus_top - 30.0)
    } else if v.bar.is_none() {
        px(g.foot_line - 10.0)
    } else {
        px(g.menus_top - 12.0)
    };
    // The column stacks the cards under the list, the description under them; no gap
    // between the description and the cards at the foot (anth_iv, 12-17).
    let mut stack = g.dock.then(|| px(g.about_top));
    // The cards at the foot of the column: what the game runs at, and what waits for a restart.
    let card_face = font(13.0, true);
    let line_face = font(14.0, false);
    // Two lines each, so the row's text and values keep the room (F1 feedback, 12-16).
    if let Some(waiting) = &v.waiting {
        let height = px(46.0);
        let (y0, y1) = match stack { Some(t) => (t, t + height), None => (floor - height, floor) };
        let card = (left as f32, y0 as f32, right as f32, y1 as f32);
        c.round_down(card, p(10.0), look::GLASS_LOW, look::GLASS_LOW, 1.0, 1.0);
        c.rim(card, p(10.0), look::WARNING, 0.7, 1.0);
        let title = format!("{} ({})", waiting.title, waiting.rows.len());
        let tw = c.text_mid(left + px(12.0), y0 + px(14.0), &title, card_face, look::WARNING, false);
        let how = cut(&mut c, &waiting.how, line_face, right - left - tw - px(36.0));
        c.text_mid(left + px(24.0) + tw, y0 + px(14.0), &how, line_face, look::TEXT_THIRD, false);
        let rows = cut(&mut c, &waiting.rows.join(", "), line_face, right - left - px(24.0));
        c.text_mid(left + px(12.0), y0 + px(33.0), &rows, line_face, look::TEXT_MAIN, false);
        match stack.as_mut() { Some(t) => *t = y1 + px(8.0), None => floor = y0 - px(8.0) }
    }
    if let Some(live) = &v.live {
        let height = px(if live.memory.is_some() { 58.0 } else { 34.0 });
        let (y0, y1) = match stack { Some(t) => (t, t + height), None => (floor - height, floor) };
        if g.dock || y0 > px(g.about_top + 160.0) {
            let card = (left as f32, y0 as f32, right as f32, y1 as f32);
            c.round_down(card, p(10.0), look::GLASS_LOW, look::GLASS_LOW, 1.0, 1.0);
            c.rim(card, p(10.0), look::SEPARATOR, 1.0, 1.0);
            // One line: the title, the figure and what it is; the memory under it.
            let tw = c.text_mid(left + px(12.0), y0 + px(17.0), &live.title, card_face, look::TEXT_THIRD, false);
            // (A number that changes while it is looked at: every figure in its cell, so that nothing beside it moves.)
            let big = font(20.0, true);
            let high = c.text_size(&live.figure, big).1;
            let fw = c.figures(left + px(22.0) + tw, y0 + px(17.0) - high / 2, &live.figure, big, look::TEXT_MAIN, 0, false);
            let rest = cut(&mut c, &live.line, line_face, right - left - tw - fw - px(46.0));
            c.text_mid(left + px(32.0) + tw + fw, y0 + px(17.0), &rest, line_face, look::TEXT_SECOND, false);
            if let Some(full) = live.memory {
                c.progress(((left + px(12.0)) as f32, (right - px(12.0)) as f32, (y0 + px(34.0)) as f32), k, full);
                let warning=if live.memory_full {format!("{} • {}",say("High VRAM"),live.memory_line)}else{live.memory_line.clone()};
                let memory = cut(&mut c, &warning, font(13.0, false), right - left - px(24.0));
                c.text_mid(left + px(12.0), y0 + px(47.0), &memory, font(13.0, false), if live.memory_full { look::WARNING } else { look::TEXT_THIRD }, false);
            }
            match stack.as_mut() { Some(t) => *t = y1 + px(8.0), None => floor = y0 - px(8.0) }
        }
    }
    let graph_room = match stack { Some(t) => floor - t > px(260.), None => floor > px(g.about_top + 280.) };
    if !v.graph.is_empty() && graph_room {
        // Three small graphs, each the accent on lower glass with its name before it.
        let y = stack.unwrap_or(floor - px(88.));
        for (j, name) in ["Frame ms", "GPU %", "VRAM %"].into_iter().enumerate() {
            let mid = y + px(12. + j as f32 * 25.);
            c.text_mid(left, mid, &say(name), font(12., false), look::TEXT_THIRD, false);
            let (from, to) = ((left + px(84.)) as f32, right as f32);
            c.round_down((from - p(3.), (mid - px(11.)) as f32, to, (mid + px(11.)) as f32), p(4.), look::GLASS_LOW, look::GLASS_LOW, 1., 1.);
            let step = (to - from - p(3.)) / 48.;
            for (i, sample) in v.graph.iter().enumerate() {
                let x = from + i as f32 * step;
                let h = p(18.) * (sample[j] / if j == 0 { 50. } else { 100. }).clamp(0., 1.);
                let base = (mid + px(9.)) as f32;
                c.shade((x, base - h, x + step * 0.8, base), look::ACCENT, look::ACCENT, 1., 1.);
            }
        }
        match stack.as_mut() { Some(t) => *t = y + px(96.), None => floor = y }
    }
    let head = font(22.0, true);
    let mut top = stack.map_or(px(g.about_top), |t| t + px(10.0));
    if v.preview && !g.dock && v.question.is_none() && v.bar.as_ref().is_none_or(|b|b.open.is_none()) && floor>px(440.) {
        // The game itself shows in a window of the box (`paint_scaled` cuts it out): a line around it, and under it what it is.
        let window = rect(g.about_left, 140., w - 36., 242.);
        hits.window = Some(window);
        let [x0, y0, x1, y1] = window.map(|at| at as f32);
        c.rim((x0 - 1.0, y0 - 1.0, x1 + 1.0, y1 + 1.0), p(8.0) + 1.0, look::CONTROL_RIM, 1.0, 1.0);
        let hold = say(if v.tools_key == "T" { "Hold V for fullscreen" } else { "Hold L3 for fullscreen" });
        c.dot((left as f32 + p(4.0), p(257.0)), p(8.0), look::ACCENT);
        let said = c.text_mid(left + px(16.0), px(256.), &say("Live scene"), font(13., true), look::TEXT_MAIN, false);
        c.text_mid(left + px(28.0) + said, px(256.), &hold, font(13., false), look::TEXT_THIRD, false);
        top=px(274.);
    }
    for line in wrapped(&mut c, &v.about_title, head, right - left) {
        let lh = c.text_size(&line, head).1;
        if top + lh > floor {
            break;
        }
        c.text_mid(left, top + lh / 2, &line, head, look::TEXT_MAIN, false);
        top += lh;
    }
    top += px(8.0);
    c.separator(left as f32, right as f32, top as f32);
    top += px(14.0);
    let body = font(17.0, false);
    // The row's values keep their room (up to five lines, the marked one among them): a long
    // description used to push them out of the panel (F1 feedback, 12-16).
    let value_rows = if v.values.len() >= 2 { v.values.len().min(5) as i32 } else { 0 };
    let value_room = if value_rows > 0 { value_rows * (c.text_size("0", body).1 + px(2.0)) + px(8.0) } else { 0 };
    let text_floor = (floor - value_room).max(top);
    // The parts of the description, in order: text, colour, gap after.
    let mut parts: Vec<(&str, Rgb, i32)> = vec![(v.about.as_str(), look::TEXT_SECOND, px(10.0))];
    for note in &v.notes {
        // The notes: a warning if one is marked so, else what the row does and when; after a tab more on it, quieter.
        let (lead, plain) = note.split_once('\t').unwrap_or((note, ""));
        let (lead, ink) = lead.strip_prefix('!').map_or((lead, look::TEXT_SECOND), |lead| (lead, look::WARNING));
        if !lead.trim().is_empty() {
            parts.push((lead, ink, px(2.0)));
        }
        if !plain.trim().is_empty() {
            parts.push((plain, look::TEXT_THIRD, px(2.0)));
        }
    }
    let height_of = |c: &mut Canvas, face: Face| -> i32 {
        parts
            .iter()
            .map(|&(text, _, gap)| {
                wrapped(c, text, face, right - left).iter().map(|l| c.text_size(l, face).1 + px(2.0)).sum::<i32>() + gap
            })
            .sum()
    };
    // The largest face it fits in, down to 12 points; else the smallest, cut with an ellipsis.
    let text_face = [17.0, 15.5, 14.0, 13.0, 12.0]
        .into_iter()
        .map(|size| font(size, false))
        .find(|&face| top + height_of(&mut c, face) <= text_floor)
        .unwrap_or_else(|| font(12.0, false));
    // Every line with its colour and the gap after it (the last line of a part has its gap).
    let mut lines: Vec<(String, Rgb, i32)> = Vec::new();
    for &(text, colour, gap) in &parts {
        let wrapped = wrapped(&mut c, text, text_face, right - left);
        let last = wrapped.len().saturating_sub(1);
        lines.extend(wrapped.into_iter().enumerate().map(|(n, line)| (line, colour, if n == last { gap } else { 0 })));
    }
    for (n, (line, colour, gap)) in lines.iter().enumerate() {
        let lh = c.text_size(line, text_face).1;
        if top + lh > text_floor {
            break;
        }
        // The last line there is room for, with more after it: it ends with an ellipsis.
        let more = n + 1 < lines.len() && top + 2 * (lh + px(2.0)) + gap > text_floor;
        let shown = if more { cut(&mut c, &format!("{line} \u{2026}"), text_face, right - left) } else { line.clone() };
        c.text_mid(left, top + lh / 2, &shown, text_face, *colour, false);
        top += lh + px(2.0) + gap;
        if more {
            break;
        }
    }
    top += px(8.0);
    // The values the row takes, the current one (or the one being chosen) marked.
    if v.values.len() >= 2 {
        let step = c.text_size("0", body).1 + px(2.0);
        let fit = (((floor - top) / step.max(1)).max(0) as usize).min(v.values.len());
        let marked = v
            .choosing
            .unwrap_or_else(|| v.values.iter().position(|(_, now)| *now).unwrap_or(0));
        if fit > 0 {
            let first = marked.saturating_sub(fit / 2).min(v.values.len() - fit);
            for (n, (value, current)) in v.values[first..first + fit].iter().enumerate() {
                let index = first + n;
                let chosen = v.choosing == Some(index);
                let face = if *current || chosen {
                    font(17.0, true)
                } else {
                    body
                };
                let lh = c.text_size(value, face).1;
                let line = top + n as i32 * step;
                if chosen {
                    // The one the keys are on: the chosen row's fill.
                    c.round_down((left as f32, line as f32, right as f32, (line + lh) as f32), p(6.0), look::SELECTION, look::SELECTION, 1.0, 1.0);
                }
                if *current {
                    // The one that counts now: the accent's mark before it.
                    c.round_down((left as f32, line as f32 + p(2.0), left as f32 + p(3.0), (line + lh) as f32 - p(2.0)), p(1.5), look::ACCENT, look::ACCENT, 1.0, 1.0);
                }
                // More of them above or below than there is room for: a chevron at that end.
                let (above, below) = (n == 0 && first > 0, n + 1 == fit && first + fit < v.values.len());
                for (_, up) in [(above, -1.0), (below, 1.0)].into_iter().filter(|(more, _)| *more) {
                    chevron(&mut c, (right as f32 - p(10.0), (line + lh / 2) as f32), p(8.0), (0.0, up), thin, look::TEXT_THIRD);
                }
                let shown = cut(&mut c, value, face, right - left - px(if above || below { 34.0 } else { 14.0 }));
                c.text_mid(
                    left + px(14.0),
                    line + lh / 2,
                    &shown,
                    face,
                    if *current || chosen {
                        look::TEXT_MAIN
                    } else {
                        look::TEXT_SECOND
                    },
                    false,
                );
            }
        }
    }

    // The foot. What a change did or wants, the keys, and the way to the tools.
    let foot = font(14.0, false);
    let legend: Legend = (font(11.0, true), font(13.0, false), k);
    let shown_key = say(v.tools_key);
    let tools = (&*shown_key, v.tools_label.as_str());
    // On a pad the link is View's: Expert mode.
    let link_hit = if v.tools_key == "T" { Hit::More } else { Hit::Expert };
    if g.dock {
        // (The column has the note over its buttons, and the link beside them, where the bar is drawn.)
        let note = cut(&mut c, &v.note, foot, px(w - 2.0 * LIST_LEFT));
        c.text_mid(px(LIST_LEFT), px(g.menus_top - 14.0), &note, foot, look::TEXT_SECOND, false);
    } else {
        c.separator(p(LIST_LEFT), p(w - LIST_LEFT), p(g.foot_line).round());
        // The keys at the foot's right, each in its cap, the way to the tools last of them; what a change did at its left. Keys there
        // is no room for beside the note are left out, from the last.
        let mut keys: Vec<(&str, &str)> = v.hint.split("   ").filter_map(|part| part.trim().split_once(' ')).collect();
        let link_w = key_and_word_width(&mut c, tools, legend);
        let note_w = if v.note.is_empty() { 0 } else { px(16.0) + c.text_width(&v.note, foot) + px(28.0) };
        let (room, gap) = (px(w - 72.0), px(20.0));
        let mut widths: Vec<i32> = keys.iter().map(|&key| key_and_word_width(&mut c, key, legend)).collect();
        while !keys.is_empty() && note_w + widths.iter().map(|wide| wide + gap).sum::<i32>() + link_w > room {
            keys.pop();
            widths.pop();
        }
        let mid = px(g.foot_text);
        let link_x = px(w - 36.0) - link_w;
        key_and_word(&mut c, link_x, mid, tools, legend, look::TEXT_SECOND);
        hits.shortcuts.push((link_hit, [(link_x - px(10.0)).max(0).min(px(w - 144.0)) as u32, px(g.foot_line) as u32, px(w - 16.0) as u32, px(h) as u32]));
        let mut x = link_x;
        for (&key, &wide) in keys.iter().zip(&widths).rev() {
            x -= gap + wide;
            key_and_word(&mut c, x, mid, key, legend, look::TEXT_THIRD);
        }
        if !v.note.is_empty() {
            c.dot((p(40.0), p(g.foot_text)), p(8.0), look::ACCENT);
            let note = cut(&mut c, &v.note, foot, x - px(52.0) - px(20.0));
            c.text_mid(px(52.0), mid, &note, foot, look::TEXT_SECOND, false);
        }
    }

    // The action bar under the list, on one line, and its open menu over the list and the
    // description, painted after them so it is on top.
    if v.compact && let Some(bar) = &v.bar {
        // The simple footer: the profile playing (its menu switches or adds one), the tools,
        // Close, and Save changes with its chevron (save and restart, save and quit).
        let profile = bar.menus.iter().position(|m| m.prefix.is_some());
        let profile_label = profile.map(|i| {
            let m = &bar.menus[i];
            format!("{} {}", m.prefix.clone().unwrap_or_default(), m.label)
        });
        let mut buttons: Vec<(Hit, f32, f32, String, f32)> = Vec::with_capacity(7);
        // The column: the profile, the save data and More on the upper line; Close, the zip and Save under them.
        let (t1, t2) = (g.menus_top, g.bar_top);
        let at = |x0: f32, x1: f32, dx0: f32, dx1: f32| if g.dock { (dx0, dx1) } else { (x0, x1) };
        if let (Some(i), Some(label)) = (profile, profile_label) {
            let (x0, x1) = at(28., 240., 24., 206.);
            buttons.push((Hit::Bar(BarSpot::Menu(i)), x0, x1, label, t1));
        }
        // Save data (import, export) as a button of its own (Albagon, 12-17).
        if let Some(i) = bar.save_data.filter(|&i| i < bar.menus.len()) {
            let (x0, x1) = at(248., 398., 214., 372.);
            buttons.push((Hit::Bar(BarSpot::Menu(i)), x0, x1, bar.menus[i].label.clone(), t1));
        }
        // The logs' zip too: players asked for it by a helper didn't find it at the end of Advanced.
        let (x0, x1) = at(406., 512., 128., 232.);
        buttons.push((Hit::Bar(BarSpot::Zip), x0, x1, say("Zip logs").into_owned(), if g.dock { t2 } else { t1 }));
        let (x0, x1) = at(520., 680., 380., w - 24.);
        buttons.push((Hit::More, x0, x1, say("More actions").into_owned(), t1));
        let (x0, x1) = at(700., 830., 24., 120.);
        buttons.push((Hit::Bar(BarSpot::Close), x0, x1, bar.close.clone(), t2));
        let (x0, x1) = at(840., 1098., 240., w - 78.);
        buttons.push((Hit::Bar(BarSpot::Save), x0, x1, say("Save changes").into_owned(), t2));
        let (x0, x1) = at(1102., 1152., w - 74., w - 24.);
        buttons.push((Hit::Bar(BarSpot::SaveMore), x0, x1, String::new(), t2));
        let open_from = bar.open.as_ref().map(|m| m.from);
        let face = font(15., true);
        // Where the keys are, if on one of the save button's two parts.
        let lit = match v.shortcut {
            Some(Hit::Bar(spot)) => Some(spot),
            _ => None,
        };
        for (n, (target, x0, x1, label, top)) in buttons.iter().enumerate() {
            let (x0, x1, top) = (*x0, *x1, *top);
            hits.shortcuts.push((*target, rect(x0,top,x1,top+BAR_H)));
            let pill = (p(x0), p(top), p(x1), p(top + BAR_H));
            let label = cut(&mut c, label, face, px(x1 - x0 - 24.0));
            let tx = px((x0+x1)*0.5) - c.text_size(&label, face).0/2;
            match target {
                Hit::Bar(BarSpot::Save) => {
                    // The first button: it and the chevron's part after it are one.
                    let (_, m0, m1, ..) = buttons[n + 1];
                    save_button(&mut c, pill, (p(m0), p(top), p(m1), p(top + BAR_H)), &label, tx, face, k, lit, open_from);
                }
                // (Drawn with the save button.)
                Hit::Bar(BarSpot::SaveMore) => {}
                _ => {
                    // The one the keys are on is the accent's; one whose menu is open has the chosen tab's pill.
                    let focused = v.shortcut == Some(*target);
                    if focused {
                        c.pill(pill, look::ACCENT, 1.0);
                    } else if matches!(target, Hit::Bar(spot) if open_from == Some(*spot)) {
                        c.chosen_pill(pill);
                    } else {
                        plain_button(&mut c, pill);
                    }
                    c.text_mid(tx, px(top+BAR_H/2.), &label, face, if focused { look::ON_PRIMARY } else { look::TEXT_MAIN }, false);
                }
            }
        }
        if let Some(menu) = &bar.open {
            let mut places = place_bar(&mut c, bar, v.text, k, &g);
            places.spots = buttons
                .iter()
                .filter_map(|(target, x0, x1, _, top)| match target {
                    Hit::Bar(spot) => Some((*spot, *x0, *x1, *top)),
                    _ => None,
                })
                .collect();
            // The chevron's menu opens under the whole save button, as on the full bar.
            if let Some(save) = places.spots.iter().find(|s| s.0 == BarSpot::Save).map(|s| s.1) {
                if let Some(more) = places.spots.iter_mut().find(|s| s.0 == BarSpot::SaveMore) {
                    more.1 = save;
                }
            }
            draw_menu(&mut c, menu, &places, v.text, k, &mut hits);
        }
    } else if let Some(bar) = &v.bar {
        let places = place_bar(&mut c, bar, v.text, k, &g);
        draw_bar(&mut c, bar, &places, k, &mut hits);
        if g.dock {
            // The Tools link left of the lower line's buttons, where it fits.
            let lw = key_and_word_width(&mut c, tools, legend) as f32 / k;
            let room = places.spots.iter().filter(|s| s.3 == g.bar_top).map(|s| s.1).fold(w, f32::min) - BAR_GAP;
            if LIST_LEFT + lw <= room {
                key_and_word(&mut c, px(LIST_LEFT + 4.0), px(g.bar_top + BAR_H / 2.0), tools, legend, look::TEXT_SECOND);
                hits.shortcuts.push((link_hit, rect(LIST_LEFT, g.bar_top, LIST_LEFT + lw + 8.0, g.bar_top + BAR_H)));
            }
        }
        if let Some(menu) = &bar.open {
            draw_menu(&mut c, menu, &places, v.text, k, &mut hits);
        }
    }

    // The reset question over the middle of the box: lower glass with the border of glass, which lets nothing through.
    if let Some(q) = &v.question {
        let half = (w / 2.0 - 16.0).min(300.0);
        let (x0, y0, x1, y1) = (
            w / 2.0 - half,
            h / 2.0 - 110.0,
            w / 2.0 + half,
            h / 2.0 + 110.0,
        );
        let panel = (p(x0), p(y0), p(x1), p(y1));
        c.shade((0.0, 0.0, pw, ph), look::VEIL, look::VEIL, UNDER_DIALOG, UNDER_DIALOG);
        c.round_down(panel, p(RADIUS), look::GLASS_LOW, look::GLASS_LOW, 1.0, 1.0);
        c.glass_border(panel, p(RADIUS));
        c.text_mid(
            px(x0 + 28.0),
            px(y0 + 40.0),
            &q.title,
            font(22.0, true),
            look::TEXT_MAIN,
            false,
        );
        let mut at = px(y0 + 70.0);
        for line in wrapped(&mut c, &q.text, body, px(x1 - x0 - 56.0)) {
            let lh = c.text_size(&line, body).1;
            c.text_mid(px(x0 + 28.0), at + lh / 2, &line, body, look::TEXT_SECOND, false);
            at += lh + px(2.0);
        }
        let face = font(15.0, true);
        let mut x = x1 - 28.0;
        for (word, filled) in [(&q.no, false), (&q.yes, true)] {
            let bw = c.text_size(word, face).0 as f32 / k + 36.0;
            let (bx0, by0, by1) = (x - bw, y1 - 64.0, y1 - 28.0);
            let mid = px((by0 + by1) / 2.0);
            hits.answers.push((filled, rect(bx0, by0, x, by1)));
            // Yes is the first button; no, any other.
            let button = (p(bx0), p(by0), p(x), p(by1));
            if filled {
                c.first_button(button);
            } else {
                plain_button(&mut c, button);
            }
            c.text_mid(px(bx0 + 18.0), mid, word, face, if filled { look::ON_PRIMARY } else { look::TEXT_MAIN }, false);
            x = bx0 - 12.0;
        }
    }

    // The text box: a field, then the keyboard, over the middle of the box.
    if let Some(tb) = &v.text_box {
        hits.typing = true;
        let half = (w / 2.0 - 16.0).min(330.0);
        let (x0, y0, x1, y1) = (w / 2.0 - half, h / 2.0 - 200.0, w / 2.0 + half, h / 2.0 + 200.0);
        let panel = (p(x0), p(y0), p(x1), p(y1));
        c.shade((0.0, 0.0, pw, ph), look::VEIL, look::VEIL, UNDER_DIALOG, UNDER_DIALOG);
        c.round_down(panel, p(RADIUS), look::GLASS_LOW, look::GLASS_LOW, 1.0, 1.0);
        c.glass_border(panel, p(RADIUS));
        c.text_mid(px(x0 + 24.0), px(y0 + 32.0), &tb.title, font(21.0, true), look::TEXT_MAIN, false);
        // The field, with a caret.
        let (fx0, fy0, fx1, fy1) = (x0 + 24.0, y0 + 56.0, x1 - 24.0, y0 + 96.0);
        c.rim((p(fx0), p(fy0), p(fx1), p(fy1)), p(10.0), look::ACCENT, 1.0, 1.0);
        let face = font(17.0, false);
        let mut shown = format!("{}|", tb.text);
        let room = px(fx1 - fx0 - 28.0);
        while shown.chars().count() > 1 && c.text_size(&shown, face).0 > room {
            shown.remove(0);
        }
        c.text_mid(px(fx0 + 14.0), px((fy0 + fy1) / 2.0), &shown, face, look::TEXT_MAIN, false);
        // The keys: ten a line, the last line's five two wide. The one the pad is on is the accent's.
        let (kx0, ky0) = (x0 + 24.0, fy1 + 16.0);
        let kw = (x1 - x0 - 48.0) / 10.0;
        let kh = 38.0;
        let key_face = font(15.0, true);
        for (i, label) in tb.keys.iter().enumerate() {
            let (row, col, span) = if i < 50 { (i / 10, i % 10, 1.0) } else { (5, (i - 50) * 2, 2.0) };
            let bx0 = kx0 + col as f32 * kw + 2.0;
            let by0 = ky0 + row as f32 * (kh + 4.0);
            let (bx1, by1) = (bx0 + kw * span - 4.0, by0 + kh);
            hits.keys.push((i, rect(bx0, by0, bx1, by1)));
            let on = i == tb.at;
            let fill = if on { look::ACCENT } else { look::SELECTION };
            c.round_down((p(bx0), p(by0), p(bx1), p(by1)), p(8.0), fill, fill, 1.0, 1.0);
            let tw = c.text_size(label, key_face).0 as f32 / k;
            c.text_mid(px((bx0 + bx1) / 2.0 - tw / 2.0), px((by0 + by1) / 2.0), label, key_face, if on { look::ON_PRIMARY } else { look::TEXT_MAIN }, false);
        }
        let hy = ky0 + 6.0 * (kh + 4.0) + 14.0;
        for (n, line) in wrapped(&mut c, &tb.hint, body, px(x1 - x0 - 48.0)).into_iter().enumerate() {
            c.text_mid(px(x0 + 24.0), px(hy) + n as i32 * px(18.0), &line, body, look::TEXT_SECOND, false);
        }
    }
    Some((c, hits))
}

/// Whether a pixel is the box's ground, which the game may show through: the glass from its lighter top down to where that runs out
/// (`look::GLASS_TOP` to `look::GLASS`), and what lies within three of it. Nothing else the box is drawn with lies there (the test below
/// says so of each): the chosen row's fill does not, so it covers the game as the row picked always did.
fn ground(r: u8, g: u8, b: u8) -> bool {
    look::seen_through((r, g, b))
}

/// The menu painted for an output `width` x `height` as the overlay takes a painted picture:
/// its size and RGBA pixels, the ground `v.see` percent see-through; none if it does not fit.
/// Where its parts are is kept for clicks ([`hit_at`]).
pub fn paint(v: &MenuView, width: u32, height: u32) -> Option<(u32, u32, Vec<[u8; 4]>)> {
    let side = if !v.dock { 0 } else if v.dock_right { 2 } else { 1 };
    super::MENU_DOCK.store(side, std::sync::atomic::Ordering::Relaxed);
    let (picture, hits) = paint_scaled(v, (width, height), height.saturating_mul(v.scale)/100)?;
    keep_places(hits);
    Some(picture)
}

/// Whether the menu can be painted for an output `width` x `height` (`fruki-hle`'s
/// `look::show` asks at 1280x720 before it shows the menu). Unlike [`paint`] it leaves the
/// parts' places as they are: a click is tested against the box on screen, and a trial
/// at another size in between made the box's rows and tabs jump under the mouse.
pub fn fits(v: &MenuView, width: u32, height: u32) -> bool {
    paint_scaled(v, (width, height), height.saturating_mul(v.scale)/100).is_some()
}

/// [`paint`], the box laid out as for a picture `scale` lines high, with where its parts are.
fn paint_scaled(
    v: &MenuView,
    (width, height): (u32, u32),
    scale: u32,
) -> Option<((u32, u32, Vec<[u8; 4]>), Hits)> {
    let (c, mut hits) = render_in(v, scale, height)?;
    if c.width > width.max(1) || c.height > height.max(1) {
        // A picture smaller than the box (a small window): the box at the scale it fits.
        let fits = (scale as f32 * width as f32 / c.width as f32)
            .min(scale as f32 * height as f32 / c.height as f32) as u32;
        if fits < 200 || fits >= scale {
            return None;
        }
        return paint_scaled(v, (width, height), fits);
    }
    let ground_alpha = ((100 - u32::from(v.see.min(100))) * 255 / 100) as u8;
    let mut px = c.rgba(look::GLASS, 0xFF);
    if ground_alpha < 0xFF {
        for p in &mut px {
            if ground(p[0], p[1], p[2]) {
                p[3] = ground_alpha;
            }
        }
    }
    if let Some([x,y,right,bottom])=hits.window {
        // (Its corners are round, as the line around it is.)
        let round = 8.0 * c.width as f32 / BOX_W;
        for row in y..bottom.min(c.height){
            let from_end = ((row - y).min(bottom - 1 - row) as f32 + 0.5 - round).min(0.0);
            let inset = (round - (round * round - from_end * from_end).max(0.0).sqrt()).round() as u32;
            let offset=(row*c.width) as usize;
            for pixel in &mut px[offset+(x+inset) as usize..offset+(right-inset).min(c.width) as usize]{pixel[3]=0;}
        }
    }
    // The box's corners, round and smoothed. (The column stands against the screen's edges and has none.)
    if !v.dock {
        round_out(&mut px, (c.width, c.height), RADIUS * c.width as f32 / BOX_W);
    }
    // Where the overlay puts it: the menu's place (the middle unless moved, `super::middle_at`).
    hits.output = (width, height);
    hits.at = super::middle_at((c.width, c.height), (width, height));
    Some(((c.width, c.height, px), hits))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The game shows through the ground alone: through none of what lies on it, the chosen row's fill least of all.
    #[test]
    fn only_the_ground_lets_the_game_through() {
        let is = |c: Rgb| ground(c.0, c.1, c.2);
        assert!(is(look::GLASS) && is(look::GLASS_TOP) && is(mix(look::GLASS, look::GLASS_TOP, 0.5)));
        for (name, colour) in [
            ("the ground under a dialog", mix(look::GLASS, look::VEIL, UNDER_DIALOG)),
            ("its top under a dialog", mix(look::GLASS_TOP, look::VEIL, UNDER_DIALOG)),
            ("the chosen row under a dialog", mix(look::SELECTION, look::VEIL, UNDER_DIALOG)),
            ("the chosen row", look::SELECTION),
            ("lower glass", look::GLASS_LOW),
            ("a line", look::SEPARATOR),
            ("a track", look::TRACK),
            ("a control's outline", look::CONTROL_RIM),
            ("the accent", look::ACCENT),
            ("the accent, deeper", look::ACCENT_DEEP),
            ("the text", look::TEXT_MAIN),
            ("the quietest text", look::TEXT_THIRD),
            ("a tab under the mouse", mix(look::GLASS_TOP, look::PILL, HOVER)),
            ("the chosen tab", mix(look::GLASS, look::PILL, look::part(look::PILL_COVERS))),
        ] {
            assert!(!is(colour), "{name} {colour:?}");
        }
    }

    /// The note after "Reset all" says where the way back is, and that at its end: nothing of it may be cut, in the column least of all (the
    /// middle box has more room).
    #[test]
    fn the_note_after_a_reset_fits_the_column_in_every_language() {
        let mut c = Canvas::new(8, 8).unwrap();
        for height in [720, 1080, 1440, 2160] {
            let (k, ..) = layout(height);
            let (face, room) = (Face::ui(((14.0 * k).round() as u32).max(8), false), ((DOCK_W - 2.0 * LIST_LEFT) * k).round() as i32);
            for note in crate::panels::f1::base::core::i18n::in_every("look.reset_all.kept") {
                assert_eq!(cut(&mut c, note, face, room), note, "{height}: {} of {room}", c.text_width(note, face));
            }
        }
    }
}
