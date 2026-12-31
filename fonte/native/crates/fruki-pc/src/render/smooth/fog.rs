//! The engine traces one point in four of its fog and smoke in a frame, and takes the others from the frames before. Where the light in them moves,
//! new and old differ in a pattern that comes again every four points. This evens it out (`shaders/fog_even.hlsl`) in the picture the engine goes
//! on with, not in the one it keeps for the next frame: what is wrong for one frame stays out of the next.
//!
//! One round along rows and down columns evens out the pattern of four, but the beams of local lights far from the camera still break up into
//! dots where the fog is only a few texels wide. A second round, over the result of the first, smooths those blocks as well.
//!
//! On cards of the RX 9000 series the first points of each block of 8 by 4 that the engine traces come out far too blue: dots in a grid all over the fog.
//! Why is not known. There ([`lone`]) they are taken out of the traced picture (`shaders/fog_dots.hlsl`), before the engine spreads each point over
//! those around it and keeps the result for the next frame. Behind that no point is brighter or darker than all those three points around it, as before
//! there was such a step: nobody has seen it on such a card yet, and this holds down what it may leave.
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

use super::super::card;
use super::super::clock;
use super::super::engine::Pipe;
use super::super::passes::{Is, Pass, texture, turn};
use super::super::rays;
use super::super::recorder::Recorder;
use super::super::records::Says;
use super::super::textures::Tex;
use super::{held, size};

/// The engine's programs that put a frame's fog together, and how many places further each has its textures: the whole picture at once (two
/// qualities), or its tiles by what is in them. Of those two kinds of tiles this is the one the engine does last.
const REBUILT: [(u64, u32); 3] = [(0xdb96_7f7b_25eb_a39a, 0), (0xe1a4_af1d_3785_a7ab, 0), (0x982f_3ccc_d5c0_4294, 1)];
/// In the table of the first: how far away things are, the light in the fog, and how much is seen through it.
const DEPTH: u32 = 14;
const LIGHT: u32 = 21;
const CLEAR: u32 = 24;

/// The last of the engine's 32 programs that trace the sun's and the sky's light in the fog, one for each kind of tile. (The light of lamps is traced
/// behind it, and added.)
const TRACES: u64 = 0xc7fe_ccae_4e01_e454;
/// In its table: how far away things are, the light, and how much is seen through it, for all of the fog and for what of it is in front of something
/// seen through; and what the first is kept in. (For all of the fog that is the second of two numbers. For the other it is no number at all where
/// nothing is seen through.)
const TRACED: [([u32; 3], DXGI_FORMAT); 2] = [([5, 16, 10], DXGI_FORMAT_R32G32_FLOAT), ([8, 14, 9], DXGI_FORMAT_R32_FLOAT)];

const PROGRAM: &[u8] = include_bytes!("../../../shaders/fog_even.dxil");
const DOTS: &[u8] = include_bytes!("../../../shaders/fog_dots.dxil");
/// How far around a point the others are that it is held to where the card makes such dots.
const AROUND: u32 = 3;

/// Whether this card makes them. `FRUKI_MOTOR_PC_RENDER_FOG_DOTS=1` looks for them on every card, `0` on none.
pub(super) fn lone() -> bool {
    #[cfg(test)]
    if super::tests::LONE.load(std::sync::atomic::Ordering::Relaxed) {
        return true;
    }
    static LONE: OnceLock<bool> = OnceLock::new();
    *LONE.get_or_init(|| match std::env::var("FRUKI_MOTOR_PC_RENDER_FOG_DOTS").ok().as_deref().map(str::trim) {
        Some("1") => true,
        Some("0") => false,
        _ => card::is_rdna4(),
    })
}

const FORMATS: [DXGI_FORMAT; 2] = [DXGI_FORMAT_R32_UINT, DXGI_FORMAT_R10G10B10A2_UNORM];
/// The same of the traced pictures.
pub(super) const TRACED_FORMATS: [DXGI_FORMAT; 2] = [DXGI_FORMAT_R16G16B16A16_FLOAT, DXGI_FORMAT_R10G10B10A2_UNORM];

struct Between {
    size: [u32; 2],
    /// Light and clearness after the first of the two runs.
    textures: [ID3D12Resource; 2],
}

