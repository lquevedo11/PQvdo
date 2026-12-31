//! The dongle's own reports, at the device SDL names for the pad: a handle for writing, a few at a time and never waited for, and one for reading on a
//! thread of its own, which passes on what the pad says of the stream. Windows gives every handle its own copy of what a device sends: SDL misses
//! nothing.

use crate::engine::{Sent, Sink};
use crate::protocol::{Report, Status, REPORT_LEN};
use std::os::windows::ffi::OsStrExt;
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::sync::Arc;
use windows_sys::Win32::Devices::HumanInterfaceDevice::{
    HidD_FreePreparsedData, HidD_GetAttributes, HidD_GetPreparsedData, HidP_GetCaps, HIDD_ATTRIBUTES, HIDP_CAPS,
};
use windows_sys::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_IO_PENDING, GENERIC_READ, GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE,
    WAIT_OBJECT_0,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, ReadFile, WriteFile, FILE_FLAG_OVERLAPPED, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows_sys::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows_sys::Win32::System::Threading::{
    CreateEventW, ResetEvent, SetEvent, WaitForMultipleObjects, WaitForSingleObject, INFINITE,
};

struct Handle(HANDLE);
// SAFETY: a kernel handle, usable from any thread.
unsafe impl Send for Handle {}
unsafe impl Sync for Handle {}
impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: owned.
        unsafe { CloseHandle(self.0) };
    }
}

fn event() -> Result<Handle, String> {
    // SAFETY: an unnamed manual-reset event.
    let h = unsafe { CreateEventW(std::ptr::null(), 1, 0, std::ptr::null()) };
    if h.is_null() {
        Err(format!("CreateEvent: {}", std::io::Error::last_os_error()))
    } else {
        Ok(Handle(h))
    }
}

fn open_handle(path: &str) -> Result<Handle, String> {
    let w: Vec<u16> = std::ffi::OsStr::new(path).encode_wide().chain([0]).collect();
    // SAFETY: a terminated path.
    let h = unsafe {
        CreateFileW(
            w.as_ptr(),
            GENERIC_READ | GENERIC_WRITE,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            std::ptr::null(),
            OPEN_EXISTING,
            FILE_FLAG_OVERLAPPED,
            std::ptr::null_mut(),
        )
    };
    if h == INVALID_HANDLE_VALUE || h.is_null() {
        Err(format!("it does not open: {}", std::io::Error::last_os_error()))
    } else {
        Ok(Handle(h))
    }
}

/// Checks it is the official dongle's vendor collection; returns the input
/// report length.
fn validate(h: &Handle) -> Result<usize, String> {
    // SAFETY: an open HID handle and room for the answers.
    unsafe {
        let mut a: HIDD_ATTRIBUTES = std::mem::zeroed();
        a.Size = size_of::<HIDD_ATTRIBUTES>() as u32;
        if !HidD_GetAttributes(h.0, &mut a) || a.VendorID != 0x28de || !matches!(a.ProductID, 0x1304 | 0x1305) {
            return Err(format!("not a Steam Controller dongle ({:04x}:{:04x})", a.VendorID, a.ProductID));
        }
        let mut pp = 0isize;
        if !HidD_GetPreparsedData(h.0, &mut pp) {
            return Err("no HID descriptor".into());
        }
        let mut caps: HIDP_CAPS = std::mem::zeroed();
        let status = HidP_GetCaps(pp, &mut caps);
        HidD_FreePreparsedData(pp);
        if status < 0 || caps.OutputReportByteLength as usize != REPORT_LEN || caps.UsagePage != 0xff00 {
            return Err(format!(
                "unexpected HID collection (output {} bytes, usage page {:04x})",
                caps.OutputReportByteLength, caps.UsagePage
            ));
        }
        Ok((caps.InputReportByteLength as usize).clamp(3, 1024))
    }
}

struct Slot {
    bytes: Report,
    ov: OVERLAPPED,
    event: Handle,
    busy: bool,
}

pub enum Input {
    Status(Status),
    Lost(String),
}

pub struct Hid {
    write: Handle,
    slots: Box<[Slot]>,
    lost: bool,
    stop: Arc<Handle>,
    reader: Option<std::thread::JoinHandle<()>>,
    rx: Receiver<Input>,
}

const SLOTS: usize = 4;

