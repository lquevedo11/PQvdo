//! The engine's picture and movements as FSR gets them: without what is not a number, endless or less than no light, which would stay in what FSR keeps of
//! earlier frames and spread there (`shaders/fsr_clean.hlsl`). All else goes on bit for bit, and the engine's own textures are only read.
//!
//! `FRUKI_MOTOR_FSR_CLEAN`: by itself on cards of AMD's and Intel's, where such values were seen (by PengVIn, in its own translation of the programs);
//! elsewhere with 1; 0 never. How many there were is in the log now and then: with none it is work for nothing. After PengVIn's
//! `external/sanitize.rs` (GPL-3.0-or-later), written anew.
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use super::super::passes::{Is, Pass, Seen, plain, texture, turn};
use super::super::{card, clock, sheet};
use super::generated::old;
use super::*;

const PROGRAM: &[u8] = include_bytes!("../../shaders/fsr_clean.dxil");
/// Of the picture and of the movements.
const FORMATS: [DXGI_FORMAT; 2] = [DXGI_FORMAT_R16G16B16A16_FLOAT, DXGI_FORMAT_R16G16_FLOAT];
/// What the program counts, in 4 bytes each.
const COUNTS: usize = 3;
/// Every so many pictures the counts are copied for the processor, and looked at half as many later: the card is long through with that copy then.
const EVERY: u32 = 1024;
/// What was found is said once, and then not again for so long.
const QUIET: Duration = Duration::from_secs(600);
/// Lists on their way may still use a texture for so long.
const STAYS: Duration = Duration::from_secs(5);

/// Whether it is to be done: what the player said, else as the card is.
fn wanted_by(said: Option<&str>, own: bool) -> bool {
    match said.map(str::trim) {
        Some("0") => false,
        Some("1") => true,
        _ => own,
    }
}

fn wanted() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = wanted_by(std::env::var("FRUKI_MOTOR_FSR_CLEAN").ok().as_deref(), card::radeon().is_some() || card::is_intel());
        tracing::info!("FSR: values that are no light and no movement are {} (FRUKI_MOTOR_FSR_CLEAN)", if on { "taken out of what it reads" } else { "left in what it reads" });
        on
    })
}

#[derive(Default)]
struct Kept {
    pass: Option<Pass>,
    /// The two, and how large each is.
    made: Option<([[u32; 2]; 2], [ID3D12Resource; 2])>,
    /// When a picture was last made with them.
    used: Option<Instant>,
    /// Those that lists on their way may still use.
    left: Vec<(Instant, [ID3D12Resource; 2])>,
    /// The counts on the card and for the processor.
    counts: Option<[ID3D12Resource; 2]>,
    pictures: u32,
    /// How many pictures the last copy of the counts is of, and those before it, with their counts.
    copied: u32,
    before: (u32, [u32; COUNTS]),
    said: Option<Instant>,
    broken: bool,
}

// SAFETY: D3D12's objects are free-threaded.
unsafe impl Send for Kept {}

static KEPT: Mutex<Option<Kept>> = Mutex::new(None);

/// How large a texture is.
fn size(texture: &ID3D12Resource) -> [u32; 2] {
    // SAFETY: a plain question.
    let desc = unsafe { texture.GetDesc() };
    [desc.Width as u32, desc.Height]
}

/// Records what makes the two of the engine's, which are at [`Is::Read`]; ours are left there as well, for [`home`]. None: FSR reads the engine's.
pub(in super::super) fn record(device: &ID3D12Device, list: &ID3D12GraphicsCommandList7, color: Seen, vectors: Seen) -> Option<[ID3D12Resource; 2]> {
    if !wanted() {
        return None;
    }
    let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    let kept = kept.get_or_insert_default();
    if kept.broken {
        return None;
    }
    match kept.record(device, list, color, vectors) {
        Ok(made) => Some(made),
        Err(why) => {
            kept.broken = true;
            tracing::warn!("FSR: it reads the engine's picture and movements as they are from now on: {why}");
            None
        }
    }
}

/// A frame ended: what no picture needs any more goes, whoever makes them now.
pub(in super::super) fn frame() {
    if let Some(kept) = KEPT.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        kept.sweep(Instant::now());
    }
}

/// FSR has read them.
pub(in super::super) fn home(list: &ID3D12GraphicsCommandList7, ours: &[ID3D12Resource; 2]) {
    ours.iter().for_each(|t| turn(list, t, Is::Read, Is::Home));
}

