//! Panels of ours over the picture (`docs/PC_RENDER.md`, "Panels"): how the game runs (F9) and the player's settings (F10).
//!
//! A thread of its own has them. It hears the keys from the window, reads the pads while the menu is open, does what the player wants, and paints a
//! panel anew when something on it has changed. The renderer asks with every picture what lies over it: a look at one number as long as nothing does.
mod canvas;
mod controls;
mod figures;
mod hud;
mod load;
mod look;
mod menu;
mod page;
mod pt_br;
mod paint;
pub(crate) mod waiting;

use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering::*};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use hustler_input::{mnk, pad};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{MAPVK_VSC_TO_VK_EX, MapVirtualKeyW};
use windows_sys::Win32::UI::WindowsAndMessaging::{WM_CHAR, WM_KEYDOWN, WM_KEYUP, WM_SYSCHAR, WM_SYSKEYDOWN, WM_SYSKEYUP};

use crate::{render, settings};
use figures::Figures;
use load::Load;
use menu::{Act, Do, Is, Item, Leaf, Menu};

/// A panel as it lies over a picture.
pub(crate) struct Pane {
    /// Its upper left corner in the picture.
    pub(crate) at: [u32; 2],
    pub(crate) size: [u32; 2],
    /// Row by row: blue in the lowest byte, green, red, and how much it covers. The colours are multiplied by that.
    pub(crate) texels: Vec<u32>,
}

/// The menu is open.
static OPEN: AtomicBool = AtomicBool::new(false);
/// How much there is of the figures: none, how fast the game runs, all.
static FIGURES: AtomicU8 = AtomicU8::new(0);
/// The size of the pictures the panels lie over: width, height.
static PICTURE: AtomicU64 = AtomicU64::new(0);
/// Something lies over them.
static ANY: AtomicBool = AtomicBool::new(false);
static PANES: Mutex<Vec<Arc<Pane>>> = Mutex::new(Vec::new());
static THREAD: OnceLock<Sender<Event>> = OnceLock::new();

/// What the thread hears of.
enum Event {
    /// The menu was opened or closed, there are more or fewer figures, or the picture has another size.
    Changed,
    /// A key went down while the menu is open; again and again as long as it is held.
    Key { vk: u8, again: bool },
}

fn lock<T>(of: &Mutex<T>) -> MutexGuard<'_, T> {
    of.lock().unwrap_or_else(PoisonError::into_inner)
}

fn tell(event: Event) {
    if let Some(thread) = THREAD.get() {
        let _ = thread.send(event);
    }
}

/// Begins the thread that has the panels. Without it there are none, and the game runs as well.
pub fn install() {
    let (say, heard) = channel();
    match std::thread::Builder::new().name("pc-panels".into()).spawn(move || Panels::default().run(&heard)) {
        Ok(_) => _ = THREAD.set(say),
        Err(e) => tracing::warn!("panels: there are none: {e}"),
    }
    let begins = std::env::var("LARP_PERF_OVERLAY").unwrap_or_default();
    let figures = match begins.trim().to_ascii_lowercase().as_str() {
        "" | "0" | "off" => 0,
        "mini" | "small" | "simple" => 1,
        _ => 2,
    };
    FIGURES.store(figures, Relaxed);
    if figures > 0 {
        tell(Event::Changed);
    }
}

/// The menu is open: pads, keys and the mouse are its own.
pub fn open() -> bool {
    OPEN.load(Relaxed)
}

/// What lies over a picture of this size.
pub(crate) fn over(size: [u32; 2]) -> Vec<Arc<Pane>> {
    let picture = u64::from(size[0]) << 32 | u64::from(size[1]);
    if PICTURE.load(Relaxed) != picture {
        PICTURE.store(picture, Relaxed);
        tell(Event::Changed);
    }
    if ANY.load(Acquire) { lock(&PANES).clone() } else { Vec::new() }
}

