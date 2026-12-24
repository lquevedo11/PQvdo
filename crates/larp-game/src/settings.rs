//! The title's graphics settings the layer offers the player (the
//! settings file and the menu over the game, `larp_hle::settings`):
//! where each lies in the title's settings block, its type, the values
//! offered, and when a change reaches the picture.
//!
//! The block (0x6F8 bytes) is the one `frame_settings_mgr_apply` takes
//! and makes current: a profile part at +0x10 and the system part at
//! +0x450, whose graphics part is at +0x460, its advanced graphics part
//! at +0x4E0 and its video part at +0x628. Offsets here are of the
//! block, as read in the title's code.

/// The size of a settings block.
pub const BLOCK_SIZE: usize = 0x6F8;

/// How a field is stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// One byte, 0 or 1.
    Bool,
    U32,
    I32,
    F32,
}

/// What an option sets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// A field of the title's settings block, at this offset.
    Field { at: usize, kind: Kind },
    /// The render size while an upscaler of ours answers the title's, as
    /// a part of the output size (`apps/larp` `fsr_render_size`).
    UpscalerScale,
    /// The driver's low latency mode (`larp_gpu::reflex`): 0 off, 1 on,
    /// 2 on with boost.
    Reflex,
    /// Native experimental Frame Warp & Async Reprojection (`larp_gpu::framewarp`):
    /// 0 off (default), 1 auto (NVIDIA Reflex 2 / Native), 2 nvidia, 3 native, 4 async.
    FrameWarp,
    /// What answers the title's upscaler (`larp_gpu::dlss`): 0 the
    /// title's own, 1 DLSS, 2 FSR.
    Upscaler,
    /// The upscaled picture's sharpening (`larp_gpu::sharpen`): 0 off
    /// to 1.
    Sharpening,
    /// Which sharpening filter runs on DLSS output (`larp_gpu::sharpen`):
    /// 0 AMD RCAS (default), 1 AMD CAS.
    Sharpener,
    /// DLSS Ray Reconstruction: 0 off, 1 on.
    RayReconstruction,
    /// How the rays of reflections find what they show, under Ray Reconstruction: 0 in the picture first (the title's way), 1 every ray traced.
    ReflectionRays,
    /// DLSS 5 neural rendering on the finished picture
    /// (`larp_gpu::dlss::nr`, experimental): 0 off, 1 on.
    NeuralRendering,
    /// The size its model works at, each side as a part of the picture's
    /// (`larp_gpu::dlss::nr::ask_scale`): 1, 0.85 or 0.5.
    NeuralRenderingScale,
    /// Which of its two models paints: 1 or 2.
    NeuralModel,
    /// How much it changes, 0 to 1: of everything (0), surfaces (1), local contrast (2), skin (3).
    NeuralStrength(u8),
    /// The pictures frame generation makes to each of the title's frames
    /// (`larp_gpu::dlssfg`): 0 none, 1 to 3.
    FrameGeneration,
    /// What generates them (`larp_gpu::dlssfg`): 1 DLSS, 2 FSR.
    FrameGenerator,
    /// The levels below the title's choice every streamed texture is asked
    /// for (`larp_gpu::cardmem` `ask_texture_drop`): 0 to 2.
    TextureDetail,
    /// The title's first-person camera: 0 off, 1 on.
    FirstPerson,
    /// Horizontal field of view in whole degrees at 16:9. Default leaves the camera alone.
    FirstPersonFov,
    /// One of the title's screen effects ([`ScreenEffect`]): 0 left out, 1 kept (the
    /// title's own look).
    ScreenEffect(ScreenEffect),
    /// A size, two u32 fields of the title's settings block: the width at
    /// `width_at`, the height at `height_at`. Its choices' values are
    /// [`size`]'s.
    OutputSize { width_at: usize, height_at: usize },
    /// How the presentation window is shown (`larp_gpu::ask_display_mode`):
    /// 0 windowed, 1 borderless fullscreen (default; Alt+Enter toggles).
    DisplayMode,
    /// HDR10 output (`larp_gpu::hdr::ask_hdr`): 0 off (SDR), 1 on (HDR10).
    Hdr,
    /// What is made of the picture on a screen in HDR (`hustler_pc::render::hdr`): the number of the word the programs take.
    HdrTonemap { field: u8 },
    /// Composite draw distance scale (`lod_scale`, `grass_lod`, and inverse
    /// `small_cull_threshold` for `< 100%`) applied dynamically to un-overridden fields.
    DrawScale,
    /// Live ambient & scenario pedestrian crowd density multiplier (`larp_hle::population`).
    CrowdDensity,
    /// Live road & parked vehicle traffic density multiplier (`larp_hle::population`).
    TrafficDensity,
    /// F9 performance overlay size relative to the monitor's text scale.
    PanelScale,
    /// Which top corner the F9 performance overlay sits in
    /// (`larp_gpu::overlay::ask_panel_side`): 0 left, 1 right.
    PanelSide,
}

impl Target {
    /// The text of what the layer does with one of its own options left
    /// at default; `None` for a field of the title's, whose default is the
    /// title's value.
    pub const fn layer_default(self) -> Option<&'static str> {
        match self {
            Target::Field { .. } | Target::OutputSize { .. } => None,
            Target::Upscaler => Some("DLSS where the card has it, else FSR"),
            Target::UpscalerScale => Some("performance"),
            Target::Sharpening => Some("0.2"),
            Target::RayReconstruction => Some("off"),
            Target::ReflectionRays => Some("full"),
            Target::NeuralRendering => Some("off"),
            Target::NeuralRenderingScale => Some("85%"),
            Target::NeuralModel => Some("B"),
            Target::NeuralStrength(0) => Some("9%"),
            Target::NeuralStrength(1) => Some("26%"),
            Target::NeuralStrength(2) => Some("16%"),
            Target::NeuralStrength(_) => Some("18%"),
            Target::Sharpener => Some("rcas"),
            Target::Reflex => Some("on"),
            Target::FrameWarp => Some("off"),
            Target::FrameGeneration => Some("off"),
            Target::FrameGenerator => Some("DLSS where the card has it, else XeSS"),
            Target::TextureDetail => Some("full"),
            Target::FirstPerson => Some("off"),
            Target::FirstPersonFov => Some("game"),
            Target::ScreenEffect(ScreenEffect::RayDetail) => Some("full"),
            Target::ScreenEffect(_) => Some("on"),
            Target::DisplayMode => Some("borderless"),
            Target::Hdr => Some("off"),
            Target::HdrTonemap { field } => Some(match field {
                0 => "game",
                1 => "display",
                2 => "203",
                10 | 11 | 20 | 22 => "0",
                16 => "100",
                17 => "none",
                18 => "oklab",
                19 => "off",
                23 => "on",
                26 => "150",
                _ => "1",
            }),
            Target::DrawScale | Target::CrowdDensity | Target::TrafficDensity | Target::PanelScale => Some("100%"),
            Target::PanelSide => Some("left"),
        }
    }

    /// Whether it sets fields of the title's settings block (else it is one
    /// of the layer's own options).
    pub const fn in_block(self) -> bool {
        match self {
            Target::Field { .. } | Target::OutputSize { .. } | Target::DrawScale => true,
            Target::UpscalerScale
            | Target::Reflex
            | Target::FrameWarp
            | Target::Upscaler
            | Target::Sharpening
            | Target::Sharpener
            | Target::RayReconstruction
            | Target::ReflectionRays
            | Target::NeuralRendering
            | Target::NeuralRenderingScale
            | Target::NeuralModel
            | Target::NeuralStrength(_)
            | Target::FrameGeneration
            | Target::FrameGenerator
            | Target::TextureDetail
            | Target::FirstPerson
            | Target::FirstPersonFov
            | Target::ScreenEffect(_)
            | Target::DisplayMode
            | Target::Hdr
            | Target::HdrTonemap { .. }
            | Target::CrowdDensity
            | Target::TrafficDensity
            | Target::PanelScale
            | Target::PanelSide => false,
        }
    }
}

/// One of the title's screen effects the layer can leave out ([`Target::ScreenEffect`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScreenEffect {
    /// Depth of field: the circle of confusion made 0 (`larp_gpu::shader_cache`).
    DepthOfField,
    /// The vignette of the final composite (`larp_gpu::shader_cache`).
    Vignette,
    /// The darker vignette when aiming or moving fast (`apps/larp` `hooks::aim_vignette`).
    AimVignette,
    /// The screen gradient behind the dark screen edges, in the composite and the
    /// local-exposure grid (`larp_gpu::shader_cache`).
    DarkEdges,
    /// Heat-haze shimmer distortion in `PS_EarlyComposite_HeatHaze_*` and
    /// `CS_*ApplyDiffusionInScattering_HeatHaze` (`larp_gpu::shader_cache`).
    HeatHaze,
    /// Shorter rays and fewer reflections on rough surfaces (`hustler-pc` `engine::light_rays`).
    /// On: the title's own values.
    RayDetail,
}

/// A size as one number, a [`Choice`]'s value for [`Target::OutputSize`]:
/// width x 65536 + height. Both sides are below 65536, so the number is
/// below 2^32 and an f64 holds it exactly; [`size_of`] gives the two back.
pub const fn size(width: u32, height: u32) -> f64 {
    (width as u64 * 65536 + height as u64) as f64
}

/// The width and the height of a number made by [`size`].
pub fn size_of(v: f64) -> (u32, u32) {
    let n = v as u64;
    ((n >> 16) as u32, (n & 0xFFFF) as u32)
}

/// The output sizes in the title's own fixed mode list (all 16:9). Any
/// other size of the Resolution option needs `larp-ultrawide`'s
/// any-resolution patches to be shown at that size.
pub const TITLE_SIZES: [(u32, u32); 5] = [
    (3840, 2160),
    (2560, 1440),
    (1920, 1080),
    (1664, 936),
    (1280, 720),
];

/// Whether the title lists `(width, height)` itself ([`TITLE_SIZES`]).
pub fn title_lists(width: u32, height: u32) -> bool {
    TITLE_SIZES.contains(&(width, height))
}

/// The largest the title's UI plane (its second set of back buffers) gets
/// for a `width` x `height` output, for the back-buffer budget: 3840x2160
/// for the sizes it lists; for any other, the size `larp-ultrawide` lays
/// the UI out at with default HUD scale, including the pause map adjustment
/// at native scale. On Series S the patches set the plane's target to this
/// size while `larp_hle` keeps `uiResolution` at 3840x2160.
pub fn ui_plane(width: u32, height: u32) -> (u32, u32) {
    if width == 0 || height == 0 || title_lists(width, height) {
        return (3840, 2160);
    }
    let (w, h) = (f64::from(width), f64::from(height));
    let mut k = (2160.0 / h)
        .max(3840.0 / w)
        .max(1.0)
        .min(16384.0 / w.max(h));
    if (k - 1.0).abs() <= 1e-3 {
        if u64::from(width) * 9 == u64::from(height) * 16 {
            return (width, height);
        }
        k = 1.01;
    }
    ((w * k).round() as u32, (h * k).round() as u32)
}

/// The size a `LARP_RESOLUTION`-style text names, if it is one of the
/// Resolution option's choices (case ignored, e.g. `2560x1600`).
pub fn output_choice(text: &str) -> Option<(u32, u32)> {
    let def = SETTINGS
        .iter()
        .find(|s| matches!(s.target, Target::OutputSize { .. }))?;
    def.choices
        .iter()
        .find(|c| c.text.eq_ignore_ascii_case(text.trim()))
        .map(|c| size_of(c.value))
}

/// When a changed value reaches the game.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum When {
    /// While it runs: the title does not list the field among those
    /// whose change needs a restart (`frame_settings_needs_restart_cmp`),
    /// and the change goes the way the title's own changes go (its
    /// settings manager's set, then its commit at the manager's update).
    Now,
    /// While it runs, by the title's frame reset: the title lists the
    /// field among those whose change it keeps apart
    /// (`frame_settings_needs_restart_cmp`). Its settings manager's set
    /// puts such a change into its restart-pending block and asks for a
    /// frame reset; at the next frame boundary the render thread commits
    /// the block, gives the alias pool back, runs the 48 callbacks that
    /// make the targets, pools and passes again from the current
    /// settings, and builds the pool anew (the frame reset).
    /// The change goes to the same set as one that takes
    /// effect at once.
    Reset,
    /// At the next start, for the reason given. Only [`Setting::at_launch`]
    /// options are excluded from the file and menu.
    Start(&'static str),
}

/// The page of the menu and the section of the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    /// Fields whose effect was read in the title's code, and the layer's
    /// own option.
    Picture,
    /// Fields the title reads whose effect on this host is not known.
    Untested,
}

/// One value offered: its text in the file and the menu, and the number
/// stored (as the field's kind; for one of the layer's own options, as its
/// [`Target`] says).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Choice {
    pub text: &'static str,
    pub value: f64,
}

/// One option: of the file and the menu, or given at the launch alone
/// ([`Setting::at_launch`]).
#[derive(Debug, Clone, Copy)]
pub struct Setting {
    /// The file's key (ours, not the title's); the option's name in the log.
    pub key: &'static str,
    pub page: Page,
    pub label: &'static str,
    /// What it does, in one line.
    pub about: &'static str,
    pub target: Target,
    pub choices: &'static [Choice],
    pub when: When,
    /// An environment variable that sets the same thing and wins over
    /// the file.
    pub env: Option<&'static str>,
}

impl Setting {
    /// Parsed and preserved in settings.ini, never listed by either settings UI.
    pub const fn ini_only(&self) -> bool {
        matches!(self.target, Target::FrameWarp)
    }


    /// Whether the option is given at the launch alone, by its environment
    /// variable: the output size, which the launcher passes through
    /// `LARP_RESOLUTION` instead of writing into `settings.ini`.
    pub const fn at_launch(&self) -> bool {
        matches!(self.target, Target::OutputSize { .. })
    }
}

/// An option given at the launch alone has a variable to be given by.
const _: () = {
    let mut i = 0;
    while i < SETTINGS.len() {
        assert!(!SETTINGS[i].at_launch() || SETTINGS[i].env.is_some());
        i += 1;
    }
};

const fn c(text: &'static str, value: f64) -> Choice {
    Choice { text, value }
}

// Keep the INI text and the slider's numeric steps identical.
macro_rules! degrees {
    ($($angle:literal),+ $(,)?) => {
        &[$(c(stringify!($angle), $angle as f64)),+]
    };
}

const SWITCH: &[Choice] = &[c("off", 0.0), c("on", 1.0)];
/// The title's quality levels (its enum table 0x146D70D18 also has
/// Custom 4 and Special 5, which are not offered).
const QUALITY: &[Choice] = &[c("low", 0.0), c("medium", 1.0), c("high", 2.0), c("ultra", 3.0)];
const DRAW_SCALE: &[Choice] = &[
    c("20%", 0.20),
    c("30%", 0.30),
    c("40%", 0.40),
    c("50%", 0.50),
    c("60%", 0.60),
    c("70%", 0.70),
    c("80%", 0.80),
    c("90%", 0.90),
    c("100%", 1.0),
    c("125%", 1.25),
    c("150%", 1.50),
];
const PANEL_SCALES: &[Choice] = &[
    c("50%", 0.50),
    c("75%", 0.75),
    c("100%", 1.0),
    c("125%", 1.25),
    c("150%", 1.50),
    c("200%", 2.0),
    c("250%", 2.5),
];

/// The F9 overlay's corner.
const PANEL_SIDES: &[Choice] = &[c("left", 0.0), c("right", 1.0)];

const DENSITY_SCALE: &[Choice] = &[
    c("0%", 0.0),
    c("10%", 0.10),
    c("25%", 0.25),
    c("40%", 0.40),
    c("50%", 0.50),
    c("65%", 0.65),
    c("75%", 0.75),
    c("85%", 0.85),
    c("100%", 1.0),
    c("125%", 1.25),
    c("150%", 1.50),
];

const fn field(at: usize, kind: Kind) -> Target {
    Target::Field { at, kind }
}

/// One of DLSS 5's strengths.
const fn neural(key: &'static str, label: &'static str, about: &'static str, which: u8) -> Setting {
    const PARTS: &[Choice] = &[
        c("0%", 0.0),
        c("5%", 0.05),
        c("10%", 0.1),
        c("15%", 0.15),
        c("20%", 0.2),
        c("25%", 0.25),
        c("30%", 0.3),
        c("35%", 0.35),
        c("40%", 0.4),
        c("45%", 0.45),
        c("50%", 0.5),
        c("55%", 0.55),
        c("60%", 0.6),
        c("65%", 0.65),
        c("70%", 0.7),
        c("75%", 0.75),
        c("80%", 0.8),
        c("85%", 0.85),
        c("90%", 0.9),
        c("95%", 0.95),
        c("100%", 1.0),
    ];
    Setting { key, page: Page::Picture, label, about, target: Target::NeuralStrength(which), choices: PARTS, when: When::Now, env: None }
}

const fn untested(
    key: &'static str,
    label: &'static str,
    about: &'static str,
    at: usize,
    kind: Kind,
    choices: &'static [Choice],
    when: When,
) -> Setting {
    Setting { key, page: Page::Untested, label, about, target: field(at, kind), choices, when, env: None }
}

