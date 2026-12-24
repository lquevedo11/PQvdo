//! DLSS 5, NVIDIA's neural rendering: its model paints the finished picture anew, before the interface is laid over it and before frames are
//! generated from it. Off unless the player turns it on.
//!
//! It wants the picture as the display gets it, in eight bits, and the frame's depth and motion, which are kept from the upscaler's list to the
//! present as frame generation has them ([`super::generate::keep`]). A frame without those (menus, films) is shown as it is.
//!
//! (What the model is told is from VODKA's openNR by way of LarpSandwich's `larp-gpu/src/nr.rs`, GPL-3.0-or-later.)
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::Interface;

use super::generate::{At, Kept, texture, turn};
use super::submit::lock;
use super::upscaler::ngx::{self, Painted, Painter, Strengths};

static ON: AtomicBool = AtomicBool::new(false);
static FAILED: AtomicBool = AtomicBool::new(false);
/// Why there is none on this PC; not set: there is, or nobody has looked yet.
static WHY_NOT: OnceLock<Option<String>> = OnceLock::new();
/// Frames it painted.
static COUNT: AtomicU64 = AtomicU64::new(0);

/// The size the model works at, as a part of the picture's, unless the player says otherwise: NVIDIA's quality step.
const SCALE: f32 = 0.85;
/// All of it, surfaces, local contrast, skin: what the runtime comes with.
const USUAL: [f32; 4] = [0.09, 0.26, 0.16, 0.18];
/// The second of its two models.
const MODEL: u32 = 2;

/// Nothing chosen.
const NONE: u32 = u32::MAX;
static ASKED_SCALE: AtomicU32 = AtomicU32::new(NONE);
static ASKED_MODEL: AtomicU32 = AtomicU32::new(NONE);
static ASKED: [AtomicU32; 4] = [const { AtomicU32::new(NONE) }; 4];

pub(crate) fn ask(on: Option<f64>) {
    ON.store(on == Some(1.0), Relaxed);
}

pub(crate) fn ask_scale(scale: Option<f64>) {
    ASKED_SCALE.store(scale.map_or(NONE, |v| (v as f32).clamp(0.25, 1.0).to_bits()), Relaxed);
}

pub(crate) fn ask_model(model: Option<f64>) {
    ASKED_MODEL.store(model.map_or(NONE, |v| v as u32), Relaxed);
}

/// `which`: a place in [`USUAL`].
pub(crate) fn ask_strength(which: u8, of: Option<f64>) {
    if let Some(slot) = ASKED.get(usize::from(which)) {
        slot.store(of.map_or(NONE, |v| (v as f32).clamp(0.0, 1.0).to_bits()), Relaxed);
    }
}

fn chosen(of: &AtomicU32, usual: f32) -> f32 {
    match of.load(Relaxed) {
        NONE => usual,
        bits => f32::from_bits(bits),
    }
}

fn strengths() -> Strengths {
    let [all, surfaces, contrast, skin] = std::array::from_fn(|i| chosen(&ASKED[i], USUAL[i]));
    Strengths { all, surfaces, contrast, skin }
}

/// Why the player cannot have it; `None`: they can.
pub(crate) fn why_not() -> Option<String> {
    if FAILED.load(Relaxed) {
        return Some("it failed in this run; the log says how".into());
    }
    if super::hdr::shown() {
        return Some("it paints ordinary pictures only, and this one is in HDR".into());
    }
    if !super::upscaler::asked_for() {
        return Some("it needs the upscaler to be DLSS".into());
    }
    here()
}

/// Whether the card and its driver have it, looked up once.
fn here() -> Option<String> {
    WHY_NOT
        .get_or_init(|| match ngx::paints() {
            Ok(()) => {
                tracing::info!("DLSS 5: the card has it");
                None
            }
            Err(why) => {
                tracing::info!("DLSS 5: not here: {why}");
                Some(why)
            }
        })
        .clone()
}

/// Whether it is to paint the frames now.
pub(super) fn wanted() -> bool {
    ON.load(Relaxed) && !super::hdr::shown() && !FAILED.load(Relaxed) && super::upscaler::answers() && here().is_none()
}

struct Made {
    of: ([u32; 2], DXGI_FORMAT, u32, u32),
    painter: Painter,
    /// The engine's picture, which it reads, and the one it paints.
    picture: ID3D12Resource,
    out: ID3D12Resource,
}

/// What is not used any more is kept for so long: the card may still be at it.
const GONE: Duration = Duration::from_secs(5);
static OLD: Mutex<Vec<(Instant, Made)>> = Mutex::new(Vec::new());
/// So many failures in a row, and it is over for this run.
const ENOUGH: u32 = 8;

#[derive(Default)]
pub(super) struct Neural {
    made: Option<Made>,
    /// The frame before this one was painted too.
    follows: bool,
    failures: u32,
}