/// A message for the game's window. True: it was for a panel, and Windows has nothing more to do with it.
pub(crate) fn message(message: u32, wparam: usize, lparam: isize) -> bool {
    const F9: usize = 0x78;
    const F10: usize = 0x79;
    const STILL_DOWN: isize = 1 << 30;
    if THREAD.get().is_none() {
        return false;
    }
    let down = matches!(message, WM_KEYDOWN | WM_SYSKEYDOWN);
    let again = lparam & STILL_DOWN != 0;
    match (wparam, message) {
        (F9 | F10, WM_KEYUP | WM_SYSKEYUP) => true,
        (F9, _) if down => {
            if !again {
                FIGURES.store((FIGURES.load(Relaxed) + 1) % 3, Relaxed);
                tell(Event::Changed);
            }
            true
        }
        (F10, _) if down => {
            if !again {
                OPEN.fetch_xor(true, Relaxed);
                tell(Event::Changed);
            }
            true
        }
        (_, WM_KEYUP | WM_SYSKEYUP | WM_CHAR | WM_SYSCHAR) => open(),
        _ if down && open() => {
            tell(Event::Key { vk: which(wparam, lparam), again });
            true
        }
        _ => false,
    }
}

/// The key that went down: of those there are two of, which one.
fn which(wparam: usize, lparam: isize) -> u8 {
    const EXTENDED: isize = 1 << 24;
    const SHIFT: usize = 0x10;
    const CONTROL: usize = 0x11;
    const ALT: usize = 0x12;
    let right = lparam & EXTENDED != 0;
    match wparam {
        // SAFETY: a plain question.
        SHIFT => match unsafe { MapVirtualKeyW((lparam >> 16 & 0xff) as u32, MAPVK_VSC_TO_VK_EX) } {
            0xa1 => 0xa1,
            _ => 0xa0,
        },
        CONTROL => 0xa2 + u8::from(right),
        ALT => 0xa4 + u8::from(right),
        other => other as u8,
    }
}

/// What a key wants of the menu. (Held down, only the ones that go somewhere do it again.)
fn wanted(vk: u8, again: bool) -> Option<Do> {
    let what = match vk {
        0x26 => Do::Up,
        0x28 => Do::Down,
        0x25 => Do::Left,
        0x27 => Do::Right,
        0x0d => Do::Enter,
        0x1b => Do::Back,
        0x21 | 0x51 => Do::LeafBefore,
        0x22 | 0x45 | 0x09 => Do::LeafAfter,
        0x20 => Do::Default,
        0x46 => Do::DefaultAll,
        0xbf | 0x6f => Do::Search,
        _ => return None,
    };
    (!again || matches!(what, Do::Up | Do::Down | Do::Left | Do::Right)).then_some(what)
}

/// The pads as the menu uses them: what goes down counts, and a direction that is held counts again and again.
#[derive(Default)]
struct Pads {
    held: Option<u32>,
    again: Option<(u32, Instant)>,
}

impl Pads {
    const DIRECTIONS: u32 = pad::UP | pad::DOWN | pad::LEFT | pad::RIGHT;
    const FIRST: Duration = Duration::from_millis(350);
    const EVERY: Duration = Duration::from_millis(90);

    /// The buttons that are pressed; the left stick is the four of the cross as well.
    fn buttons(now: &pad::PadState) -> u32 {
        let far = |v: f32, less: u32, more: u32| match v {
            ..=-0.6 => less,
            0.6.. => more,
            _ => 0,
        };
        now.buttons | far(now.left_y, pad::DOWN, pad::UP) | far(now.left_x, pad::LEFT, pad::RIGHT)
    }

