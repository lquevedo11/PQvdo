//! Who plays: the full-screen choice of a player profile at the start (`fruki_hle::profiles`).
//!
//! Shown by `fruki-motor run` before the title reads its storage, only when there is more than one
//! profile and `FRUKI_MOTOR_PROFILE` does not already name one (a restart from F1 keeps the
//! profile that way; F1's PROFILE menu comes back here). A dark screen, in the look of the
//! preparation's window (`preload_ui.rs`), with one round picture a profile in a row, the chosen one larger with a ring, its name under it.
//!
//! - Pad (any: XInput, PlayStation, generic): d-pad or left stick moves, the bottom face
//!   button (Cross, A) plays, the top one (Triangle, Y) renames, the left one (Square, X)
//!   deletes.
//! - Keyboard: Left and Right move, Enter plays, F2 renames, Delete deletes, Esc quits.
//! - Mouse: a click on a picture plays as that profile.
//!
//! Renaming is typed on the keyboard (Enter keeps the name, Esc leaves it). Deleting asks
//! first: the same button again deletes (the saves go to the Recycle Bin), any other step
//! keeps the profile. The first profile cannot be deleted (`profiles::remove`). The picture is
//! drawn into that window's canvas (the ground, the smooth circles and boxes), the text
//! by GDI on top: no manifest, no library.

use anyhow::Result;
use fruki_hle::profiles::{self, Profile};
use std::path::PathBuf;

/// Asks who plays, where there is a choice, before the game's program is started: that takes the player from `FRUKI_MOTOR_PROFILE` and asks nobody
/// itself. `false`: the player closed the choice and does not want to play.
#[cfg(windows)]
pub(crate) fn before_play(data: &std::path::Path) -> bool {
    let all = profiles::load(data);
    if !asks(&all, std::env::var("FRUKI_MOTOR_PROFILE").ok().as_deref()) {
        return true;
    }
    // (The screen goes when somebody is chosen: nothing of this process draws over it.)
    let _screen = LaunchGuard;
    let Some(profile) = window::launch(data, all) else {
        println!("profile        none chosen: quitting");
        return false;
    };
    println!("profile        {} ({})", profile.name, profile.id);
    // SAFETY: the start's own thread, before the game's program is started with this environment.
    unsafe { std::env::set_var("FRUKI_MOTOR_PROFILE", &profile.id) };
    true
}

/// Whether the player is asked: there is a choice, and nobody made it (`asked`: `FRUKI_MOTOR_PROFILE`).
fn asks(all: &[Profile], asked: Option<&str>) -> bool {
    let known = |id: &str| id == profiles::BENCHMARK || all.iter().any(|p| p.id == id);
    all.len() > 1 && !asked.is_some_and(|id| known(id.trim()))
}

/// `fruki profiles <data>`: the choice alone, for trying the screen.
pub(crate) fn preview(data: &std::path::Path) -> Result<()> {
    match window::pick(data, profiles::load(data)) {
        Some(profile) => println!("chosen: {} ({})", profile.name, profile.id),
        None => println!("closed without a choice"),
    }
    Ok(())
}

/// What the picker holds while it is open.
struct State {
    add: bool,
    data: PathBuf,
    profiles: Vec<Profile>,
    selected: usize,
    /// The name being typed while renaming.
    typing: Option<String>,
    /// Delete was pressed once on the chosen profile: the next press deletes it.
    deleting: bool,
    /// A line said under the pictures until the next step (a key of `fruki_core::i18n`).
    note: Option<&'static str>,
    /// A PlayStation pad is connected: its buttons' names are shown.
    playstation: bool,
    chosen: Option<usize>,
}

/// One step of the picker: what a key, a pad button or a click asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Down,
    Left,
    Right,
    Confirm,
    Rename,
    Delete,
    Back,
    Char(char),
    Erase,
}

fn key_step(key: u32, lparam: isize, typing: bool) -> Option<Step> {
    match key {
        0x28 if !typing => Some(Step::Down),
        0x25 if !typing => Some(Step::Left),
        0x27 if !typing => Some(Step::Right),
        0x0D => Some(Step::Confirm),
        0x1B => Some(Step::Back),
        0x71 if !typing => Some(Step::Rename),
        // WM_KEYDOWN sets bit 30 when the key was already down. Confirming a
        // deletion requires a fresh press, even if Windows repeats the key.
        0x2E if !typing && lparam & (1 << 30) == 0 => Some(Step::Delete),
        0x08 if typing => Some(Step::Erase),
        _ => None,
    }
}

/// What the window does after a step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum After {
    Stay,
    Play,
    Quit,
}

impl State {
    fn step(&mut self, step: Step) -> After {
        if let Some(name) = &mut self.typing {
            match step {
                Step::Char(c) if !c.is_control() && name.chars().count() < profiles::NAME_CHARS => {
                    name.push(c)
                }
                Step::Erase => {
                    name.pop();
                }
                Step::Confirm => {
                    let name = self.typing.take().unwrap_or_default();
                    let id = self.profiles[self.selected].id.clone();
                    if matches!(profiles::rename(&self.data, &id, &name), Ok(true)) {
                        self.profiles = profiles::load(&self.data);
                        self.selected = self.profiles.iter().position(|p| p.id == id).unwrap_or(0);
                    }
                }
                Step::Back => self.typing = None,
                _ => {}
            }
            return After::Stay;
        }
        self.note = None;
        if self.deleting {
            // Asked once: the same button deletes, anything else keeps the profile.
            self.deleting = false;
            if step == Step::Delete {
                self.delete_chosen();
            }
            return After::Stay;
        }
        if self.add {
            self.add = step == Step::Down;
            if step == Step::Right {
                self.selected = 0;
            } else if step == Step::Left {
                self.selected = self.profiles.len() - 1;
            }
            if step == Step::Confirm {
                if let Ok(Some(profile)) = profiles::add(&self.data) {
                    self.profiles.push(profile);
                    self.selected = self.profiles.len() - 1;
                } else {
                    self.note = Some("profiles.add_failed");
                }
            }
            return After::Stay;
        }
        let n = self.profiles.len();
        match step {
            Step::Down => self.add = !self.playstation && n < profiles::MOST,
            Step::Left if !self.playstation && self.selected == 0 && n < profiles::MOST => {
                self.add = true
            }
            Step::Left => self.selected = (self.selected + n - 1) % n,
            Step::Right if !self.playstation && self.selected + 1 == n && n < profiles::MOST => {
                self.add = true
            }
            Step::Right => self.selected = (self.selected + 1) % n,
            Step::Confirm => {
                self.chosen = Some(self.selected);
                return After::Play;
            }
            Step::Rename => self.typing = Some(self.profiles[self.selected].name.clone()),
            Step::Delete if self.profiles[self.selected].id == profiles::MAIN => {
                self.note = Some("profiles.delete_first")
            }
            Step::Delete => self.deleting = true,
            Step::Back => return After::Quit,
            Step::Char(_) | Step::Erase => {}
        }
        After::Stay
    }