impl Neural {
    /// Nobody wants it now: its memory is given back. Whether it was at work until now.
    pub(super) fn rest(&mut self) -> bool {
        self.follows = false;
        let worked = self.made.is_some();
        if self.made.is_some() || lock(&OLD).iter().any(|(since, _)| since.elapsed() >= GONE) {
            retire(self.made.take());
        }
        worked
    }

    /// Records what paints `shown`. The painted picture, which lies at home then; `None`: the frame is shown as it is.
    ///
    /// # Safety
    /// An open list of the engine's queue, whose state is anybody's afterwards. `shown` lies at home, is of this size and format, and lives until
    /// the list has run, and so does `kept`.
    pub(super) unsafe fn paint(&mut self, list: &ID3D12GraphicsCommandList7, shown: &ID3D12Resource, size: [u32; 2], format: DXGI_FORMAT, kept: Option<&Kept>) -> Option<ID3D12Resource> {
        let Some(kept) = kept else {
            self.follows = false;
            return None;
        };
        // SAFETY: the caller's.
        match unsafe { self.painting(list, shown, size, format, kept) } {
            Ok(out) => {
                (self.follows, self.failures) = (true, 0);
                if COUNT.fetch_add(1, Relaxed) == 0 {
                    tracing::info!("DLSS 5: the first frame is painted");
                }
                Some(out)
            }
            Err(why) => {
                self.follows = false;
                self.failures += 1;
                if self.failures == 1 {
                    tracing::warn!("DLSS 5: {why}");
                }
                if self.failures >= ENOUGH && !FAILED.swap(true, Relaxed) {
                    tracing::error!("DLSS 5: {why}; that was {ENOUGH} times in a row, it is off for this run");
                }
                None
            }
        }
    }

    /// # Safety
    /// As [`Self::paint`].
    unsafe fn painting(&mut self, list: &ID3D12GraphicsCommandList7, shown: &ID3D12Resource, size: [u32; 2], format: DXGI_FORMAT, kept: &Kept) -> Result<ID3D12Resource, String> {
        if !matches!(format, DXGI_FORMAT_R8G8B8A8_UNORM | DXGI_FORMAT_B8G8R8A8_UNORM) {
            return Err(format!("it paints pictures of eight bits a colour, not format {}", format.0));
        }
        let scale = chosen(&ASKED_SCALE, SCALE);
        let model = Some(ASKED_MODEL.load(Relaxed)).filter(|&m| m != NONE).unwrap_or(MODEL);
        let of = (size, format, scale.to_bits(), model);
        if self.made.as_ref().is_none_or(|m| m.of != of) {
            retire(self.made.take());
            self.follows = false;
            let picture = texture(size, format, D3D12_RESOURCE_FLAG_NONE)?;
            let out = texture(size, format, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS)?;
            // SAFETY: the caller's list.
            let painter = unsafe { Painter::new(list.as_raw(), size, scale, model, &strengths())? };
            tracing::info!("DLSS 5: it is made for {size:?}, format {}, model {model} at {:.0}% of that", format.0, scale * 100.0);
            self.made = Some(Made { of, painter, picture, out });
        }
        let m = self.made.as_ref().ok_or("there is no painter")?;
        let what = Painted {
            picture: m.picture.as_raw(),
            out: m.out.as_raw(),
            depth: kept.copies.depth.as_raw(),
            motion: kept.copies.motion.as_raw(),
            size,
            depth_size: kept.render,
            motion_size: kept.motion_size,
            motion_scale: kept.motion_scale,
            inverted: kept.inverted,
            reset: kept.reset || !self.follows,
        };
        // SAFETY: the caller's; every texture is as it has to be for its use.
        unsafe {
            turn(list, &[(&m.picture, At::Home, At::To)]);
            list.CopyResource(&m.picture, shown);
            turn(
                list,
                &[(&m.picture, At::To, At::Read), (&kept.copies.depth, At::Home, At::Read), (&kept.copies.motion, At::Home, At::Read), (&m.out, At::Home, At::Written)],
            );
            let done = m.painter.paint(list.as_raw(), &what, scale, &strengths());
            turn(
                list,
                &[(&m.picture, At::Read, At::Home), (&kept.copies.depth, At::Read, At::Home), (&kept.copies.motion, At::Read, At::Home), (&m.out, At::Written, At::Home)],
            );
            done?;
        }
        Ok(m.out.clone())
    }
}

fn retire(of: Option<Made>) {
    let mut old = lock(&OLD);
    old.retain(|(since, _)| since.elapsed() < GONE);
    old.extend(of.map(|m| (Instant::now(), m)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_nobody_chose_is_what_the_runtime_comes_with() {
        assert_eq!(strengths(), Strengths { all: 0.09, surfaces: 0.26, contrast: 0.16, skin: 0.18 });
        ask_strength(3, Some(0.5));
        ask_strength(9, Some(0.5));
        assert_eq!(strengths().skin, 0.5);
        ask_strength(3, None);
        assert_eq!(strengths().skin, 0.18);
    }

    #[test]
    fn without_a_card_nobody_wants_it() {
        ask(Some(1.0));
        assert!(!wanted());
        ask(None);
    }
}