    fn read(&mut self, buttons: u32, now: Instant) -> Option<Do> {
        // (What is held while the menu opens was meant for the game.)
        let before = self.held.replace(buttons).unwrap_or(buttons);
        let new = buttons & !before;
        let mut what = new;
        if new & Self::DIRECTIONS != 0 {
            self.again = Some((new & Self::DIRECTIONS, now + Self::FIRST));
        } else if let Some((which, at)) = self.again {
            if buttons & which == 0 {
                self.again = None;
            } else if now >= at {
                self.again = Some((which, now + Self::EVERY));
                what |= which;
            }
        }
        let all = [
            (pad::UP, Do::Up),
            (pad::DOWN, Do::Down),
            (pad::LEFT, Do::Left),
            (pad::RIGHT, Do::Right),
            (pad::A, Do::Enter),
            (pad::B, Do::Back),
            (pad::X, Do::Default),
            (pad::Y, Do::DefaultAll),
            (pad::LEFT_SHOULDER, Do::LeafBefore),
            (pad::RIGHT_SHOULDER, Do::LeafAfter),
        ];
        all.iter().find(|(button, _)| what & button != 0).map(|&(_, what)| what)
    }
}

/// The tabs, as LarpSandwich has them: their names, the headings on them, and the settings under each. What does nothing here (yet) is not shown, a heading without
/// a setting neither, and a setting that is not named here is under "Advanced".
const LAYOUT: &[(&str, &[(&str, &[&str])])] = &[
    (
        "Display",
        &[
            ("Output", &["display_mode", "frame_rate", "sync_interval"]),
            ("Picture", &["gamma"]),
            ("Performance overlay", &["panel_side", "panel_scale"]),
        ],
    ),
    (
        "Upscaling",
        &[
            ("Upscaler", &["upscaler", "upscaler_mode", "ray_reconstruction", "upscaler_sharpening", "upscaler_sharpener", "scaling_mode"]),
            ("Anti-aliasing and detail", &["taa", "texture_detail"]),
        ],
    ),
    ("Frame gen", &[("Frame generation", &["frame_generation", "frame_generator"]), ("Latency", &["reflex", "frame_warp"])]),
    (
        "Ray tracing",
        &[
            ("Shadows", &["rt_directional_shadows", "rt_local_shadows", "rt_lod_light_shadows", "rt_dynamic_shadows"]),
            ("Reflections and light", &["ray_detail", "reflection_quality", "reflection_rays", "global_illumination_quality", "bvh_quality"]),
        ],
    ),
    (
        "DLSS 5",
        &[
            ("Neural rendering", &["neural_rendering", "neural_rendering_scale", "neural_model"]),
            ("Strength", &["neural_intensity", "neural_surfaces", "neural_contrast", "neural_skin"]),
        ],
    ),
    (
        "HDR",
        &[
            ("Output", &["hdr", "hdr_peak_nits", "hdr_game_nits", "hdr_paper_white"]),
            (
                "Tone mapping and grading",
                &[
                    "hdr_tonemap",
                    "hdr_exposure",
                    "hdr_highlights",
                    "hdr_shadows",
                    "hdr_contrast",
                    "hdr_saturation",
                    "hdr_highlight_saturation",
                    "hdr_blowout",
                    "hdr_black_floor",
                    "hdr_hue_correction",
                    "hdr_grade_strength",
                    "hdr_vignette",
                ],
            ),
            (
                "RenoDX",
                &[
                    "hdr_renodx_upgrade",
                    "hdr_white_clip",
                    "hdr_gamma_correction",
                    "hdr_hue_processor",
                    "hdr_per_channel",
                    "hdr_blowout_restoration",
                    "hdr_saturation_correction",
                    "hdr_grade_hue_correction",
                ],
            ),
        ],
    ),
    (
        "Graphics",
        &[
            (
                "Lighting and shadows",
                &[
                    "directional_shadow_quality",
                    "lighting_quality",
                    "local_shadow_quality",
                    "mirror_quality",
                    "subsurface_scatter_quality",
                    "volumetrics_quality",
                    "particle_quality",
                ],
            ),
            ("Textures", &["texture_quality", "texture_streaming_quality", "tessellation", "pom_quality", "decal_quality"]),
            (
                "Water",
                &["water_quality", "water_lighting_quality", "water_simulation_quality", "water_surface_wave_sim_quality", "water_tessellation_quality"],
            ),
            (
                "Camera and effects",
                &[
                    "motion_blur",
                    "motion_blur_limit",
                    "motion_blur_scale",
                    "depth_of_field",
                    "vignette",
                    "aim_vignette",
                    "dark_edges",
                    "heat_haze",
                ],
            ),
        ],
    ),
    (
        "World",
        &[
            ("Trees and foliage", &["tree_quality", "tree_tessellation_enabled", "imposter_quality", "grass_lod"]),
            ("People and traffic", &["crowd_density", "traffic_density"]),
            ("Detail distance", &["draw_scale", "lod_scale", "vehicle_lod_bias"]),
        ],
    ),
    ("Controls", &[("Camera", &["first_person", "first_person_fov"])]),
];

