//! How the panels look, as the player wants it: the options of the base's menu (`panel_*`, `stats_*`), each with the environment variable that says it
//! at the start.
use std::sync::{Mutex, MutexGuard, PoisonError};

use super::super::page::Colour;

/// The parts of the whole panel that can be left out, by their variables and the menu's names; whether they are there if nothing is said.
const PARTS: [(&str, &str, bool); 10] = [
    ("FRUKI_MOTOR_PANEL_FPS", "stats_fps", true),
    ("FRUKI_MOTOR_PANEL_GAME", "stats_game", true),
    ("FRUKI_MOTOR_PANEL_PICTURE", "stats_picture", true),
    ("FRUKI_MOTOR_PANEL_GPU", "stats_gpu", true),
    ("FRUKI_MOTOR_PANEL_MEMORY", "stats_memory", true),
    ("FRUKI_MOTOR_PANEL_CPU", "stats_cpu", true),
    ("FRUKI_MOTOR_PANEL_SPECS", "stats_specs", true),
    ("FRUKI_MOTOR_PANEL_GRAPHS", "stats_graphs", true),
    ("FRUKI_MOTOR_PANEL_COST", "stats_cost", false),
    ("FRUKI_MOTOR_PANEL_GPU_TEMP", "stats_gpu_temp", false),
];

/// One of them, by its place in [`PARTS`].
#[derive(Clone, Copy, Debug)]
pub(super) enum Part {
    Fps,
    Game,
    Picture,
    Gpu,
    Memory,
    Cpu,
    Specs,
    Graphs,
    Cost,
    Warm,
}

/// The rest: variables and names.
const OTHERS: [(&str, &str); 6] = [
    ("FRUKI_MOTOR_PANEL_CORNER", "panel_corner"),
    ("FRUKI_MOTOR_PANEL_OPACITY", "panel_opacity"),
    ("FRUKI_MOTOR_PANEL_COLOR", "panel_color"),
    ("FRUKI_MOTOR_PANEL_SMALL_DETAIL", "panel_small_detail"),
    ("FRUKI_MOTOR_PANEL_SEE", "stats_see"),
    ("FRUKI_MOTOR_UI_PCT", "ui_pct"),
];

/// The colours of the small one's shade, at its corners (top left, top right, bottom left, bottom right); the first is the usual one, which
/// is the look's own glass: its lighter top on the left, running into its lower one (`panels/theme.rs`: `GLASS_TOP`, `GLASS`, `GLASS_LOW`).
const COLOURS: [(&str, [Colour; 4]); 10] = [
    ("black", [[16, 36, 38], [11, 23, 24], [11, 23, 24], [5, 13, 15]]),
    ("plum", [[90, 46, 99], [146, 77, 138], [69, 36, 86], [91, 37, 101]]),
    ("graphite", [[38, 40, 44], [62, 65, 70], [30, 32, 35], [44, 46, 50]]),
    ("navy", [[14, 24, 58], [32, 52, 104], [10, 18, 44], [18, 30, 70]]),
    ("petrol", [[8, 50, 60], [18, 88, 100], [6, 38, 46], [10, 58, 68]]),
    ("forest", [[16, 52, 30], [34, 90, 52], [12, 40, 22], [20, 58, 34]]),
    ("wine", [[76, 14, 30], [124, 30, 52], [58, 10, 22], [86, 18, 34]]),
    ("violet", [[52, 26, 96], [90, 52, 150], [40, 18, 76], [60, 30, 106]]),
    ("brown", [[64, 40, 22], [104, 70, 42], [50, 30, 16], [72, 46, 26]]),
    ("midnight", [[10, 12, 30], [26, 30, 64], [6, 8, 22], [14, 16, 38]]),
];

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Look {
    /// Whether they are on the right side, and at the bottom; none: `panel_side` of the settings says the side.
    pub(super) corner: Option<[bool; 2]>,
    /// How strong the small one's shade is, and how much one sees through the ground of the whole one (0 to 1).
    pub(super) opacity: f32,
    pub(super) see: f32,
    colour: usize,
    /// The small one says more than how fast it is.
    pub(super) detail: bool,
    /// The scale of the text in percent, in the place of the one for the picture's height.
    pub(super) percent: Option<u32>,
    parts: [bool; PARTS.len()],
}

/// How strong the small one's shade is for what the player chose (`panel_opacity`, 0 to 1): none for none and all for all, and between them more
/// than was asked, so that what stands on it can be read over a bright picture too (72 % for the usual half).
pub(super) fn strength(opacity: f32) -> f32 {
    1.0 - (1.0 - opacity.clamp(0.0, 1.0)).powf(1.85)
}

impl Default for Look {
    fn default() -> Look {
        Look { corner: None, opacity: 0.5, see: 0.0, colour: 0, detail: true, percent: None, parts: PARTS.map(|p| p.2) }
    }
}