    /// Deletes the chosen profile, and chooses the one now in its place.
    fn delete_chosen(&mut self) {
        let profile = self.profiles[self.selected].clone();
        match profiles::remove(&self.data, &profile.id) {
            Ok(_) => println!("profile        deleted: {} ({})", profile.name, profile.id),
            Err(e) => {
                println!(
                    "profile        not deleted: {} ({}): {e}",
                    profile.name, profile.id
                );
                self.note = Some("profiles.delete_failed");
            }
        }
        self.profiles = profiles::load(&self.data);
        self.selected = self.selected.min(self.profiles.len() - 1);
    }
}

/// The text of the hint line: the pad's button names when a pad is there, the keys always.
fn hint(playstation: bool, typing: bool, deleting: bool) -> String {
    let tr = fruki_core::i18n::text;
    if typing {
        return format!(
            "Enter  {}      Esc  {}",
            tr("profiles.keep_name"),
            tr("profiles.cancel")
        );
    }
    let (confirm, rename, delete, back) = if playstation {
        ("\u{D7}", "\u{25B3}", "\u{25A1}", "\u{25CB}")
    } else {
        ("A", "Y", "X", "B")
    };
    if deleting {
        return format!(
            "{delete} / Del  {}      {back} / Esc  {}",
            tr("profiles.delete"),
            tr("profiles.cancel")
        );
    }
    format!(
        "{confirm} / Enter  {}      {rename} / F2  {}      {delete} / Del  {}      Esc  {}",
        tr("profiles.play"),
        tr("profiles.rename"),
        tr("profiles.delete"),
        tr("profiles.quit")
    )
}

/// The first letter of a name, upper case, for its picture.
fn initial(name: &str) -> String {
    name.chars()
        .find(|c| c.is_alphanumeric())
        .map(|c| c.to_uppercase().collect())
        .unwrap_or_else(|| "?".into())
}

/// The pictures' colours (`Profile::colour`), red, green, blue: cold ones, each dark enough for the white letter on it.
const COLOURS: [(u8, u8, u8); profiles::COLOURS as usize] = [
    (36, 92, 146),
    (92, 84, 158),
    (38, 118, 134),
    (74, 100, 132),
    (60, 72, 148),
    (54, 126, 170),
    (116, 98, 146),
    (92, 104, 124),
];

/// Where the pictures are in a client area of `w` by `h` pixels at `scale` (pixels a unit of
/// 96 dots an inch): each one's centre and radius, the chosen one larger.
fn layout(w: i32, h: i32, scale: f32, n: usize, selected: usize) -> Vec<(i32, i32, i32)> {
    let gap = ((452.0 * scale) as i32).min((w - (60.0 * scale) as i32) / n.max(1) as i32);
    let small = (gap as f32 * 0.30) as i32;
    let large = (gap as f32 * 0.42) as i32;
    let y = h / 2;
    (0..n)
        .map(|i| {
            let x = w / 2 + (2 * i as i32 - (n as i32 - 1)) * gap / 2;
            (x, y, if i == selected { large } else { small })
        })
        .collect()
}

#[cfg(windows)]
mod avatar;
#[cfg(windows)]
mod scene;
#[cfg(windows)]
mod sound;
#[cfg(windows)]
pub(crate) struct LaunchGuard;
#[cfg(windows)]
impl Drop for LaunchGuard {
    fn drop(&mut self) {
        window::close();
    }
}

