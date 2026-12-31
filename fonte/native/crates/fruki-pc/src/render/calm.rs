//! Points that flash in what shines, brought down before NVIDIA's upscaler gets the picture: a pixel that is suddenly much brighter than it and those
//! around it were is brought down to that (`shaders/calm.hlsl` has the rule). The engine's own upscaler cuts such points off itself, DLSS keeps them as
//! stars. A light that comes on over more than a point shows at once but for its rim. A lone point that comes on and stays is let through every fifth
//! picture, until what is kept of it has caught up. (That is how the rule was measured: a history that jumps with it would let more points through.)
//!
//! `FRUKI_MOTOR_CALM_REFLECTIONS=1`; without it nothing is made and nothing recorded, and DLSS gets the engine's picture. Ray Reconstruction, which
//! wants the points as they are, always does. After OreoFR and Tweek (Mandy: the rule and its numbers) and ka1qux (clancy-larp), GPL-3.0-or-later.
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

use super::clock;
use super::passes::{Is, Pass, Seen, plain, texture, turn};

const PROGRAM: &[u8] = include_bytes!("../../shaders/calm.dxil");
/// How many words it is given.
const WORDS: usize = 10;
/// So many times the brightest that was around it a pixel may be.
const MOST: f32 = 1.25;
/// How much what was there before weighs against what is there now.
const WEIGHT: f32 = 0.9;
/// How far the depth there may be from the pixel's, as a part of it, and still be of the same thing.
const NEAR: f32 = 0.1;
/// Brought down in so many pictures in a row, a pixel is let through: it is a light.
const RELEASE: u32 = 4;
const VALID: u32 = 1;
const INVERTED: u32 = 2;
/// Longer ago than this, the picture before says nothing any more.
const GAP: Duration = Duration::from_millis(250);
/// Lists on their way may still use a texture for so long.
const STAYS: Duration = Duration::from_secs(5);

fn wanted() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("FRUKI_MOTOR_CALM_REFLECTIONS").is_ok_and(|v| v.trim() == "1");
        if on {
            tracing::info!("DLSS: points that flash in reflections are brought down before it gets the picture (FRUKI_MOTOR_CALM_REFLECTIONS)");
        }
        on
    })
}

/// A picture of the engine's for its upscaler, all of it at home.
pub(super) struct Picture<'a> {
    pub(super) colour: Seen<'a>,
    pub(super) depth: &'a ID3D12Resource,
    pub(super) vectors: &'a ID3D12Resource,
    pub(super) render: [u32; 2],
    /// What makes pixels of `render` of the vectors.
    pub(super) scale: [f32; 2],
    pub(super) inverted: bool,
    pub(super) reset: bool,
    pub(super) exposure: f32,
}

struct Made {
    /// What the upscaler gets, at home, and what it was made for.
    ours: ID3D12Resource,
    size: ([u32; 2], DXGI_FORMAT),
    /// How bright and how deep it was before and is now, in turn; always at [`Is::Written`].
    history: [ID3D12Resource; 2],
    render: [u32; 2],
    now: usize,
    /// When a picture was last made with it.
    used: Option<Instant>,
}

#[derive(Default)]
struct Kept {
    pass: Option<Pass>,
    made: Option<Made>,
    /// Those that lists on their way may still use.
    left: Vec<(Instant, Made)>,
    broken: bool,
}

// SAFETY: D3D12's objects are free-threaded.
unsafe impl Send for Kept {}

static KEPT: Mutex<Option<Kept>> = Mutex::new(None);

/// Records what makes the picture the upscaler is to get in the place of the engine's; it is at home. None: the engine's own.
pub(super) fn record(device: &ID3D12Device, list: &ID3D12GraphicsCommandList7, of: &Picture) -> Option<ID3D12Resource> {
    if !wanted() {
        return None;
    }
    let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    let kept = kept.get_or_insert_default();
    if kept.broken {
        return None;
    }
    match kept.record(device, list, of) {
        Ok(ours) => Some(ours),
        Err(why) => {
            kept.broken = true;
            tracing::warn!("DLSS: points that flash in reflections stay from now on: {why}");
            None
        }
    }
}