struct Kept {
    pass: Option<Pass>,
    dots: Option<Pass>,
    between: Option<Between>,
    /// Those that lists on their way may still use.
    left: Vec<(Instant, Between)>,
}

// SAFETY: D3D12's objects are free-threaded.
unsafe impl Send for Kept {}

static KEPT: Mutex<Kept> = Mutex::new(Kept { pass: None, dots: None, between: None, left: Vec::new() });

/// Whether fog is ready behind a program with this sum: how many places further its textures are.
pub(super) fn after(hash: u64) -> Option<u32> {
    REBUILT.iter().find(|(of, _)| *of == hash).map(|(_, moved)| *moved)
}

/// Whether all of the sun's and the sky's light in the fog is traced behind a program with this sum.
pub(super) fn traced(hash: u64) -> bool {
    hash == TRACES
}

/// Whether the textures are as large as each other, and of the kinds the program takes.
pub(super) fn fits([light, clear, depth]: [&Tex; 3], [lit, through, far]: [DXGI_FORMAT; 3]) -> Result<(), String> {
    let of = size(light);
    if size(clear) != of || size(depth) != of {
        return Err(format!("its light is {of:?}, what is seen through it {:?}, its depth {:?}", size(clear), size(depth)));
    }
    let as_is = |t: &Tex, format: DXGI_FORMAT, written: bool| t.view_format(format.0 as u32, written, 0) == Some(format.0 as u32);
    if !(as_is(light, lit, true) && as_is(clear, through, true) && as_is(depth, far, false)) {
        return Err("its textures are of other formats".into());
    }
    Ok(())
}

/// How many rounds of the two runs (along rows, then down columns): the pattern of four needs one, the blocks that remain a second.
const ROUNDS: usize = 2;
/// The depth a neighbour may be from the point, as a share of its distance, for each round. A loose first round let a bright beam behind
/// a person within a tenth of their depth count for them; the tight ones keep the light on its own surface and still even out the fog around it.
const TOLERANCE: [f32; 2] = [0.02, 0.02];

/// Records both runs, the first without lone dots if there are any (`lone`); all textures are at home, before and after.
pub(super) fn record(device: &ID3D12Device, list: &ID3D12GraphicsCommandList7, light: &Tex, clear: &Tex, depth: &Tex, lone: bool) -> Result<(), String> {
    clock::part("fog and smoke evened out");
    let size = size(light);
    let mut kept = held(&KEPT);
    let kept = &mut *kept;
    kept.left.retain(|(since, _)| since.elapsed() < Duration::from_secs(5));
    if kept.between.as_ref().is_some_and(|b| b.size != size) {
        kept.left.extend(kept.between.take().map(|b| (Instant::now(), b)));
    }
    if kept.between.is_none() {
        let [a, b] = FORMATS.map(|f| texture(device, size, f));
        kept.between = Some(Between { size, textures: [a?, b?] });
    }
    if kept.pass.is_none() {
        kept.pass = Some(Pass::new(device, PROGRAM, 4, 3, 2)?);
    }
    let (Some(pass), Some(Between { textures: between, .. })) = (&mut kept.pass, &kept.between) else { return Err("no program".into()) };
    let groups = size.map(|s| s.div_ceil(8));
    let theirs = [&light.resource, &clear.resource];
    let far = Some((&depth.resource, DXGI_FORMAT_R32_FLOAT));
    let with = |of: [_; 2]| [(of[0], FORMATS[0]), (of[1], FORMATS[1])];
    let ours = [&between[0], &between[1]];

    for round in 0..ROUNDS {
        let strict = TOLERANCE[round.min(TOLERANCE.len() - 1)].to_bits();
        ours.iter().for_each(|t| turn(list, t, Is::Home, Is::Written));
        let [a, b] = with(theirs);
        pass.run(device, list, &[1, 0, strict, if lone && round == 0 { AROUND } else { 0 }], &[Some(a), Some(b), far], &with(ours), groups);
        ours.iter().for_each(|t| turn(list, t, Is::Written, Is::Read));
        theirs.iter().for_each(|t| turn(list, t, Is::Home, Is::Written));
        let [a, b] = with(ours);
        pass.run(device, list, &[0, 1, strict, 0], &[Some(a), Some(b), far], &with(theirs), groups);
        ours.iter().for_each(|t| turn(list, t, Is::Read, Is::Home));
        theirs.iter().for_each(|t| turn(list, t, Is::Written, Is::Home));
    }
    Ok(())
}