#[cfg(windows)]
mod window {
    use super::sound::{self, Cue};
    use crate::preload_ui::window::{Canvas, Rgb, THEME, col, font_of, icons, wide};
    use super::{After, State, Step, avatar, hint, initial, key_step, scene};
    use fruki_gpu::overlay::perf::STARTUP_PRESENT;
    use fruki_hle::profiles::Profile;
    use std::cell::RefCell;
    use std::path::Path;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
    use std::sync::mpsc;
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
    use windows_sys::Win32::Graphics::Gdi::{
        BeginPaint, BitBlt, DeleteObject, DrawTextW, EndPaint, HDC, InvalidateRect, PAINTSTRUCT,
        SRCCOPY, SelectObject, SetTextCharacterExtra, SetTextColor,
    };
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW,
        GetClientRect, GetMessageW, GetSystemMetrics, IDC_ARROW, KillTimer, LoadCursorW,
        MSG, PostMessageW, PostQuitMessage, RegisterClassExW, SM_CXSCREEN, SM_CYSCREEN, SW_SHOW,
        SetForegroundWindow, SetTimer, ShowWindow, TranslateMessage, WM_APP, WM_CHAR, WM_CLOSE,
        WM_DESTROY, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONUP, WM_PAINT, WM_RBUTTONUP, WM_TIMER,
        WNDCLASSEXW, WS_POPUP,
    };

    const DT_CENTER: u32 = 0x1;
    const DT_VCENTER: u32 = 0x4;
    const DT_SINGLELINE: u32 = 0x20;
    const DT_NOPREFIX: u32 = 0x800;
    const DT_END_ELLIPSIS: u32 = 0x8000;
    /// A pad's step, sent to the window by the pad thread: `wparam` is the step.
    const PAD_STEP: u32 = WM_APP + 1;

    static STATE: Mutex<Option<State>> = Mutex::new(None);
    static OPEN: AtomicBool = AtomicBool::new(false);
    static WINDOW: AtomicIsize = AtomicIsize::new(0);
    /// The caret of the name being typed is shown (it blinks on the timer).
    static CARET: AtomicBool = AtomicBool::new(true);

    fn state() -> std::sync::MutexGuard<'static, Option<State>> {
        STATE.lock().unwrap_or_else(|e| e.into_inner())
    }

    thread_local! {
        static CHOICE: RefCell<Option<mpsc::Sender<Option<Profile>>>> = const { RefCell::new(None) };
        static SOUND: RefCell<Option<mpsc::Sender<Cue>>> = const { RefCell::new(None) };
        static SCENE: RefCell<scene::Scene> = RefCell::new(scene::Scene::default());
    }
    fn cue(c: Cue) {
        SOUND.with_borrow(|tx| {
            if let Some(tx) = tx {
                let _ = tx.send(c);
            }
        });
    }

    pub(super) fn close() {
        let hwnd = WINDOW.load(Ordering::Acquire);
        if hwnd != 0 {
            // SAFETY: the picker thread owns the window and processes its close message.
            unsafe {
                PostMessageW(hwnd as HWND, WM_CLOSE, 0, 0);
            }
        }
    }

    pub(super) fn launch(data: &Path, profiles: Vec<Profile>) -> Option<Profile> {
        let data = data.to_owned();
        let (tx, rx) = mpsc::channel();
        STARTUP_PRESENT.store(false, Ordering::Release);
        std::thread::Builder::new()
            .name("profile launch".into())
            .spawn(move || {
                CHOICE.replace(Some(tx.clone()));
                let result = pick(&data, profiles);
                let _ = tx.send(result);
            })
            .ok()?;
        rx.recv().ok().flatten()
    }

    static DIALOG: AtomicBool = AtomicBool::new(false);

    fn choose_picture(hwnd: HWND) {
        let Some((data, id)) = state()
            .as_ref()
            .filter(|s| s.typing.is_none() && !s.deleting)
            .map(|s| (s.data.clone(), s.profiles[s.selected].id.clone()))
        else {
            return;
        };
        if DIALOG.swap(true, Ordering::AcqRel) {
            return;
        }
        // Never hold the state lock across a native dialog's nested message loop.
        let result = avatar::choose(hwnd, &data, &id);
        if result == Ok(true) {
            SCENE.with_borrow_mut(|scene| scene.clear_images());
        }
        if let Some(s) = state().as_mut() {
            s.note = result.err().map(|_| "profiles.picture_failed");
        }
        DIALOG.store(false, Ordering::Release);
    }

    /// `what` in the box `r`, `size` pixels high (12 at least: less is not read), its letters `apart` pixels further from each other than the face has them.
    #[allow(clippy::too_many_arguments)]
    fn text(c: &Canvas, what: &str, mut r: RECT, size: f32, bold: bool, colour: Rgb, centered: bool, apart: f32) {
        // SAFETY: the canvas's device context is there as long as it is; the text ends in a nought and outlives the call; the font is selected
        // out before it is deleted.
        unsafe {
            let (dc, font) = (c.dc(), font_of(size.max(12.) as i32, bold, what));
            let old = SelectObject(dc, font);
            SetTextColor(dc, col(colour));
            SetTextCharacterExtra(dc, apart.round() as i32);
            let w = wide(what);
            let place = if centered { DT_CENTER } else { 0 };
            DrawTextW(dc, w.as_ptr(), -1, &mut r, place | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS);
            SetTextCharacterExtra(dc, 0);
            SelectObject(dc, old);
            DeleteObject(font);
        }
    }

    /// # Safety
    /// `dc` is the window's device context, `client` its client area.
    unsafe fn paint(dc: HDC, client: &RECT) {
        SCENE.with_borrow_mut(|scene| unsafe {
            let t = scene.time();
            render(dc, client, scene, t, None);
        });
    }

    unsafe fn render(
        dc: HDC,
        client: &RECT,
        scene: &mut scene::Scene,
        t: f32,
        capture: Option<&mut Vec<u32>>,
    ) {
        let (w, h) = (client.right.max(1), client.bottom.max(1));
        let guard = state();
        let Some(s) = guard.as_ref() else { return };
        let Some(mut canvas) = Canvas::new(w, h) else { return };
        let c = &mut canvas;
        let intro = scene.draw(c.pixels(), w as usize, h as usize, s, t);
        let places = &scene.places;
        let sc = scene::scale(w, h);
        let px = |v: f32| (v * sc).round() as i32;
        let draw = |c: &Canvas, what: &str, r: RECT, size: f32, bold: bool, colour: Rgb| {
            text(c, what, r, size * sc, bold, colour, true, 0.)
        };
        // A box with round corners (its middle, half its width and height): filled, or only its outline.
        let shape = |c: &mut Canvas, [x, y, wide, high]: [i32; 4], radius: f32, line: Option<f32>, colour: Rgb| {
            let at = [x - wide, y - high, x + wide, y + high].map(|v| v as f32);
            c.round(at, radius * sc, line.map(|v| (v * sc).max(1.)), |_, _| colour)
        };
        let line = |cy: i32, height: i32| RECT {
            left: 0,
            top: cy - height / 2,
            right: w,
            bottom: cy + height / 2,
        };
        let around = |x: i32, y: i32, r: i32| RECT {
            left: x - r,
            top: y - r,
            right: x + r,
            bottom: y + r,
        };
        // Whose screen it is: the name, as at the top of the preparation's window.
        let (left, head) = (w / 22, h / 13);
        let (sign, high) = ([left, head - px(15.)], px(30.));
        let [x, y] = sign.map(|v| v as f32);
        c.brand_name((x, y), high as f32);
        if let Some(start) = scene.launch {
            let (x, y, r) = places[s.selected];
            let name = &s.profiles[s.selected].name;
            if !scene.photo(s.selected) {
                draw(c, &initial(name), around(x, y, r), r as f32 / sc * 0.8, true, THEME.white);
            }
            let shift = px(36. * (1. - (t - start) / 0.52).max(0.));
            draw(c, name, line(y + r + px(68.) + shift, px(62.)), 32., true, THEME.white);
            let what = fruki_core::i18n::text("profiles.launching");
            draw(c, what, line(y + r + px(116.) + shift, px(50.)), 20., false, THEME.text);
        } else {
            let tr = fruki_core::i18n::text;
            let shift = px((1. - intro) * 18.);
            let still = s.typing.is_none() && !s.deleting;
            if !s.playstation {
                let (left, gap, add) = scene::metro_row(w, h, s.profiles.len());
                let title = RECT { left, right: w - left, ..line(h * 20 / 100 + shift, px(100.)) };
                text(c, tr("profiles.xbox_title"), title, 56. * sc, true, THEME.white, false, -sc);
                if still && s.profiles.len() < fruki_hle::profiles::MOST {
                    let y = h * 54 / 100;
                    let r = (gap / 7).min(px(42.));
                    if s.add {
                        let (wide, high) = (gap * 3 / 10, px(98.));
                        shape(c, [add, y, wide, high], 16., None, THEME.ring);
                        shape(c, [add, y, wide + px(4.), high + px(4.)], 20., Some(2.), THEME.accent);
                    }
                    let (rim, sign) = if s.add { (THEME.accent, THEME.white) } else { (THEME.rim, THEME.text) };
                    shape(c, [add, y - px(20.), r, r], 42., Some(2.), rim);
                    shape(c, [add, y - px(20.), r / 2, px(1.5)], 0., None, sign);
                    shape(c, [add, y - px(20.), px(1.5), r / 2], 0., None, sign);
                    let what = tr("profiles.add_new").trim_start_matches('+').trim();
                    let room = gap * 3 / 10 - px(8.);
                    let at = RECT { left: add - room, right: add + room, ..line(y + px(52.), px(48.)) };
                    draw(c, what, at, 18f32.min(gap as f32 / sc * 0.09), true, sign);
                }
            } else {
                draw(c, tr("profiles.welcome"), line(h / 10 + shift, px(48.)), 24., false, THEME.text);
                let title = line(h * 17 / 100 + shift, px(94.));
                text(c, tr("profiles.title"), title, 56. * sc, true, THEME.white, true, -sc);
            }
            let gap = if s.playstation {
                places.get(1).map_or(w / 2, |p| p.0 - places[0].0)
            } else {
                scene::metro_row(w, h, s.profiles.len()).1
            };
            for (i, (profile, &(x, y, radius))) in s.profiles.iter().zip(places).enumerate() {
                let on = i == s.selected;
                let focus = scene.focus(i);
                if !scene.photo(i) {
                    draw(c, &initial(&profile.name), around(x, y, radius), radius as f32 / sc * 0.8, true, THEME.white);
                }
                let half = (gap / 2 - px(14.)).max(1);
                let top = if s.playstation {
                    y + radius + px(17.)
                } else {
                    y + gap * 63 / 100 - px(30.)
                };
                let name = RECT {
                    left: x - half,
                    top,
                    right: x + half,
                    bottom: top + px(60.),
                };
                match (&s.typing, on) {
                    (Some(typed), true) => {
                        let caret = if CARET.load(Ordering::Relaxed) {
                            "|"
                        } else {
                            " "
                        };
                        draw(c, &format!("{typed}{caret}"), name, 24., true, THEME.white);
                        shape(c, [x, name.bottom - px(6.), half - px(14.), px(1.).max(1)], 0., None, THEME.accent);
                    }
                    _ => draw(
                        c,
                        &profile.name,
                        name,
                        (if s.playstation { 26. + 6. * focus } else { 22. + 4. * focus })
                            .min(gap as f32 / sc * 0.12),
                        on,
                        if on { THEME.white } else { THEME.text },
                    ),
                }
            }
            let note = line(h * 81 / 100, px(44.));
            if s.typing.is_some() {
                draw(c, tr("profiles.type_name"), note, 18., false, THEME.text);
            } else if s.deleting {
                let ask = tr("profiles.delete_ask").replace("{name}", &s.profiles[s.selected].name);
                draw(c, &ask, note, 20., true, THEME.warn);
            } else if let Some(key) = s.note {
                draw(c, tr(key), note, 18., false, THEME.warn);
            }
            if still {
                // (As large as where a click changes the picture: `proc`.)
                let y = h * 87 / 100;
                shape(c, [w / 2, y, px(170.), px(20.)], 20., Some(1.), THEME.rim);
                let what = format!("↑ / F3    {}", tr("profiles.picture"));
                draw(c, &what, line(y, px(38.)), 16., true, THEME.white);
            }
            if !s.playstation && still {
                let keys = [
                    ("A", tr(if s.add { "profiles.add_new" } else { "profiles.play" }), "Enter"),
                    ("B", tr(if s.add { "profiles.cancel" } else { "profiles.quit" }), "Esc"),
                    ("X", tr("profiles.delete"), "Del"),
                    ("Y", tr("profiles.rename"), "F2"),
                ];
                for (i, (key, label, shortcut)) in keys.into_iter().take(if s.add { 2 } else { 4 }).enumerate() {
                    let (cx, cy) = (left + px(18. + i as f32 * 270.), h * 93 / 100);
                    shape(c, [cx, cy, px(18.), px(16.)], 8., None, THEME.ink);
                    shape(c, [cx, cy, px(18.), px(16.)], 8., Some(1.), THEME.rim);
                    draw(c, key, around(cx, cy, px(18.)), 16., true, THEME.white);
                    let at = RECT {
                        left: cx + px(30.),
                        right: cx + px(246.),
                        ..line(cy, px(48.))
                    };
                    let what = format!("{}  /  {shortcut}", label.trim_start_matches('+').trim());
                    text(c, &what, at, 16. * sc, false, THEME.text, false, 0.);
                }
            } else {
                let what = hint(s.playstation, s.typing.is_some(), s.deleting);
                draw(c, &what, line(h * 93 / 100, px(50.)), 18., false, THEME.text);
            }
        }
        if intro < 1. {
            let opacity = (intro * 256.) as u32;
            for p in c.pixels() {
                *p = (((*p & 0xff00ff) * opacity >> 8) & 0xff00ff)
                    | (((*p & 0xff00) * opacity >> 8) & 0xff00);
            }
        }
        if let Some(out) = capture {
            out.extend_from_slice(c.pixels());
        }
        if !dc.is_null() {
            // SAFETY: the caller's device context, and the canvas's, which is as large as the client area.
            unsafe { BitBlt(dc, 0, 0, w, h, c.dc(), 0, 0, SRCCOPY) };
        }
    }

    #[cfg(test)]
    static TEST_WINDOW: Mutex<()> = Mutex::new(());

    #[test]
    fn controller_messages_launch_once_and_wait_for_present() {
        let _lock = TEST_WINDOW.lock().unwrap();
        let profiles = ["One", "Two"].map(|name| Profile {
            id: name.into(),
            name: name.into(),
            colour: 0,
        });
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(launch(&std::env::temp_dir(), profiles.to_vec()));
        });
        let wait = |open: bool| {
            let start = std::time::Instant::now();
            while (WINDOW.load(Ordering::Acquire) != 0) != open {
                assert!(start.elapsed().as_secs() < 5);
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        };
        wait(true);
        let hwnd = WINDOW.load(Ordering::Acquire) as HWND;
        for step in [1, 2, 0, 2] {
            // SAFETY: the hidden test window receives the same messages as the polling thread.
            assert_ne!(unsafe { PostMessageW(hwnd, PAD_STEP, step, 0) }, 0);
        }
        let chosen = rx
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap()
            .unwrap();
        assert_eq!(chosen.name, "Two");
        std::thread::sleep(std::time::Duration::from_millis(650));
        assert_eq!(state().as_ref().unwrap().selected, 1);
        STARTUP_PRESENT.store(true, Ordering::Release);
        wait(false);
        STARTUP_PRESENT.store(false, Ordering::Release);
    }

    /// How long a frame takes to draw at big window sizes (`--ignored --nocapture`).
    #[test]
    #[ignore]
    fn picker_frame_time() {
        let _lock = TEST_WINDOW.lock().unwrap();
        let data = std::env::temp_dir().join(format!("fruki-picker-time-{}", std::process::id()));
        let profiles = ["main", "p2", "p3", "p4"]
            .into_iter()
            .enumerate()
            .map(|(i, id)| Profile {
                id: id.into(),
                name: format!("Player {}", i + 1),
                colour: i as u8,
            })
            .collect();
        *state() = Some(State {
            data,
            profiles,
            selected: 1,
            typing: None,
            deleting: false,
            note: None,
            playstation: true,
            add: false,
            chosen: None,
        });
        for (w, h) in [(1920, 1080), (2560, 1440), (3840, 2160)] {
            let mut scene = scene::Scene::default();
            let client = RECT {
                left: 0,
                top: 0,
                right: w,
                bottom: h,
            };
            let mut draw_only = std::time::Duration::ZERO;
            let start = std::time::Instant::now();
            for i in 0..40 {
                let t = 1. + i as f32 / 60.;
                let d = std::time::Instant::now();
                let mut px = vec![0u32; (w * h) as usize];
                scene.draw(
                    &mut px,
                    w as usize,
                    h as usize,
                    state().as_ref().unwrap(),
                    t,
                );
                draw_only += d.elapsed();
                unsafe { render(std::ptr::null_mut(), &client, &mut scene, t, None) };
            }
            let whole = start.elapsed() - draw_only;
            println!(
                "{w}x{h}: whole frame {:.1} ms, scene draw {:.1} ms",
                whole.as_secs_f64() * 25.0,
                draw_only.as_secs_f64() * 25.0
            );
        }
    }

    #[test]
    fn another_pad_changes_the_layout_and_back_again() {
        let mut s = State {
            data: std::env::temp_dir().join("fruki-theme-test"),
            profiles: vec![Profile {
                id: "main".into(),
                name: "Player 1".into(),
                colour: 0,
            }],
            selected: 0,
            typing: None,
            deleting: false,
            note: None,
            playstation: true,
            add: false,
            chosen: None,
        };
        let mut scene = scene::Scene::default();
        let mut pixels = vec![0; 640 * 360];
        scene.draw(&mut pixels, 640, 360, &s, 1.);
        let original = pixels.clone();
        let places = scene.places.clone();
        s.playstation = false;
        scene.draw(&mut pixels, 640, 360, &s, 1.);
        assert_eq!(scene.places.len(), places.len());
        assert_ne!(original, pixels);
        assert_ne!(hint(true, false, false), hint(false, false, false));
        s.playstation = true;
        scene.draw(&mut pixels, 640, 360, &s, 1.);
        assert_eq!(pixels, original);
    }

    /// `FRUKI_MOTOR_PICKER_PICTURES=<folder>`: the choice as it looks in its states, as PNG files, drawn into no window.
    #[test]
    #[ignore = "writes pictures, and changes the language of the whole process: run alone, with FRUKI_MOTOR_PICKER_PICTURES"]
    fn pictures_of_the_choice() {
        let Some(folder) = std::env::var_os("FRUKI_MOTOR_PICKER_PICTURES").map(std::path::PathBuf::from) else { return };
        let _lock = TEST_WINDOW.lock().unwrap();
        std::fs::create_dir_all(&folder).unwrap();
        let picture = |name: &str, tag: &str, [w, h]: [i32; 2], n: usize, launch: bool, change: &dyn Fn(&mut State)| {
            fruki_core::i18n::set_language(Some(tag));
            let names = ["Player 1", "Lucía", "Алексей", "玩家四", "WWWWWWWWWWWWWWWW", "Player 6", "Player 7", "Player 8"];
            let profiles = (0..n).map(|i| Profile { id: if i == 0 { "main".into() } else { format!("p{}", i + 1) }, name: names[i].into(), colour: i as u8 });
            let mut s = State {
                data: folder.join("none"),
                profiles: profiles.collect(),
                selected: 1,
                typing: None,
                deleting: false,
                note: None,
                playstation: false,
                add: false,
                chosen: None,
            };
            change(&mut s);
            *state() = Some(s);
            let mut scene = scene::Scene::default();
            let client = RECT { left: 0, top: 0, right: w, bottom: h };
            // SAFETY: into no device context.
            let mut draw = |scene: &mut scene::Scene, t: f32, out: &mut Vec<u32>| unsafe { render(std::ptr::null_mut(), &client, scene, t, Some(out)) };
            let mut frame = Vec::new();
            draw(&mut scene, 1., &mut frame);
            scene.launch = launch.then_some(1.);
            frame.clear();
            draw(&mut scene, 2., &mut frame);
            let rgb: Vec<u8> = frame.iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8]).collect();
            crate::preload_ui::demo::png(&folder.join(format!("{name}-{tag}-{h}.png")), [w as u32, h as u32], &rgb);
            state().take();
        };
        let hd = [1920, 1080];
        for tag in ["en", "es", "de", "ru", "zh-CN"] {
            picture("keys", tag, hd, 4, false, &|_| {});
            picture("ps", tag, hd, 3, false, &|s| s.playstation = true);
        }
        picture("add", "es", hd, 3, false, &|s| s.add = true);
        picture("delete", "es", hd, 4, false, &|s| s.deleting = true);
        picture("name", "es", hd, 4, false, &|s| s.typing = Some("Lucía".into()));
        picture("note", "es", hd, 6, false, &|s| (s.selected, s.note) = (4, Some("profiles.delete_first")));
        picture("eight", "es", hd, 8, false, &|s| s.selected = 4);
        picture("ps-eight", "es", hd, 8, false, &|s| (s.playstation, s.selected) = (true, 4));
        picture("launch", "es", hd, 4, true, &|_| {});
        for size in [[1280, 720], [3440, 1440], [3840, 2160]] {
            picture("keys", "es", size, 5, false, &|s| s.selected = 4);
        }
    }

    #[test]
    fn animated_picker_frames() {
        let _lock = TEST_WINDOW.lock().unwrap();
        use std::io::Write;
        let data = std::env::temp_dir().join(format!("fruki-picker-scene-{}", std::process::id()));
        let profiles = [
            ("main", "Player 1", 3),
            ("p2", "Player 2", 0),
            ("p3", "Player 3", 4),
            ("p4", "Player 4", 1),
        ]
        .into_iter()
        .map(|(id, name, colour)| Profile {
            id: id.into(),
            name: name.into(),
            colour,
        })
        .collect();
        *state() = Some(State {
            data,
            profiles,
            selected: 1,
            typing: None,
            deleting: false,
            note: None,
            playstation: std::env::var_os("FRUKI_MOTOR_XBOX_PREVIEW").is_none(),
            add: false,
            chosen: None,
        });
        let mut scene = scene::Scene::default();
        let mut output = std::env::var_os("FRUKI_MOTOR_PICKER_FRAMES")
            .map(|p| std::io::BufWriter::new(std::fs::File::create(p).unwrap()));
        let client = RECT {
            left: 0,
            top: 0,
            right: 1280,
            bottom: 720,
        };
        let mut frame = Vec::new();
        let mut first = 0;
        let mut audio = std::env::var_os("FRUKI_MOTOR_PICKER_FRAMES").map(|p| {
            std::io::BufWriter::new(
                std::fs::File::create(std::path::PathBuf::from(p).with_extension("pcm")).unwrap(),
            )
        });
        let xbox = !state().as_ref().unwrap().playstation;
        let mut mix = sound::Mix::default();
        for i in 0..if output.is_some() { 225 } else { 6 } {
            let time = if output.is_some() {
                i as f32 / 30.
            } else {
                [0., 0.8, 0.84, 1.5, 2., 3.][i]
            };
            if i == if output.is_some() { 47 } else { 2 } {
                state().as_mut().unwrap().selected = 2;
            }
            if i == 86 {
                state().as_mut().unwrap().selected = 0;
            }
            if i == 119 {
                state().as_mut().unwrap().selected = 1;
            }
            if matches!(i, 47 | 86 | 119) {
                mix.cue(if xbox { Cue::XboxMove } else { Cue::Move });
            }
            if i == if output.is_some() { 146 } else { 4 } {
                scene.launch = Some(time);
                mix.cue(if xbox { Cue::XboxSelect } else { Cue::Select });
            }
            for j in 0..800 {
                let sample = mix.sample();
                assert!(sample.unsigned_abs() < 32767);
                if let Some(f) = audio.as_mut() {
                    let fade = ((225 * 800 - i * 800 - j) as f32 / 3600.).min(1.);
                    f.write_all(&((sample as f32 * fade) as i16).to_le_bytes())
                        .unwrap();
                }
            }
            frame.clear();
            unsafe {
                render(
                    std::ptr::null_mut(),
                    &client,
                    &mut scene,
                    time,
                    Some(&mut frame),
                );
            }
            assert_eq!(frame.len(), 1280 * 720);
            if let Some(f) = output.as_mut() {
                // SAFETY: contiguous initialized BGRA data, only read during write_all.
                f.write_all(unsafe {
                    std::slice::from_raw_parts(frame.as_ptr().cast(), frame.len() * 4)
                })
                .unwrap();
            } else {
                if i == 0 {
                    assert!(frame.iter().all(|&p| p == 0));
                }
                if i == 1 {
                    first = scene.places[1].2;
                    assert!(first > scene.places[2].2);
                }
                if i == 2 {
                    assert!(scene.places[1].2 < first && scene.focus(1) > 0.);
                }
                if i == 5 {
                    assert_eq!(scene.places[2].0, 640);
                    assert_eq!(scene.places[1].2, 0);
                }
                if i == 3 {
                    assert!(scene.places[2].2 > scene.places[1].2);
                }
            }
        }
        state().take();
    }

    /// Takes a step and does what follows: draws again, plays or quits.
    unsafe fn take(hwnd: HWND, step: Step) {
        let after = state().as_mut().map_or(After::Quit, |s| {
            let old = (s.selected, s.add);
            let after = s.step(step);
            if old != (s.selected, s.add) {
                cue(if s.playstation {
                    Cue::Move
                } else {
                    Cue::XboxMove
                });
            }
            after
        });
        CARET.store(true, Ordering::Relaxed);
        unsafe {
            match after {
                After::Stay => {
                    InvalidateRect(hwnd, std::ptr::null(), 0);
                }
                After::Play => {
                    cue(if state().as_ref().is_some_and(|s| s.playstation) {
                        Cue::Select
                    } else {
                        Cue::XboxSelect
                    });
                    OPEN.store(false, Ordering::Release);
                    if let Some(tx) = CHOICE.take() {
                        SCENE.with_borrow_mut(|sc| sc.launch = Some(sc.time()));
                        let selected = state().as_ref().map(|s| s.profiles[s.selected].clone());
                        if tx.send(selected).is_ok() {
                            return;
                        }
                    }
                    DestroyWindow(hwnd);
                }
                After::Quit => {
                    DestroyWindow(hwnd);
                }
            }
        }
    }

    unsafe extern "system" fn proc(
        hwnd: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        unsafe {
            match message {
                WM_KEYDOWN | WM_CHAR | WM_LBUTTONUP | WM_RBUTTONUP | PAD_STEP
                    if SCENE.with_borrow(|s| s.launch.is_some()) =>
                {
                    if message == WM_KEYDOWN && wparam == 27 {
                        DestroyWindow(hwnd);
                    }
                    return 0;
                }
                WM_ERASEBKGND => return 1,
                WM_PAINT => {
                    let mut ps: PAINTSTRUCT = std::mem::zeroed();
                    let dc = BeginPaint(hwnd, &mut ps);
                    let mut client: RECT = std::mem::zeroed();
                    GetClientRect(hwnd, &mut client);
                    paint(dc, &client);
                    EndPaint(hwnd, &ps);
                    return 0;
                }
                WM_TIMER if wparam == 2 => {
                    if let Some(elapsed) =
                        SCENE.with_borrow(|sc| sc.launch.map(|start| sc.time() - start))
                    {
                        if elapsed > 0.55 && STARTUP_PRESENT.load(Ordering::Acquire) {
                            DestroyWindow(hwnd);
                            return 0;
                        }
                        // Cover the game's empty window without obscuring setup dialogs or other apps.
                        use windows_sys::Win32::UI::WindowsAndMessaging::*;
                        let fg = GetForegroundWindow();
                        if !fg.is_null() && fg != hwnd {
                            let mut pid = 0;
                            GetWindowThreadProcessId(fg, &mut pid);
                            let mut class = [0u16; 32];
                            let len = GetClassNameW(fg, class.as_mut_ptr(), 32);
                            if pid == std::process::id()
                                && class[..len as usize]
                                    .iter()
                                    .copied()
                                    .eq("fruki".encode_utf16())
                                && GetWindow(fg, GW_HWNDPREV) != hwnd
                            {
                                SetWindowPos(
                                    hwnd,
                                    HWND_TOP,
                                    0,
                                    0,
                                    0,
                                    0,
                                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                                );
                            }
                        }
                    }
                    if !DIALOG.load(Ordering::Acquire) {
                        InvalidateRect(hwnd, std::ptr::null(), 0);
                    }
                    return 0;
                }
                WM_TIMER => {
                    if state().as_ref().is_some_and(|s| s.typing.is_some()) {
                        CARET.fetch_xor(true, Ordering::Relaxed);
                        InvalidateRect(hwnd, std::ptr::null(), 0);
                    }
                    return 0;
                }
                WM_KEYDOWN if wparam == 0x26 && state().as_ref().is_some_and(|s| s.add) => {
                    take(hwnd, Step::Back);
                    return 0;
                }
                WM_KEYDOWN if wparam == 0x0D && lparam & (1 << 30) != 0 => return 0,
                WM_KEYDOWN if wparam == 0x72 && lparam & (1 << 30) == 0 => {
                    choose_picture(hwnd);
                    return 0;
                }
                WM_KEYDOWN => {
                    let typing = state().as_ref().is_some_and(|s| s.typing.is_some());
                    if let Some(step) = key_step(wparam as u32, lparam, typing) {
                        take(hwnd, step);
                    }
                    return 0;
                }
                WM_CHAR => {
                    if let Some(c) = char::from_u32(wparam as u32).filter(|c| !c.is_control()) {
                        take(hwnd, Step::Char(c));
                    }
                    return 0;
                }
                PAD_STEP if DIALOG.load(Ordering::Acquire) => return 0,
                PAD_STEP
                    if (wparam == 7 || wparam == 4) && state().as_ref().is_some_and(|s| s.add) =>
                {
                    take(hwnd, Step::Back);
                    return 0;
                }
                PAD_STEP if wparam == 7 => {
                    choose_picture(hwnd);
                    return 0;
                }
                PAD_STEP => {
                    let typing = state().as_ref().is_some_and(|s| s.typing.is_some());
                    let deleting = state().as_ref().is_some_and(|s| s.deleting);
                    let step = match wparam {
                        0 => Some(Step::Left),
                        1 => Some(Step::Right),
                        2 => Some(Step::Confirm),
                        3 => Some(Step::Rename),
                        // The pad's back button leaves a rename or a delete; it does not quit the base.
                        4 if typing
                            || deleting
                            || state().as_ref().is_some_and(|s| !s.playstation) =>
                        {
                            Some(Step::Back)
                        }
                        6 => Some(Step::Delete),
                        8 => Some(Step::Down),
                        _ => None,
                    };
                    // While a name is typed the pad only keeps or leaves it.
                    if let Some(step) =
                        step.filter(|s| !typing || matches!(s, Step::Confirm | Step::Back))
                    {
                        take(hwnd, step);
                    } else if wparam == 5 {
                        // The pads changed (a PlayStation pad came or went): the hint's names.
                        InvalidateRect(hwnd, std::ptr::null(), 0);
                    }
                    return 0;
                }
                WM_LBUTTONUP | WM_RBUTTONUP => {
                    let (x, y) = (
                        (lparam & 0xFFFF) as i16 as i32,
                        (lparam >> 16 & 0xFFFF) as i16 as i32,
                    );
                    let mut client: RECT = std::mem::zeroed();
                    GetClientRect(hwnd, &mut client);
                    let sc = scene::scale(client.right, client.bottom);
                    if message == WM_LBUTTONUP
                        && (y - client.bottom * 54 / 100).abs() < (98. * sc) as i32
                        && state().as_ref().is_some_and(|s| {
                            let (_, gap, add) =
                                scene::metro_row(client.right, client.bottom, s.profiles.len());
                            (x - add).abs() <= gap * 3 / 10
                                && !s.playstation
                                && !s.deleting
                                && s.typing.is_none()
                                && s.profiles.len() < fruki_hle::profiles::MOST
                        })
                    {
                        take(hwnd, Step::Down);
                        take(hwnd, Step::Confirm);
                        return 0;
                    }
                    if (x - client.right / 2).abs() < (170. * sc) as i32
                        && (y - client.bottom * 87 / 100).abs() < (20. * sc) as i32
                    {
                        choose_picture(hwnd);
                        return 0;
                    }
                    let hit = state().as_mut().and_then(|s| {
                        if s.typing.is_some() || s.deleting {
                            return None;
                        }
                        let places = SCENE.with_borrow(|scene| scene.places.clone());
                        let at = places.iter().position(|&(cx, cy, r)| {
                            if s.playstation {
                                (x - cx).pow(2) + (y - cy).pow(2) <= r * r
                            } else {
                                let gap =
                                    scene::metro_row(client.right, client.bottom, s.profiles.len())
                                        .1;
                                (x - cx).abs() < gap / 2
                                    && (y - cy - gap / 6).abs() < gap * 68 / 100
                            }
                        })?;
                        s.add = false;
                        s.selected = at;
                        Some(at)
                    });
                    if hit.is_some() {
                        if message == WM_RBUTTONUP {
                            choose_picture(hwnd);
                        } else {
                            take(hwnd, Step::Confirm);
                        }
                    }
                    return 0;
                }
                WM_CLOSE => {
                    DestroyWindow(hwnd);
                    return 0;
                }
                WM_DESTROY => {
                    KillTimer(hwnd, 1);
                    KillTimer(hwnd, 2);
                    OPEN.store(false, Ordering::Release);
                    PostQuitMessage(0);
                    return 0;
                }
                _ => {}
            }
            DefWindowProcW(hwnd, message, wparam, lparam)
        }
    }

    /// Reads the pads while the window is open and sends it their steps: a press once, a
    /// held left or right again after 400 ms and then every 160 ms.
    fn pads() {
        use std::time::{Duration, Instant};
        let mut before = fruki_hle::modules::gameinput::picker_pad();
        // Native detection can precede the first input report. Keep that theme
        // until the device disconnects, including when a remapper also exposes XInput.
        let mut native = state().as_ref().is_some_and(|s| s.playstation);
        let mut checked = Instant::now();
        let mut shown = native;
        // What is held when the window opens (the button that started the base) does not count.
        let mut held_since: Option<(usize, Instant, Instant)> = None;
        let send = |step: usize| {
            let hwnd = WINDOW.load(Ordering::Acquire);
            if hwnd != 0 {
                // SAFETY: a message to our own window; ignored if it is gone.
                unsafe { PostMessageW(hwnd as HWND, PAD_STEP, step, 0) };
            }
        };
        while OPEN.load(Ordering::Acquire) {
            std::thread::sleep(Duration::from_millis(8));
            let now = fruki_hle::modules::gameinput::picker_pad();
            let time = Instant::now();
            if time.duration_since(checked) >= Duration::from_secs(1) {
                native = fruki_hle::modules::gameinput::playstation_pad_present();
                checked = time;
            }
            let sony = native || now.playstation;
            if shown != sony {
                if let Some(s) = state().as_mut() {
                    s.playstation = sony;
                    s.add = false;
                }
                shown = sony;
                send(5);
            }
            for (step, (is, was)) in [(now.left, before.left), (now.right, before.right)]
                .into_iter()
                .enumerate()
            {
                if is && !was {
                    send(step);
                    held_since = Some((step, time, time + Duration::from_millis(400)));
                } else if is
                    && let Some((held, _, again)) = held_since.as_mut().filter(|h| h.0 == step)
                {
                    if time >= *again {
                        send(*held);
                        *again = time + Duration::from_millis(160);
                    }
                } else if !is && held_since.is_some_and(|h| h.0 == step) {
                    held_since = None;
                }
            }
            for (step, is, was) in [
                (2, now.confirm, before.confirm),
                (3, now.top, before.top),
                (4, now.back, before.back),
                (6, now.left_face, before.left_face),
                (7, now.up, before.up),
                (8, now.down, before.down),
            ] {
                if is && !was {
                    send(step);
                }
            }
            before = now;
        }
    }

    /// Shows the picker and returns the profile chosen, `None` when it was closed (quit) or
    /// could not be shown and so nothing was chosen... in which case the first profile plays.
    pub(super) fn pick(data: &Path, profiles: Vec<Profile>) -> Option<Profile> {
        let first = profiles[0].clone();
        let playstation = !cfg!(test) && fruki_hle::modules::gameinput::playstation_pad_present();
        *state() = Some(State {
            data: data.to_path_buf(),
            profiles,
            selected: 0,
            typing: None,
            deleting: false,
            note: None,
            playstation,
            add: false,
            chosen: None,
        });
        // SAFETY: a window of our own class on this thread, with its message loop.
        let made = unsafe {
            let instance = GetModuleHandleW(std::ptr::null());
            let class = wide("FrukiNativeProfiles");
            let [large, small] = icons();
            let wc = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(proc),
                hInstance: instance,
                hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
                hIcon: large,
                hIconSm: small,
                lpszClassName: class.as_ptr(),
                ..std::mem::zeroed()
            };
            RegisterClassExW(&wc);
            let title = wide("FRUKI");
            let hwnd = CreateWindowExW(
                0,
                class.as_ptr(),
                title.as_ptr(),
                WS_POPUP,
                0,
                0,
                GetSystemMetrics(SM_CXSCREEN),
                GetSystemMetrics(SM_CYSCREEN),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                instance,
                std::ptr::null(),
            );
            if !hwnd.is_null() {
                WINDOW.store(hwnd as isize, Ordering::Release);
                OPEN.store(true, Ordering::Release);
                if !cfg!(test) {
                    SOUND.replace(sound::start());
                }
                let pads = std::thread::Builder::new()
                    .name("profile picker pads".into())
                    .spawn(|| {
                        if !cfg!(test) {
                            pads()
                        }
                    });
                SCENE.with_borrow_mut(|scene| *scene = scene::Scene::default());
                SetTimer(hwnd, 1, 500, None);
                SetTimer(hwnd, 2, 16, None);
                if !cfg!(test) {
                    ShowWindow(hwnd, SW_SHOW);
                    SetForegroundWindow(hwnd);
                }
                let mut msg: MSG = std::mem::zeroed();
                while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                OPEN.store(false, Ordering::Release);
                SOUND.take();

                if let Ok(pads) = pads {
                    let _ = pads.join();
                }
            }
            !hwnd.is_null()
        };
        SCENE.with_borrow_mut(|scene| *scene = scene::Scene::default());
        let ended = state().take();
        WINDOW.store(0, Ordering::Release);
        if !made {
            println!(
                "profile        the choice could not be shown ({}): the first profile plays",
                std::io::Error::last_os_error()
            );
            return Some(first);
        }
        let ended = ended?;
        ended.chosen.and_then(|at| ended.profiles.get(at).cloned())
    }
}