impl Kept {
    fn sweep(&mut self, now: Instant) {
        self.left.retain(|(since, _)| now.duration_since(*since) < STAYS);
        if self.used.is_some_and(|used| now.duration_since(used) >= STAYS) {
            (self.made, self.used) = (None, None);
        }
    }

    fn record(&mut self, device: &ID3D12Device, list: &ID3D12GraphicsCommandList7, color: Seen, vectors: Seen) -> Result<[ID3D12Resource; 2], String> {
        let seen = [color, vectors].map(|(t, format)| (t, plain(format)));
        // (Others would lose something in ours.)
        if !matches!(seen[0].1, DXGI_FORMAT_R16G16B16A16_FLOAT | DXGI_FORMAT_R11G11B10_FLOAT) || seen[1].1 != FORMATS[1] {
            return Err(format!("they are of formats {} and {}", seen[0].1.0, seen[1].1.0));
        }
        let sizes = [size(color.0), size(vectors.0)];
        self.sweep(Instant::now());
        self.used = Some(Instant::now());
        if self.made.as_ref().is_some_and(|m| m.0 != sizes) {
            self.left.extend(self.made.take().map(|m| (Instant::now(), m.1)));
        }
        if self.made.is_none() {
            self.made = Some((sizes, [texture(device, sizes[0], FORMATS[0])?, texture(device, sizes[1], FORMATS[1])?]));
        }
        if self.pass.is_none() {
            self.pass = Some(Pass::with_buffers(device, PROGRAM, 4, 2, 2, [0, 1])?);
        }
        if self.counts.is_none() {
            let [on_card, back] = [D3D12_HEAP_TYPE_DEFAULT, D3D12_HEAP_TYPE_READBACK].map(|kind| sheet::buffer(device, 4 * COUNTS as u64, kind));
            self.counts = Some([on_card?, back?]);
        }
        let (Some(pass), Some((_, made)), Some([counts, back])) = (&mut self.pass, &self.made, &self.counts) else { return Err("nothing to do it with".into()) };
        clock::part("FSR's picture and movements without what is neither");
        made.iter().for_each(|t| turn(list, t, Is::Home, Is::Written));
        let [[w, h], [vw, vh]] = sizes;
        // SAFETY: a plain question.
        let at = unsafe { counts.GetGPUVirtualAddress() };
        pass.run_with(device, list, &[w, h, vw, vh], &seen.map(Some), &[(&made[0], FORMATS[0]), (&made[1], FORMATS[1])], &[at], [w.max(vw).div_ceil(8), h.max(vh).div_ceil(8)]);
        made.iter().for_each(|t| turn(list, t, Is::Written, Is::Read));
        self.pictures = self.pictures.wrapping_add(1);
        match self.pictures % EVERY {
            0 => {
                // SAFETY: an open list, two buffers as long as that; the first is at what the program did with it, and goes back by itself behind the list.
                unsafe {
                    old(list, &[counts], D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE);
                    list.CopyBufferRegion(back, 0, counts, 0, 4 * COUNTS as u64);
                }
                self.copied = self.pictures;
            }
            n if n == EVERY / 2 && self.copied != self.before.0 => {
                let now = read(back)?;
                let (pictures, found) = (self.copied.wrapping_sub(self.before.0), std::array::from_fn(|i| now[i].wrapping_sub(self.before.1[i])));
                self.before = (self.copied, now);
                if tells(found, self.said) {
                    self.said = Some(Instant::now());
                    tracing::info!("FSR: {}", told(pictures, found));
                }
            }
            _ => {}
        }
        Ok(made.clone())
    }
}

fn read(back: &ID3D12Resource) -> Result<[u32; COUNTS], String> {
    let mut at = std::ptr::null_mut();
    // SAFETY: a buffer for the processor, as long as that, which the card wrote long ago.
    unsafe {
        back.Map(0, None, Some(&mut at)).map_err(crate::d3d::err("the counts of what FSR is not to read"))?;
        let found = at.cast::<[u32; COUNTS]>().read_unaligned();
        back.Unmap(0, None);
        Ok(found)
    }
}

/// The first counts are said whatever they are, later ones only if there is something in them, and not often.
fn tells(found: [u32; COUNTS], said: Option<Instant>) -> bool {
    said.is_none_or(|since| found != [0; COUNTS] && since.elapsed() >= QUIET)
}

fn told(pictures: u32, [endless, less, lost]: [u32; COUNTS]) -> String {
    format!("in {pictures} pictures of the engine's {endless} points of light were not a number or endless, {less} less than nothing, and {lost} movements not a number or endless")
}

#[cfg(test)]
#[path = "fsr_clean_tests.rs"]
mod tests;