impl Look {
    fn of(says: impl Fn(&str) -> Option<String>) -> Look {
        let mut look = Look::default();
        let names = OTHERS.into_iter().chain(PARTS.map(|(variable, key, _)| (variable, key)));
        for (variable, key) in names {
            if let Some(value) = says(variable).filter(|v| !v.trim().is_empty()) {
                look.set(key, &value);
            }
        }
        look
    }

    /// An option by the menu's name for it; what is no value of it is its usual one. `false`: it is none of these.
    pub(super) fn set(&mut self, key: &str, value: &str) -> bool {
        let (value, usual) = (value.trim(), Look::default());
        let part = || value.trim_end_matches('%').parse::<f32>().ok().map(|n| n.clamp(0.0, 100.0) / 100.0);
        let off = matches!(value, "0" | "off" | "false" | "hidden");
        match key {
            "panel_corner" => {
                self.corner = match value {
                    "top-left" | "left" => Some([false, false]),
                    "top-right" | "right" => Some([true, false]),
                    "bottom-left" => Some([false, true]),
                    "bottom-right" => Some([true, true]),
                    _ => None,
                }
            }
            "panel_opacity" => self.opacity = part().unwrap_or(usual.opacity),
            "panel_color" => self.colour = COLOURS.iter().position(|c| c.0 == value).unwrap_or(0),
            "panel_small_detail" => self.detail = !off,
            "stats_see" => self.see = part().unwrap_or(usual.see),
            "ui_pct" => self.percent = value.parse().ok().filter(|&n| n >= 50).map(|n: u32| n.min(400)),
            _ => match PARTS.iter().position(|p| p.1 == key) {
                Some(i) => self.parts[i] = if value.is_empty() { PARTS[i].2 } else { !off },
                None => return false,
            },
        }
        true
    }

    pub(super) fn has(&self, part: Part) -> bool {
        self.parts[part as usize]
    }

    pub(super) fn colours(&self) -> &'static [Colour; 4] {
        &COLOURS[self.colour].1
    }
}

static LOOK: Mutex<Option<Look>> = Mutex::new(None);

fn held() -> MutexGuard<'static, Option<Look>> {
    LOOK.lock().unwrap_or_else(PoisonError::into_inner)
}

fn from_start() -> Look {
    Look::of(|name| std::env::var(name).ok())
}

pub(super) fn now() -> Look {
    held().get_or_insert_with(from_start).clone()
}

/// The menu changes one of the options, by the base's name for it (`panel_corner`, `panel_opacity`, `panel_color`, `panel_small_detail`, `stats_*`): the
/// panel follows with its next figures. `false`: it is none of these.
#[allow(dead_code, reason = "for Fruki's menu, which has these options")]
pub(crate) fn set(key: &str, value: &str) -> bool {
    held().get_or_insert_with(from_start).set(key, value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_come_from_the_start_and_from_the_menu() {
        assert_eq!(Look::of(|_| None), Look::default());
        let says = [("FRUKI_MOTOR_PANEL_CORNER", "bottom-right"), ("FRUKI_MOTOR_PANEL_OPACITY", "75"), ("FRUKI_MOTOR_PANEL_GRAPHS", "0"), ("FRUKI_MOTOR_PANEL_COST", "1"), ("FRUKI_MOTOR_UI_PCT", "20")];
        let mut look = Look::of(|name| says.iter().find(|s| s.0 == name).map(|s| s.1.to_owned()));
        assert_eq!((look.corner, look.opacity, look.percent), (Some([true, true]), 0.75, None));
        assert!(!look.has(Part::Graphs) && look.has(Part::Cost) && look.has(Part::Fps));
        assert!(look.set("panel_color", "navy") && look.set("stats_see", "25%") && look.set("stats_graphs", "1") && look.set("panel_opacity", "much"));
        assert_eq!((look.colours()[0], look.see, look.has(Part::Graphs), look.opacity), ([14, 24, 58], 0.25, true, 0.5));
        assert!(!look.set("vignette", "off"));
        // The usual shade is the look's glass, from its lighter top to its lower one; what is no colour of these is the usual one.
        use crate::panels::theme::{GLASS, GLASS_LOW, GLASS_TOP, rgb};
        let [top, glass, low] = [rgb(GLASS_TOP), rgb(GLASS), rgb(GLASS_LOW)];
        assert!(look.set("panel_color", "pink"));
        assert_eq!((Look::default().colours(), look.colours()), (&[top, glass, glass, low], &[top, glass, glass, low]));
        // The shade is never weaker than was asked for.
        assert_eq!([strength(0.0), strength(1.0)], [0.0, 1.0]);
        assert!([0.25, 0.5, 0.75].iter().all(|&asked| strength(asked) > asked) && (0.7..0.75).contains(&strength(0.5)));
        // Each part is where its name says.
        assert_eq!([Part::Fps, Part::Specs, Part::Cost].map(|p| PARTS[p as usize].1), ["stats_fps", "stats_specs", "stats_cost"]);
    }
}