#[cfg(not(windows))]
mod window {
    use fruki_hle::profiles::Profile;
    use std::path::Path;

    pub(super) use pick as launch;
    pub(super) fn pick(_data: &Path, profiles: Vec<Profile>) -> Option<Profile> {
        profiles.into_iter().next()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(names: &[&str]) -> (State, PathBuf) {
        let data = std::env::temp_dir().join(format!(
            "fruki-profile-pick-{}-{}-{:?}",
            names.len(),
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&data);
        std::fs::create_dir_all(&data).unwrap();
        for _ in 1..names.len() {
            profiles::add(&data).unwrap();
        }
        let all = profiles::load(&data);
        (
            State {
                data: data.clone(),
                profiles: all,
                selected: 0,
                typing: None,
                deleting: false,
                note: None,
                playstation: false,
                add: false,
                chosen: None,
            },
            data,
        )
    }

    #[test]
    fn a_native_start_asks_who_plays_unless_that_is_known() {
        let (s, data) = state(&["a", "b"]);
        for (asked, asks_who) in [(None, true), (Some(""), true), (Some("p7"), true), (Some("p2"), false), (Some(" main "), false), (Some("benchmark"), false)] {
            assert_eq!(asks(&s.profiles, asked), asks_who, "{asked:?}");
        }
        assert!(!asks(&s.profiles[..1], None), "nobody to choose from");
        let _ = std::fs::remove_dir_all(&data);
    }

    #[test]
    fn metro_right_reaches_add_and_left_returns() {
        let (mut s, data) = state(&["a", "b"]);
        s.step(Step::Right);
        s.step(Step::Right);
        assert!(s.add);
        s.step(Step::Left);
        assert!(!s.add);
        assert_eq!(s.selected, 1);
        s.step(Step::Right);
        s.step(Step::Right);
        assert_eq!(s.selected, 0);
        assert!(!s.add);
        s.step(Step::Left);
        assert!(s.add);
        s.step(Step::Left);
        assert_eq!(s.selected, 1);
        assert!(!s.add);
        let _ = std::fs::remove_dir_all(data);
    }

    #[test]
    fn add_new_requires_confirmation() {
        let (mut s, data) = state(&["a", "b"]);
        s.step(Step::Down);
        assert!(s.add);
        s.step(Step::Back);
        assert_eq!(s.profiles.len(), 2);
        s.step(Step::Down);
        assert_eq!(s.step(Step::Confirm), After::Stay);
        assert_eq!(profiles::load(&data).len(), 3);
        assert_eq!(s.selected, 2);
        let _ = std::fs::remove_dir_all(data);
    }

    #[test]
    fn left_and_right_go_round_and_confirm_plays_the_chosen_one() {
        let (mut s, data) = state(&["a", "b", "c"]);
        s.playstation = true;
        assert_eq!(s.step(Step::Left), After::Stay);
        assert_eq!(s.selected, 2);
        s.step(Step::Right);
        s.step(Step::Right);
        assert_eq!(s.selected, 1);
        assert_eq!(s.step(Step::Confirm), After::Play);
        assert_eq!(s.chosen, Some(1));
        let _ = std::fs::remove_dir_all(&data);
    }

    #[test]
    fn renaming_types_a_name_keeps_it_on_confirm_and_leaves_it_on_back() {
        let (mut s, data) = state(&["a", "b"]);
        s.step(Step::Right);
        s.step(Step::Rename);
        for _ in 0.."Player 2".len() {
            s.step(Step::Erase);
        }
        for c in "Lucia".chars() {
            s.step(Step::Char(c));
        }
        // While typing, moving does nothing and confirm keeps the name, without playing.
        assert_eq!(s.step(Step::Left), After::Stay);
        assert_eq!(s.selected, 1);
        assert_eq!(s.step(Step::Confirm), After::Stay);
        assert_eq!(s.profiles[1].name, "Lucia");
        assert_eq!(profiles::load(&data)[1].name, "Lucia");
        s.step(Step::Rename);
        s.step(Step::Char('x'));
        assert_eq!(s.step(Step::Back), After::Stay);
        assert_eq!(s.profiles[1].name, "Lucia");
        // Back outside a rename quits.
        assert_eq!(s.step(Step::Back), After::Quit);
        let _ = std::fs::remove_dir_all(&data);
    }

    #[test]
    fn holding_delete_does_not_confirm_profile_deletion() {
        let (mut picker, data) = state(&["a", "b", "c", "d", "e"]);
        picker.step(Step::Right);
        let fresh = 1;
        let repeated = (1 << 30) | 1;
        for flags in [fresh, repeated, repeated] {
            if let Some(step) = key_step(0x2E, flags, false) {
                picker.step(step);
            }
        }
        assert!(picker.deleting);
        assert_eq!(profiles::load(&data).len(), 5);
        picker.step(key_step(0x2E, fresh, false).unwrap());
        assert!(!picker.deleting);
        assert_eq!(profiles::load(&data).len(), 4);
        assert_eq!(key_step(0x2E, fresh, true), None);
        assert_eq!(key_step(0x27, repeated, false), Some(Step::Right));
        assert_eq!(key_step(0x08, repeated, true), Some(Step::Erase));
        let _ = std::fs::remove_dir_all(&data);
    }

    #[test]
    fn deleting_asks_first_and_never_takes_the_first_profile() {
        let (mut s, data) = state(&["a", "b", "c", "d"]);
        // The first profile: a note, nothing asked.
        assert_eq!(s.step(Step::Delete), After::Stay);
        assert!(!s.deleting);
        assert_eq!(s.note, Some("profiles.delete_first"));
        // Asked, then kept by any other step (back does not quit here).
        s.step(Step::Left);
        assert!(s.add);
        s.step(Step::Left);
        assert_eq!(s.note, None);
        s.step(Step::Delete);
        assert!(s.deleting);
        assert_eq!(s.step(Step::Back), After::Stay);
        assert!(!s.deleting);
        s.step(Step::Delete);
        assert_eq!(s.step(Step::Confirm), After::Stay);
        assert_eq!(s.chosen, None);
        assert_eq!(profiles::load(&data).len(), 4);
        // The same button again deletes the last one and chooses the one now last.
        s.step(Step::Delete);
        s.step(Step::Delete);
        assert_eq!(
            s.profiles.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(),
            [profiles::MAIN, "p2", "p3"]
        );
        assert_eq!(profiles::load(&data).len(), 3);
        assert_eq!(s.selected, 2);
        // While a name is typed, Delete is not a step of its own.
        s.step(Step::Rename);
        s.step(Step::Delete);
        assert!(!s.deleting && s.typing.is_some());
        let _ = std::fs::remove_dir_all(&data);
    }

    #[test]
    fn the_pictures_are_centred_in_a_row_with_the_chosen_one_larger() {
        let places = layout(1920, 1080, 1.0, 3, 1);
        assert_eq!(
            places.iter().map(|p| p.0).collect::<Vec<_>>(),
            [508, 960, 1412]
        );
        assert!(places[1].2 > places[0].2 && places[0].2 == places[2].2);
        // Eight still fit a narrow screen.
        let places = layout(1280, 720, 1.0, 8, 0);
        assert!(places[0].0 - places[0].2 > 0 && places[7].0 + places[7].2 < 1280);
    }

    #[test]
    fn the_first_letter_stands_for_a_name() {
        assert_eq!(initial("lucia"), "L");
        assert_eq!(initial("  42nd"), "4");
        assert_eq!(initial("!!"), "?");
    }
}