/// Where one stands that [`LAYOUT`] does not name.
const REST: [&str; 4] = ["More quality options", "Shadow detail", "Texture detail", "Water and volumetric detail"];

fn rest(key: &str) -> usize {
    let has = |of: &[&str]| of.iter().any(|part| key.contains(part));
    match key {
        _ if key.contains("shadow") || key.starts_with("rt_") => 1,
        _ if key.starts_with("water") || key.starts_with("volumetrics") => 3,
        _ if key.starts_with("tex_") || has(&["lod", "texture", "mip", "cull", "decoration"]) => 2,
        _ => 0,
    }
}

/// All settings as the menu shows them.
fn leaves() -> Vec<Leaf> {
    let all = settings::shown();
    let mut placed = std::collections::HashSet::new();
    let mut leaves = Vec::new();
    for &(name, sections) in LAYOUT {
        let mut items = Vec::new();
        for &(section, keys) in sections {
            for o in keys.iter().filter_map(|key| all.iter().find(|o| o.def.key == *key)) {
                placed.insert(o.def.key);
                items.push(item(o, section));
            }
        }
        if name == "Controls" {
            items.extend(controls::items());
        }
        leaves.push(Leaf { name, items });
    }
    let left: Vec<_> = all.iter().filter(|o| !placed.contains(o.def.key)).collect();
    let items = (0..REST.len()).flat_map(|n| left.iter().filter(move |o| rest(o.def.key) == n).map(move |o| item(o, REST[n]))).collect();
    leaves.push(Leaf { name: "Advanced", items });
    leaves.retain(|leaf| !leaf.items.is_empty());
    for leaf in &mut leaves {
        leaf.name = pt_br::tr(leaf.name);
        leaf.items.iter_mut().for_each(|item| item.section = pt_br::tr(item.section));
    }
    leaves
}

/// A card's name without what every one of its maker's begins with.
fn short(name: &str) -> String {
    let name = name.trim();
    let begins = ["NVIDIA GeForce ", "AMD Radeon ", "NVIDIA ", "Intel(R) "];
    begins.iter().find_map(|b| name.strip_prefix(b)).unwrap_or(name).to_owned()
}

fn item(o: &settings::Shown, section: &'static str) -> Item {
    use larp_game::settings::When;
    let is = match &o.fixed {
        Some((value, by)) => Is::Fixed { value: value.clone(), by },
        None => {
            let usual = match o.usual.as_str() {
                "" => "padrão".into(),
                usual => format!("padrão ({})", o.def.choices.iter().find(|c| c.text == usual).map_or(usual, |c| pt_br::tr(c.text))),
            };
            let of = std::iter::once(usual).chain(o.def.choices.iter().map(|c| pt_br::tr(c.text).to_owned())).collect();
            Is::One { of, at: o.pick.map_or(0, |pick| pick + 1), usual: true }
        }
    };
    let when = match o.def.when {
        When::Now => None,
        When::Reset => Some("A imagem é refeita, o que leva um instante."),
        When::Start(_) => Some("Vale na próxima abertura."),
    };
    Item { key: o.def.key, section, label: pt_br::tr(o.def.label), about: pt_br::tr(o.def.about).into(), when, is }
}

