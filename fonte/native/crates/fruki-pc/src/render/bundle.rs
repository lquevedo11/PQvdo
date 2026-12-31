use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT;

use super::generate;
use super::screen::{Shot, eight_bits, mapped, read_back};
use super::submit::lock;

const PATIENCE: u32 = 8;

pub(crate) static HERE: Bundle = Bundle::new();

pub(super) type Done = Box<dyn Fn() -> bool + Send>;

pub(crate) struct Bundle {
    armed: AtomicBool,
    state: Mutex<State>,
}

struct State {
    take: Option<Take>,
    left: Vec<(Done, Vec<Copied>)>,
}

struct Take {
    presents: u32,
    upscaler: Upscaler,
    picture: Option<Shown>,
}

enum Upscaler {
    Free,
    Claimed,
    Recorded(Box<Recorded>),
    PassedBy,
}

struct Recorded {
    list: u64,
    ran: bool,
    done: Done,
    device: ID3D12Device,
    copies: Vec<Copied>,
    notes: Vec<String>,
    facts: Facts,
}

struct Copied {
    name: &'static str,
    memory: ID3D12Resource,
    footprint: D3D12_SUBRESOURCE_FOOTPRINT,
    row: usize,
    format: DXGI_FORMAT,
}

pub(super) struct Shown {
    pub(super) copy: Result<(ID3D12Resource, D3D12_SUBRESOURCE_FOOTPRINT), String>,
    pub(super) fence: ID3D12Fence,
    pub(super) n: u64,
    pub(super) size: [u32; 2],
    pub(super) format: DXGI_FORMAT,
    pub(super) white: f32,
    pub(super) interface: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Eye {
    pub(crate) at: [f32; 3],
    pub(crate) pitch: f32,
    pub(crate) heading: f32,
    pub(crate) fov: f32,
}

impl Eye {
    fn of([_, _, back, at]: [[f32; 4]; 4], degrees: f32) -> Eye {
        Eye {
            at: [at[0], at[1], at[2]],
            pitch: (-back[2]).clamp(-1.0, 1.0).asin().to_degrees(),
            heading: back[0].atan2(-back[1]).to_degrees(),
            fov: degrees,
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Facts {
    pub(crate) render: [u32; 2],
    pub(crate) output: [u32; 2],
    pub(crate) rays: bool,
    pub(crate) camera: Option<Eye>,
}

#[derive(Default)]
pub(crate) struct Gathered {
    pub(crate) picture: Option<Picture>,
    pub(crate) upscaler: Option<Facts>,
    pub(crate) stages: Vec<Stage>,
    pub(crate) notes: Vec<String>,
}

pub(crate) struct Picture {
    pub(crate) size: [u32; 2],
    pub(crate) format: i32,
    pub(crate) white: f32,
    pub(crate) interface: bool,
    pub(crate) pixels: Pixels,
}

pub(crate) enum Pixels {
    Eight(Vec<u8>),
    Raw(Vec<u8>),
}

pub(crate) struct Stage {
    pub(crate) name: &'static str,
    pub(crate) size: [u32; 2],
    pub(crate) format: i32,
    pub(crate) copied_as: i32,
    pub(crate) row: usize,
    pub(crate) bytes: Vec<u8>,
}

pub(super) struct Upscaling {
    of: &'static Bundle,
    device: ID3D12Device,
    copies: Vec<Copied>,
    notes: Vec<String>,
    facts: Facts,
}

impl Upscaling {
    pub(super) unsafe fn copy(&mut self, list: &ID3D12GraphicsCommandList7, textures: &[(&'static str, &ID3D12Resource)]) {
        for &(name, texture) in textures {
            let desc = unsafe { texture.GetDesc() };
            if desc.SampleDesc.Count > 1 {
                self.notes.push(format!("{name}: not copied, it has {} samples", desc.SampleDesc.Count));
                continue;
            }
            let mut row = 0;
            unsafe { self.device.GetCopyableFootprints(&desc, 0, 1, 0, None, None, Some(&mut row), None) };
            match unsafe { read_back(&self.device, list, texture) } {
                Ok((memory, footprint)) => self.copies.push(Copied { name, memory, footprint, row: row as usize, format: desc.Format }),
                Err(why) => self.notes.push(format!("{name}: {why}")),
            }
        }
    }

    pub(super) fn recorded(self, list: u64, rays: bool, done: Done) {
        let Upscaling { of, device, copies, notes, facts } = self;
        let mut state = lock(&of.state);
        let Some(take) = state.take.as_mut().filter(|take| matches!(take.upscaler, Upscaler::Claimed)) else {
            state.left.push((done, copies));
            return;
        };
        if copies.is_empty() && notes.is_empty() {
            take.upscaler = Upscaler::Free;
            return;
        }
        let facts = Facts { rays, ..facts };
        take.upscaler = Upscaler::Recorded(Box::new(Recorded { list, ran: false, done, device, copies, notes, facts }));
    }
}

impl Bundle {
    pub(super) const fn new() -> Bundle {
        Bundle { armed: AtomicBool::new(false), state: Mutex::new(State { take: None, left: Vec::new() }) }
    }

    pub(crate) fn arm(&self) {
        let mut state = lock(&self.state);
        state.left.retain(|(done, _)| !done());
        state.take = Some(Take { presents: 0, upscaler: Upscaler::Free, picture: None });
        self.armed.store(true, Relaxed);
    }

    pub(super) fn due(&self) -> bool {
        if !self.armed.load(Relaxed) {
            return false;
        }
        let mut state = lock(&self.state);
        let Some(take) = state.take.as_mut().filter(|take| take.picture.is_none()) else { return false };
        if matches!(&take.upscaler, Upscaler::Recorded(recorded) if recorded.ran) {
            return true;
        }
        take.presents += 1;
        take.presents > PATIENCE || matches!(take.upscaler, Upscaler::PassedBy)
    }

    pub(super) fn shown(&self, shown: Shown) {
        let mut state = lock(&self.state);
        let Some(take) = state.take.as_mut() else { return };
        if matches!(take.upscaler, Upscaler::Free) {
            take.upscaler = Upscaler::PassedBy;
        }
        take.picture = Some(shown);
    }

    pub(super) fn upscaling(&'static self, device: &ID3D12Device, render: [u32; 2], output: [u32; 2]) -> Option<Upscaling> {
        if !self.armed.load(Relaxed) {
            return None;
        }
        let mut state = lock(&self.state);
        let take = state.take.as_mut().filter(|take| matches!(take.upscaler, Upscaler::Free))?;
        take.upscaler = Upscaler::Claimed;
        take.presents = 0;
        let camera = generate::camera().map(|camera| Eye::of(camera.matrix, camera.degrees));
        let facts = Facts { render, output, rays: false, camera };
        Some(Upscaling { of: self, device: device.clone(), copies: Vec::new(), notes: Vec::new(), facts })
    }

    #[inline]
    pub(super) fn ran(&self, list: u64) {
        if !self.armed.load(Relaxed) {
            return;
        }
        if let Some(Take { upscaler: Upscaler::Recorded(recorded), .. }) = &mut lock(&self.state).take
            && recorded.list == list
        {
            recorded.ran = true;
        }
    }

    pub(crate) fn settled(&self) -> bool {
        let state = lock(&self.state);
        let Some(take) = &state.take else { return true };
        let picture = take.picture.as_ref().is_some_and(|shown| shown.copy.is_err() || unsafe { shown.fence.GetCompletedValue() } >= shown.n);
        picture
            && match &take.upscaler {
                Upscaler::Free | Upscaler::Claimed => false,
                Upscaler::Recorded(recorded) => (recorded.done)(),
                Upscaler::PassedBy => true,
            }
    }

    pub(crate) fn gather(&self) -> Gathered {
        self.armed.store(false, Relaxed);
        let mut gathered = Gathered::default();
        let Some(take) = lock(&self.state).take.take() else { return gathered };
        match take.picture.map(read_picture) {
            Some(Ok(picture)) => gathered.picture = Some(picture),
            Some(Err(why)) => gathered.notes.push(format!("no picture: {why}")),
            None => gathered.notes.push("no picture: no frame was shown in time".into()),
        }
        match take.upscaler {
            Upscaler::Free | Upscaler::PassedBy => {
                gathered.notes.push("no upscaler inputs: DLSS and FSR were not called (the game's own upscaler, or no 3D picture)".into());
            }
            Upscaler::Claimed => gathered.notes.push("no upscaler inputs: they were still being recorded".into()),
            Upscaler::Recorded(recorded) => self.read_upscaler(*recorded, &mut gathered),
        }
        gathered
    }

    fn read_upscaler(&self, recorded: Recorded, gathered: &mut Gathered) {
        let Recorded { ran, done, device, copies, notes, facts, .. } = recorded;
        gathered.upscaler = Some(facts);
        gathered.notes.extend(notes);
        if !done() {
            gathered.notes.push("no upscaler inputs: the card was not through with their list in time".into());
            lock(&self.state).left.push((done, copies));
            return;
        }
        if !ran {
            gathered.notes.push("no upscaler inputs: their list never went to the card".into());
            return;
        }
        if unsafe { device.GetDeviceRemovedReason() }.is_err() {
            gathered.notes.push("no upscaler inputs: the graphics device was lost".into());
            return;
        }
        for copy in copies {
            match read_stage(&copy) {
                Ok(stage) => gathered.stages.push(stage),
                Err(why) => gathered.notes.push(format!("{}: {why}", copy.name)),
            }
        }
    }
}

fn read_picture(shown: Shown) -> Result<Picture, String> {
    let (memory, footprint) = shown.copy?;
    let done = unsafe { shown.fence.GetCompletedValue() };
    if done == u64::MAX {
        return Err("the graphics device was lost".into());
    }
    if done < shown.n {
        return Err("the card was not through with it in time".into());
    }
    let shot = Shot { size: shown.size, format: shown.format, pitch: footprint.RowPitch as usize, rows: mapped(&memory)?, white: shown.white };
    let pixels = match eight_bits(&shot) {
        Some(texels) => Pixels::Eight(texels),
        None => Pixels::Raw(shot.rows),
    };
    Ok(Picture { size: shown.size, format: shown.format.0, white: shown.white, interface: shown.interface, pixels })
}

fn read_stage(copy: &Copied) -> Result<Stage, String> {
    let bytes = mapped(&copy.memory)?;
    let rows = bytes.chunks(copy.footprint.RowPitch as usize).take(copy.footprint.Height as usize);
    let tight: Vec<u8> = rows.flat_map(|line| line.iter().take(copy.row)).copied().collect();
    Ok(Stage {
        name: copy.name,
        size: [copy.footprint.Width, copy.footprint.Height],
        format: copy.format.0,
        copied_as: copy.footprint.Format.0,
        row: copy.row,
        bytes: tight,
    })
}

#[cfg(test)]
#[path = "bundle_tests.rs"]
mod tests;