/// Takes the lone dots out of a traced picture; `far`: the format of its depth. All textures are at home, before and after.
pub(super) fn undot(device: &ID3D12Device, list: &ID3D12GraphicsCommandList7, [light, clear, depth]: [&Tex; 3], far: DXGI_FORMAT) -> Result<(), String> {
    clock::part("dots taken out of fog");
    let mut kept = held(&KEPT);
    if kept.dots.is_none() {
        kept.dots = Some(Pass::new(device, DOTS, 1, 1, 2)?);
    }
    let Some(pass) = &mut kept.dots else { return Err("no program".into()) };
    let (theirs, [width, height]) = ([&light.resource, &clear.resource], size(light));
    let written = [(theirs[0], TRACED_FORMATS[0]), (theirs[1], TRACED_FORMATS[1])];
    theirs.iter().for_each(|t| turn(list, t, Is::Home, Is::Written));
    pass.run(device, list, &[(far == DXGI_FORMAT_R32G32_FLOAT).into()], &[Some((&depth.resource, far))], &written, [width.div_ceil(8), height.div_ceil(4)]);
    theirs.iter().for_each(|t| turn(list, t, Is::Written, Is::Home));
    Ok(())
}

impl Recorder {
    /// A picture of the fog: how far away things are, its light and how much is seen through it, by the entries in the table of the engine's step.
    /// Given back is the light first, as [`fits`] has them.
    ///
    /// # Safety
    /// As [`Recorder::smooth`].
    unsafe fn fog_at(&mut self, pipe: Pipe, entries: [u32; 3], formats: [DXGI_FORMAT; 3]) -> Result<[Arc<Tex>; 3], String> {
        let r = self.shared();
        let [depth, light, clear] = entries.map(|entry| {
            // SAFETY: the caller's.
            match unsafe { self.says(pipe, 1, entry) } {
                Some(Says::Shader { resource, .. } | Says::Unordered { resource, .. }) => r.textures.get(resource.object),
                _ => None,
            }
        });
        let light = light.ok_or("its light is not found")?;
        let clear = clear.ok_or("how much is seen through it is not found")?;
        let depth = depth.ok_or("how far away things are is not found")?;
        fits([&light, &clear, &depth], formats)?;
        Ok([light, clear, depth])
    }

    /// The lone dots are taken out of the fog the engine has just traced: of both pictures, or of the one that is as it has to be.
    ///
    /// # Safety
    /// As [`Recorder::smooth`].
    pub(super) unsafe fn undot_fog(&mut self, pipe: Pipe) -> Result<(), String> {
        let r = self.shared();
        let [lit, through] = TRACED_FORMATS;
        // SAFETY: the caller's.
        let found = TRACED.map(|(entries, far)| unsafe { self.fog_at(pipe, entries, [lit, through, far]) }.map(|p| (p, far)));
        let all: Vec<_> = found.iter().flatten().collect();
        let mut done = Err("there is no list".to_owned());
        if !all.is_empty() {
            // SAFETY: the caller's.
            unsafe {
                self.aside(&all.iter().flat_map(|(p, _)| p.clone()).collect::<Vec<_>>(), |list| {
                    rays::barrier(list);
                    done = all.iter().try_for_each(|(p, far)| undot(&r.device, list, p.each_ref().map(|t| &**t), *far));
                })
            };
        }
        found.into_iter().try_for_each(|p| p.map(drop)).and(done)
    }

    /// The fog the engine has just put together is evened out.
    ///
    /// # Safety
    /// As [`Recorder::smooth`].
    pub(super) unsafe fn even_fog(&mut self, pipe: Pipe, moved: u32) -> Result<(), String> {
        let r = self.shared();
        // SAFETY: the caller's.
        let [light, clear, depth] = unsafe { self.fog_at(pipe, [DEPTH, LIGHT, CLEAR].map(|entry| entry + moved), [FORMATS[0], FORMATS[1], DXGI_FORMAT_R32_FLOAT]) }?;
        let mut done = Err("there is no list".to_owned());
        // SAFETY: the caller's.
        unsafe {
            self.aside(&[light.clone(), clear.clone(), depth.clone()], |list| {
                rays::barrier(list);
                done = record(&r.device, list, &light, &clear, &depth, lone());
            })
        };
        done
    }
}