impl Hid {
    pub fn open(path: &str) -> Result<Self, String> {
        if !path.to_ascii_lowercase().starts_with(r"\\?\hid#") {
            return Err("what SDL names is no HID device of Windows".into());
        }
        let write = open_handle(path)?;
        let input_len = validate(&write)?;
        let read = open_handle(path)?;
        let mut slots = Vec::with_capacity(SLOTS);
        for _ in 0..SLOTS {
            let ev = event()?;
            // SAFETY: plain data.
            let mut ov: OVERLAPPED = unsafe { std::mem::zeroed() };
            ov.hEvent = ev.0;
            slots.push(Slot { bytes: [0; REPORT_LEN], ov, event: ev, busy: false });
        }
        let stop = Arc::new(event()?);
        let (tx, rx) = channel();
        let reader = {
            let stop = stop.clone();
            std::thread::Builder::new()
                .name("fruki grips reads".into())
                .spawn(move || {
                    if let Err(e) = read_loop(&read, input_len, &stop, &tx) {
                        let _ = tx.send(Input::Lost(e));
                    }
                })
                .map_err(|e| e.to_string())?
        };
        Ok(Self { write, slots: slots.into_boxed_slice(), lost: false, stop, reader: Some(reader), rx })
    }

    fn reap(&mut self) {
        for s in self.slots.iter_mut().filter(|s| s.busy) {
            // SAFETY: our pending write's event and OVERLAPPED.
            unsafe {
                if WaitForSingleObject(s.event.0, 0) == WAIT_OBJECT_0 {
                    let mut n = 0;
                    if GetOverlappedResult(self.write.0, &s.ov, &mut n, 0) == 0 {
                        self.lost = true;
                    }
                    s.busy = false;
                }
            }
        }
    }

    /// The pad's stream events since the last call; false once the device is gone.
    pub fn poll(&mut self, out: &mut Vec<Status>) -> Result<(), String> {
        loop {
            match self.rx.try_recv() {
                Ok(Input::Status(s)) => out.push(s),
                Ok(Input::Lost(e)) => return Err(e),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return Err("the HID reader stopped".into()),
            }
        }
        if self.lost {
            return Err("a write to the pad failed".into());
        }
        Ok(())
    }
}

impl Sink for Hid {
    fn send(&mut self, report: &Report) -> Sent {
        self.reap();
        if self.lost {
            return Sent::Lost;
        }
        let Some(s) = self.slots.iter_mut().find(|s| !s.busy) else {
            return Sent::Busy;
        };
        s.bytes = *report;
        // SAFETY: the slot's buffer and OVERLAPPED stay put (boxed) until the
        // write completes or is cancelled in drop.
        unsafe {
            ResetEvent(s.event.0);
            let ev = s.ov.hEvent;
            s.ov = std::mem::zeroed();
            s.ov.hEvent = ev;
            if WriteFile(self.write.0, s.bytes.as_ptr(), REPORT_LEN as u32, std::ptr::null_mut(), &mut s.ov) != 0 {
                return Sent::Ok;
            }
            if GetLastError() == ERROR_IO_PENDING {
                s.busy = true;
                return Sent::Ok;
            }
        }
        self.lost = true;
        Sent::Lost
    }
}

impl Drop for Hid {
    fn drop(&mut self) {
        // SAFETY: our handles; pending writes get 50 ms each to finish (a final stop
        // command among them), then are cancelled and waited for.
        unsafe {
            for s in self.slots.iter_mut().filter(|s| s.busy) {
                if WaitForSingleObject(s.event.0, 50) != WAIT_OBJECT_0 {
                    CancelIoEx(self.write.0, &s.ov);
                }
                let mut n = 0;
                GetOverlappedResult(self.write.0, &s.ov, &mut n, 1);
                s.busy = false;
            }
            SetEvent(self.stop.0);
        }
        if let Some(r) = self.reader.take() {
            let _ = r.join();
        }
    }
}

fn read_loop(h: &Handle, len: usize, stop: &Handle, tx: &std::sync::mpsc::Sender<Input>) -> Result<(), String> {
    let ev = event()?;
    let mut buf = vec![0u8; len];
    loop {
        // SAFETY: our buffer and OVERLAPPED live until the read completes or is
        // cancelled and waited for below.
        unsafe {
            let mut ov: OVERLAPPED = std::mem::zeroed();
            ov.hEvent = ev.0;
            ResetEvent(ev.0);
            if ReadFile(h.0, buf.as_mut_ptr(), len as u32, std::ptr::null_mut(), &mut ov) == 0
                && GetLastError() != ERROR_IO_PENDING
            {
                return Err(format!("reading the pad: {}", std::io::Error::last_os_error()));
            }
            let waits = [ev.0, stop.0];
            let w = WaitForMultipleObjects(2, waits.as_ptr(), 0, INFINITE);
            let mut n = 0;
            if w != WAIT_OBJECT_0 {
                CancelIoEx(h.0, &ov);
                GetOverlappedResult(h.0, &ov, &mut n, 1);
                return Ok(());
            }
            if GetOverlappedResult(h.0, &ov, &mut n, 0) == 0 {
                return Err(format!("reading the pad: {}", std::io::Error::last_os_error()));
            }
            if let Some(s) = Status::parse(&buf[..n as usize]) {
                if tx.send(Input::Status(s)).is_err() {
                    return Ok(());
                }
            }
        }
    }
}