/// A frame ended: what no picture needs any more goes, whoever makes them now.
pub(super) fn frame() {
    if let Some(kept) = KEPT.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        kept.sweep(Instant::now());
    }
}

impl Kept {
    fn sweep(&mut self, now: Instant) {
        self.left.retain(|(since, _)| now.duration_since(*since) < STAYS);
        self.made.take_if(|made| made.used.is_some_and(|used| now.duration_since(used) >= STAYS));
    }

    fn record(&mut self, device: &ID3D12Device, list: &ID3D12GraphicsCommandList7, of: &Picture) -> Result<ID3D12Resource, String> {
        // SAFETY: a plain question.
        let desc = unsafe { of.colour.0.GetDesc() };
        let size = ([desc.Width as u32, desc.Height], plain(of.colour.1));
        let render = [0, 1].map(|i| of.render[i].min(size.0[i]));
        self.sweep(Instant::now());
        if self.made.as_ref().is_some_and(|m| (m.size, m.render) != (size, render)) {
            self.left.extend(self.made.take().map(|m| (Instant::now(), m)));
        }
        if self.pass.is_none() {
            self.pass = Some(Pass::new(device, PROGRAM, WORDS as u32, 3, 3)?);
        }
        if self.made.is_none() {
            let history = [texture(device, render, DXGI_FORMAT_R32_UINT)?, texture(device, render, DXGI_FORMAT_R32_UINT)?];
            let ours = texture(device, size.0, size.1)?;
            history.iter().for_each(|h| turn(list, h, Is::Home, Is::Written));
            self.made = Some(Made { ours, size, history, render, now: 0, used: None });
        }
        let (Some(pass), Some(made)) = (&mut self.pass, &mut self.made) else { return Err("nothing to do it with".into()) };
        clock::part("points that flash in reflections, brought down");
        let valid = !of.reset && made.used.replace(Instant::now()).is_some_and(|used| used.elapsed() <= GAP);
        let marks = if valid { VALID } else { 0 } | if of.inverted { INVERTED } else { 0 };
        let exposure = if of.exposure.is_finite() && of.exposure > 0.0 { of.exposure } else { 1.0 };
        let [across, down] = of.scale.map(|s| if s == 0.0 { 1.0 } else { s }.to_bits());
        let [most, weight, light, near] = [MOST, WEIGHT, 1.0 / exposure, NEAR].map(f32::to_bits);
        let words: [u32; WORDS] = [render[0], render[1], across, down, most, weight, light, near, marks, RELEASE];
        // SAFETY: plain questions.
        let [depth, vectors] = [of.depth, of.vectors].map(|t| (t, plain(unsafe { t.GetDesc() }.Format)));
        let reads = [(of.colour.0, size.1), depth, vectors];
        reads.iter().for_each(|t| turn(list, t.0, Is::Home, Is::Read));
        turn(list, &made.ours, Is::Home, Is::Written);
        // (What the picture before wrote is there.)
        made.history.iter().for_each(|h| turn(list, h, Is::Written, Is::Written));
        let [before, after] = [made.now, 1 - made.now].map(|n| (&made.history[n], DXGI_FORMAT_R32_UINT));
        pass.run(device, list, &words, &reads.map(Some), &[(&made.ours, size.1), before, after], render.map(|n| n.div_ceil(8)));
        turn(list, &made.ours, Is::Written, Is::Home);
        reads.iter().for_each(|t| turn(list, t.0, Is::Read, Is::Home));
        made.now = 1 - made.now;
        Ok(made.ours.clone())
    }
}

#[cfg(test)]
#[path = "calm_tests.rs"]
mod tests;