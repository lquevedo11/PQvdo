//! AMD's Anti-Lag 2: AMD's driver holds the engine's thread at the start of a tick of the game until the card can soon take the frame that tick makes,
//! as NVIDIA's does in [`super::reflex`], which calls this where the renderer's card is one of AMD's.
//!
//! A try, off unless `FRUKI_MOTOR_ANTILAG=1` is set (the setting for Reflex turns it off as well): none of us has such a card. While we make pictures
//! between the engine's it is off, for the driver would have to be told of each present what it shows. From Hustler-AMD's `antilag.rs` by
//! notpyrodonkey (GPL-3.0-or-later).
// The interface's numbers and structures are after that SDK's header, whose notice this is:
//
// This file is part of the Anti-Lag 2.0 SDK.
//
// Copyright (c) 2024 Advanced Micro Devices, Inc. All rights reserved.
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
// The above copyright notice and this permission notice shall be included in
// all copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN
// THE SOFTWARE.

use std::ffi::c_void;
use std::sync::OnceLock;

use windows::Win32::Graphics::Direct3D12::ID3D12Device;
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::core::{GUID, HRESULT, Interface, s, w};

/// `IAmdExtAntiLagApi`.
const ID: GUID = GUID::from_u128(0x44085fbe_e839_40c5_bf38_0ebc5ab4d0a6);

/// `APIData_v1`.
#[repr(C)]
struct Mode {
    size: u32,
    version: u32,
    mode: u32,
    control: *const u8,
    control_length: u32,
    most_frames: u32,
}

const _: () = assert!(size_of::<Mode>() == 32);

#[repr(C)]
struct Functions {
    unknown: [usize; 3],
    update: unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT,
}

/// The driver's object. It stays for the whole run.
pub(super) struct Api(*mut *const Functions);

// SAFETY: AMD has its function called from the game's threads.
unsafe impl Send for Api {}
// SAFETY: as above.
unsafe impl Sync for Api {}

impl Api {
    fn new(device: &ID3D12Device) -> Result<Api, String> {
        type Create = unsafe extern "C" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT;
        // SAFETY: the driver's own library, which is there with a device of its card; its function has AMD's signature.
        let api = unsafe {
            let module = GetModuleHandleW(w!("amdxc64.dll")).map_err(|_| "no driver of AMD's")?;
            let create = GetProcAddress(module, s!("AmdExtD3DCreateInterface")).ok_or("the driver has no interface for it")?;
            let create: Create = std::mem::transmute(create);
            let mut api = std::ptr::null_mut();
            create(device.as_raw(), &ID, &mut api).ok().map_err(|e| format!("the driver does not have it: {e}"))?;
            Api(api.cast())
        };
        if api.0.is_null() {
            return Err("the driver gives nothing for it".into());
        }
        match api.mode(false) {
            0 => Ok(api),
            answer => Err(format!("the driver does not take it: {answer:#010x}")),
        }
    }

    fn call(&self, what: *mut c_void) -> i32 {
        // SAFETY: the driver's object, whose fourth function takes the structure or nothing.
        unsafe { ((**self.0).update)(self.0.cast(), what) }.0
    }

    /// The driver's answer: 0 if it took it.
    pub(super) fn mode(&self, on: bool) -> i32 {
        let mode = if on { 1 } else { 2 };
        let mut told = Mode { size: size_of::<Mode>() as u32, version: 1, mode, control: std::ptr::null(), control_length: 0, most_frames: 0 };
        self.call((&raw mut told).cast())
    }

    /// The driver may hold the calling thread here.
    pub(super) fn wait(&self) -> i32 {
        self.call(std::ptr::null_mut())
    }
}

fn asked(radeon: bool, value: Option<&str>) -> bool {
    radeon && value.is_some_and(|v| v.trim() == "1")
}

/// The driver's object, on AMD's cards where it is asked for; made when it is first to be on.
pub(super) fn api(on: bool) -> Option<&'static Api> {
    static API: OnceLock<Option<Api>> = OnceLock::new();
    if !on {
        return API.get()?.as_ref();
    }
    let made = API.get_or_init(|| {
        if !asked(super::card::radeon().is_some(), std::env::var("FRUKI_MOTOR_ANTILAG").ok().as_deref()) {
            return None;
        }
        Api::new(&super::card::get()?.device).inspect_err(|why| tracing::info!("Anti-Lag 2: not on this PC: {why}")).ok()
    });
    made.as_ref()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_radeon_that_is_asked_has_it() {
        assert_eq!([None, Some("0"), Some(" 1 ")].map(|v| asked(true, v)), [false, false, true]);
        assert!(!asked(false, Some("1")));
    }

    /// On a card of AMD's with a driver that has it: it goes on, waits, and goes off again.
    #[test]
    fn the_driver_takes_what_it_is_told() {
        let Some(gpu) = super::super::testgpu::Gpu::get() else { return };
        let Ok(api) = Api::new(&gpu.device) else { return };
        assert_eq!([api.mode(true), api.wait(), api.wait(), api.mode(false)], [0; 4]);
    }
}