/// What the thread has.
#[derive(Default)]
struct Panels {
    menu: Option<Menu>,
    pads: Pads,
    /// The figures: how much of them is painted, and when they are painted anew.
    figures: u8,
    load: Option<Load>,
    next: Option<Instant>,
    /// The panels as they were painted last: the menu, the figures.
    painted: [Option<Arc<Pane>>; 2],
    /// The size of the picture they were painted for.
    picture: [u32; 2],
    /// The menu's page the player was at last.
    page: &'static str,
}

impl Panels {
    /// How often the pads are read while the menu is open.
    const PADS: Duration = Duration::from_millis(12);
    /// How often there are new figures.
    const FIGURES: Duration = Duration::from_millis(500);

    fn run(mut self, heard: &Receiver<Event>) {
        loop {
            let event = if self.menu.is_some() {
                heard.recv_timeout(Self::PADS)
            } else if let Some(next) = self.next {
                heard.recv_timeout(next.saturating_duration_since(Instant::now()))
            } else {
                heard.recv().map_err(|_| RecvTimeoutError::Disconnected)
            };
            let event = match event {
                Ok(event) => Some(event),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            };
            self.turn(event, Instant::now());
        }
    }

    fn turn(&mut self, event: Option<Event>, now: Instant) {
        let packed = PICTURE.load(Relaxed);
        let picture = [(packed >> 32) as u32, packed as u32];
        let another = std::mem::replace(&mut self.picture, picture) != picture;
        let figures = FIGURES.load(Relaxed);
        let mut menu_changed = another;
        if open() && self.menu.is_none() {
            let mut menu = Menu::new(leaves());
            menu.turn_to(self.page);
            if let Some(first) = settings::trouble().or_else(|| mnk::trouble().into_iter().next()) {
                menu.tells(first);
            }
            self.menu = Some(menu);
            self.pads = Pads::default();
            menu_changed = true;
        }
        if let Some(menu) = &mut self.menu {
            let mut acts = Vec::new();
            if !open() {
                // (The key that closes it ends what was begun.)
                acts.extend(menu.settle());
                acts.push(Act::Close);
            }
            match event {
                Some(Event::Key { vk, again }) if menu.listens() => {
                    if !again {
                        acts.extend(menu.heard(vk));
                    }
                }
                Some(Event::Key { vk, again }) => {
                    menu.pad = false;
                    let (typed, act) = menu.types(vk);
                    acts.extend(act);
                    menu_changed |= typed;
                    if let Some(what) = wanted(vk, again).filter(|_| !typed) {
                        acts.extend(menu.act(what, now));
                        menu_changed = true;
                    }
                }
                _ => {}
            }
            if menu.listens() {
                acts.extend(mnk::take_rebind_mouse_vk().map(|vk| menu.heard(vk)).unwrap_or_default());
            }
            if let Some(what) = self.pads.read(Pads::buttons(&hustler_input::pads_now()), now) {
                // (No button of a pad can be a key.)
                menu.pad = true;
                let what = if menu.listens() { menu.heard(0x1b) } else { menu.act(what, now) };
                acts.extend(what);
                menu_changed = true;
            }
            acts.extend(menu.due(now));
            menu_changed |= !acts.is_empty();
            let closes = acts.contains(&Act::Close);
            for act in acts {
                done(menu, act);
            }
            if closes {
                self.page = menu.name();
                mnk::set_capturing_rebind(false);
                OPEN.store(false, Relaxed);
                self.menu = None;
            }
        }
        let figures_due = figures > 0 && (another || figures != self.figures || self.next.is_none_or(|next| now >= next));
        if !menu_changed && !figures_due && figures == self.figures {
            return;
        }
        self.figures = figures;
        if picture[0] == 0 {
            return;
        }
        if menu_changed {
            let menu = self.menu.as_ref().and_then(|menu| look::paint(&menu.view(), picture));
            self.painted[0] = menu.map(|(at, size, texels)| Arc::new(Pane { at, size, texels }));
        }
        if figures == 0 {
            (self.painted[1], self.next, self.load) = (None, None, None);
        } else if figures_due {
            self.next = Some(now + Self::FIGURES);
            let all = figures == 2;
            let load = self.load.get_or_insert_with(Load::default);
            let mut numbers = Figures::of_frames(&render::frames::last_minute());
            numbers.shown = render::generate::rate();
            if all {
                load.fill(&mut numbers, now);
            }
            let (size, texels) = hud::paint(&numbers, all, &short(&render::card_name()), picture, settings::panel_scale());
            let margin = (12.0 * hud::pixels(picture[1])).round() as u32;
            let free = [0, 1].map(|i| picture[i].saturating_sub(size[i]));
            let left = if settings::panel_left() { margin.min(free[0]) } else { free[0].saturating_sub(margin) };
            self.painted[1] = Some(Arc::new(Pane { at: [left, margin.min(free[1])], size, texels }));
        }
        let panes: Vec<_> = self.painted.iter().rev().flatten().cloned().collect();
        let any = !panes.is_empty();
        *lock(&PANES) = panes;
        ANY.store(any, Release);
    }
}