/// Every option: those of the file and the menu in their order there, and
/// the one given at the launch alone. Left out of the
/// title's graphics, advanced graphics and video parts: what the layer's
/// presentation decides on this host (adapter and output, the other
/// resolutions, refresh rate, the window, triple buffering) and the HDR
/// fields (the layer's swap chain is not an HDR one).
pub const SETTINGS: &[Setting] = &[
    Setting {
        key: "resolution",
        page: Page::Picture,
        label: "Resolution",
        about: "Output size the title renders at: its window, its back buffers and the targets sized from the output (the render size is a part of it).",
        // video.resolutionFullscreen: frame_settings_fill_device_cfg copies
        // it into the device config and takes the mode of that size from
        // the title's own fixed list ([`TITLE_SIZES`]; one not in it
        // becomes a listed one there, while the frame resets take the
        // setting as it is). rdev_init makes the window and the back
        // buffers at the config's size, once; nothing makes the back
        // buffers again for a changed size. For unlisted sizes (16:10
        // and 3440x1440), `apps/larp` starts `larp-ultrawide`'s any-resolution
        // patches for them, which put the size in the list and give the
        // camera, the UI and the render pools its aspect.
        target: Target::OutputSize { width_at: 0x654, height_at: 0x658 },
        choices: &[
            c("5120x2160", size(5120, 2160)),
            c("5120x1440", size(5120, 1440)),
            c("3840x2400", size(3840, 2400)),
            c("3840x2160", size(3840, 2160)),
            c("3840x1600", size(3840, 1600)),
            c("3440x1440", size(3440, 1440)),
            c("2880x1800", size(2880, 1800)),
            c("2560x1600", size(2560, 1600)),
            c("2560x1440", size(2560, 1440)),
            c("2560x1080", size(2560, 1080)),
            c("1920x1200", size(1920, 1200)),
            c("1920x1080", size(1920, 1080)),
            c("1680x1050", size(1680, 1050)),
            c("1664x936", size(1664, 936)),
            c("1440x900", size(1440, 900)),
            c("1280x800", size(1280, 800)),
            c("1280x720", size(1280, 720)),
        ],
        when: When::Start("the title makes its window and back buffers at this size once, at start"),
        env: Some("LARP_RESOLUTION"),
    },
    Setting {
        key: "display_mode",
        page: Page::Picture,
        label: "Window mode",
        about: "Borderless: fills the whole monitor with Direct Flip and instant Alt+Tab (default). Windowed: standard movable window with a frame. Alt+Enter toggles while playing.",
        target: Target::DisplayMode,
        choices: &[c("borderless", 1.0), c("windowed", 0.0)],
        when: When::Now,
        env: Some("LARP_DISPLAY_MODE"),
    },
    Setting {
        key: "hdr",
        page: Page::Picture,
        label: "HDR10",
        about: "HDR10 output (BT.2020 PQ). Windows HDR is switched on for your display while the game runs, if the display has it; without it the picture stays SDR. DLSS 5 rests in HDR.",
        target: Target::Hdr,
        choices: &[c("off", 0.0), c("on", 1.0)],
        when: When::Start("the title queries HDR capability once at startup"),
        env: Some("LARP_HDR"),
    },
    Setting {
        key: "hdr_tonemap",
        page: Page::Picture,
        label: "HDR tone mapper",
        about: "Tone mapping and grading before the HUD in HDR (native RenoDX-style HDR). RenoDRT is the reference; RenoDX: clshortfuse's own RenoDRT and grading (its shader library, with the four RenoDX rows below); Game keeps the game's own curve with the grading below; Off leaves the game's picture untouched. Taken now; whether it runs at all is decided at the start (HDR on).",
        target: Target::HdrTonemap { field: 0 },
        choices: &[c("off", -1.0), c("game", 0.0), c("renodrt", 1.0), c("aces", 2.0), c("dice", 3.0), c("reinhard", 4.0), c("renodx", 5.0), c("psychov", 6.0)],
        when: When::Now,
        env: Some("LARP_HDR_TONEMAP"),
    },
    Setting {
        key: "hdr_peak_nits",
        page: Page::Picture,
        label: "HDR peak brightness",
        about: "The brightest the tone mapper lets highlights go, in nits; display: what Windows reports for the monitor (run Windows HDR Calibration for it to be right).",
        target: Target::HdrTonemap { field: 1 },
        choices: &[c("display", 0.0), c("100", 100.0), c("125", 125.0), c("150", 150.0), c("175", 175.0), c("200", 200.0), c("225", 225.0), c("250", 250.0), c("275", 275.0), c("300", 300.0), c("325", 325.0), c("350", 350.0), c("375", 375.0), c("400", 400.0), c("425", 425.0), c("450", 450.0), c("475", 475.0), c("500", 500.0), c("525", 525.0), c("550", 550.0), c("575", 575.0), c("600", 600.0), c("625", 625.0), c("650", 650.0), c("675", 675.0), c("700", 700.0), c("725", 725.0), c("750", 750.0), c("775", 775.0), c("800", 800.0), c("825", 825.0), c("850", 850.0), c("875", 875.0), c("900", 900.0), c("925", 925.0), c("950", 950.0), c("975", 975.0), c("1000", 1000.0), c("1025", 1025.0), c("1050", 1050.0), c("1075", 1075.0), c("1100", 1100.0), c("1125", 1125.0), c("1150", 1150.0), c("1175", 1175.0), c("1200", 1200.0), c("1225", 1225.0), c("1250", 1250.0), c("1275", 1275.0), c("1300", 1300.0), c("1325", 1325.0), c("1350", 1350.0), c("1375", 1375.0), c("1400", 1400.0), c("1425", 1425.0), c("1450", 1450.0), c("1475", 1475.0), c("1500", 1500.0), c("1525", 1525.0), c("1550", 1550.0), c("1575", 1575.0), c("1600", 1600.0), c("1625", 1625.0), c("1650", 1650.0), c("1675", 1675.0), c("1700", 1700.0), c("1725", 1725.0), c("1750", 1750.0), c("1775", 1775.0), c("1800", 1800.0), c("1825", 1825.0), c("1850", 1850.0), c("1875", 1875.0), c("1900", 1900.0), c("1925", 1925.0), c("1950", 1950.0), c("1975", 1975.0), c("2000", 2000.0), c("2100", 2100.0), c("2200", 2200.0), c("2300", 2300.0), c("2400", 2400.0), c("2500", 2500.0), c("2600", 2600.0), c("2700", 2700.0), c("2800", 2800.0), c("2900", 2900.0), c("3000", 3000.0), c("3100", 3100.0), c("3200", 3200.0), c("3300", 3300.0), c("3400", 3400.0), c("3500", 3500.0), c("3600", 3600.0), c("3700", 3700.0), c("3800", 3800.0), c("3900", 3900.0), c("4000", 4000.0), c("4100", 4100.0), c("4200", 4200.0), c("4300", 4300.0), c("4400", 4400.0), c("4500", 4500.0), c("4600", 4600.0), c("4700", 4700.0), c("4800", 4800.0), c("4900", 4900.0), c("5000", 5000.0), c("5100", 5100.0), c("5200", 5200.0), c("5300", 5300.0), c("5400", 5400.0), c("5500", 5500.0), c("5600", 5600.0), c("5700", 5700.0), c("5800", 5800.0), c("5900", 5900.0), c("6000", 6000.0), c("6100", 6100.0), c("6200", 6200.0), c("6300", 6300.0), c("6400", 6400.0), c("6500", 6500.0), c("6600", 6600.0), c("6700", 6700.0), c("6800", 6800.0), c("6900", 6900.0), c("7000", 7000.0), c("7100", 7100.0), c("7200", 7200.0), c("7300", 7300.0), c("7400", 7400.0), c("7500", 7500.0), c("7600", 7600.0), c("7700", 7700.0), c("7800", 7800.0), c("7900", 7900.0), c("8000", 8000.0), c("8100", 8100.0), c("8200", 8200.0), c("8300", 8300.0), c("8400", 8400.0), c("8500", 8500.0), c("8600", 8600.0), c("8700", 8700.0), c("8800", 8800.0), c("8900", 8900.0), c("9000", 9000.0), c("9100", 9100.0), c("9200", 9200.0), c("9300", 9300.0), c("9400", 9400.0), c("9500", 9500.0), c("9600", 9600.0), c("9700", 9700.0), c("9800", 9800.0), c("9900", 9900.0), c("10000", 10000.0)],
        when: When::Now,
        env: Some("LARP_HDR_PEAK_NITS"),
    },
    Setting {
        key: "hdr_game_nits",
        page: Page::Picture,
        label: "HDR scene paper white",
        about: "How bright the scene's white is in HDR, in nits (203 the reference; 150 to 300 to taste). The HUD has its own.",
        target: Target::HdrTonemap { field: 2 },
        choices: &[c("80", 80.0), c("81", 81.0), c("82", 82.0), c("83", 83.0), c("84", 84.0), c("85", 85.0), c("86", 86.0), c("87", 87.0), c("88", 88.0), c("89", 89.0), c("90", 90.0), c("91", 91.0), c("92", 92.0), c("93", 93.0), c("94", 94.0), c("95", 95.0), c("96", 96.0), c("97", 97.0), c("98", 98.0), c("99", 99.0), c("100", 100.0), c("101", 101.0), c("102", 102.0), c("103", 103.0), c("104", 104.0), c("105", 105.0), c("106", 106.0), c("107", 107.0), c("108", 108.0), c("109", 109.0), c("110", 110.0), c("111", 111.0), c("112", 112.0), c("113", 113.0), c("114", 114.0), c("115", 115.0), c("116", 116.0), c("117", 117.0), c("118", 118.0), c("119", 119.0), c("120", 120.0), c("121", 121.0), c("122", 122.0), c("123", 123.0), c("124", 124.0), c("125", 125.0), c("126", 126.0), c("127", 127.0), c("128", 128.0), c("129", 129.0), c("130", 130.0), c("131", 131.0), c("132", 132.0), c("133", 133.0), c("134", 134.0), c("135", 135.0), c("136", 136.0), c("137", 137.0), c("138", 138.0), c("139", 139.0), c("140", 140.0), c("141", 141.0), c("142", 142.0), c("143", 143.0), c("144", 144.0), c("145", 145.0), c("146", 146.0), c("147", 147.0), c("148", 148.0), c("149", 149.0), c("150", 150.0), c("151", 151.0), c("152", 152.0), c("153", 153.0), c("154", 154.0), c("155", 155.0), c("156", 156.0), c("157", 157.0), c("158", 158.0), c("159", 159.0), c("160", 160.0), c("161", 161.0), c("162", 162.0), c("163", 163.0), c("164", 164.0), c("165", 165.0), c("166", 166.0), c("167", 167.0), c("168", 168.0), c("169", 169.0), c("170", 170.0), c("171", 171.0), c("172", 172.0), c("173", 173.0), c("174", 174.0), c("175", 175.0), c("176", 176.0), c("177", 177.0), c("178", 178.0), c("179", 179.0), c("180", 180.0), c("181", 181.0), c("182", 182.0), c("183", 183.0), c("184", 184.0), c("185", 185.0), c("186", 186.0), c("187", 187.0), c("188", 188.0), c("189", 189.0), c("190", 190.0), c("191", 191.0), c("192", 192.0), c("193", 193.0), c("194", 194.0), c("195", 195.0), c("196", 196.0), c("197", 197.0), c("198", 198.0), c("199", 199.0), c("200", 200.0), c("201", 201.0), c("202", 202.0), c("203", 203.0), c("204", 204.0), c("205", 205.0), c("206", 206.0), c("207", 207.0), c("208", 208.0), c("209", 209.0), c("210", 210.0), c("211", 211.0), c("212", 212.0), c("213", 213.0), c("214", 214.0), c("215", 215.0), c("216", 216.0), c("217", 217.0), c("218", 218.0), c("219", 219.0), c("220", 220.0), c("221", 221.0), c("222", 222.0), c("223", 223.0), c("224", 224.0), c("225", 225.0), c("226", 226.0), c("227", 227.0), c("228", 228.0), c("229", 229.0), c("230", 230.0), c("231", 231.0), c("232", 232.0), c("233", 233.0), c("234", 234.0), c("235", 235.0), c("236", 236.0), c("237", 237.0), c("238", 238.0), c("239", 239.0), c("240", 240.0), c("241", 241.0), c("242", 242.0), c("243", 243.0), c("244", 244.0), c("245", 245.0), c("246", 246.0), c("247", 247.0), c("248", 248.0), c("249", 249.0), c("250", 250.0), c("251", 251.0), c("252", 252.0), c("253", 253.0), c("254", 254.0), c("255", 255.0), c("256", 256.0), c("257", 257.0), c("258", 258.0), c("259", 259.0), c("260", 260.0), c("261", 261.0), c("262", 262.0), c("263", 263.0), c("264", 264.0), c("265", 265.0), c("266", 266.0), c("267", 267.0), c("268", 268.0), c("269", 269.0), c("270", 270.0), c("271", 271.0), c("272", 272.0), c("273", 273.0), c("274", 274.0), c("275", 275.0), c("276", 276.0), c("277", 277.0), c("278", 278.0), c("279", 279.0), c("280", 280.0), c("281", 281.0), c("282", 282.0), c("283", 283.0), c("284", 284.0), c("285", 285.0), c("286", 286.0), c("287", 287.0), c("288", 288.0), c("289", 289.0), c("290", 290.0), c("291", 291.0), c("292", 292.0), c("293", 293.0), c("294", 294.0), c("295", 295.0), c("296", 296.0), c("297", 297.0), c("298", 298.0), c("299", 299.0), c("300", 300.0), c("301", 301.0), c("302", 302.0), c("303", 303.0), c("304", 304.0), c("305", 305.0), c("306", 306.0), c("307", 307.0), c("308", 308.0), c("309", 309.0), c("310", 310.0), c("311", 311.0), c("312", 312.0), c("313", 313.0), c("314", 314.0), c("315", 315.0), c("316", 316.0), c("317", 317.0), c("318", 318.0), c("319", 319.0), c("320", 320.0), c("321", 321.0), c("322", 322.0), c("323", 323.0), c("324", 324.0), c("325", 325.0), c("326", 326.0), c("327", 327.0), c("328", 328.0), c("329", 329.0), c("330", 330.0), c("331", 331.0), c("332", 332.0), c("333", 333.0), c("334", 334.0), c("335", 335.0), c("336", 336.0), c("337", 337.0), c("338", 338.0), c("339", 339.0), c("340", 340.0), c("341", 341.0), c("342", 342.0), c("343", 343.0), c("344", 344.0), c("345", 345.0), c("346", 346.0), c("347", 347.0), c("348", 348.0), c("349", 349.0), c("350", 350.0), c("351", 351.0), c("352", 352.0), c("353", 353.0), c("354", 354.0), c("355", 355.0), c("356", 356.0), c("357", 357.0), c("358", 358.0), c("359", 359.0), c("360", 360.0), c("361", 361.0), c("362", 362.0), c("363", 363.0), c("364", 364.0), c("365", 365.0), c("366", 366.0), c("367", 367.0), c("368", 368.0), c("369", 369.0), c("370", 370.0), c("371", 371.0), c("372", 372.0), c("373", 373.0), c("374", 374.0), c("375", 375.0), c("376", 376.0), c("377", 377.0), c("378", 378.0), c("379", 379.0), c("380", 380.0), c("381", 381.0), c("382", 382.0), c("383", 383.0), c("384", 384.0), c("385", 385.0), c("386", 386.0), c("387", 387.0), c("388", 388.0), c("389", 389.0), c("390", 390.0), c("391", 391.0), c("392", 392.0), c("393", 393.0), c("394", 394.0), c("395", 395.0), c("396", 396.0), c("397", 397.0), c("398", 398.0), c("399", 399.0), c("400", 400.0), c("401", 401.0), c("402", 402.0), c("403", 403.0), c("404", 404.0), c("405", 405.0), c("406", 406.0), c("407", 407.0), c("408", 408.0), c("409", 409.0), c("410", 410.0), c("411", 411.0), c("412", 412.0), c("413", 413.0), c("414", 414.0), c("415", 415.0), c("416", 416.0), c("417", 417.0), c("418", 418.0), c("419", 419.0), c("420", 420.0), c("421", 421.0), c("422", 422.0), c("423", 423.0), c("424", 424.0), c("425", 425.0), c("426", 426.0), c("427", 427.0), c("428", 428.0), c("429", 429.0), c("430", 430.0), c("431", 431.0), c("432", 432.0), c("433", 433.0), c("434", 434.0), c("435", 435.0), c("436", 436.0), c("437", 437.0), c("438", 438.0), c("439", 439.0), c("440", 440.0), c("441", 441.0), c("442", 442.0), c("443", 443.0), c("444", 444.0), c("445", 445.0), c("446", 446.0), c("447", 447.0), c("448", 448.0), c("449", 449.0), c("450", 450.0), c("451", 451.0), c("452", 452.0), c("453", 453.0), c("454", 454.0), c("455", 455.0), c("456", 456.0), c("457", 457.0), c("458", 458.0), c("459", 459.0), c("460", 460.0), c("461", 461.0), c("462", 462.0), c("463", 463.0), c("464", 464.0), c("465", 465.0), c("466", 466.0), c("467", 467.0), c("468", 468.0), c("469", 469.0), c("470", 470.0), c("471", 471.0), c("472", 472.0), c("473", 473.0), c("474", 474.0), c("475", 475.0), c("476", 476.0), c("477", 477.0), c("478", 478.0), c("479", 479.0), c("480", 480.0), c("481", 481.0), c("482", 482.0), c("483", 483.0), c("484", 484.0), c("485", 485.0), c("486", 486.0), c("487", 487.0), c("488", 488.0), c("489", 489.0), c("490", 490.0), c("491", 491.0), c("492", 492.0), c("493", 493.0), c("494", 494.0), c("495", 495.0), c("496", 496.0), c("497", 497.0), c("498", 498.0), c("499", 499.0), c("500", 500.0)],
        when: When::Now,
        env: Some("LARP_HDR_GAME_NITS"),
    },
    Setting {
        key: "hdr_vignette",
        page: Page::Picture,
        label: "HDR vignette",
        about: "Controls HDR vignette strength for the current picture. 1 keeps the game's strength and 0 removes it.",
        target: Target::HdrTonemap { field: 14 },
        choices: &[c("0.00", 0.0), c("0.01", 0.01), c("0.02", 0.02), c("0.03", 0.03), c("0.04", 0.04), c("0.05", 0.05), c("0.06", 0.06), c("0.07", 0.07), c("0.08", 0.08), c("0.09", 0.09), c("0.10", 0.1), c("0.11", 0.11), c("0.12", 0.12), c("0.13", 0.13), c("0.14", 0.14), c("0.15", 0.15), c("0.16", 0.16), c("0.17", 0.17), c("0.18", 0.18), c("0.19", 0.19), c("0.20", 0.2), c("0.21", 0.21), c("0.22", 0.22), c("0.23", 0.23), c("0.24", 0.24), c("0.25", 0.25), c("0.26", 0.26), c("0.27", 0.27), c("0.28", 0.28), c("0.29", 0.29), c("0.30", 0.3), c("0.31", 0.31), c("0.32", 0.32), c("0.33", 0.33), c("0.34", 0.34), c("0.35", 0.35), c("0.36", 0.36), c("0.37", 0.37), c("0.38", 0.38), c("0.39", 0.39), c("0.40", 0.4), c("0.41", 0.41), c("0.42", 0.42), c("0.43", 0.43), c("0.44", 0.44), c("0.45", 0.45), c("0.46", 0.46), c("0.47", 0.47), c("0.48", 0.48), c("0.49", 0.49), c("0.50", 0.5), c("0.51", 0.51), c("0.52", 0.52), c("0.53", 0.53), c("0.54", 0.54), c("0.55", 0.55), c("0.56", 0.56), c("0.57", 0.57), c("0.58", 0.58), c("0.59", 0.59), c("0.60", 0.6), c("0.61", 0.61), c("0.62", 0.62), c("0.63", 0.63), c("0.64", 0.64), c("0.65", 0.65), c("0.66", 0.66), c("0.67", 0.67), c("0.68", 0.68), c("0.69", 0.69), c("0.70", 0.7), c("0.71", 0.71), c("0.72", 0.72), c("0.73", 0.73), c("0.74", 0.74), c("0.75", 0.75), c("0.76", 0.76), c("0.77", 0.77), c("0.78", 0.78), c("0.79", 0.79), c("0.80", 0.8), c("0.81", 0.81), c("0.82", 0.82), c("0.83", 0.83), c("0.84", 0.84), c("0.85", 0.85), c("0.86", 0.86), c("0.87", 0.87), c("0.88", 0.88), c("0.89", 0.89), c("0.90", 0.9), c("0.91", 0.91), c("0.92", 0.92), c("0.93", 0.93), c("0.94", 0.94), c("0.95", 0.95), c("0.96", 0.96), c("0.97", 0.97), c("0.98", 0.98), c("0.99", 0.99), c("1.00", 1.0), c("1.01", 1.01), c("1.02", 1.02), c("1.03", 1.03), c("1.04", 1.04), c("1.05", 1.05), c("1.06", 1.06), c("1.07", 1.07), c("1.08", 1.08), c("1.09", 1.09), c("1.10", 1.1), c("1.11", 1.11), c("1.12", 1.12), c("1.13", 1.13), c("1.14", 1.14), c("1.15", 1.15), c("1.16", 1.16), c("1.17", 1.17), c("1.18", 1.18), c("1.19", 1.19), c("1.20", 1.2), c("1.21", 1.21), c("1.22", 1.22), c("1.23", 1.23), c("1.24", 1.24), c("1.25", 1.25), c("1.26", 1.26), c("1.27", 1.27), c("1.28", 1.28), c("1.29", 1.29), c("1.30", 1.3), c("1.31", 1.31), c("1.32", 1.32), c("1.33", 1.33), c("1.34", 1.34), c("1.35", 1.35), c("1.36", 1.36), c("1.37", 1.37), c("1.38", 1.38), c("1.39", 1.39), c("1.40", 1.4), c("1.41", 1.41), c("1.42", 1.42), c("1.43", 1.43), c("1.44", 1.44), c("1.45", 1.45), c("1.46", 1.46), c("1.47", 1.47), c("1.48", 1.48), c("1.49", 1.49), c("1.50", 1.5), c("1.51", 1.51), c("1.52", 1.52), c("1.53", 1.53), c("1.54", 1.54), c("1.55", 1.55), c("1.56", 1.56), c("1.57", 1.57), c("1.58", 1.58), c("1.59", 1.59), c("1.60", 1.6), c("1.61", 1.61), c("1.62", 1.62), c("1.63", 1.63), c("1.64", 1.64), c("1.65", 1.65), c("1.66", 1.66), c("1.67", 1.67), c("1.68", 1.68), c("1.69", 1.69), c("1.70", 1.7), c("1.71", 1.71), c("1.72", 1.72), c("1.73", 1.73), c("1.74", 1.74), c("1.75", 1.75), c("1.76", 1.76), c("1.77", 1.77), c("1.78", 1.78), c("1.79", 1.79), c("1.80", 1.8), c("1.81", 1.81), c("1.82", 1.82), c("1.83", 1.83), c("1.84", 1.84), c("1.85", 1.85), c("1.86", 1.86), c("1.87", 1.87), c("1.88", 1.88), c("1.89", 1.89), c("1.90", 1.9), c("1.91", 1.91), c("1.92", 1.92), c("1.93", 1.93), c("1.94", 1.94), c("1.95", 1.95), c("1.96", 1.96), c("1.97", 1.97), c("1.98", 1.98), c("1.99", 1.99), c("2.00", 2.0)],
        when: When::Now,
        env: Some("LARP_HDR_VIGNETTE"),
    },
    Setting {
        key: "hdr_black_floor",
        page: Page::Picture,
        label: "HDR black floor",
        about: "Lowers raised blacks toward true black without crushing shadows (OLEDs: 0.05 to 0.2).",
        target: Target::HdrTonemap { field: 11 },
        choices: &[c("0.000", 0.0), c("0.005", 0.005), c("0.010", 0.01), c("0.015", 0.015), c("0.020", 0.02), c("0.025", 0.025), c("0.030", 0.03), c("0.035", 0.035), c("0.040", 0.04), c("0.045", 0.045), c("0.050", 0.05), c("0.055", 0.055), c("0.060", 0.06), c("0.065", 0.065), c("0.070", 0.07), c("0.075", 0.075), c("0.080", 0.08), c("0.085", 0.085), c("0.090", 0.09), c("0.095", 0.095), c("0.100", 0.1), c("0.105", 0.105), c("0.110", 0.11), c("0.115", 0.115), c("0.120", 0.12), c("0.125", 0.125), c("0.130", 0.13), c("0.135", 0.135), c("0.140", 0.14), c("0.145", 0.145), c("0.150", 0.15), c("0.155", 0.155), c("0.160", 0.16), c("0.165", 0.165), c("0.170", 0.17), c("0.175", 0.175), c("0.180", 0.18), c("0.185", 0.185), c("0.190", 0.19), c("0.195", 0.195), c("0.200", 0.2), c("0.205", 0.205), c("0.210", 0.21), c("0.215", 0.215), c("0.220", 0.22), c("0.225", 0.225), c("0.230", 0.23), c("0.235", 0.235), c("0.240", 0.24), c("0.245", 0.245), c("0.250", 0.25), c("0.255", 0.255), c("0.260", 0.26), c("0.265", 0.265), c("0.270", 0.27), c("0.275", 0.275), c("0.280", 0.28), c("0.285", 0.285), c("0.290", 0.29), c("0.295", 0.295), c("0.300", 0.3), c("0.305", 0.305), c("0.310", 0.31), c("0.315", 0.315), c("0.320", 0.32), c("0.325", 0.325), c("0.330", 0.33), c("0.335", 0.335), c("0.340", 0.34), c("0.345", 0.345), c("0.350", 0.35), c("0.355", 0.355), c("0.360", 0.36), c("0.365", 0.365), c("0.370", 0.37), c("0.375", 0.375), c("0.380", 0.38), c("0.385", 0.385), c("0.390", 0.39), c("0.395", 0.395), c("0.400", 0.4), c("0.405", 0.405), c("0.410", 0.41), c("0.415", 0.415), c("0.420", 0.42), c("0.425", 0.425), c("0.430", 0.43), c("0.435", 0.435), c("0.440", 0.44), c("0.445", 0.445), c("0.450", 0.45), c("0.455", 0.455), c("0.460", 0.46), c("0.465", 0.465), c("0.470", 0.47), c("0.475", 0.475), c("0.480", 0.48), c("0.485", 0.485), c("0.490", 0.49), c("0.495", 0.495), c("0.500", 0.5), c("0.505", 0.505), c("0.510", 0.51), c("0.515", 0.515), c("0.520", 0.52), c("0.525", 0.525), c("0.530", 0.53), c("0.535", 0.535), c("0.540", 0.54), c("0.545", 0.545), c("0.550", 0.55), c("0.555", 0.555), c("0.560", 0.56), c("0.565", 0.565), c("0.570", 0.57), c("0.575", 0.575), c("0.580", 0.58), c("0.585", 0.585), c("0.590", 0.59), c("0.595", 0.595), c("0.600", 0.6), c("0.605", 0.605), c("0.610", 0.61), c("0.615", 0.615), c("0.620", 0.62), c("0.625", 0.625), c("0.630", 0.63), c("0.635", 0.635), c("0.640", 0.64), c("0.645", 0.645), c("0.650", 0.65), c("0.655", 0.655), c("0.660", 0.66), c("0.665", 0.665), c("0.670", 0.67), c("0.675", 0.675), c("0.680", 0.68), c("0.685", 0.685), c("0.690", 0.69), c("0.695", 0.695), c("0.700", 0.7), c("0.705", 0.705), c("0.710", 0.71), c("0.715", 0.715), c("0.720", 0.72), c("0.725", 0.725), c("0.730", 0.73), c("0.735", 0.735), c("0.740", 0.74), c("0.745", 0.745), c("0.750", 0.75), c("0.755", 0.755), c("0.760", 0.76), c("0.765", 0.765), c("0.770", 0.77), c("0.775", 0.775), c("0.780", 0.78), c("0.785", 0.785), c("0.790", 0.79), c("0.795", 0.795), c("0.800", 0.8), c("0.805", 0.805), c("0.810", 0.81), c("0.815", 0.815), c("0.820", 0.82), c("0.825", 0.825), c("0.830", 0.83), c("0.835", 0.835), c("0.840", 0.84), c("0.845", 0.845), c("0.850", 0.85), c("0.855", 0.855), c("0.860", 0.86), c("0.865", 0.865), c("0.870", 0.87), c("0.875", 0.875), c("0.880", 0.88), c("0.885", 0.885), c("0.890", 0.89), c("0.895", 0.895), c("0.900", 0.9), c("0.905", 0.905), c("0.910", 0.91), c("0.915", 0.915), c("0.920", 0.92), c("0.925", 0.925), c("0.930", 0.93), c("0.935", 0.935), c("0.940", 0.94), c("0.945", 0.945), c("0.950", 0.95), c("0.955", 0.955), c("0.960", 0.96), c("0.965", 0.965), c("0.970", 0.97), c("0.975", 0.975), c("0.980", 0.98), c("0.985", 0.985), c("0.990", 0.99), c("0.995", 0.995), c("1.000", 1.0)],
        when: When::Now,
        env: Some("LARP_HDR_FLARE"),
    },
    Setting {
        key: "hdr_exposure",
        page: Page::Picture,
        label: "HDR exposure",
        about: "A linear exposure multiplier before tone mapping (1 neutral).",
        target: Target::HdrTonemap { field: 4 },
        choices: &[c("0.05", 0.05), c("0.06", 0.06), c("0.07", 0.07), c("0.08", 0.08), c("0.09", 0.09), c("0.10", 0.1), c("0.11", 0.11), c("0.12", 0.12), c("0.13", 0.13), c("0.14", 0.14), c("0.15", 0.15), c("0.16", 0.16), c("0.17", 0.17), c("0.18", 0.18), c("0.19", 0.19), c("0.20", 0.2), c("0.21", 0.21), c("0.22", 0.22), c("0.23", 0.23), c("0.24", 0.24), c("0.25", 0.25), c("0.26", 0.26), c("0.27", 0.27), c("0.28", 0.28), c("0.29", 0.29), c("0.30", 0.3), c("0.31", 0.31), c("0.32", 0.32), c("0.33", 0.33), c("0.34", 0.34), c("0.35", 0.35), c("0.36", 0.36), c("0.37", 0.37), c("0.38", 0.38), c("0.39", 0.39), c("0.40", 0.4), c("0.41", 0.41), c("0.42", 0.42), c("0.43", 0.43), c("0.44", 0.44), c("0.45", 0.45), c("0.46", 0.46), c("0.47", 0.47), c("0.48", 0.48), c("0.49", 0.49), c("0.50", 0.5), c("0.51", 0.51), c("0.52", 0.52), c("0.53", 0.53), c("0.54", 0.54), c("0.55", 0.55), c("0.56", 0.56), c("0.57", 0.57), c("0.58", 0.58), c("0.59", 0.59), c("0.60", 0.6), c("0.61", 0.61), c("0.62", 0.62), c("0.63", 0.63), c("0.64", 0.64), c("0.65", 0.65), c("0.66", 0.66), c("0.67", 0.67), c("0.68", 0.68), c("0.69", 0.69), c("0.70", 0.7), c("0.71", 0.71), c("0.72", 0.72), c("0.73", 0.73), c("0.74", 0.74), c("0.75", 0.75), c("0.76", 0.76), c("0.77", 0.77), c("0.78", 0.78), c("0.79", 0.79), c("0.80", 0.8), c("0.81", 0.81), c("0.82", 0.82), c("0.83", 0.83), c("0.84", 0.84), c("0.85", 0.85), c("0.86", 0.86), c("0.87", 0.87), c("0.88", 0.88), c("0.89", 0.89), c("0.90", 0.9), c("0.91", 0.91), c("0.92", 0.92), c("0.93", 0.93), c("0.94", 0.94), c("0.95", 0.95), c("0.96", 0.96), c("0.97", 0.97), c("0.98", 0.98), c("0.99", 0.99), c("1.00", 1.0), c("1.01", 1.01), c("1.02", 1.02), c("1.03", 1.03), c("1.04", 1.04), c("1.05", 1.05), c("1.06", 1.06), c("1.07", 1.07), c("1.08", 1.08), c("1.09", 1.09), c("1.10", 1.1), c("1.11", 1.11), c("1.12", 1.12), c("1.13", 1.13), c("1.14", 1.14), c("1.15", 1.15), c("1.16", 1.16), c("1.17", 1.17), c("1.18", 1.18), c("1.19", 1.19), c("1.20", 1.2), c("1.21", 1.21), c("1.22", 1.22), c("1.23", 1.23), c("1.24", 1.24), c("1.25", 1.25), c("1.26", 1.26), c("1.27", 1.27), c("1.28", 1.28), c("1.29", 1.29), c("1.30", 1.3), c("1.31", 1.31), c("1.32", 1.32), c("1.33", 1.33), c("1.34", 1.34), c("1.35", 1.35), c("1.36", 1.36), c("1.37", 1.37), c("1.38", 1.38), c("1.39", 1.39), c("1.40", 1.4), c("1.41", 1.41), c("1.42", 1.42), c("1.43", 1.43), c("1.44", 1.44), c("1.45", 1.45), c("1.46", 1.46), c("1.47", 1.47), c("1.48", 1.48), c("1.49", 1.49), c("1.50", 1.5), c("1.51", 1.51), c("1.52", 1.52), c("1.53", 1.53), c("1.54", 1.54), c("1.55", 1.55), c("1.56", 1.56), c("1.57", 1.57), c("1.58", 1.58), c("1.59", 1.59), c("1.60", 1.6), c("1.61", 1.61), c("1.62", 1.62), c("1.63", 1.63), c("1.64", 1.64), c("1.65", 1.65), c("1.66", 1.66), c("1.67", 1.67), c("1.68", 1.68), c("1.69", 1.69), c("1.70", 1.7), c("1.71", 1.71), c("1.72", 1.72), c("1.73", 1.73), c("1.74", 1.74), c("1.75", 1.75), c("1.76", 1.76), c("1.77", 1.77), c("1.78", 1.78), c("1.79", 1.79), c("1.80", 1.8), c("1.81", 1.81), c("1.82", 1.82), c("1.83", 1.83), c("1.84", 1.84), c("1.85", 1.85), c("1.86", 1.86), c("1.87", 1.87), c("1.88", 1.88), c("1.89", 1.89), c("1.90", 1.9), c("1.91", 1.91), c("1.92", 1.92), c("1.93", 1.93), c("1.94", 1.94), c("1.95", 1.95), c("1.96", 1.96), c("1.97", 1.97), c("1.98", 1.98), c("1.99", 1.99), c("2.00", 2.0), c("2.01", 2.01), c("2.02", 2.02), c("2.03", 2.03), c("2.04", 2.04), c("2.05", 2.05), c("2.06", 2.06), c("2.07", 2.07), c("2.08", 2.08), c("2.09", 2.09), c("2.10", 2.1), c("2.11", 2.11), c("2.12", 2.12), c("2.13", 2.13), c("2.14", 2.14), c("2.15", 2.15), c("2.16", 2.16), c("2.17", 2.17), c("2.18", 2.18), c("2.19", 2.19), c("2.20", 2.2), c("2.21", 2.21), c("2.22", 2.22), c("2.23", 2.23), c("2.24", 2.24), c("2.25", 2.25), c("2.26", 2.26), c("2.27", 2.27), c("2.28", 2.28), c("2.29", 2.29), c("2.30", 2.3), c("2.31", 2.31), c("2.32", 2.32), c("2.33", 2.33), c("2.34", 2.34), c("2.35", 2.35), c("2.36", 2.36), c("2.37", 2.37), c("2.38", 2.38), c("2.39", 2.39), c("2.40", 2.4), c("2.41", 2.41), c("2.42", 2.42), c("2.43", 2.43), c("2.44", 2.44), c("2.45", 2.45), c("2.46", 2.46), c("2.47", 2.47), c("2.48", 2.48), c("2.49", 2.49), c("2.50", 2.5), c("2.51", 2.51), c("2.52", 2.52), c("2.53", 2.53), c("2.54", 2.54), c("2.55", 2.55), c("2.56", 2.56), c("2.57", 2.57), c("2.58", 2.58), c("2.59", 2.59), c("2.60", 2.6), c("2.61", 2.61), c("2.62", 2.62), c("2.63", 2.63), c("2.64", 2.64), c("2.65", 2.65), c("2.66", 2.66), c("2.67", 2.67), c("2.68", 2.68), c("2.69", 2.69), c("2.70", 2.7), c("2.71", 2.71), c("2.72", 2.72), c("2.73", 2.73), c("2.74", 2.74), c("2.75", 2.75), c("2.76", 2.76), c("2.77", 2.77), c("2.78", 2.78), c("2.79", 2.79), c("2.80", 2.8), c("2.81", 2.81), c("2.82", 2.82), c("2.83", 2.83), c("2.84", 2.84), c("2.85", 2.85), c("2.86", 2.86), c("2.87", 2.87), c("2.88", 2.88), c("2.89", 2.89), c("2.90", 2.9), c("2.91", 2.91), c("2.92", 2.92), c("2.93", 2.93), c("2.94", 2.94), c("2.95", 2.95), c("2.96", 2.96), c("2.97", 2.97), c("2.98", 2.98), c("2.99", 2.99), c("3.00", 3.0), c("3.01", 3.01), c("3.02", 3.02), c("3.03", 3.03), c("3.04", 3.04), c("3.05", 3.05), c("3.06", 3.06), c("3.07", 3.07), c("3.08", 3.08), c("3.09", 3.09), c("3.10", 3.1), c("3.11", 3.11), c("3.12", 3.12), c("3.13", 3.13), c("3.14", 3.14), c("3.15", 3.15), c("3.16", 3.16), c("3.17", 3.17), c("3.18", 3.18), c("3.19", 3.19), c("3.20", 3.2), c("3.21", 3.21), c("3.22", 3.22), c("3.23", 3.23), c("3.24", 3.24), c("3.25", 3.25), c("3.26", 3.26), c("3.27", 3.27), c("3.28", 3.28), c("3.29", 3.29), c("3.30", 3.3), c("3.31", 3.31), c("3.32", 3.32), c("3.33", 3.33), c("3.34", 3.34), c("3.35", 3.35), c("3.36", 3.36), c("3.37", 3.37), c("3.38", 3.38), c("3.39", 3.39), c("3.40", 3.4), c("3.41", 3.41), c("3.42", 3.42), c("3.43", 3.43), c("3.44", 3.44), c("3.45", 3.45), c("3.46", 3.46), c("3.47", 3.47), c("3.48", 3.48), c("3.49", 3.49), c("3.50", 3.5), c("3.51", 3.51), c("3.52", 3.52), c("3.53", 3.53), c("3.54", 3.54), c("3.55", 3.55), c("3.56", 3.56), c("3.57", 3.57), c("3.58", 3.58), c("3.59", 3.59), c("3.60", 3.6), c("3.61", 3.61), c("3.62", 3.62), c("3.63", 3.63), c("3.64", 3.64), c("3.65", 3.65), c("3.66", 3.66), c("3.67", 3.67), c("3.68", 3.68), c("3.69", 3.69), c("3.70", 3.7), c("3.71", 3.71), c("3.72", 3.72), c("3.73", 3.73), c("3.74", 3.74), c("3.75", 3.75), c("3.76", 3.76), c("3.77", 3.77), c("3.78", 3.78), c("3.79", 3.79), c("3.80", 3.8), c("3.81", 3.81), c("3.82", 3.82), c("3.83", 3.83), c("3.84", 3.84), c("3.85", 3.85), c("3.86", 3.86), c("3.87", 3.87), c("3.88", 3.88), c("3.89", 3.89), c("3.90", 3.9), c("3.91", 3.91), c("3.92", 3.92), c("3.93", 3.93), c("3.94", 3.94), c("3.95", 3.95), c("3.96", 3.96), c("3.97", 3.97), c("3.98", 3.98), c("3.99", 3.99), c("4.00", 4.0)],
        when: When::Now,
        env: Some("LARP_HDR_EXPOSURE"),
    },
    Setting {
        key: "hdr_highlights",
        page: Page::Picture,
        label: "HDR highlights",
        about: "Highlight gain (1 neutral).",
        target: Target::HdrTonemap { field: 5 },
        choices: &[c("0.00", 0.0), c("0.01", 0.01), c("0.02", 0.02), c("0.03", 0.03), c("0.04", 0.04), c("0.05", 0.05), c("0.06", 0.06), c("0.07", 0.07), c("0.08", 0.08), c("0.09", 0.09), c("0.10", 0.1), c("0.11", 0.11), c("0.12", 0.12), c("0.13", 0.13), c("0.14", 0.14), c("0.15", 0.15), c("0.16", 0.16), c("0.17", 0.17), c("0.18", 0.18), c("0.19", 0.19), c("0.20", 0.2), c("0.21", 0.21), c("0.22", 0.22), c("0.23", 0.23), c("0.24", 0.24), c("0.25", 0.25), c("0.26", 0.26), c("0.27", 0.27), c("0.28", 0.28), c("0.29", 0.29), c("0.30", 0.3), c("0.31", 0.31), c("0.32", 0.32), c("0.33", 0.33), c("0.34", 0.34), c("0.35", 0.35), c("0.36", 0.36), c("0.37", 0.37), c("0.38", 0.38), c("0.39", 0.39), c("0.40", 0.4), c("0.41", 0.41), c("0.42", 0.42), c("0.43", 0.43), c("0.44", 0.44), c("0.45", 0.45), c("0.46", 0.46), c("0.47", 0.47), c("0.48", 0.48), c("0.49", 0.49), c("0.50", 0.5), c("0.51", 0.51), c("0.52", 0.52), c("0.53", 0.53), c("0.54", 0.54), c("0.55", 0.55), c("0.56", 0.56), c("0.57", 0.57), c("0.58", 0.58), c("0.59", 0.59), c("0.60", 0.6), c("0.61", 0.61), c("0.62", 0.62), c("0.63", 0.63), c("0.64", 0.64), c("0.65", 0.65), c("0.66", 0.66), c("0.67", 0.67), c("0.68", 0.68), c("0.69", 0.69), c("0.70", 0.7), c("0.71", 0.71), c("0.72", 0.72), c("0.73", 0.73), c("0.74", 0.74), c("0.75", 0.75), c("0.76", 0.76), c("0.77", 0.77), c("0.78", 0.78), c("0.79", 0.79), c("0.80", 0.8), c("0.81", 0.81), c("0.82", 0.82), c("0.83", 0.83), c("0.84", 0.84), c("0.85", 0.85), c("0.86", 0.86), c("0.87", 0.87), c("0.88", 0.88), c("0.89", 0.89), c("0.90", 0.9), c("0.91", 0.91), c("0.92", 0.92), c("0.93", 0.93), c("0.94", 0.94), c("0.95", 0.95), c("0.96", 0.96), c("0.97", 0.97), c("0.98", 0.98), c("0.99", 0.99), c("1.00", 1.0), c("1.01", 1.01), c("1.02", 1.02), c("1.03", 1.03), c("1.04", 1.04), c("1.05", 1.05), c("1.06", 1.06), c("1.07", 1.07), c("1.08", 1.08), c("1.09", 1.09), c("1.10", 1.1), c("1.11", 1.11), c("1.12", 1.12), c("1.13", 1.13), c("1.14", 1.14), c("1.15", 1.15), c("1.16", 1.16), c("1.17", 1.17), c("1.18", 1.18), c("1.19", 1.19), c("1.20", 1.2), c("1.21", 1.21), c("1.22", 1.22), c("1.23", 1.23), c("1.24", 1.24), c("1.25", 1.25), c("1.26", 1.26), c("1.27", 1.27), c("1.28", 1.28), c("1.29", 1.29), c("1.30", 1.3), c("1.31", 1.31), c("1.32", 1.32), c("1.33", 1.33), c("1.34", 1.34), c("1.35", 1.35), c("1.36", 1.36), c("1.37", 1.37), c("1.38", 1.38), c("1.39", 1.39), c("1.40", 1.4), c("1.41", 1.41), c("1.42", 1.42), c("1.43", 1.43), c("1.44", 1.44), c("1.45", 1.45), c("1.46", 1.46), c("1.47", 1.47), c("1.48", 1.48), c("1.49", 1.49), c("1.50", 1.5), c("1.51", 1.51), c("1.52", 1.52), c("1.53", 1.53), c("1.54", 1.54), c("1.55", 1.55), c("1.56", 1.56), c("1.57", 1.57), c("1.58", 1.58), c("1.59", 1.59), c("1.60", 1.6), c("1.61", 1.61), c("1.62", 1.62), c("1.63", 1.63), c("1.64", 1.64), c("1.65", 1.65), c("1.66", 1.66), c("1.67", 1.67), c("1.68", 1.68), c("1.69", 1.69), c("1.70", 1.7), c("1.71", 1.71), c("1.72", 1.72), c("1.73", 1.73), c("1.74", 1.74), c("1.75", 1.75), c("1.76", 1.76), c("1.77", 1.77), c("1.78", 1.78), c("1.79", 1.79), c("1.80", 1.8), c("1.81", 1.81), c("1.82", 1.82), c("1.83", 1.83), c("1.84", 1.84), c("1.85", 1.85), c("1.86", 1.86), c("1.87", 1.87), c("1.88", 1.88), c("1.89", 1.89), c("1.90", 1.9), c("1.91", 1.91), c("1.92", 1.92), c("1.93", 1.93), c("1.94", 1.94), c("1.95", 1.95), c("1.96", 1.96), c("1.97", 1.97), c("1.98", 1.98), c("1.99", 1.99), c("2.00", 2.0), c("2.01", 2.01), c("2.02", 2.02), c("2.03", 2.03), c("2.04", 2.04), c("2.05", 2.05), c("2.06", 2.06), c("2.07", 2.07), c("2.08", 2.08), c("2.09", 2.09), c("2.10", 2.1), c("2.11", 2.11), c("2.12", 2.12), c("2.13", 2.13), c("2.14", 2.14), c("2.15", 2.15), c("2.16", 2.16), c("2.17", 2.17), c("2.18", 2.18), c("2.19", 2.19), c("2.20", 2.2), c("2.21", 2.21), c("2.22", 2.22), c("2.23", 2.23), c("2.24", 2.24), c("2.25", 2.25), c("2.26", 2.26), c("2.27", 2.27), c("2.28", 2.28), c("2.29", 2.29), c("2.30", 2.3), c("2.31", 2.31), c("2.32", 2.32), c("2.33", 2.33), c("2.34", 2.34), c("2.35", 2.35), c("2.36", 2.36), c("2.37", 2.37), c("2.38", 2.38), c("2.39", 2.39), c("2.40", 2.4), c("2.41", 2.41), c("2.42", 2.42), c("2.43", 2.43), c("2.44", 2.44), c("2.45", 2.45), c("2.46", 2.46), c("2.47", 2.47), c("2.48", 2.48), c("2.49", 2.49), c("2.50", 2.5), c("2.51", 2.51), c("2.52", 2.52), c("2.53", 2.53), c("2.54", 2.54), c("2.55", 2.55), c("2.56", 2.56), c("2.57", 2.57), c("2.58", 2.58), c("2.59", 2.59), c("2.60", 2.6), c("2.61", 2.61), c("2.62", 2.62), c("2.63", 2.63), c("2.64", 2.64), c("2.65", 2.65), c("2.66", 2.66), c("2.67", 2.67), c("2.68", 2.68), c("2.69", 2.69), c("2.70", 2.7), c("2.71", 2.71), c("2.72", 2.72), c("2.73", 2.73), c("2.74", 2.74), c("2.75", 2.75), c("2.76", 2.76), c("2.77", 2.77), c("2.78", 2.78), c("2.79", 2.79), c("2.80", 2.8), c("2.81", 2.81), c("2.82", 2.82), c("2.83", 2.83), c("2.84", 2.84), c("2.85", 2.85), c("2.86", 2.86), c("2.87", 2.87), c("2.88", 2.88), c("2.89", 2.89), c("2.90", 2.9), c("2.91", 2.91), c("2.92", 2.92), c("2.93", 2.93), c("2.94", 2.94), c("2.95", 2.95), c("2.96", 2.96), c("2.97", 2.97), c("2.98", 2.98), c("2.99", 2.99), c("3.00", 3.0), c("3.01", 3.01), c("3.02", 3.02), c("3.03", 3.03), c("3.04", 3.04), c("3.05", 3.05), c("3.06", 3.06), c("3.07", 3.07), c("3.08", 3.08), c("3.09", 3.09), c("3.10", 3.1), c("3.11", 3.11), c("3.12", 3.12), c("3.13", 3.13), c("3.14", 3.14), c("3.15", 3.15), c("3.16", 3.16), c("3.17", 3.17), c("3.18", 3.18), c("3.19", 3.19), c("3.20", 3.2), c("3.21", 3.21), c("3.22", 3.22), c("3.23", 3.23), c("3.24", 3.24), c("3.25", 3.25), c("3.26", 3.26), c("3.27", 3.27), c("3.28", 3.28), c("3.29", 3.29), c("3.30", 3.3), c("3.31", 3.31), c("3.32", 3.32), c("3.33", 3.33), c("3.34", 3.34), c("3.35", 3.35), c("3.36", 3.36), c("3.37", 3.37), c("3.38", 3.38), c("3.39", 3.39), c("3.40", 3.4), c("3.41", 3.41), c("3.42", 3.42), c("3.43", 3.43), c("3.44", 3.44), c("3.45", 3.45), c("3.46", 3.46), c("3.47", 3.47), c("3.48", 3.48), c("3.49", 3.49), c("3.50", 3.5), c("3.51", 3.51), c("3.52", 3.52), c("3.53", 3.53), c("3.54", 3.54), c("3.55", 3.55), c("3.56", 3.56), c("3.57", 3.57), c("3.58", 3.58), c("3.59", 3.59), c("3.60", 3.6), c("3.61", 3.61), c("3.62", 3.62), c("3.63", 3.63), c("3.64", 3.64), c("3.65", 3.65), c("3.66", 3.66), c("3.67", 3.67), c("3.68", 3.68), c("3.69", 3.69), c("3.70", 3.7), c("3.71", 3.71), c("3.72", 3.72), c("3.73", 3.73), c("3.74", 3.74), c("3.75", 3.75), c("3.76", 3.76), c("3.77", 3.77), c("3.78", 3.78), c("3.79", 3.79), c("3.80", 3.8), c("3.81", 3.81), c("3.82", 3.82), c("3.83", 3.83), c("3.84", 3.84), c("3.85", 3.85), c("3.86", 3.86), c("3.87", 3.87), c("3.88", 3.88), c("3.89", 3.89), c("3.90", 3.9), c("3.91", 3.91), c("3.92", 3.92), c("3.93", 3.93), c("3.94", 3.94), c("3.95", 3.95), c("3.96", 3.96), c("3.97", 3.97), c("3.98", 3.98), c("3.99", 3.99), c("4.00", 4.0)],
        when: When::Now,
        env: Some("LARP_HDR_HIGHLIGHTS"),
    },
    Setting {
        key: "hdr_shadows",
        page: Page::Picture,
        label: "HDR shadows",
        about: "Shadow lift or depth (1 neutral).",
        target: Target::HdrTonemap { field: 6 },
        choices: &[c("0.00", 0.0), c("0.01", 0.01), c("0.02", 0.02), c("0.03", 0.03), c("0.04", 0.04), c("0.05", 0.05), c("0.06", 0.06), c("0.07", 0.07), c("0.08", 0.08), c("0.09", 0.09), c("0.10", 0.1), c("0.11", 0.11), c("0.12", 0.12), c("0.13", 0.13), c("0.14", 0.14), c("0.15", 0.15), c("0.16", 0.16), c("0.17", 0.17), c("0.18", 0.18), c("0.19", 0.19), c("0.20", 0.2), c("0.21", 0.21), c("0.22", 0.22), c("0.23", 0.23), c("0.24", 0.24), c("0.25", 0.25), c("0.26", 0.26), c("0.27", 0.27), c("0.28", 0.28), c("0.29", 0.29), c("0.30", 0.3), c("0.31", 0.31), c("0.32", 0.32), c("0.33", 0.33), c("0.34", 0.34), c("0.35", 0.35), c("0.36", 0.36), c("0.37", 0.37), c("0.38", 0.38), c("0.39", 0.39), c("0.40", 0.4), c("0.41", 0.41), c("0.42", 0.42), c("0.43", 0.43), c("0.44", 0.44), c("0.45", 0.45), c("0.46", 0.46), c("0.47", 0.47), c("0.48", 0.48), c("0.49", 0.49), c("0.50", 0.5), c("0.51", 0.51), c("0.52", 0.52), c("0.53", 0.53), c("0.54", 0.54), c("0.55", 0.55), c("0.56", 0.56), c("0.57", 0.57), c("0.58", 0.58), c("0.59", 0.59), c("0.60", 0.6), c("0.61", 0.61), c("0.62", 0.62), c("0.63", 0.63), c("0.64", 0.64), c("0.65", 0.65), c("0.66", 0.66), c("0.67", 0.67), c("0.68", 0.68), c("0.69", 0.69), c("0.70", 0.7), c("0.71", 0.71), c("0.72", 0.72), c("0.73", 0.73), c("0.74", 0.74), c("0.75", 0.75), c("0.76", 0.76), c("0.77", 0.77), c("0.78", 0.78), c("0.79", 0.79), c("0.80", 0.8), c("0.81", 0.81), c("0.82", 0.82), c("0.83", 0.83), c("0.84", 0.84), c("0.85", 0.85), c("0.86", 0.86), c("0.87", 0.87), c("0.88", 0.88), c("0.89", 0.89), c("0.90", 0.9), c("0.91", 0.91), c("0.92", 0.92), c("0.93", 0.93), c("0.94", 0.94), c("0.95", 0.95), c("0.96", 0.96), c("0.97", 0.97), c("0.98", 0.98), c("0.99", 0.99), c("1.00", 1.0), c("1.01", 1.01), c("1.02", 1.02), c("1.03", 1.03), c("1.04", 1.04), c("1.05", 1.05), c("1.06", 1.06), c("1.07", 1.07), c("1.08", 1.08), c("1.09", 1.09), c("1.10", 1.1), c("1.11", 1.11), c("1.12", 1.12), c("1.13", 1.13), c("1.14", 1.14), c("1.15", 1.15), c("1.16", 1.16), c("1.17", 1.17), c("1.18", 1.18), c("1.19", 1.19), c("1.20", 1.2), c("1.21", 1.21), c("1.22", 1.22), c("1.23", 1.23), c("1.24", 1.24), c("1.25", 1.25), c("1.26", 1.26), c("1.27", 1.27), c("1.28", 1.28), c("1.29", 1.29), c("1.30", 1.3), c("1.31", 1.31), c("1.32", 1.32), c("1.33", 1.33), c("1.34", 1.34), c("1.35", 1.35), c("1.36", 1.36), c("1.37", 1.37), c("1.38", 1.38), c("1.39", 1.39), c("1.40", 1.4), c("1.41", 1.41), c("1.42", 1.42), c("1.43", 1.43), c("1.44", 1.44), c("1.45", 1.45), c("1.46", 1.46), c("1.47", 1.47), c("1.48", 1.48), c("1.49", 1.49), c("1.50", 1.5), c("1.51", 1.51), c("1.52", 1.52), c("1.53", 1.53), c("1.54", 1.54), c("1.55", 1.55), c("1.56", 1.56), c("1.57", 1.57), c("1.58", 1.58), c("1.59", 1.59), c("1.60", 1.6), c("1.61", 1.61), c("1.62", 1.62), c("1.63", 1.63), c("1.64", 1.64), c("1.65", 1.65), c("1.66", 1.66), c("1.67", 1.67), c("1.68", 1.68), c("1.69", 1.69), c("1.70", 1.7), c("1.71", 1.71), c("1.72", 1.72), c("1.73", 1.73), c("1.74", 1.74), c("1.75", 1.75), c("1.76", 1.76), c("1.77", 1.77), c("1.78", 1.78), c("1.79", 1.79), c("1.80", 1.8), c("1.81", 1.81), c("1.82", 1.82), c("1.83", 1.83), c("1.84", 1.84), c("1.85", 1.85), c("1.86", 1.86), c("1.87", 1.87), c("1.88", 1.88), c("1.89", 1.89), c("1.90", 1.9), c("1.91", 1.91), c("1.92", 1.92), c("1.93", 1.93), c("1.94", 1.94), c("1.95", 1.95), c("1.96", 1.96), c("1.97", 1.97), c("1.98", 1.98), c("1.99", 1.99), c("2.00", 2.0), c("2.01", 2.01), c("2.02", 2.02), c("2.03", 2.03), c("2.04", 2.04), c("2.05", 2.05), c("2.06", 2.06), c("2.07", 2.07), c("2.08", 2.08), c("2.09", 2.09), c("2.10", 2.1), c("2.11", 2.11), c("2.12", 2.12), c("2.13", 2.13), c("2.14", 2.14), c("2.15", 2.15), c("2.16", 2.16), c("2.17", 2.17), c("2.18", 2.18), c("2.19", 2.19), c("2.20", 2.2), c("2.21", 2.21), c("2.22", 2.22), c("2.23", 2.23), c("2.24", 2.24), c("2.25", 2.25), c("2.26", 2.26), c("2.27", 2.27), c("2.28", 2.28), c("2.29", 2.29), c("2.30", 2.3), c("2.31", 2.31), c("2.32", 2.32), c("2.33", 2.33), c("2.34", 2.34), c("2.35", 2.35), c("2.36", 2.36), c("2.37", 2.37), c("2.38", 2.38), c("2.39", 2.39), c("2.40", 2.4), c("2.41", 2.41), c("2.42", 2.42), c("2.43", 2.43), c("2.44", 2.44), c("2.45", 2.45), c("2.46", 2.46), c("2.47", 2.47), c("2.48", 2.48), c("2.49", 2.49), c("2.50", 2.5), c("2.51", 2.51), c("2.52", 2.52), c("2.53", 2.53), c("2.54", 2.54), c("2.55", 2.55), c("2.56", 2.56), c("2.57", 2.57), c("2.58", 2.58), c("2.59", 2.59), c("2.60", 2.6), c("2.61", 2.61), c("2.62", 2.62), c("2.63", 2.63), c("2.64", 2.64), c("2.65", 2.65), c("2.66", 2.66), c("2.67", 2.67), c("2.68", 2.68), c("2.69", 2.69), c("2.70", 2.7), c("2.71", 2.71), c("2.72", 2.72), c("2.73", 2.73), c("2.74", 2.74), c("2.75", 2.75), c("2.76", 2.76), c("2.77", 2.77), c("2.78", 2.78), c("2.79", 2.79), c("2.80", 2.8), c("2.81", 2.81), c("2.82", 2.82), c("2.83", 2.83), c("2.84", 2.84), c("2.85", 2.85), c("2.86", 2.86), c("2.87", 2.87), c("2.88", 2.88), c("2.89", 2.89), c("2.90", 2.9), c("2.91", 2.91), c("2.92", 2.92), c("2.93", 2.93), c("2.94", 2.94), c("2.95", 2.95), c("2.96", 2.96), c("2.97", 2.97), c("2.98", 2.98), c("2.99", 2.99), c("3.00", 3.0), c("3.01", 3.01), c("3.02", 3.02), c("3.03", 3.03), c("3.04", 3.04), c("3.05", 3.05), c("3.06", 3.06), c("3.07", 3.07), c("3.08", 3.08), c("3.09", 3.09), c("3.10", 3.1), c("3.11", 3.11), c("3.12", 3.12), c("3.13", 3.13), c("3.14", 3.14), c("3.15", 3.15), c("3.16", 3.16), c("3.17", 3.17), c("3.18", 3.18), c("3.19", 3.19), c("3.20", 3.2), c("3.21", 3.21), c("3.22", 3.22), c("3.23", 3.23), c("3.24", 3.24), c("3.25", 3.25), c("3.26", 3.26), c("3.27", 3.27), c("3.28", 3.28), c("3.29", 3.29), c("3.30", 3.3), c("3.31", 3.31), c("3.32", 3.32), c("3.33", 3.33), c("3.34", 3.34), c("3.35", 3.35), c("3.36", 3.36), c("3.37", 3.37), c("3.38", 3.38), c("3.39", 3.39), c("3.40", 3.4), c("3.41", 3.41), c("3.42", 3.42), c("3.43", 3.43), c("3.44", 3.44), c("3.45", 3.45), c("3.46", 3.46), c("3.47", 3.47), c("3.48", 3.48), c("3.49", 3.49), c("3.50", 3.5), c("3.51", 3.51), c("3.52", 3.52), c("3.53", 3.53), c("3.54", 3.54), c("3.55", 3.55), c("3.56", 3.56), c("3.57", 3.57), c("3.58", 3.58), c("3.59", 3.59), c("3.60", 3.6), c("3.61", 3.61), c("3.62", 3.62), c("3.63", 3.63), c("3.64", 3.64), c("3.65", 3.65), c("3.66", 3.66), c("3.67", 3.67), c("3.68", 3.68), c("3.69", 3.69), c("3.70", 3.7), c("3.71", 3.71), c("3.72", 3.72), c("3.73", 3.73), c("3.74", 3.74), c("3.75", 3.75), c("3.76", 3.76), c("3.77", 3.77), c("3.78", 3.78), c("3.79", 3.79), c("3.80", 3.8), c("3.81", 3.81), c("3.82", 3.82), c("3.83", 3.83), c("3.84", 3.84), c("3.85", 3.85), c("3.86", 3.86), c("3.87", 3.87), c("3.88", 3.88), c("3.89", 3.89), c("3.90", 3.9), c("3.91", 3.91), c("3.92", 3.92), c("3.93", 3.93), c("3.94", 3.94), c("3.95", 3.95), c("3.96", 3.96), c("3.97", 3.97), c("3.98", 3.98), c("3.99", 3.99), c("4.00", 4.0)],
        when: When::Now,
        env: Some("LARP_HDR_SHADOWS"),
    },
    Setting {
        key: "hdr_contrast",
        page: Page::Picture,
        label: "HDR contrast",
        about: "Contrast around mid grey (1 neutral).",
        target: Target::HdrTonemap { field: 7 },
        choices: &[c("0.00", 0.0), c("0.01", 0.01), c("0.02", 0.02), c("0.03", 0.03), c("0.04", 0.04), c("0.05", 0.05), c("0.06", 0.06), c("0.07", 0.07), c("0.08", 0.08), c("0.09", 0.09), c("0.10", 0.1), c("0.11", 0.11), c("0.12", 0.12), c("0.13", 0.13), c("0.14", 0.14), c("0.15", 0.15), c("0.16", 0.16), c("0.17", 0.17), c("0.18", 0.18), c("0.19", 0.19), c("0.20", 0.2), c("0.21", 0.21), c("0.22", 0.22), c("0.23", 0.23), c("0.24", 0.24), c("0.25", 0.25), c("0.26", 0.26), c("0.27", 0.27), c("0.28", 0.28), c("0.29", 0.29), c("0.30", 0.3), c("0.31", 0.31), c("0.32", 0.32), c("0.33", 0.33), c("0.34", 0.34), c("0.35", 0.35), c("0.36", 0.36), c("0.37", 0.37), c("0.38", 0.38), c("0.39", 0.39), c("0.40", 0.4), c("0.41", 0.41), c("0.42", 0.42), c("0.43", 0.43), c("0.44", 0.44), c("0.45", 0.45), c("0.46", 0.46), c("0.47", 0.47), c("0.48", 0.48), c("0.49", 0.49), c("0.50", 0.5), c("0.51", 0.51), c("0.52", 0.52), c("0.53", 0.53), c("0.54", 0.54), c("0.55", 0.55), c("0.56", 0.56), c("0.57", 0.57), c("0.58", 0.58), c("0.59", 0.59), c("0.60", 0.6), c("0.61", 0.61), c("0.62", 0.62), c("0.63", 0.63), c("0.64", 0.64), c("0.65", 0.65), c("0.66", 0.66), c("0.67", 0.67), c("0.68", 0.68), c("0.69", 0.69), c("0.70", 0.7), c("0.71", 0.71), c("0.72", 0.72), c("0.73", 0.73), c("0.74", 0.74), c("0.75", 0.75), c("0.76", 0.76), c("0.77", 0.77), c("0.78", 0.78), c("0.79", 0.79), c("0.80", 0.8), c("0.81", 0.81), c("0.82", 0.82), c("0.83", 0.83), c("0.84", 0.84), c("0.85", 0.85), c("0.86", 0.86), c("0.87", 0.87), c("0.88", 0.88), c("0.89", 0.89), c("0.90", 0.9), c("0.91", 0.91), c("0.92", 0.92), c("0.93", 0.93), c("0.94", 0.94), c("0.95", 0.95), c("0.96", 0.96), c("0.97", 0.97), c("0.98", 0.98), c("0.99", 0.99), c("1.00", 1.0), c("1.01", 1.01), c("1.02", 1.02), c("1.03", 1.03), c("1.04", 1.04), c("1.05", 1.05), c("1.06", 1.06), c("1.07", 1.07), c("1.08", 1.08), c("1.09", 1.09), c("1.10", 1.1), c("1.11", 1.11), c("1.12", 1.12), c("1.13", 1.13), c("1.14", 1.14), c("1.15", 1.15), c("1.16", 1.16), c("1.17", 1.17), c("1.18", 1.18), c("1.19", 1.19), c("1.20", 1.2), c("1.21", 1.21), c("1.22", 1.22), c("1.23", 1.23), c("1.24", 1.24), c("1.25", 1.25), c("1.26", 1.26), c("1.27", 1.27), c("1.28", 1.28), c("1.29", 1.29), c("1.30", 1.3), c("1.31", 1.31), c("1.32", 1.32), c("1.33", 1.33), c("1.34", 1.34), c("1.35", 1.35), c("1.36", 1.36), c("1.37", 1.37), c("1.38", 1.38), c("1.39", 1.39), c("1.40", 1.4), c("1.41", 1.41), c("1.42", 1.42), c("1.43", 1.43), c("1.44", 1.44), c("1.45", 1.45), c("1.46", 1.46), c("1.47", 1.47), c("1.48", 1.48), c("1.49", 1.49), c("1.50", 1.5), c("1.51", 1.51), c("1.52", 1.52), c("1.53", 1.53), c("1.54", 1.54), c("1.55", 1.55), c("1.56", 1.56), c("1.57", 1.57), c("1.58", 1.58), c("1.59", 1.59), c("1.60", 1.6), c("1.61", 1.61), c("1.62", 1.62), c("1.63", 1.63), c("1.64", 1.64), c("1.65", 1.65), c("1.66", 1.66), c("1.67", 1.67), c("1.68", 1.68), c("1.69", 1.69), c("1.70", 1.7), c("1.71", 1.71), c("1.72", 1.72), c("1.73", 1.73), c("1.74", 1.74), c("1.75", 1.75), c("1.76", 1.76), c("1.77", 1.77), c("1.78", 1.78), c("1.79", 1.79), c("1.80", 1.8), c("1.81", 1.81), c("1.82", 1.82), c("1.83", 1.83), c("1.84", 1.84), c("1.85", 1.85), c("1.86", 1.86), c("1.87", 1.87), c("1.88", 1.88), c("1.89", 1.89), c("1.90", 1.9), c("1.91", 1.91), c("1.92", 1.92), c("1.93", 1.93), c("1.94", 1.94), c("1.95", 1.95), c("1.96", 1.96), c("1.97", 1.97), c("1.98", 1.98), c("1.99", 1.99), c("2.00", 2.0), c("2.01", 2.01), c("2.02", 2.02), c("2.03", 2.03), c("2.04", 2.04), c("2.05", 2.05), c("2.06", 2.06), c("2.07", 2.07), c("2.08", 2.08), c("2.09", 2.09), c("2.10", 2.1), c("2.11", 2.11), c("2.12", 2.12), c("2.13", 2.13), c("2.14", 2.14), c("2.15", 2.15), c("2.16", 2.16), c("2.17", 2.17), c("2.18", 2.18), c("2.19", 2.19), c("2.20", 2.2), c("2.21", 2.21), c("2.22", 2.22), c("2.23", 2.23), c("2.24", 2.24), c("2.25", 2.25), c("2.26", 2.26), c("2.27", 2.27), c("2.28", 2.28), c("2.29", 2.29), c("2.30", 2.3), c("2.31", 2.31), c("2.32", 2.32), c("2.33", 2.33), c("2.34", 2.34), c("2.35", 2.35), c("2.36", 2.36), c("2.37", 2.37), c("2.38", 2.38), c("2.39", 2.39), c("2.40", 2.4), c("2.41", 2.41), c("2.42", 2.42), c("2.43", 2.43), c("2.44", 2.44), c("2.45", 2.45), c("2.46", 2.46), c("2.47", 2.47), c("2.48", 2.48), c("2.49", 2.49), c("2.50", 2.5), c("2.51", 2.51), c("2.52", 2.52), c("2.53", 2.53), c("2.54", 2.54), c("2.55", 2.55), c("2.56", 2.56), c("2.57", 2.57), c("2.58", 2.58), c("2.59", 2.59), c("2.60", 2.6), c("2.61", 2.61), c("2.62", 2.62), c("2.63", 2.63), c("2.64", 2.64), c("2.65", 2.65), c("2.66", 2.66), c("2.67", 2.67), c("2.68", 2.68), c("2.69", 2.69), c("2.70", 2.7), c("2.71", 2.71), c("2.72", 2.72), c("2.73", 2.73), c("2.74", 2.74), c("2.75", 2.75), c("2.76", 2.76), c("2.77", 2.77), c("2.78", 2.78), c("2.79", 2.79), c("2.80", 2.8), c("2.81", 2.81), c("2.82", 2.82), c("2.83", 2.83), c("2.84", 2.84), c("2.85", 2.85), c("2.86", 2.86), c("2.87", 2.87), c("2.88", 2.88), c("2.89", 2.89), c("2.90", 2.9), c("2.91", 2.91), c("2.92", 2.92), c("2.93", 2.93), c("2.94", 2.94), c("2.95", 2.95), c("2.96", 2.96), c("2.97", 2.97), c("2.98", 2.98), c("2.99", 2.99), c("3.00", 3.0), c("3.01", 3.01), c("3.02", 3.02), c("3.03", 3.03), c("3.04", 3.04), c("3.05", 3.05), c("3.06", 3.06), c("3.07", 3.07), c("3.08", 3.08), c("3.09", 3.09), c("3.10", 3.1), c("3.11", 3.11), c("3.12", 3.12), c("3.13", 3.13), c("3.14", 3.14), c("3.15", 3.15), c("3.16", 3.16), c("3.17", 3.17), c("3.18", 3.18), c("3.19", 3.19), c("3.20", 3.2), c("3.21", 3.21), c("3.22", 3.22), c("3.23", 3.23), c("3.24", 3.24), c("3.25", 3.25), c("3.26", 3.26), c("3.27", 3.27), c("3.28", 3.28), c("3.29", 3.29), c("3.30", 3.3), c("3.31", 3.31), c("3.32", 3.32), c("3.33", 3.33), c("3.34", 3.34), c("3.35", 3.35), c("3.36", 3.36), c("3.37", 3.37), c("3.38", 3.38), c("3.39", 3.39), c("3.40", 3.4), c("3.41", 3.41), c("3.42", 3.42), c("3.43", 3.43), c("3.44", 3.44), c("3.45", 3.45), c("3.46", 3.46), c("3.47", 3.47), c("3.48", 3.48), c("3.49", 3.49), c("3.50", 3.5), c("3.51", 3.51), c("3.52", 3.52), c("3.53", 3.53), c("3.54", 3.54), c("3.55", 3.55), c("3.56", 3.56), c("3.57", 3.57), c("3.58", 3.58), c("3.59", 3.59), c("3.60", 3.6), c("3.61", 3.61), c("3.62", 3.62), c("3.63", 3.63), c("3.64", 3.64), c("3.65", 3.65), c("3.66", 3.66), c("3.67", 3.67), c("3.68", 3.68), c("3.69", 3.69), c("3.70", 3.7), c("3.71", 3.71), c("3.72", 3.72), c("3.73", 3.73), c("3.74", 3.74), c("3.75", 3.75), c("3.76", 3.76), c("3.77", 3.77), c("3.78", 3.78), c("3.79", 3.79), c("3.80", 3.8), c("3.81", 3.81), c("3.82", 3.82), c("3.83", 3.83), c("3.84", 3.84), c("3.85", 3.85), c("3.86", 3.86), c("3.87", 3.87), c("3.88", 3.88), c("3.89", 3.89), c("3.90", 3.9), c("3.91", 3.91), c("3.92", 3.92), c("3.93", 3.93), c("3.94", 3.94), c("3.95", 3.95), c("3.96", 3.96), c("3.97", 3.97), c("3.98", 3.98), c("3.99", 3.99), c("4.00", 4.0)],
        when: When::Now,
        env: Some("LARP_HDR_CONTRAST"),
    },
    Setting {
        key: "hdr_saturation",
        page: Page::Picture,
        label: "HDR saturation",
        about: "Global saturation (1 neutral).",
        target: Target::HdrTonemap { field: 8 },
        choices: &[c("0.00", 0.0), c("0.01", 0.01), c("0.02", 0.02), c("0.03", 0.03), c("0.04", 0.04), c("0.05", 0.05), c("0.06", 0.06), c("0.07", 0.07), c("0.08", 0.08), c("0.09", 0.09), c("0.10", 0.1), c("0.11", 0.11), c("0.12", 0.12), c("0.13", 0.13), c("0.14", 0.14), c("0.15", 0.15), c("0.16", 0.16), c("0.17", 0.17), c("0.18", 0.18), c("0.19", 0.19), c("0.20", 0.2), c("0.21", 0.21), c("0.22", 0.22), c("0.23", 0.23), c("0.24", 0.24), c("0.25", 0.25), c("0.26", 0.26), c("0.27", 0.27), c("0.28", 0.28), c("0.29", 0.29), c("0.30", 0.3), c("0.31", 0.31), c("0.32", 0.32), c("0.33", 0.33), c("0.34", 0.34), c("0.35", 0.35), c("0.36", 0.36), c("0.37", 0.37), c("0.38", 0.38), c("0.39", 0.39), c("0.40", 0.4), c("0.41", 0.41), c("0.42", 0.42), c("0.43", 0.43), c("0.44", 0.44), c("0.45", 0.45), c("0.46", 0.46), c("0.47", 0.47), c("0.48", 0.48), c("0.49", 0.49), c("0.50", 0.5), c("0.51", 0.51), c("0.52", 0.52), c("0.53", 0.53), c("0.54", 0.54), c("0.55", 0.55), c("0.56", 0.56), c("0.57", 0.57), c("0.58", 0.58), c("0.59", 0.59), c("0.60", 0.6), c("0.61", 0.61), c("0.62", 0.62), c("0.63", 0.63), c("0.64", 0.64), c("0.65", 0.65), c("0.66", 0.66), c("0.67", 0.67), c("0.68", 0.68), c("0.69", 0.69), c("0.70", 0.7), c("0.71", 0.71), c("0.72", 0.72), c("0.73", 0.73), c("0.74", 0.74), c("0.75", 0.75), c("0.76", 0.76), c("0.77", 0.77), c("0.78", 0.78), c("0.79", 0.79), c("0.80", 0.8), c("0.81", 0.81), c("0.82", 0.82), c("0.83", 0.83), c("0.84", 0.84), c("0.85", 0.85), c("0.86", 0.86), c("0.87", 0.87), c("0.88", 0.88), c("0.89", 0.89), c("0.90", 0.9), c("0.91", 0.91), c("0.92", 0.92), c("0.93", 0.93), c("0.94", 0.94), c("0.95", 0.95), c("0.96", 0.96), c("0.97", 0.97), c("0.98", 0.98), c("0.99", 0.99), c("1.00", 1.0), c("1.01", 1.01), c("1.02", 1.02), c("1.03", 1.03), c("1.04", 1.04), c("1.05", 1.05), c("1.06", 1.06), c("1.07", 1.07), c("1.08", 1.08), c("1.09", 1.09), c("1.10", 1.1), c("1.11", 1.11), c("1.12", 1.12), c("1.13", 1.13), c("1.14", 1.14), c("1.15", 1.15), c("1.16", 1.16), c("1.17", 1.17), c("1.18", 1.18), c("1.19", 1.19), c("1.20", 1.2), c("1.21", 1.21), c("1.22", 1.22), c("1.23", 1.23), c("1.24", 1.24), c("1.25", 1.25), c("1.26", 1.26), c("1.27", 1.27), c("1.28", 1.28), c("1.29", 1.29), c("1.30", 1.3), c("1.31", 1.31), c("1.32", 1.32), c("1.33", 1.33), c("1.34", 1.34), c("1.35", 1.35), c("1.36", 1.36), c("1.37", 1.37), c("1.38", 1.38), c("1.39", 1.39), c("1.40", 1.4), c("1.41", 1.41), c("1.42", 1.42), c("1.43", 1.43), c("1.44", 1.44), c("1.45", 1.45), c("1.46", 1.46), c("1.47", 1.47), c("1.48", 1.48), c("1.49", 1.49), c("1.50", 1.5), c("1.51", 1.51), c("1.52", 1.52), c("1.53", 1.53), c("1.54", 1.54), c("1.55", 1.55), c("1.56", 1.56), c("1.57", 1.57), c("1.58", 1.58), c("1.59", 1.59), c("1.60", 1.6), c("1.61", 1.61), c("1.62", 1.62), c("1.63", 1.63), c("1.64", 1.64), c("1.65", 1.65), c("1.66", 1.66), c("1.67", 1.67), c("1.68", 1.68), c("1.69", 1.69), c("1.70", 1.7), c("1.71", 1.71), c("1.72", 1.72), c("1.73", 1.73), c("1.74", 1.74), c("1.75", 1.75), c("1.76", 1.76), c("1.77", 1.77), c("1.78", 1.78), c("1.79", 1.79), c("1.80", 1.8), c("1.81", 1.81), c("1.82", 1.82), c("1.83", 1.83), c("1.84", 1.84), c("1.85", 1.85), c("1.86", 1.86), c("1.87", 1.87), c("1.88", 1.88), c("1.89", 1.89), c("1.90", 1.9), c("1.91", 1.91), c("1.92", 1.92), c("1.93", 1.93), c("1.94", 1.94), c("1.95", 1.95), c("1.96", 1.96), c("1.97", 1.97), c("1.98", 1.98), c("1.99", 1.99), c("2.00", 2.0), c("2.01", 2.01), c("2.02", 2.02), c("2.03", 2.03), c("2.04", 2.04), c("2.05", 2.05), c("2.06", 2.06), c("2.07", 2.07), c("2.08", 2.08), c("2.09", 2.09), c("2.10", 2.1), c("2.11", 2.11), c("2.12", 2.12), c("2.13", 2.13), c("2.14", 2.14), c("2.15", 2.15), c("2.16", 2.16), c("2.17", 2.17), c("2.18", 2.18), c("2.19", 2.19), c("2.20", 2.2), c("2.21", 2.21), c("2.22", 2.22), c("2.23", 2.23), c("2.24", 2.24), c("2.25", 2.25), c("2.26", 2.26), c("2.27", 2.27), c("2.28", 2.28), c("2.29", 2.29), c("2.30", 2.3), c("2.31", 2.31), c("2.32", 2.32), c("2.33", 2.33), c("2.34", 2.34), c("2.35", 2.35), c("2.36", 2.36), c("2.37", 2.37), c("2.38", 2.38), c("2.39", 2.39), c("2.40", 2.4), c("2.41", 2.41), c("2.42", 2.42), c("2.43", 2.43), c("2.44", 2.44), c("2.45", 2.45), c("2.46", 2.46), c("2.47", 2.47), c("2.48", 2.48), c("2.49", 2.49), c("2.50", 2.5), c("2.51", 2.51), c("2.52", 2.52), c("2.53", 2.53), c("2.54", 2.54), c("2.55", 2.55), c("2.56", 2.56), c("2.57", 2.57), c("2.58", 2.58), c("2.59", 2.59), c("2.60", 2.6), c("2.61", 2.61), c("2.62", 2.62), c("2.63", 2.63), c("2.64", 2.64), c("2.65", 2.65), c("2.66", 2.66), c("2.67", 2.67), c("2.68", 2.68), c("2.69", 2.69), c("2.70", 2.7), c("2.71", 2.71), c("2.72", 2.72), c("2.73", 2.73), c("2.74", 2.74), c("2.75", 2.75), c("2.76", 2.76), c("2.77", 2.77), c("2.78", 2.78), c("2.79", 2.79), c("2.80", 2.8), c("2.81", 2.81), c("2.82", 2.82), c("2.83", 2.83), c("2.84", 2.84), c("2.85", 2.85), c("2.86", 2.86), c("2.87", 2.87), c("2.88", 2.88), c("2.89", 2.89), c("2.90", 2.9), c("2.91", 2.91), c("2.92", 2.92), c("2.93", 2.93), c("2.94", 2.94), c("2.95", 2.95), c("2.96", 2.96), c("2.97", 2.97), c("2.98", 2.98), c("2.99", 2.99), c("3.00", 3.0), c("3.01", 3.01), c("3.02", 3.02), c("3.03", 3.03), c("3.04", 3.04), c("3.05", 3.05), c("3.06", 3.06), c("3.07", 3.07), c("3.08", 3.08), c("3.09", 3.09), c("3.10", 3.1), c("3.11", 3.11), c("3.12", 3.12), c("3.13", 3.13), c("3.14", 3.14), c("3.15", 3.15), c("3.16", 3.16), c("3.17", 3.17), c("3.18", 3.18), c("3.19", 3.19), c("3.20", 3.2), c("3.21", 3.21), c("3.22", 3.22), c("3.23", 3.23), c("3.24", 3.24), c("3.25", 3.25), c("3.26", 3.26), c("3.27", 3.27), c("3.28", 3.28), c("3.29", 3.29), c("3.30", 3.3), c("3.31", 3.31), c("3.32", 3.32), c("3.33", 3.33), c("3.34", 3.34), c("3.35", 3.35), c("3.36", 3.36), c("3.37", 3.37), c("3.38", 3.38), c("3.39", 3.39), c("3.40", 3.4), c("3.41", 3.41), c("3.42", 3.42), c("3.43", 3.43), c("3.44", 3.44), c("3.45", 3.45), c("3.46", 3.46), c("3.47", 3.47), c("3.48", 3.48), c("3.49", 3.49), c("3.50", 3.5), c("3.51", 3.51), c("3.52", 3.52), c("3.53", 3.53), c("3.54", 3.54), c("3.55", 3.55), c("3.56", 3.56), c("3.57", 3.57), c("3.58", 3.58), c("3.59", 3.59), c("3.60", 3.6), c("3.61", 3.61), c("3.62", 3.62), c("3.63", 3.63), c("3.64", 3.64), c("3.65", 3.65), c("3.66", 3.66), c("3.67", 3.67), c("3.68", 3.68), c("3.69", 3.69), c("3.70", 3.7), c("3.71", 3.71), c("3.72", 3.72), c("3.73", 3.73), c("3.74", 3.74), c("3.75", 3.75), c("3.76", 3.76), c("3.77", 3.77), c("3.78", 3.78), c("3.79", 3.79), c("3.80", 3.8), c("3.81", 3.81), c("3.82", 3.82), c("3.83", 3.83), c("3.84", 3.84), c("3.85", 3.85), c("3.86", 3.86), c("3.87", 3.87), c("3.88", 3.88), c("3.89", 3.89), c("3.90", 3.9), c("3.91", 3.91), c("3.92", 3.92), c("3.93", 3.93), c("3.94", 3.94), c("3.95", 3.95), c("3.96", 3.96), c("3.97", 3.97), c("3.98", 3.98), c("3.99", 3.99), c("4.00", 4.0)],
        when: When::Now,
        env: Some("LARP_HDR_SATURATION"),
    },
    Setting {
        key: "hdr_highlight_saturation",
        page: Page::Picture,
        label: "HDR highlight saturation",
        about: "Chroma in highlights (1 neutral).",
        target: Target::HdrTonemap { field: 9 },
        choices: &[c("0.00", 0.0), c("0.01", 0.01), c("0.02", 0.02), c("0.03", 0.03), c("0.04", 0.04), c("0.05", 0.05), c("0.06", 0.06), c("0.07", 0.07), c("0.08", 0.08), c("0.09", 0.09), c("0.10", 0.1), c("0.11", 0.11), c("0.12", 0.12), c("0.13", 0.13), c("0.14", 0.14), c("0.15", 0.15), c("0.16", 0.16), c("0.17", 0.17), c("0.18", 0.18), c("0.19", 0.19), c("0.20", 0.2), c("0.21", 0.21), c("0.22", 0.22), c("0.23", 0.23), c("0.24", 0.24), c("0.25", 0.25), c("0.26", 0.26), c("0.27", 0.27), c("0.28", 0.28), c("0.29", 0.29), c("0.30", 0.3), c("0.31", 0.31), c("0.32", 0.32), c("0.33", 0.33), c("0.34", 0.34), c("0.35", 0.35), c("0.36", 0.36), c("0.37", 0.37), c("0.38", 0.38), c("0.39", 0.39), c("0.40", 0.4), c("0.41", 0.41), c("0.42", 0.42), c("0.43", 0.43), c("0.44", 0.44), c("0.45", 0.45), c("0.46", 0.46), c("0.47", 0.47), c("0.48", 0.48), c("0.49", 0.49), c("0.50", 0.5), c("0.51", 0.51), c("0.52", 0.52), c("0.53", 0.53), c("0.54", 0.54), c("0.55", 0.55), c("0.56", 0.56), c("0.57", 0.57), c("0.58", 0.58), c("0.59", 0.59), c("0.60", 0.6), c("0.61", 0.61), c("0.62", 0.62), c("0.63", 0.63), c("0.64", 0.64), c("0.65", 0.65), c("0.66", 0.66), c("0.67", 0.67), c("0.68", 0.68), c("0.69", 0.69), c("0.70", 0.7), c("0.71", 0.71), c("0.72", 0.72), c("0.73", 0.73), c("0.74", 0.74), c("0.75", 0.75), c("0.76", 0.76), c("0.77", 0.77), c("0.78", 0.78), c("0.79", 0.79), c("0.80", 0.8), c("0.81", 0.81), c("0.82", 0.82), c("0.83", 0.83), c("0.84", 0.84), c("0.85", 0.85), c("0.86", 0.86), c("0.87", 0.87), c("0.88", 0.88), c("0.89", 0.89), c("0.90", 0.9), c("0.91", 0.91), c("0.92", 0.92), c("0.93", 0.93), c("0.94", 0.94), c("0.95", 0.95), c("0.96", 0.96), c("0.97", 0.97), c("0.98", 0.98), c("0.99", 0.99), c("1.00", 1.0), c("1.01", 1.01), c("1.02", 1.02), c("1.03", 1.03), c("1.04", 1.04), c("1.05", 1.05), c("1.06", 1.06), c("1.07", 1.07), c("1.08", 1.08), c("1.09", 1.09), c("1.10", 1.1), c("1.11", 1.11), c("1.12", 1.12), c("1.13", 1.13), c("1.14", 1.14), c("1.15", 1.15), c("1.16", 1.16), c("1.17", 1.17), c("1.18", 1.18), c("1.19", 1.19), c("1.20", 1.2), c("1.21", 1.21), c("1.22", 1.22), c("1.23", 1.23), c("1.24", 1.24), c("1.25", 1.25), c("1.26", 1.26), c("1.27", 1.27), c("1.28", 1.28), c("1.29", 1.29), c("1.30", 1.3), c("1.31", 1.31), c("1.32", 1.32), c("1.33", 1.33), c("1.34", 1.34), c("1.35", 1.35), c("1.36", 1.36), c("1.37", 1.37), c("1.38", 1.38), c("1.39", 1.39), c("1.40", 1.4), c("1.41", 1.41), c("1.42", 1.42), c("1.43", 1.43), c("1.44", 1.44), c("1.45", 1.45), c("1.46", 1.46), c("1.47", 1.47), c("1.48", 1.48), c("1.49", 1.49), c("1.50", 1.5), c("1.51", 1.51), c("1.52", 1.52), c("1.53", 1.53), c("1.54", 1.54), c("1.55", 1.55), c("1.56", 1.56), c("1.57", 1.57), c("1.58", 1.58), c("1.59", 1.59), c("1.60", 1.6), c("1.61", 1.61), c("1.62", 1.62), c("1.63", 1.63), c("1.64", 1.64), c("1.65", 1.65), c("1.66", 1.66), c("1.67", 1.67), c("1.68", 1.68), c("1.69", 1.69), c("1.70", 1.7), c("1.71", 1.71), c("1.72", 1.72), c("1.73", 1.73), c("1.74", 1.74), c("1.75", 1.75), c("1.76", 1.76), c("1.77", 1.77), c("1.78", 1.78), c("1.79", 1.79), c("1.80", 1.8), c("1.81", 1.81), c("1.82", 1.82), c("1.83", 1.83), c("1.84", 1.84), c("1.85", 1.85), c("1.86", 1.86), c("1.87", 1.87), c("1.88", 1.88), c("1.89", 1.89), c("1.90", 1.9), c("1.91", 1.91), c("1.92", 1.92), c("1.93", 1.93), c("1.94", 1.94), c("1.95", 1.95), c("1.96", 1.96), c("1.97", 1.97), c("1.98", 1.98), c("1.99", 1.99), c("2.00", 2.0), c("2.01", 2.01), c("2.02", 2.02), c("2.03", 2.03), c("2.04", 2.04), c("2.05", 2.05), c("2.06", 2.06), c("2.07", 2.07), c("2.08", 2.08), c("2.09", 2.09), c("2.10", 2.1), c("2.11", 2.11), c("2.12", 2.12), c("2.13", 2.13), c("2.14", 2.14), c("2.15", 2.15), c("2.16", 2.16), c("2.17", 2.17), c("2.18", 2.18), c("2.19", 2.19), c("2.20", 2.2), c("2.21", 2.21), c("2.22", 2.22), c("2.23", 2.23), c("2.24", 2.24), c("2.25", 2.25), c("2.26", 2.26), c("2.27", 2.27), c("2.28", 2.28), c("2.29", 2.29), c("2.30", 2.3), c("2.31", 2.31), c("2.32", 2.32), c("2.33", 2.33), c("2.34", 2.34), c("2.35", 2.35), c("2.36", 2.36), c("2.37", 2.37), c("2.38", 2.38), c("2.39", 2.39), c("2.40", 2.4), c("2.41", 2.41), c("2.42", 2.42), c("2.43", 2.43), c("2.44", 2.44), c("2.45", 2.45), c("2.46", 2.46), c("2.47", 2.47), c("2.48", 2.48), c("2.49", 2.49), c("2.50", 2.5), c("2.51", 2.51), c("2.52", 2.52), c("2.53", 2.53), c("2.54", 2.54), c("2.55", 2.55), c("2.56", 2.56), c("2.57", 2.57), c("2.58", 2.58), c("2.59", 2.59), c("2.60", 2.6), c("2.61", 2.61), c("2.62", 2.62), c("2.63", 2.63), c("2.64", 2.64), c("2.65", 2.65), c("2.66", 2.66), c("2.67", 2.67), c("2.68", 2.68), c("2.69", 2.69), c("2.70", 2.7), c("2.71", 2.71), c("2.72", 2.72), c("2.73", 2.73), c("2.74", 2.74), c("2.75", 2.75), c("2.76", 2.76), c("2.77", 2.77), c("2.78", 2.78), c("2.79", 2.79), c("2.80", 2.8), c("2.81", 2.81), c("2.82", 2.82), c("2.83", 2.83), c("2.84", 2.84), c("2.85", 2.85), c("2.86", 2.86), c("2.87", 2.87), c("2.88", 2.88), c("2.89", 2.89), c("2.90", 2.9), c("2.91", 2.91), c("2.92", 2.92), c("2.93", 2.93), c("2.94", 2.94), c("2.95", 2.95), c("2.96", 2.96), c("2.97", 2.97), c("2.98", 2.98), c("2.99", 2.99), c("3.00", 3.0), c("3.01", 3.01), c("3.02", 3.02), c("3.03", 3.03), c("3.04", 3.04), c("3.05", 3.05), c("3.06", 3.06), c("3.07", 3.07), c("3.08", 3.08), c("3.09", 3.09), c("3.10", 3.1), c("3.11", 3.11), c("3.12", 3.12), c("3.13", 3.13), c("3.14", 3.14), c("3.15", 3.15), c("3.16", 3.16), c("3.17", 3.17), c("3.18", 3.18), c("3.19", 3.19), c("3.20", 3.2), c("3.21", 3.21), c("3.22", 3.22), c("3.23", 3.23), c("3.24", 3.24), c("3.25", 3.25), c("3.26", 3.26), c("3.27", 3.27), c("3.28", 3.28), c("3.29", 3.29), c("3.30", 3.3), c("3.31", 3.31), c("3.32", 3.32), c("3.33", 3.33), c("3.34", 3.34), c("3.35", 3.35), c("3.36", 3.36), c("3.37", 3.37), c("3.38", 3.38), c("3.39", 3.39), c("3.40", 3.4), c("3.41", 3.41), c("3.42", 3.42), c("3.43", 3.43), c("3.44", 3.44), c("3.45", 3.45), c("3.46", 3.46), c("3.47", 3.47), c("3.48", 3.48), c("3.49", 3.49), c("3.50", 3.5), c("3.51", 3.51), c("3.52", 3.52), c("3.53", 3.53), c("3.54", 3.54), c("3.55", 3.55), c("3.56", 3.56), c("3.57", 3.57), c("3.58", 3.58), c("3.59", 3.59), c("3.60", 3.6), c("3.61", 3.61), c("3.62", 3.62), c("3.63", 3.63), c("3.64", 3.64), c("3.65", 3.65), c("3.66", 3.66), c("3.67", 3.67), c("3.68", 3.68), c("3.69", 3.69), c("3.70", 3.7), c("3.71", 3.71), c("3.72", 3.72), c("3.73", 3.73), c("3.74", 3.74), c("3.75", 3.75), c("3.76", 3.76), c("3.77", 3.77), c("3.78", 3.78), c("3.79", 3.79), c("3.80", 3.8), c("3.81", 3.81), c("3.82", 3.82), c("3.83", 3.83), c("3.84", 3.84), c("3.85", 3.85), c("3.86", 3.86), c("3.87", 3.87), c("3.88", 3.88), c("3.89", 3.89), c("3.90", 3.9), c("3.91", 3.91), c("3.92", 3.92), c("3.93", 3.93), c("3.94", 3.94), c("3.95", 3.95), c("3.96", 3.96), c("3.97", 3.97), c("3.98", 3.98), c("3.99", 3.99), c("4.00", 4.0)],
        when: When::Now,
        env: Some("LARP_HDR_HIGHLIGHT_SATURATION"),
    },
    Setting {
        key: "hdr_blowout",
        page: Page::Picture,
        label: "HDR blowout",
        about: "Desaturates the brightest highlights toward white (0 off).",
        target: Target::HdrTonemap { field: 10 },
        choices: &[c("0.00", 0.0), c("0.01", 0.01), c("0.02", 0.02), c("0.03", 0.03), c("0.04", 0.04), c("0.05", 0.05), c("0.06", 0.06), c("0.07", 0.07), c("0.08", 0.08), c("0.09", 0.09), c("0.10", 0.1), c("0.11", 0.11), c("0.12", 0.12), c("0.13", 0.13), c("0.14", 0.14), c("0.15", 0.15), c("0.16", 0.16), c("0.17", 0.17), c("0.18", 0.18), c("0.19", 0.19), c("0.20", 0.2), c("0.21", 0.21), c("0.22", 0.22), c("0.23", 0.23), c("0.24", 0.24), c("0.25", 0.25), c("0.26", 0.26), c("0.27", 0.27), c("0.28", 0.28), c("0.29", 0.29), c("0.30", 0.3), c("0.31", 0.31), c("0.32", 0.32), c("0.33", 0.33), c("0.34", 0.34), c("0.35", 0.35), c("0.36", 0.36), c("0.37", 0.37), c("0.38", 0.38), c("0.39", 0.39), c("0.40", 0.4), c("0.41", 0.41), c("0.42", 0.42), c("0.43", 0.43), c("0.44", 0.44), c("0.45", 0.45), c("0.46", 0.46), c("0.47", 0.47), c("0.48", 0.48), c("0.49", 0.49), c("0.50", 0.5), c("0.51", 0.51), c("0.52", 0.52), c("0.53", 0.53), c("0.54", 0.54), c("0.55", 0.55), c("0.56", 0.56), c("0.57", 0.57), c("0.58", 0.58), c("0.59", 0.59), c("0.60", 0.6), c("0.61", 0.61), c("0.62", 0.62), c("0.63", 0.63), c("0.64", 0.64), c("0.65", 0.65), c("0.66", 0.66), c("0.67", 0.67), c("0.68", 0.68), c("0.69", 0.69), c("0.70", 0.7), c("0.71", 0.71), c("0.72", 0.72), c("0.73", 0.73), c("0.74", 0.74), c("0.75", 0.75), c("0.76", 0.76), c("0.77", 0.77), c("0.78", 0.78), c("0.79", 0.79), c("0.80", 0.8), c("0.81", 0.81), c("0.82", 0.82), c("0.83", 0.83), c("0.84", 0.84), c("0.85", 0.85), c("0.86", 0.86), c("0.87", 0.87), c("0.88", 0.88), c("0.89", 0.89), c("0.90", 0.9), c("0.91", 0.91), c("0.92", 0.92), c("0.93", 0.93), c("0.94", 0.94), c("0.95", 0.95), c("0.96", 0.96), c("0.97", 0.97), c("0.98", 0.98), c("0.99", 0.99), c("1.00", 1.0)],
        when: When::Now,
        env: Some("LARP_HDR_BLOWOUT"),
    },
    Setting {
        key: "hdr_hue_correction",
        page: Page::Picture,
        label: "HDR hue correction",
        about: "Keeps hues as the game graded them through the curve (1 the default: the game's; 0.5 reference).",
        target: Target::HdrTonemap { field: 12 },
        choices: &[c("0.00", 0.0), c("0.01", 0.01), c("0.02", 0.02), c("0.03", 0.03), c("0.04", 0.04), c("0.05", 0.05), c("0.06", 0.06), c("0.07", 0.07), c("0.08", 0.08), c("0.09", 0.09), c("0.10", 0.1), c("0.11", 0.11), c("0.12", 0.12), c("0.13", 0.13), c("0.14", 0.14), c("0.15", 0.15), c("0.16", 0.16), c("0.17", 0.17), c("0.18", 0.18), c("0.19", 0.19), c("0.20", 0.2), c("0.21", 0.21), c("0.22", 0.22), c("0.23", 0.23), c("0.24", 0.24), c("0.25", 0.25), c("0.26", 0.26), c("0.27", 0.27), c("0.28", 0.28), c("0.29", 0.29), c("0.30", 0.3), c("0.31", 0.31), c("0.32", 0.32), c("0.33", 0.33), c("0.34", 0.34), c("0.35", 0.35), c("0.36", 0.36), c("0.37", 0.37), c("0.38", 0.38), c("0.39", 0.39), c("0.40", 0.4), c("0.41", 0.41), c("0.42", 0.42), c("0.43", 0.43), c("0.44", 0.44), c("0.45", 0.45), c("0.46", 0.46), c("0.47", 0.47), c("0.48", 0.48), c("0.49", 0.49), c("0.50", 0.5), c("0.51", 0.51), c("0.52", 0.52), c("0.53", 0.53), c("0.54", 0.54), c("0.55", 0.55), c("0.56", 0.56), c("0.57", 0.57), c("0.58", 0.58), c("0.59", 0.59), c("0.60", 0.6), c("0.61", 0.61), c("0.62", 0.62), c("0.63", 0.63), c("0.64", 0.64), c("0.65", 0.65), c("0.66", 0.66), c("0.67", 0.67), c("0.68", 0.68), c("0.69", 0.69), c("0.70", 0.7), c("0.71", 0.71), c("0.72", 0.72), c("0.73", 0.73), c("0.74", 0.74), c("0.75", 0.75), c("0.76", 0.76), c("0.77", 0.77), c("0.78", 0.78), c("0.79", 0.79), c("0.80", 0.8), c("0.81", 0.81), c("0.82", 0.82), c("0.83", 0.83), c("0.84", 0.84), c("0.85", 0.85), c("0.86", 0.86), c("0.87", 0.87), c("0.88", 0.88), c("0.89", 0.89), c("0.90", 0.9), c("0.91", 0.91), c("0.92", 0.92), c("0.93", 0.93), c("0.94", 0.94), c("0.95", 0.95), c("0.96", 0.96), c("0.97", 0.97), c("0.98", 0.98), c("0.99", 0.99), c("1.00", 1.0)],
        when: When::Now,
        env: Some("LARP_HDR_HUE_CORRECTION"),
    },
    Setting {
        key: "hdr_grade_strength",
        page: Page::Picture,
        label: "HDR colour grade",
        about: "How much of the game's own colour grade (LUT) is kept (1 all).",
        target: Target::HdrTonemap { field: 13 },
        choices: &[c("0.00", 0.0), c("0.01", 0.01), c("0.02", 0.02), c("0.03", 0.03), c("0.04", 0.04), c("0.05", 0.05), c("0.06", 0.06), c("0.07", 0.07), c("0.08", 0.08), c("0.09", 0.09), c("0.10", 0.1), c("0.11", 0.11), c("0.12", 0.12), c("0.13", 0.13), c("0.14", 0.14), c("0.15", 0.15), c("0.16", 0.16), c("0.17", 0.17), c("0.18", 0.18), c("0.19", 0.19), c("0.20", 0.2), c("0.21", 0.21), c("0.22", 0.22), c("0.23", 0.23), c("0.24", 0.24), c("0.25", 0.25), c("0.26", 0.26), c("0.27", 0.27), c("0.28", 0.28), c("0.29", 0.29), c("0.30", 0.3), c("0.31", 0.31), c("0.32", 0.32), c("0.33", 0.33), c("0.34", 0.34), c("0.35", 0.35), c("0.36", 0.36), c("0.37", 0.37), c("0.38", 0.38), c("0.39", 0.39), c("0.40", 0.4), c("0.41", 0.41), c("0.42", 0.42), c("0.43", 0.43), c("0.44", 0.44), c("0.45", 0.45), c("0.46", 0.46), c("0.47", 0.47), c("0.48", 0.48), c("0.49", 0.49), c("0.50", 0.5), c("0.51", 0.51), c("0.52", 0.52), c("0.53", 0.53), c("0.54", 0.54), c("0.55", 0.55), c("0.56", 0.56), c("0.57", 0.57), c("0.58", 0.58), c("0.59", 0.59), c("0.60", 0.6), c("0.61", 0.61), c("0.62", 0.62), c("0.63", 0.63), c("0.64", 0.64), c("0.65", 0.65), c("0.66", 0.66), c("0.67", 0.67), c("0.68", 0.68), c("0.69", 0.69), c("0.70", 0.7), c("0.71", 0.71), c("0.72", 0.72), c("0.73", 0.73), c("0.74", 0.74), c("0.75", 0.75), c("0.76", 0.76), c("0.77", 0.77), c("0.78", 0.78), c("0.79", 0.79), c("0.80", 0.8), c("0.81", 0.81), c("0.82", 0.82), c("0.83", 0.83), c("0.84", 0.84), c("0.85", 0.85), c("0.86", 0.86), c("0.87", 0.87), c("0.88", 0.88), c("0.89", 0.89), c("0.90", 0.9), c("0.91", 0.91), c("0.92", 0.92), c("0.93", 0.93), c("0.94", 0.94), c("0.95", 0.95), c("0.96", 0.96), c("0.97", 0.97), c("0.98", 0.98), c("0.99", 0.99), c("1.00", 1.0), c("1.01", 1.01), c("1.02", 1.02), c("1.03", 1.03), c("1.04", 1.04), c("1.05", 1.05), c("1.06", 1.06), c("1.07", 1.07), c("1.08", 1.08), c("1.09", 1.09), c("1.10", 1.1), c("1.11", 1.11), c("1.12", 1.12), c("1.13", 1.13), c("1.14", 1.14), c("1.15", 1.15), c("1.16", 1.16), c("1.17", 1.17), c("1.18", 1.18), c("1.19", 1.19), c("1.20", 1.2), c("1.21", 1.21), c("1.22", 1.22), c("1.23", 1.23), c("1.24", 1.24), c("1.25", 1.25), c("1.26", 1.26), c("1.27", 1.27), c("1.28", 1.28), c("1.29", 1.29), c("1.30", 1.3), c("1.31", 1.31), c("1.32", 1.32), c("1.33", 1.33), c("1.34", 1.34), c("1.35", 1.35), c("1.36", 1.36), c("1.37", 1.37), c("1.38", 1.38), c("1.39", 1.39), c("1.40", 1.4), c("1.41", 1.41), c("1.42", 1.42), c("1.43", 1.43), c("1.44", 1.44), c("1.45", 1.45), c("1.46", 1.46), c("1.47", 1.47), c("1.48", 1.48), c("1.49", 1.49), c("1.50", 1.5), c("1.51", 1.51), c("1.52", 1.52), c("1.53", 1.53), c("1.54", 1.54), c("1.55", 1.55), c("1.56", 1.56), c("1.57", 1.57), c("1.58", 1.58), c("1.59", 1.59), c("1.60", 1.6), c("1.61", 1.61), c("1.62", 1.62), c("1.63", 1.63), c("1.64", 1.64), c("1.65", 1.65), c("1.66", 1.66), c("1.67", 1.67), c("1.68", 1.68), c("1.69", 1.69), c("1.70", 1.7), c("1.71", 1.71), c("1.72", 1.72), c("1.73", 1.73), c("1.74", 1.74), c("1.75", 1.75), c("1.76", 1.76), c("1.77", 1.77), c("1.78", 1.78), c("1.79", 1.79), c("1.80", 1.8), c("1.81", 1.81), c("1.82", 1.82), c("1.83", 1.83), c("1.84", 1.84), c("1.85", 1.85), c("1.86", 1.86), c("1.87", 1.87), c("1.88", 1.88), c("1.89", 1.89), c("1.90", 1.9), c("1.91", 1.91), c("1.92", 1.92), c("1.93", 1.93), c("1.94", 1.94), c("1.95", 1.95), c("1.96", 1.96), c("1.97", 1.97), c("1.98", 1.98), c("1.99", 1.99), c("2.00", 2.0)],
        when: When::Now,
        env: Some("LARP_HDR_GRADE_STRENGTH"),
    },
    Setting {
        key: "hdr_white_clip",
        page: Page::Picture,
        label: "HDR white clip (RenoDX)",
        about: "With the RenoDX tone mapper: where RenoDRT's curve reaches white, in scene units (100 RenoDX's default; lower: highlights reach the peak sooner).",
        target: Target::HdrTonemap { field: 16 },
        choices: &[c("1", 1.0), c("2", 2.0), c("3", 3.0), c("4", 4.0), c("5", 5.0), c("6", 6.0), c("7", 7.0), c("8", 8.0), c("9", 9.0), c("10", 10.0), c("11", 11.0), c("12", 12.0), c("13", 13.0), c("14", 14.0), c("15", 15.0), c("16", 16.0), c("17", 17.0), c("18", 18.0), c("19", 19.0), c("20", 20.0), c("21", 21.0), c("22", 22.0), c("23", 23.0), c("24", 24.0), c("25", 25.0), c("26", 26.0), c("27", 27.0), c("28", 28.0), c("29", 29.0), c("30", 30.0), c("31", 31.0), c("32", 32.0), c("33", 33.0), c("34", 34.0), c("35", 35.0), c("36", 36.0), c("37", 37.0), c("38", 38.0), c("39", 39.0), c("40", 40.0), c("41", 41.0), c("42", 42.0), c("43", 43.0), c("44", 44.0), c("45", 45.0), c("46", 46.0), c("47", 47.0), c("48", 48.0), c("49", 49.0), c("50", 50.0), c("51", 51.0), c("52", 52.0), c("53", 53.0), c("54", 54.0), c("55", 55.0), c("56", 56.0), c("57", 57.0), c("58", 58.0), c("59", 59.0), c("60", 60.0), c("61", 61.0), c("62", 62.0), c("63", 63.0), c("64", 64.0), c("65", 65.0), c("66", 66.0), c("67", 67.0), c("68", 68.0), c("69", 69.0), c("70", 70.0), c("71", 71.0), c("72", 72.0), c("73", 73.0), c("74", 74.0), c("75", 75.0), c("76", 76.0), c("77", 77.0), c("78", 78.0), c("79", 79.0), c("80", 80.0), c("81", 81.0), c("82", 82.0), c("83", 83.0), c("84", 84.0), c("85", 85.0), c("86", 86.0), c("87", 87.0), c("88", 88.0), c("89", 89.0), c("90", 90.0), c("91", 91.0), c("92", 92.0), c("93", 93.0), c("94", 94.0), c("95", 95.0), c("96", 96.0), c("97", 97.0), c("98", 98.0), c("99", 99.0), c("100", 100.0), c("105", 105.0), c("110", 110.0), c("115", 115.0), c("120", 120.0), c("125", 125.0), c("130", 130.0), c("135", 135.0), c("140", 140.0), c("145", 145.0), c("150", 150.0), c("155", 155.0), c("160", 160.0), c("165", 165.0), c("170", 170.0), c("175", 175.0), c("180", 180.0), c("185", 185.0), c("190", 190.0), c("195", 195.0), c("200", 200.0), c("205", 205.0), c("210", 210.0), c("215", 215.0), c("220", 220.0), c("225", 225.0), c("230", 230.0), c("235", 235.0), c("240", 240.0), c("245", 245.0), c("250", 250.0), c("255", 255.0), c("260", 260.0), c("265", 265.0), c("270", 270.0), c("275", 275.0), c("280", 280.0), c("285", 285.0), c("290", 290.0), c("295", 295.0), c("300", 300.0), c("305", 305.0), c("310", 310.0), c("315", 315.0), c("320", 320.0), c("325", 325.0), c("330", 330.0), c("335", 335.0), c("340", 340.0), c("345", 345.0), c("350", 350.0), c("355", 355.0), c("360", 360.0), c("365", 365.0), c("370", 370.0), c("375", 375.0), c("380", 380.0), c("385", 385.0), c("390", 390.0), c("395", 395.0), c("400", 400.0), c("405", 405.0), c("410", 410.0), c("415", 415.0), c("420", 420.0), c("425", 425.0), c("430", 430.0), c("435", 435.0), c("440", 440.0), c("445", 445.0), c("450", 450.0), c("455", 455.0), c("460", 460.0), c("465", 465.0), c("470", 470.0), c("475", 475.0), c("480", 480.0), c("485", 485.0), c("490", 490.0), c("495", 495.0), c("500", 500.0)],
        when: When::Now,
        env: Some("LARP_HDR_WHITE_CLIP"),
    },
    Setting {
        key: "hdr_gamma_correction",
        page: Page::Picture,
        label: "HDR gamma correction (RenoDX)",
        about: "With the RenoDX tone mapper: the game was graded on sRGB screens that show gamma 2.2; 2.2 deepens the shadows as such a screen showed them (RenoDX's default for its games), none leaves them as computed.",
        target: Target::HdrTonemap { field: 17 },
        choices: &[c("none", 0.0), c("2.2", 1.0), c("2.4", 2.0)],
        when: When::Now,
        env: Some("LARP_HDR_GAMMA_CORRECTION"),
    },
    Setting {
        key: "hdr_hue_processor",
        page: Page::Picture,
        label: "HDR hue processor (RenoDX)",
        about: "With the RenoDX tone mapper: the colour space its hue correction works in (OKLab RenoDX's default; ICtCp; darktable UCS).",
        target: Target::HdrTonemap { field: 18 },
        choices: &[c("oklab", 0.0), c("ictcp", 1.0), c("dtucs", 2.0)],
        when: When::Now,
        env: Some("LARP_HDR_HUE_PROCESSOR"),
    },
    Setting {
        key: "hdr_per_channel",
        page: Page::Picture,
        label: "HDR per-channel tone mapping (RenoDX)",
        about: "With the RenoDX tone mapper: each colour channel tone mapped on its own (bright colours drift toward white, as film does) instead of by luminance.",
        target: Target::HdrTonemap { field: 19 },
        choices: &[c("off", 0.0), c("on", 1.0)],
        when: When::Now,
        env: Some("LARP_HDR_PER_CHANNEL"),
    },
    Setting {
        key: "hdr_blowout_restoration",
        page: Page::Picture,
        label: "HDR blowout restoration (RenoDX)",
        about: "With the RenoDX tone mapper: how much colour it brings back into highlights the game's grade blew out to white (0 by default, neutral; RenoDX's own 0.2).",
        target: Target::HdrTonemap { field: 20 },
        choices: &[c("0.00", 0.0), c("0.01", 0.01), c("0.02", 0.02), c("0.03", 0.03), c("0.04", 0.04), c("0.05", 0.05), c("0.06", 0.06), c("0.07", 0.07), c("0.08", 0.08), c("0.09", 0.09), c("0.10", 0.1), c("0.11", 0.11), c("0.12", 0.12), c("0.13", 0.13), c("0.14", 0.14), c("0.15", 0.15), c("0.16", 0.16), c("0.17", 0.17), c("0.18", 0.18), c("0.19", 0.19), c("0.20", 0.2), c("0.21", 0.21), c("0.22", 0.22), c("0.23", 0.23), c("0.24", 0.24), c("0.25", 0.25), c("0.26", 0.26), c("0.27", 0.27), c("0.28", 0.28), c("0.29", 0.29), c("0.30", 0.3), c("0.31", 0.31), c("0.32", 0.32), c("0.33", 0.33), c("0.34", 0.34), c("0.35", 0.35), c("0.36", 0.36), c("0.37", 0.37), c("0.38", 0.38), c("0.39", 0.39), c("0.40", 0.4), c("0.41", 0.41), c("0.42", 0.42), c("0.43", 0.43), c("0.44", 0.44), c("0.45", 0.45), c("0.46", 0.46), c("0.47", 0.47), c("0.48", 0.48), c("0.49", 0.49), c("0.50", 0.5), c("0.51", 0.51), c("0.52", 0.52), c("0.53", 0.53), c("0.54", 0.54), c("0.55", 0.55), c("0.56", 0.56), c("0.57", 0.57), c("0.58", 0.58), c("0.59", 0.59), c("0.60", 0.6), c("0.61", 0.61), c("0.62", 0.62), c("0.63", 0.63), c("0.64", 0.64), c("0.65", 0.65), c("0.66", 0.66), c("0.67", 0.67), c("0.68", 0.68), c("0.69", 0.69), c("0.70", 0.7), c("0.71", 0.71), c("0.72", 0.72), c("0.73", 0.73), c("0.74", 0.74), c("0.75", 0.75), c("0.76", 0.76), c("0.77", 0.77), c("0.78", 0.78), c("0.79", 0.79), c("0.80", 0.8), c("0.81", 0.81), c("0.82", 0.82), c("0.83", 0.83), c("0.84", 0.84), c("0.85", 0.85), c("0.86", 0.86), c("0.87", 0.87), c("0.88", 0.88), c("0.89", 0.89), c("0.90", 0.9), c("0.91", 0.91), c("0.92", 0.92), c("0.93", 0.93), c("0.94", 0.94), c("0.95", 0.95), c("0.96", 0.96), c("0.97", 0.97), c("0.98", 0.98), c("0.99", 0.99), c("1.00", 1.0)],
        when: When::Now,
        env: Some("LARP_HDR_BLOWOUT_RESTORATION"),
    },
    Setting {
        key: "hdr_saturation_correction",
        page: Page::Picture,
        label: "HDR saturation correction (RenoDX)",
        about: "With the RenoDX tone mapper: how much of the graded picture's saturation it keeps against the untonemapped one (1 by default).",
        target: Target::HdrTonemap { field: 21 },
        choices: &[c("0.00", 0.0), c("0.01", 0.01), c("0.02", 0.02), c("0.03", 0.03), c("0.04", 0.04), c("0.05", 0.05), c("0.06", 0.06), c("0.07", 0.07), c("0.08", 0.08), c("0.09", 0.09), c("0.10", 0.1), c("0.11", 0.11), c("0.12", 0.12), c("0.13", 0.13), c("0.14", 0.14), c("0.15", 0.15), c("0.16", 0.16), c("0.17", 0.17), c("0.18", 0.18), c("0.19", 0.19), c("0.20", 0.2), c("0.21", 0.21), c("0.22", 0.22), c("0.23", 0.23), c("0.24", 0.24), c("0.25", 0.25), c("0.26", 0.26), c("0.27", 0.27), c("0.28", 0.28), c("0.29", 0.29), c("0.30", 0.3), c("0.31", 0.31), c("0.32", 0.32), c("0.33", 0.33), c("0.34", 0.34), c("0.35", 0.35), c("0.36", 0.36), c("0.37", 0.37), c("0.38", 0.38), c("0.39", 0.39), c("0.40", 0.4), c("0.41", 0.41), c("0.42", 0.42), c("0.43", 0.43), c("0.44", 0.44), c("0.45", 0.45), c("0.46", 0.46), c("0.47", 0.47), c("0.48", 0.48), c("0.49", 0.49), c("0.50", 0.5), c("0.51", 0.51), c("0.52", 0.52), c("0.53", 0.53), c("0.54", 0.54), c("0.55", 0.55), c("0.56", 0.56), c("0.57", 0.57), c("0.58", 0.58), c("0.59", 0.59), c("0.60", 0.6), c("0.61", 0.61), c("0.62", 0.62), c("0.63", 0.63), c("0.64", 0.64), c("0.65", 0.65), c("0.66", 0.66), c("0.67", 0.67), c("0.68", 0.68), c("0.69", 0.69), c("0.70", 0.7), c("0.71", 0.71), c("0.72", 0.72), c("0.73", 0.73), c("0.74", 0.74), c("0.75", 0.75), c("0.76", 0.76), c("0.77", 0.77), c("0.78", 0.78), c("0.79", 0.79), c("0.80", 0.8), c("0.81", 0.81), c("0.82", 0.82), c("0.83", 0.83), c("0.84", 0.84), c("0.85", 0.85), c("0.86", 0.86), c("0.87", 0.87), c("0.88", 0.88), c("0.89", 0.89), c("0.90", 0.9), c("0.91", 0.91), c("0.92", 0.92), c("0.93", 0.93), c("0.94", 0.94), c("0.95", 0.95), c("0.96", 0.96), c("0.97", 0.97), c("0.98", 0.98), c("0.99", 0.99), c("1.00", 1.0)],
        when: When::Now,
        env: Some("LARP_HDR_SATURATION_CORRECTION"),
    },
    Setting {
        key: "hdr_grade_hue_correction",
        page: Page::Picture,
        label: "HDR grade hue correction (RenoDX)",
        about: "With the RenoDX tone mapper: how far hues are pulled back toward the untonemapped picture's (0 by default, neutral; RenoDX's own 0.2).",
        target: Target::HdrTonemap { field: 22 },
        choices: &[c("0.00", 0.0), c("0.01", 0.01), c("0.02", 0.02), c("0.03", 0.03), c("0.04", 0.04), c("0.05", 0.05), c("0.06", 0.06), c("0.07", 0.07), c("0.08", 0.08), c("0.09", 0.09), c("0.10", 0.1), c("0.11", 0.11), c("0.12", 0.12), c("0.13", 0.13), c("0.14", 0.14), c("0.15", 0.15), c("0.16", 0.16), c("0.17", 0.17), c("0.18", 0.18), c("0.19", 0.19), c("0.20", 0.2), c("0.21", 0.21), c("0.22", 0.22), c("0.23", 0.23), c("0.24", 0.24), c("0.25", 0.25), c("0.26", 0.26), c("0.27", 0.27), c("0.28", 0.28), c("0.29", 0.29), c("0.30", 0.3), c("0.31", 0.31), c("0.32", 0.32), c("0.33", 0.33), c("0.34", 0.34), c("0.35", 0.35), c("0.36", 0.36), c("0.37", 0.37), c("0.38", 0.38), c("0.39", 0.39), c("0.40", 0.4), c("0.41", 0.41), c("0.42", 0.42), c("0.43", 0.43), c("0.44", 0.44), c("0.45", 0.45), c("0.46", 0.46), c("0.47", 0.47), c("0.48", 0.48), c("0.49", 0.49), c("0.50", 0.5), c("0.51", 0.51), c("0.52", 0.52), c("0.53", 0.53), c("0.54", 0.54), c("0.55", 0.55), c("0.56", 0.56), c("0.57", 0.57), c("0.58", 0.58), c("0.59", 0.59), c("0.60", 0.6), c("0.61", 0.61), c("0.62", 0.62), c("0.63", 0.63), c("0.64", 0.64), c("0.65", 0.65), c("0.66", 0.66), c("0.67", 0.67), c("0.68", 0.68), c("0.69", 0.69), c("0.70", 0.7), c("0.71", 0.71), c("0.72", 0.72), c("0.73", 0.73), c("0.74", 0.74), c("0.75", 0.75), c("0.76", 0.76), c("0.77", 0.77), c("0.78", 0.78), c("0.79", 0.79), c("0.80", 0.8), c("0.81", 0.81), c("0.82", 0.82), c("0.83", 0.83), c("0.84", 0.84), c("0.85", 0.85), c("0.86", 0.86), c("0.87", 0.87), c("0.88", 0.88), c("0.89", 0.89), c("0.90", 0.9), c("0.91", 0.91), c("0.92", 0.92), c("0.93", 0.93), c("0.94", 0.94), c("0.95", 0.95), c("0.96", 0.96), c("0.97", 0.97), c("0.98", 0.98), c("0.99", 0.99), c("1.00", 1.0)],
        when: When::Now,
        env: Some("LARP_HDR_GRADE_HUE_CORRECTION"),
    },
    Setting {
        key: "hdr_renodx_upgrade",
        page: Page::Picture,
        label: "HDR grade upgrade (RenoDX)",
        about: "With the RenoDX tone mappers: the game's SDR grade carried into HDR by RenoDX's UpgradeToneMap (on), or the older path (off).",
        target: Target::HdrTonemap { field: 23 },
        choices: &[c("on", 1.0), c("off", 0.0)],
        when: When::Now,
        env: Some("LARP_HDR_RENODX_UPGRADE"),
    },
    Setting {
        key: "hdr_paper_white",
        page: Page::Picture,
        label: "HDR HUD brightness",
        about: "How bright white is in the HUD, the menus and our panels in HDR, in nits (150 the default). The scene has its own. At 3840x2160 the game draws its HUD into the picture itself, and only our panels follow this.",
        target: Target::HdrTonemap { field: 26 },
        choices: &[c("80", 80.0), c("100", 100.0), c("125", 125.0), c("150", 150.0), c("175", 175.0), c("203", 203.0), c("225", 225.0), c("250", 250.0), c("275", 275.0), c("300", 300.0), c("350", 350.0), c("400", 400.0), c("500", 500.0)],
        when: When::Now,
        env: Some("LARP_HDR_PAPER_WHITE"),
    },
    Setting {
        key: "frame_rate",
        page: Page::Picture,
        label: "Frame-rate cap",
        about: "Frames a second the title aims for: the frame interval it asks for and the least step of its game clock.",
        // video.frameRateLimit: frame_settings_apply_display_q makes the
        // target interval and the game timer's least step from it at
        // every apply.
        target: field(0x660, Kind::U32),
        // (Hustler, 12-12: up to 240 in the menu too, for frame generation's headroom; the launch's
        // LARP_FRAME_RATE already took any value. Added after the console's four, which keep their places.)
        choices: &[c("20", 20.0), c("30", 30.0), c("40", 40.0), c("60", 60.0), c("120", 120.0), c("144", 144.0), c("240", 240.0)],
        when: When::Now,
        env: Some("LARP_FRAME_RATE"),
    },
    Setting {
        key: "upscaler",
        page: Page::Picture,
        label: "Upscaler",
        about: "Game Default (TAAU) uses the game's upscaler. At 1920x1080 it renders at 1280x720. Select DLSS, FSR or XeSS to change the render scale.",
        target: Target::Upscaler,
        choices: &[c("off", 0.0), c("dlss", 1.0), c("fsr", 2.0), c("xess", 3.0)],
        when: When::Reset,
        env: Some("LARP_UPSCALER"),
    },
    Setting {
        key: "upscaler_mode",
        page: Page::Picture,
        label: "Upscaler mode",
        about: "Native uses DLAA with DLSS. Series S supports up to 2560x1440 (experimental). At 1920x1080, Quality renders at 1280x720.",
        target: Target::UpscalerScale,
        choices: &[
            c("native", 1.0),
            c("ultra quality", 0.77),
            c("quality", 2.0 / 3.0),
            c("balanced", 0.58),
            c("performance", 0.5),
            c("ultra performance", 1.0 / 3.0),
        ],
        when: When::Reset,
        env: Some("LARP_UPSCALER_SCALE"),
    },
    Setting {
        key: "upscaler_sharpening",
        page: Page::Picture,
        label: "Upscaler sharpening",
        about: "Sharpening strength for the upscaled picture (off to 1.0): runs AMD RCAS or CAS on DLSS's picture, or on the game's own when Upscaler is off or DLSS cannot run. The HUD is left alone.",
        target: Target::Sharpening,
        choices: &[
            c("off", 0.0),
            c("0.1", 0.1),
            c("0.2", 0.2),
            c("0.3", 0.3),
            c("0.4", 0.4),
            c("0.5", 0.5),
            c("0.6", 0.6),
            c("0.7", 0.7),
            c("0.8", 0.8),
            c("0.9", 0.9),
            c("1", 1.0),
        ],
        when: When::Now,
        env: Some("LARP_SHARPENING"),
    },
    Setting {
        key: "upscaler_sharpener",
        page: Page::Picture,
        label: "DLSS sharpener",
        about: "Sharpening filter used with DLSS: AMD RCAS (anti-ringing + denoise, default) or AMD CAS (contrast-adaptive micro-contrast). Switches live.",
        target: Target::Sharpener,
        choices: &[c("rcas", 0.0), c("cas", 1.0)],
        when: When::Now,
        env: Some("LARP_SHARPENER"),
    },
    Setting {
        key: "ray_reconstruction",
        page: Page::Picture,
        label: "Ray Reconstruction",
        about: "Use DLSS to denoise ray-traced reflections and shadows. Requires nvngx_dlssd.dll. The title's spatial filters are configured at startup.",
        target: Target::RayReconstruction,
        choices: &[c("off", 0.0), c("on", 1.0)],
        when: When::Now,
        env: Some("LARP_RR"),
    },
    Setting {
        key: "reflection_rays",
        page: Page::Picture,
        label: "Reflection rays",
        about: "How reflections are found, only with Ray Reconstruction on. Full traces every ray and looks best. Game looks in the picture first and traces the rest, which is faster.",
        target: Target::ReflectionRays,
        choices: &[c("game", 0.0), c("full", 1.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "neural_rendering",
        page: Page::Picture,
        label: "DLSS 5",
        about: "NVIDIA's neural rendering paints light, skin and surfaces anew on the finished picture. Needs DLSS upscaling and an RTX 50 card, or an RTX 20, 30 or 40 with openNR from the launcher's DLSS 5 tab, and costs a lot of FPS and video memory.",
        target: Target::NeuralRendering,
        choices: &[c("off", 0.0), c("on", 1.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "neural_rendering_scale",
        page: Page::Picture,
        label: "Working resolution",
        about: "The size its model works at. Lower is faster and softer; the picture keeps its size.",
        target: Target::NeuralRenderingScale,
        choices: &[c("50%", 0.5), c("85%", 0.85), c("100%", 1.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "neural_model",
        page: Page::Picture,
        label: "Model",
        about: "Which of its two models paints. B is what it comes with.",
        target: Target::NeuralModel,
        choices: &[c("A", 1.0), c("B", 2.0)],
        when: When::Now,
        env: None,
    },
    neural("neural_intensity", "Overall strength", "How much of what it paints is seen. High values can look overdone.", 0),
    neural("neural_surfaces", "Surface detail", "Fine detail on surfaces. Lower it if they look too sharp or grainy.", 1),
    neural("neural_contrast", "Local contrast", "Light and shade across objects and rooms.", 2),
    neural("neural_skin", "Skin detail", "Detail on faces and skin.", 3),
    Setting {
        key: "frame_generation",
        page: Page::Picture,
        label: "Frame generation",
        about: "Pictures generated between the game's own, for smoother motion: 2x to 4x with DLSS, 2x with XeSS. Needs DLSS upscaling.",
        target: Target::FrameGeneration,
        choices: &[c("off", 0.0), c("2x", 1.0), c("3x", 2.0), c("4x", 3.0)],
        when: When::Now,
        env: Some("LARP_FRAME_GENERATION"),
    },
    Setting {
        key: "frame_generator",
        page: Page::Picture,
        label: "Frame generator",
        about: "Who makes the pictures in between. DLSS: RTX 40 and 50. XeSS: any RTX card here, 2x; it also takes the place of Reflex.",
        target: Target::FrameGenerator,
        choices: &[c("dlss", 1.0), c("xess", 3.0)],
        when: When::Now,
        env: Some("LARP_FRAME_GENERATOR"),
    },
    Setting {
        key: "reflex",
        page: Page::Picture,
        label: "NVIDIA Reflex",
        about: "The driver starts each frame's game tick as late as the card can take the frame, so what the pad does shows sooner. Boost also holds the card at its highest clock. NVIDIA cards.",
        target: Target::Reflex,
        choices: &[c("off", 0.0), c("on", 1.0), c("boost", 2.0)],
        when: When::Now,
        env: Some("LARP_REFLEX"),
    },
    Setting {
        key: "frame_warp",
        page: Page::Picture,
        label: "Reflex 2 Frame Warp (Experimental)",
        about: "Experimental NVIDIA Reflex 2 Frame Warp (requires nvngx_latewarp.dll in dlss/ or streamline/). Warps each HUDless 3D frame to your latest camera aim right before display while keeping the HUD unwarped. Best in 1st-person at high FPS without Frame Gen. Off by default.",
        target: Target::FrameWarp,
        choices: &[c("off", 0.0), c("on", 1.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "texture_detail",
        page: Page::Picture,
        label: "Texture detail",
        about: "Streamed textures one or two levels coarser than the title asks for, at every distance: each level down takes about three quarters off the nearest textures' memory on the card. For a card whose memory fills (the VRAM row of the panel, F9).",
        target: Target::TextureDetail,
        choices: &[c("full", 0.0), c("1 level down", 1.0), c("2 levels down", 2.0)],
        when: When::Now,
        env: Some("LARP_TEXTURE_DETAIL"),
    },
    Setting {
        key: "depth_of_field",
        page: Page::Picture,
        label: "Depth of field",
        about: "Off: no blur, everything stays in focus.",
        target: Target::ScreenEffect(ScreenEffect::DepthOfField),
        choices: SWITCH,
        when: When::Now,
        env: Some("LARP_DEPTH_OF_FIELD"),
    },
    Setting {
        key: "first_person",
        page: Page::Picture,
        label: "First-person view",
        about: "Switches to the character's view on foot and while driving. F7 also toggles it. Game build 1.0.2.1 only.",
        target: Target::FirstPerson,
        choices: SWITCH,
        when: When::Now,
        env: Some("LARP_FIRST_PERSON"),
    },
    Setting {
        key: "first_person_fov",
        page: Page::Picture,
        label: "First-person FOV",
        about: "Base horizontal field of view at 16:9. Zoom still works.",
        target: Target::FirstPersonFov,
        choices: degrees![
            70, 71, 72, 73, 74, 75, 76, 77, 78, 79,
            80, 81, 82, 83, 84, 85, 86, 87, 88, 89,
            90, 91, 92, 93, 94, 95, 96, 97, 98, 99,
            100, 101, 102, 103, 104, 105, 106, 107, 108, 109,
            110, 111, 112, 113, 114, 115, 116, 117, 118, 119, 120,
        ],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "vignette",
        page: Page::Picture,
        label: "Vignette",
        about: "Off: the corners of the picture are not darkened.",
        target: Target::ScreenEffect(ScreenEffect::Vignette),
        choices: SWITCH,
        when: When::Now,
        env: Some("LARP_VIGNETTE"),
    },
    Setting {
        key: "aim_vignette",
        page: Page::Picture,
        label: "Aim and speed vignette",
        about: "Experimental, game build 1.0.2.1 only. Off: no dark vignette when aiming or moving fast; the exposure then stays as it is too.",
        target: Target::ScreenEffect(ScreenEffect::AimVignette),
        choices: SWITCH,
        when: When::Start("the title's code is patched for it once, before it runs"),
        env: Some("LARP_AIM_VIGNETTE"),
    },
    Setting {
        key: "dark_edges",
        page: Page::Picture,
        label: "Dark screen edges",
        about: "Off: the top, the bottom and the sides of the picture are not darkened.",
        target: Target::ScreenEffect(ScreenEffect::DarkEdges),
        choices: SWITCH,
        when: When::Now,
        env: Some("LARP_DARK_EDGES"),
    },
    Setting {
        key: "heat_haze",
        page: Page::Picture,
        label: "Heat haze",
        about: "Off: the air over hot ground does not shimmer.",
        target: Target::ScreenEffect(ScreenEffect::HeatHaze),
        choices: SWITCH,
        when: When::Now,
        env: Some("LARP_HEAT_HAZE"),
    },
    Setting {
        key: "ray_detail",
        page: Page::Picture,
        label: "Ray tracing detail",
        about: "Light: shorter rays and fewer reflections on rough surfaces, for more FPS when the graphics card is the limit.",
        target: Target::ScreenEffect(ScreenEffect::RayDetail),
        choices: &[c("light", 0.0), c("full", 1.0)],
        when: When::Start("the title's tables are changed for it once, before it runs"),
        env: Some("LARP_RAY_DETAIL"),
    },
    Setting {
        key: "draw_scale",
        page: Page::Picture,
        label: "Draw distance scale",
        about: "Scales object and grass detail distances and raises small-object culling below 100% to cut CPU draw calls live.",
        target: Target::DrawScale,
        choices: DRAW_SCALE,
        when: When::Now,
        env: Some("LARP_DRAW_SCALE"),
    },
    Setting {
        key: "crowd_density",
        page: Page::Picture,
        label: "Crowd density",
        about: "Scales ambient pedestrian and scenario spawn density live (0% to 150%) to cut CPU AI and draw load (1.0.2.1).",
        target: Target::CrowdDensity,
        choices: DENSITY_SCALE,
        when: When::Now,
        env: Some("LARP_CROWD_DENSITY"),
    },
    Setting {
        key: "traffic_density",
        page: Page::Picture,
        label: "Traffic density",
        about: "Scales road and parked vehicle spawn density live (0% to 150%) to cut CPU simulation and draw load (1.0.2.1).",
        target: Target::TrafficDensity,
        choices: DENSITY_SCALE,
        when: When::Now,
        env: Some("LARP_TRAFFIC_DENSITY"),
    },
    Setting {
        key: "scaling_mode",
        page: Page::Picture,
        label: "Render scale (title's)",
        about: "The title's own render size as a part of the output size; while DLSS or FSR upscales its size is used instead.",
        // advancedGraphics.scalingMode: frame_render_ratio_by_mode_q.
        target: field(0x594, Kind::I32),
        choices: &[
            c("1/1", 0.0),
            c("1/2", 1.0),
            c("2/3", 2.0),
            c("3/4", 3.0),
            c("4/5", 4.0),
            c("5/6", 5.0),
            c("7/8", 6.0),
            c("9/10", 7.0),
            c("11/12", 8.0),
            c("14/15", 9.0),
            c("29/30", 10.0),
        ],
        when: When::Reset,
        env: None,
    },
    Setting {
        key: "taa",
        page: Page::Picture,
        label: "Temporal anti-aliasing",
        about: "The title's temporal anti-aliasing: 0 turns it off, above 0 on (1 is the title's default).",
        // graphics.taa: frame_settings_apply_sharpen_taa_fsr (> 0, == 1).
        target: field(0x4CC, Kind::I32),
        choices: &[c("0", 0.0), c("1", 1.0), c("2", 2.0)],
        when: When::Reset,
        env: None,
    },
    Setting {
        key: "motion_blur",
        page: Page::Picture,
        label: "Motion blur",
        about: "The title's motion blur.",
        // advancedGraphics.motionBlur: frame_settings_apply_motion_blur.
        target: field(0x56C, Kind::Bool),
        choices: SWITCH,
        when: When::Reset,
        env: None,
    },
    Setting {
        key: "motion_blur_limit",
        page: Page::Picture,
        label: "Motion blur limit",
        about: "Longest blur, the limit of the motion blur's length (the title's default is 16).",
        // advancedGraphics.motionBlurLimit: read every frame by
        // frame_settings_apply_motion_blur.
        target: field(0x570, Kind::F32),
        choices: &[c("4", 4.0), c("8", 8.0), c("12", 12.0), c("16", 16.0), c("24", 24.0), c("32", 32.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "motion_blur_scale",
        page: Page::Picture,
        label: "Motion blur scale",
        about: "Strength of the motion blur, a factor on its length (the title's default is 1).",
        target: field(0x574, Kind::F32),
        choices: &[c("0.25", 0.25), c("0.5", 0.5), c("0.75", 0.75), c("1", 1.0), c("1.5", 1.5), c("2", 2.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "gamma",
        page: Page::Picture,
        label: "Gamma",
        about: "The picture's gamma, 2.4 at the title's default of 15 (gamma x 0.0533 + 1.6).",
        // graphics.gamma: frame_render_settings_init_q at the renderer's
        // start, and frame_settings_listener_gamma_q, a listener of the
        // settings manager's, at every apply that changes it.
        target: field(0x490, Kind::U32),
        choices: &[
            c("0", 0.0), c("1", 1.0), c("2", 2.0), c("3", 3.0), c("4", 4.0), c("5", 5.0), c("6", 6.0), c("7", 7.0),
            c("8", 8.0), c("9", 9.0), c("10", 10.0), c("11", 11.0), c("12", 12.0), c("13", 13.0), c("14", 14.0),
            c("15", 15.0), c("16", 16.0), c("17", 17.0), c("18", 18.0), c("19", 19.0), c("20", 20.0), c("21", 21.0),
            c("22", 22.0), c("23", 23.0), c("24", 24.0), c("25", 25.0), c("26", 26.0), c("27", 27.0), c("28", 28.0),
            c("29", 29.0), c("30", 30.0),
        ],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "sync_interval",
        page: Page::Picture,
        label: "Sync interval",
        about: "Display refreshes a frame; it sets the frame rate only while the frame-rate cap is 0.",
        // video.vSync: frame_settings_target_fps.
        target: field(0x664, Kind::U32),
        choices: &[c("1", 1.0), c("2", 2.0), c("3", 3.0), c("4", 4.0)],
        when: When::Reset,
        env: None,
    },
    Setting {
        key: "panel_scale",
        page: Page::Picture,
        label: "Performance overlay size",
        about: "Resize the F9 performance overlay and its text. Large sizes shrink to fit the screen.",
        target: Target::PanelScale,
        choices: PANEL_SCALES,
        when: When::Now,
        env: Some("LARP_PANEL_SCALE"),
    },
    Setting {
        key: "panel_side",
        page: Page::Picture,
        label: "F9 panel side",
        about: "Put the F9 performance overlay in the top left (the default) or the top right corner of the screen.",
        target: Target::PanelSide,
        choices: PANEL_SIDES,
        when: When::Now,
        env: Some("LARP_HUD_SIDE"),
    },
    untested("desired_fps", "Desired frame rate", "A frame rate the title keeps beside the cap; no reader of it was found.", 0x49c, Kind::U32, &[c("30", 30.0), c("40", 40.0), c("60", 60.0)], When::Now),
    untested("directional_shadow_quality", "Sun shadow quality", "Quality of the sun's shadows.", 0x4a0, Kind::I32, QUALITY, When::Reset),
    untested("global_illumination_quality", "Global illumination quality", "Quality of the global illumination.", 0x4a8, Kind::I32, QUALITY, When::Reset),
    untested("graphics_quality_preset", "Graphics quality preset", "The title's graphics preset number; no reader of it was found.", 0x4ac, Kind::F32, &[c("0", 0.0), c("1", 1.0), c("2", 2.0), c("3", 3.0)], When::Now),
    untested("lighting_quality", "Lighting quality", "Quality of the lighting.", 0x4b4, Kind::I32, QUALITY, When::Now),
    untested("local_shadow_quality", "Local shadow quality", "Quality of the shadows of local lights.", 0x4b8, Kind::I32, QUALITY, When::Reset),
    untested("mirror_quality", "Mirror quality", "Quality of mirror reflections.", 0x4bc, Kind::I32, QUALITY, When::Reset),
    untested("particle_quality", "Particle quality", "Quality of particles.", 0x4c0, Kind::I32, QUALITY, When::Now),
    untested("reflection_quality", "Reflection quality", "Quality of reflections.", 0x4c4, Kind::I32, QUALITY, When::Start("a crash was reported after changing reflections during play")),
    untested("subsurface_scatter_quality", "Subsurface scattering", "Quality of subsurface scattering (skin and the like).", 0x4c8, Kind::I32, QUALITY, When::Reset),
    untested("tessellation", "Tessellation", "Tessellation level.", 0x4d0, Kind::I32, QUALITY, When::Now),
    untested("texture_quality", "Texture quality", "Texture quality; no reader of it was found.", 0x4d4, Kind::I32, QUALITY, When::Now),
    untested("volumetrics_quality", "Volumetrics quality", "Quality of volumetric effects (fog, light shafts).", 0x4d8, Kind::I32, QUALITY, When::Now),
    untested("water_quality", "Water quality", "Quality of water.", 0x4dc, Kind::I32, QUALITY, When::Now),
    untested("async_compute_enabled", "Asynchronous compute", "Lets the title run work on its asynchronous compute queue.", 0x4f0, Kind::Bool, SWITCH, When::Now),
    untested("alpha_transmission", "Light through thin surfaces", "Quality of light through thin surfaces (leaves, cloth).", 0x4f4, Kind::I32, QUALITY, When::Now),
    untested("bvh_quality", "Ray-tracing detail", "How much of the world the rays see. Higher keeps far buildings and props in reflections.", 0x4f8, Kind::I32, QUALITY, When::Now),
    untested("damage_models_enabled", "Damage models", "Damage models of vehicles and objects.", 0x4fc, Kind::Bool, SWITCH, When::Now),
    untested("decal_quality", "Decal quality", "Quality of decals.", 0x500, Kind::I32, QUALITY, When::Now),
    untested("decoration_resolution_shift", "Decoration texture shift", "Resolution of decoration textures, as a power-of-two shift down.", 0x504, Kind::I32, &[c("0", 0.0), c("1", 1.0), c("2", 2.0), c("3", 3.0)], When::Reset),
    untested("deepsurface_quality", "Deep surface quality", "Quality of deep surfaces (snow, mud, sand that deforms).", 0x508, Kind::I32, QUALITY, When::Reset),
    untested("directional_screen_space_shadow_quality", "Sun screen-space shadows", "Quality of the sun's screen-space shadows.", 0x50c, Kind::F32, &[c("0", 0.0), c("1", 1.0), c("2", 2.0), c("3", 3.0)], When::Now),
    untested("fur_display_quality", "Fur display quality", "Quality of fur.", 0x514, Kind::I32, QUALITY, When::Now),
    untested("grass_lod", "Grass detail distance", "Distance scale of grass detail.", 0x518, Kind::F32, &[c("0.25", 0.25), c("0.5", 0.5), c("0.75", 0.75), c("1", 1.0), c("1.5", 1.5), c("2", 2.0), c("4", 4.0)], When::Now),
    untested("hair_gpu_memory_budget", "Hair memory budget", "Memory budget of hair on the card.", 0x51c, Kind::I32, QUALITY, When::Now),
    untested("hair_simulation_quality", "Hair simulation quality", "Quality of the hair simulation.", 0x520, Kind::I32, QUALITY, When::Now),
    untested("lod_scale", "Object detail distance", "Distance scale of object detail.", 0x524, Kind::F32, &[c("0.25", 0.25), c("0.5", 0.5), c("0.75", 0.75), c("1", 1.0), c("1.5", 1.5), c("2", 2.0), c("4", 4.0)], When::Now),
    untested("tex_lod_scale_global", "Texture distance, all", "Texture detail distance scale, all textures.", 0x528, Kind::F32, &[c("0.25", 0.25), c("0.5", 0.5), c("0.75", 0.75), c("1", 1.0), c("1.5", 1.5), c("2", 2.0), c("4", 4.0)], When::Now),
    untested("tex_lod_scale_mat_high", "Texture distance, high mat.", "Texture detail distance scale, high-detail materials.", 0x52c, Kind::F32, &[c("0.0625", 0.0625), c("0.125", 0.125), c("0.1875", 0.1875), c("0.25", 0.25), c("0.375", 0.375), c("0.5", 0.5), c("1", 1.0)], When::Now),
    untested("tex_lod_scale_mat_med", "Texture distance, medium mat.", "Texture detail distance scale, medium-detail materials.", 0x530, Kind::F32, &[c("0.125", 0.125), c("0.25", 0.25), c("0.375", 0.375), c("0.5", 0.5), c("0.75", 0.75), c("1", 1.0), c("2", 2.0)], When::Now),
    untested("tex_lod_scale_mat_low", "Texture distance, low mat.", "Texture detail distance scale, low-detail materials.", 0x534, Kind::F32, &[c("0.25", 0.25), c("0.5", 0.5), c("0.75", 0.75), c("1", 1.0), c("1.5", 1.5), c("2", 2.0), c("4", 4.0)], When::Now),
    untested("tex_lod_scale_buildings", "Texture distance, buildings", "Texture detail distance scale, buildings.", 0x538, Kind::F32, &[c("0.25", 0.25), c("0.5", 0.5), c("0.75", 0.75), c("1", 1.0), c("1.5", 1.5), c("2", 2.0), c("4", 4.0)], When::Now),
    untested("tex_lod_scale_objects", "Texture distance, objects", "Texture detail distance scale, objects.", 0x53c, Kind::F32, &[c("0.25", 0.25), c("0.5", 0.5), c("0.75", 0.75), c("1", 1.0), c("1.5", 1.5), c("2", 2.0), c("4", 4.0)], When::Now),
    untested("tex_lod_scale_hd", "Texture distance, HD models", "Texture detail distance scale, high-detail models.", 0x540, Kind::F32, &[c("0.25", 0.25), c("0.5", 0.5), c("0.75", 0.75), c("1", 1.0), c("1.5", 1.5), c("2", 2.0), c("4", 4.0)], When::Now),
    untested("tex_lod_scale_orphan_hd", "Texture distance, lone HD", "Texture detail distance scale, high-detail models without a parent.", 0x544, Kind::F32, &[c("0.25", 0.25), c("0.5", 0.5), c("0.75", 0.75), c("1", 1.0), c("1.5", 1.5), c("2", 2.0), c("4", 4.0)], When::Now),
    untested("tex_lod_scale_lod", "Texture distance, distant", "Texture detail distance scale, distant models.", 0x548, Kind::F32, &[c("0.5", 0.5), c("1", 1.0), c("1.5", 1.5), c("2", 2.0), c("3", 3.0), c("4", 4.0), c("8", 8.0)], When::Now),
    untested("tex_lod_scale_slod1", "Texture distance, far 1", "Texture detail distance scale, far models, level 1.", 0x54c, Kind::F32, &[c("1", 1.0), c("2", 2.0), c("3", 3.0), c("4", 4.0), c("6", 6.0), c("8", 8.0), c("16", 16.0)], When::Now),
    untested("tex_lod_scale_slod2", "Texture distance, far 2", "Texture detail distance scale, far models, level 2.", 0x550, Kind::F32, &[c("2", 2.0), c("4", 4.0), c("6", 6.0), c("8", 8.0), c("12", 12.0), c("16", 16.0), c("32", 32.0)], When::Now),
    untested("tex_lod_scale_slod3", "Texture distance, far 3", "Texture detail distance scale, far models, level 3.", 0x554, Kind::F32, &[c("4", 4.0), c("8", 8.0), c("12", 12.0), c("16", 16.0), c("24", 24.0), c("32", 32.0), c("64", 64.0)], When::Now),
    untested("tex_lod_scale_slod4", "Texture distance, far 4", "Texture detail distance scale, far models, level 4.", 0x558, Kind::F32, &[c("8", 8.0), c("16", 16.0), c("24", 24.0), c("32", 32.0), c("48", 48.0), c("64", 64.0), c("128", 128.0)], When::Now),
    untested("small_cull_threshold", "Small object cull size", "Size under which small objects are not drawn.", 0x55c, Kind::F32, &[c("0", 0.0), c("0.5", 0.5), c("1", 1.0), c("2", 2.0), c("4", 4.0)], When::Now),
    untested("max_tex_upgrades_per_frame", "Texture upgrades a frame", "Texture detail upgrades the streamer makes a frame at most.", 0x560, Kind::I32, &[c("1", 1.0), c("2", 2.0), c("5", 5.0), c("10", 10.0), c("20", 20.0), c("40", 40.0)], When::Now),
    untested("texture_streaming_quality", "Texture streaming quality", "Quality of texture streaming.", 0x564, Kind::I32, QUALITY, When::Now),
    untested("lens_flares_screen_res_div_exponent", "Lens flare resolution shift", "Resolution of lens flares, as a power-of-two division of the screen.", 0x568, Kind::I32, &[c("0", 0.0), c("1", 1.0), c("2", 2.0), c("3", 3.0), c("4", 4.0)], When::Now),
    untested("ped_max_texture_quality", "People texture limit", "Highest texture quality of people.", 0x57c, Kind::I32, QUALITY, When::Now),
    untested("ped_prop_max_texture_quality", "People props texture limit", "Highest texture quality of people's props.", 0x580, Kind::I32, QUALITY, When::Now),
    untested("pom_quality", "Parallax occlusion quality", "Quality of parallax occlusion mapping.", 0x584, Kind::I32, QUALITY, When::Now),
    untested("rt_directional_shadows", "Ray-traced sun shadows", "Shadows of the sun by rays. Low is the lightest. In the old build people's hair could glow above Low.", 0x588, Kind::I32, QUALITY, When::Now),
    untested("rt_local_shadows", "Ray-traced local shadows", "Shadows of street lamps, headlights and rooms, by rays.", 0x58c, Kind::I32, QUALITY, When::Start("turned on during play they crash the game")),
    untested("rt_lod_light_shadows", "Ray-traced distant lights", "Lights in the distance cast shadows by rays too.", 0x590, Kind::Bool, SWITCH, When::Now),
    untested("rt_dynamic_shadows", "Ray-traced moving shadows", "People and cars cast lamp shadows by rays. Keep it on: off leaves only a head's shadow.", 0x591, Kind::Bool, SWITCH, When::Now),
    untested("shadow_alpha_shadow_quality", "See-through shadow quality", "Quality of shadows of see-through surfaces.", 0x59c, Kind::I32, QUALITY, When::Now),
    untested("shadow_alpha_tinted_shadows", "Tinted see-through shadows", "Tinted shadows of see-through surfaces.", 0x5a0, Kind::Bool, SWITCH, When::Now),
    untested("shadow_grass_shadows", "Grass shadows", "Quality of grass shadows.", 0x5a4, Kind::I32, QUALITY, When::Now),
    untested("shadow_long_shadows", "Long shadows", "Long shadows.", 0x5a8, Kind::Bool, SWITCH, When::Now),
    untested("shadow_particle_shadows", "Particle shadows", "Shadows of particles.", 0x5a9, Kind::Bool, SWITCH, When::Now),
    untested("shadow_soft_shadows", "Soft shadows", "Soft shadows.", 0x5ac, Kind::I32, QUALITY, When::Reset),
    untested("sharpen_intensity", "Sharpening strength (adv.)", "A second sharpening strength, of the advanced part; no reader of it was found.", 0x5b4, Kind::F32, &[c("0", 0.0), c("0.25", 0.25), c("0.5", 0.5), c("0.75", 0.75), c("1", 1.0), c("1.25", 1.25), c("1.5", 1.5), c("2", 2.0)], When::Now),
    untested("ssro_sample_count", "Screen-space samples", "Samples of the screen-space reflection and occlusion.", 0x5b8, Kind::I32, &[c("1", 1.0), c("2", 2.0), c("4", 4.0), c("8", 8.0)], When::Now),
    untested("transfer_queues_enabled", "Transfer queues", "Lets the title use its transfer queues.", 0x5c4, Kind::Bool, SWITCH, When::Now),
    untested("tree_quality", "Tree quality", "Quality of trees.", 0x5c8, Kind::I32, QUALITY, When::Now),
    untested("tree_tessellation_enabled", "Tree tessellation", "Tessellation of trees.", 0x5cc, Kind::Bool, SWITCH, When::Now),
    untested("imposter_quality", "Imposter quality", "Quality of imposters (flat stand-ins for distant objects).", 0x5d0, Kind::I32, QUALITY, When::Now),
    untested("vehicle_lod_bias", "Vehicle detail bias", "Detail bias of vehicles.", 0x5d4, Kind::F32, &[c("-1", -1.0), c("-0.5", -0.5), c("0", 0.0), c("0.5", 0.5), c("1", 1.0)], When::Now),
    untested("vehicle_max_texture_quality", "Vehicle texture limit", "Highest texture quality of vehicles.", 0x5d8, Kind::I32, QUALITY, When::Now),
    untested("vehicle_hd_count", "High-detail vehicles", "Vehicles in high detail at once.", 0x5dc, Kind::I32, &[c("0", 0.0), c("1", 1.0), c("2", 2.0), c("3", 3.0), c("4", 4.0), c("6", 6.0), c("8", 8.0)], When::Now),
    untested("volumetrics_lighting_quality", "Volumetric lighting quality", "Quality of the lighting of volumetric effects.", 0x5e0, Kind::I32, QUALITY, When::Reset),
    untested("volumetrics_raymarch_resolution_unclamped", "Volumetric full resolution", "Ray marching of volumetric effects at an unclamped resolution.", 0x5e8, Kind::Bool, SWITCH, When::Reset),
    untested("water_lighting_quality", "Water lighting quality", "Quality of the lighting of water.", 0x5ec, Kind::I32, QUALITY, When::Reset),
    untested("water_reflection_res_x", "Water reflection width", "Width of the water reflection.", 0x5f0, Kind::I32, &[c("256", 256.0), c("512", 512.0), c("1024", 1024.0), c("2048", 2048.0)], When::Now),
    untested("water_reflection_res_y", "Water reflection height", "Height of the water reflection.", 0x5f4, Kind::I32, &[c("128", 128.0), c("256", 256.0), c("512", 512.0), c("1024", 1024.0)], When::Now),
    untested("water_reflection_ssr", "Water screen-space reflection", "Screen-space reflections on water.", 0x5f8, Kind::Bool, SWITCH, When::Now),
    untested("water_simulation_quality", "Water simulation quality", "Quality of the water simulation.", 0x604, Kind::I32, QUALITY, When::Reset),
    untested("water_surface_wave_sim_quality", "Water wave simulation", "Quality of the water surface wave simulation.", 0x608, Kind::I32, QUALITY, When::Now),
    untested("water_tessellation_quality", "Water tessellation", "Tessellation of water.", 0x60c, Kind::I32, QUALITY, When::Now),
    untested("weapon_max_texture_quality", "Weapon texture limit", "Highest texture quality of weapons.", 0x610, Kind::I32, QUALITY, When::Now),
    untested("world_height_shadow_quality", "Height-map shadow quality", "Quality of the world height-map shadows.", 0x614, Kind::F32, &[c("0", 0.0), c("1", 1.0), c("2", 2.0), c("3", 3.0)], When::Now),
    untested("map_msaa", "Map multisampling", "Multisampling of the map.", 0x618, Kind::Bool, SWITCH, When::Now),
    untested("vrs_enabled", "Variable-rate shading", "Variable-rate shading.", 0x619, Kind::Bool, SWITCH, When::Now),
    untested("timecycle_quality", "Time-of-day quality", "Quality of the time-of-day effects.", 0x61c, Kind::I32, QUALITY, When::Now),
    untested("manual_mip_bias", "Texture level bias", "Texture level bias added by hand (below 0 sharper, above 0 blurrier).", 0x620, Kind::F32, &[c("-2", -2.0), c("-1", -1.0), c("-0.5", -0.5), c("0", 0.0), c("0.5", 0.5), c("1", 1.0)], When::Now),
];

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(text: &str, width: usize) -> usize {
        let mut lines = 1;
        let mut col = 0;
        for word in text.split_whitespace() {
            let w = word.chars().count();
            if col > 0 && col + 1 + w <= width {
                col += 1 + w;
            } else {
                if col > 0 {
                    lines += 1;
                }
                col = w;
            }
        }
        lines
    }

    #[test]
    fn resolution_offers_listed_and_patched_sizes_in_descending_order() {
        let def = SETTINGS.iter().find(|s| s.key == "resolution").unwrap();
        let sizes: Vec<(u32, u32)> = def.choices.iter().map(|c| size_of(c.value)).collect();
        assert!(sizes.windows(2).all(|pair| pair[0] > pair[1]));
        for (w, h) in TITLE_SIZES {
            assert!(sizes.contains(&(w, h)), "{w}x{h}");
            assert!(title_lists(w, h));
        }
        for c in def.choices {
            let (w, h) = size_of(c.value);
            assert_eq!(c.text, format!("{w}x{h}"));
            assert_eq!(output_choice(&c.text.to_uppercase()), Some((w, h)));
            // Only offer unlisted sizes covered by the hosted patches.
            if !title_lists(w, h) {
                assert!(w * 10 == h * 16 || w * 9 > h * 16, "{w}x{h}");
                assert!((640..=7680).contains(&w) && (360..=4320).contains(&h));
            }
        }
        assert_eq!(ui_plane(2560, 1600), (3840, 2400));
        assert_eq!(ui_plane(1920, 1200), (3840, 2400));
        assert_eq!(ui_plane(3840, 2400), (3878, 2424));
        assert_eq!(ui_plane(5120, 2160), (5171, 2182));
        assert_eq!(ui_plane(1920, 1080), (3840, 2160));
        assert_eq!(output_choice(" 2560x1600 "), Some((2560, 1600)));
        assert!(!title_lists(2560, 1600));
        assert_eq!(output_choice("3441x1440"), None);
    }

    #[test]
    fn ultrawide_preset_requests_the_any_resolution_patches_at_launch() {
        let def = SETTINGS.iter().find(|s| s.key == "resolution").unwrap();
        assert!(def.at_launch());
        assert_eq!(def.env, Some("LARP_RESOLUTION"));
        let (w, h) = output_choice(" 3440X1440 ").unwrap();
        assert_eq!((w, h), (3440, 1440));
        assert!(!title_lists(w, h));
        assert_eq!(ui_plane(w, h), (5160, 2160));
    }

    #[test]
    fn native_mode_and_series_s_help_fit_the_menu() {
        let mode = SETTINGS.iter().find(|s| s.key == "upscaler_mode").unwrap();
        assert!(lines(mode.about, 74) <= 2);
        for size in ["1920x1080", "2560x1440"] {
            assert!(mode.about.contains(size));
            assert!(output_choice(size).is_some());
        }
        assert!(mode.choices.iter().any(|c| c.text == "native" && c.value == 1.0));
        assert!(mode.choices.iter().any(|c| c.text == "quality" && c.value == 2.0 / 3.0));
    }

    #[test]
    fn panel_scale_is_a_live_picture_setting() {
        let def = SETTINGS.iter().find(|s| s.key == "panel_scale").unwrap();
        assert_eq!(def.page, Page::Picture);
        assert_eq!(def.target, Target::PanelScale);
        assert_eq!(def.target.layer_default(), Some("100%"));
        assert!(!def.target.in_block() && !def.at_launch() && !def.ini_only());
        assert_eq!(def.when, When::Now);
        assert_eq!(def.env, Some("LARP_PANEL_SCALE"));
        assert!(def.label.len() < 32 && lines(def.about, 74) <= 2);
        assert_eq!(def.choices.len(), 7);
        for (choice, percent) in def.choices.iter().zip([50, 75, 100, 125, 150, 200, 250]) {
            assert_eq!(choice.text, format!("{percent}%"));
            assert_eq!(choice.value, f64::from(percent) / 100.0);
        }
    }

    #[test]
    fn panel_side_is_a_live_picture_setting_beside_the_size() {
        let at = |key| SETTINGS.iter().position(|s| s.key == key).unwrap();
        assert_eq!(at("panel_side"), at("panel_scale") + 1);
        let def = &SETTINGS[at("panel_side")];
        assert_eq!(def.page, Page::Picture);
        assert_eq!(def.target, Target::PanelSide);
        assert_eq!(def.target.layer_default(), Some("left"));
        assert!(!def.target.in_block() && !def.at_launch() && !def.ini_only());
        assert_eq!(def.when, When::Now);
        assert_eq!(def.env, Some("LARP_HUD_SIDE"));
        assert!(def.label.len() < 32 && lines(def.about, 74) <= 2);
        let choices: Vec<_> = def.choices.iter().map(|c| (c.text, c.value)).collect();
        assert_eq!(choices, [("left", 0.0), ("right", 1.0)]);
    }

    #[test]
    fn every_key_is_in_the_table_once() {
        for (n, s) in SETTINGS.iter().enumerate() {
            assert!(SETTINGS[n + 1..].iter().all(|o| o.key != s.key), "{}", s.key);
            if let Some(env) = s.env {
                assert!(SETTINGS[n + 1..].iter().all(|o| o.env != Some(env)), "{env}");
            }
        }
    }

    #[test]
    fn the_screen_effects_keep_the_titles_look_unless_asked() {
        let keys = ["depth_of_field", "vignette", "aim_vignette", "dark_edges", "heat_haze"];
        for key in keys {
            let s = SETTINGS.iter().find(|s| s.key == key).expect(key);
            assert!(matches!(s.target, Target::ScreenEffect(_)), "{key}");
            assert_eq!(s.page, Page::Picture, "{key}");
            assert_eq!(s.choices, SWITCH, "{key}");
            assert_eq!(s.target.layer_default(), Some("on"), "{key}");
            assert!(!s.target.in_block(), "{key}");
            assert!(!s.at_launch(), "{key}");
            // (The one of them that is a jump in the engine's code is changed before that runs.)
            assert_eq!(matches!(s.when, When::Start(_)), key == "aim_vignette", "{key}");
            assert_eq!(s.env, Some(format!("LARP_{}", key.to_ascii_uppercase()).as_str()), "{key}");
            assert!(lines(s.about, 74) <= 2, "{key}: {}", s.about);
        }
    }
}