/// Does what the player wanted, and lets the menu say how it went.
fn done(menu: &mut Menu, act: Act) {
    let (key, went) = match act {
        Act::Close => return,
        Act::Listen(on) => return mnk::set_capturing_rebind(on),
        Act::Set { key, to } if controls::has(key) => (key, controls::set(key, to)),
        Act::Set { key, to } => (key, settings::choose(key, to.checked_sub(1))),
        Act::Bind { key, to } => (key, controls::bind(key, to)),
        Act::Told(key) => (key, controls::told(key)),
    };
    if let Err(why) = &went {
        tracing::warn!("panels: {key}: {why}");
    }
    menu.renew(leaves());
    menu.went(key, went);
}

/// Lays a panel over a picture in a file, for a person to look at.
#[cfg(test)]
fn picture(path: &std::path::Path, size: [u32; 2], texels: &[u32]) {
    let over = |t: u32| {
        let left = 255 - (t >> 24);
        [0, 8, 16].map(|s| ((t >> s & 0xff) + left * 120 / 255).min(255) as u8)
    };
    let mut file = b"BM".to_vec();
    let all = 54 + 4 * size[0] * size[1];
    for n in [all, 0, 54, 40, size[0], size[1].wrapping_neg(), 1 | 32 << 16, 0, 0, 0, 0, 0, 0] {
        file.extend(n.to_le_bytes());
    }
    texels.iter().for_each(|&t| {
        let [b, g, r] = over(t);
        file.extend([b, g, r, 255]);
    });
    std::fs::write(path, file).unwrap();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_setting_the_tabs_name_there_is() {
        let known = |key: &str| larp_game::settings::SETTINGS.iter().any(|s| s.key == key);
        let named: Vec<_> = LAYOUT.iter().flat_map(|(_, sections)| *sections).flat_map(|(_, keys)| *keys).collect();
        let unknown: Vec<_> = named.iter().filter(|key| !known(key)).collect();
        assert!(unknown.is_empty(), "{unknown:?}");
        let once: std::collections::HashSet<_> = named.iter().collect();
        assert_eq!(once.len(), named.len());
        assert_eq!(["shadow_long_shadows", "water_reflection_ssr", "tex_lod_scale_hd", "fur_display_quality"].map(rest), [1, 3, 2, 0]);
        assert_eq!((short("NVIDIA GeForce RTX 5070"), short("Intel(R) Arc(TM) B580")), ("RTX 5070".into(), "Arc(TM) B580".into()));
    }

    #[test]
    fn the_menu_is_painted_over_pictures_of_every_shape() {
        let one = |key, section, label, n, at| {
            let of = ["default (medium)", "low", "medium", "high", "ultra"].iter().cycle().take(n).map(ToString::to_string).collect();
            let about = "What it does to the picture, in a sentence or two that go over more than a line of the help at the right.".into();
            Item { key, section, label, about, when: Some("The picture is rebuilt for it, which takes a moment."), is: Is::One { of, at, usual: true } }
        };
        let names = ["Display", "Upscaling", "Frame gen", "Graphics", "World", "Controls", "Advanced"];
        let labels = ["Sun shadow quality", "Global illumination quality", "Lighting quality", "Local shadow quality", "Reflection quality"];
        let items = |s| labels.iter().map(move |label| one(label, s, label, 5, 3));
        let all: Vec<_> = items("Lighting and shadows").chain(items("Ray tracing")).chain(items("Water")).collect();
        let mut menu = Menu::new(names.map(|name| Leaf { name, items: all.clone() }).into());
        menu.turn_to("Graphics");
        for size in [[2560, 1440], [1280, 800], [3440, 1440], [640, 360]] {
            let (at, has, texels) = look::paint(&menu.view(), size).unwrap();
            assert_eq!(texels.len(), (has[0] * has[1]) as usize);
            assert!(at[0] + has[0] <= size[0] && at[1] + has[1] <= size[1], "{size:?}: {at:?} {has:?}");
            assert!(texels.iter().all(|t| t >> 24 >= 200 && [16, 8, 0].iter().all(|s| t >> s & 0xff <= t >> 24)));
        }
        let t = Instant::now();
        let mut shots = vec![menu.view()];
        menu.act(Do::Enter, t);
        menu.act(Do::Down, t);
        shots.push(menu.view());
        menu.act(Do::Back, t);
        menu.act(Do::DefaultAll, t);
        shots.push(menu.view());
        menu.act(Do::Back, t);
        menu.act(Do::Search, t);
        "SHADOW".bytes().for_each(|c| _ = menu.types(c));
        shots.push(menu.view());
        for (i, view) in shots.iter().enumerate() {
            let (_, size, texels) = look::paint(view, [2560, 1440]).unwrap();
            if let Some(to) = std::env::var_os("HUSTLER_PANEL_PICTURES") {
                picture(&std::path::Path::new(&to).join(format!("f10-{i}.bmp")), size, &texels);
            }
        }
    }

    #[test]
    fn keys_go_to_the_menu_only_while_it_is_open() {
        assert_eq!((wanted(0x26, true), wanted(0x0d, false), wanted(0x0d, true), wanted(b'W', false)), (Some(Do::Up), Some(Do::Enter), None, None));
        const RIGHT: isize = 1 << 24;
        assert_eq!([which(0x11, 0), which(0x11, RIGHT), which(0x12, RIGHT), which(b'Q'.into(), RIGHT)], [0xa2, 0xa3, 0xa5, b'Q']);
        // (The left and the right one have places of their own on every keyboard.)
        assert_eq!([which(0x10, 0x2a << 16), which(0x10, 0x36 << 16)], [0xa0, 0xa1]);
        // Without the thread nobody would close it again.
        assert!(!message(WM_KEYDOWN, 0x79, 0) && !open());
    }

    #[test]
    fn a_pad_goes_through_the_menu() {
        let (mut pads, t) = (Pads::default(), Instant::now());
        let at = |ms| t + Duration::from_millis(ms);
        assert_eq!(pads.read(pad::A | pad::DOWN, at(0)), None, "held since before the menu");
        assert_eq!(pads.read(pad::A, at(10)), None);
        assert_eq!(pads.read(pad::DOWN, at(20)), Some(Do::Down));
        assert_eq!(pads.read(pad::DOWN, at(300)), None);
        assert_eq!(pads.read(pad::DOWN, at(371)), Some(Do::Down));
        assert_eq!(pads.read(pad::DOWN, at(400)), None);
        assert_eq!(pads.read(pad::DOWN, at(465)), Some(Do::Down));
        assert_eq!(pads.read(pad::DOWN | pad::B, at(470)), Some(Do::Back));
        assert_eq!(pads.read(0, at(480)), None);
        assert_eq!(pads.read(0, at(900)), None);
        let stick = |left_x, left_y| Pads::buttons(&pad::PadState { left_x, left_y, buttons: pad::X, ..Default::default() });
        assert_eq!([stick(0.0, 0.9), stick(-0.7, 0.3), stick(0.5, -0.5)], [pad::X | pad::UP, pad::X | pad::LEFT, pad::X]);
    }
}
