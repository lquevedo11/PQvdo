//! Menyoo's menu and the game sharing one set of inputs. Menyoo is a `dxgi.dll` beside the program, so Windows loads it with ours. While its menu is
//! open the game gets no input, as with a panel of ours.
//!
//! It has no call that says so, and what it does to keep the keys to itself reaches the program alone, not this library, which reads them here. But it
//! has its hand on the program's `GetProcAddress`, and who asks that one for `GetKeyState` gets Menyoo's. That `GetKeyState` answers "up" for every key while the menu keeps the input to itself, so a thread of our own marks a
//! key no keyboard has as down (in that thread's key table alone; nothing is typed) and reads it back: down, the menu is closed; up, it is open.
//! Windows may bring a thread's key table up to date with the real keyboard, and the mark is gone then: so an "up" counts only if the key, marked
//! anew, is still up. (LarpSandwich's, from its build on Larp More Better.)
use std::sync::LazyLock;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, Instant};

use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::SetKeyboardState;

type KeyState = unsafe extern "system" fn(i32) -> i16;
type Lookup = unsafe extern "system" fn(*mut std::ffi::c_void, *const u8) -> usize;

/// Unassigned in Windows' list of virtual keys.
const NO_KEY: usize = 0xE8;

static OPEN: AtomicBool = AtomicBool::new(false);

/// Its menu is open and has the input.
pub(crate) fn open() -> bool {
    OPEN.load(Relaxed)
}

/// It is there: its keys, F7 for the menu and F6 to go to the map's marker, are its own then.
pub(crate) fn there() -> bool {
    static THERE: LazyLock<bool> = LazyLock::new(|| {
        use std::os::windows::ffi::OsStrExt;
        std::env::current_exe().is_ok_and(|exe| {
            let path: Vec<u16> = exe.with_file_name("dxgi.dll").as_os_str().encode_wide().chain([0]).collect();
            // SAFETY: texts with an end; the library is only looked up.
            unsafe {
                let module = GetModuleHandleW(path.as_ptr());
                !module.is_null() && GetProcAddress(module, c"MenyooDX12ProxyMarker".as_ptr().cast()).is_some()
            }
        })
    });
    *THERE
}

/// Whether the menu is open, by what the made-up key reads: known only once it was seen down.
#[derive(Default)]
struct Probe {
    works: bool,
}

impl Probe {
    fn open(&mut self, down: bool) -> bool {
        self.works |= down;
        self.works && !down
    }
}

/// Menyoo's `GetKeyState`, by what the program has in the `slot` for `GetProcAddress`; nothing: it has not changed that yet.
///
/// # Safety
/// `slot` is the program's, and filled in.
unsafe fn its_key_state(slot: usize) -> Option<KeyState> {
    // SAFETY: by contract; both libraries are there for as long as the program is.
    unsafe {
        let lookup: Lookup = std::mem::transmute((slot as *const usize).read_volatile());
        let windows = GetModuleHandleW(windows_sys::w!("user32.dll"));
        let name = c"GetKeyState".as_ptr().cast();
        let own = GetProcAddress(windows, name)? as usize;
        let given = lookup(windows, name);
        (given != 0 && given != own).then(|| std::mem::transmute::<usize, KeyState>(given))
    }
}

/// Begins to look for its menu, if it is there.
///
/// # Safety
/// `slot` is the address of the program's slot for `GetProcAddress`, and filled in.
pub(crate) unsafe fn watch(slot: Option<usize>) {
    if !there() {
        return;
    }
    tracing::info!("mods: Menyoo is here: F7 opens its menu, first person is on F4");
    let begun = std::thread::Builder::new().name("menyoo menu".into()).spawn(move || {
        let mut probe = Probe::default();
        let begun = Instant::now();
        let asks = loop {
            // SAFETY: the caller's promise.
            if let Some(asks) = slot.and_then(|slot| unsafe { its_key_state(slot) }) {
                break asks;
            }
            if slot.is_none() || begun.elapsed() > Duration::from_secs(120) || !mark() {
                tracing::warn!("mods: Menyoo's menu cannot be watched; it and the game may share inputs");
                return;
            }
            std::thread::sleep(Duration::from_millis(250));
        };
        tracing::info!("mods: the game's input will be held back while Menyoo's menu is open");
        loop {
            let open = probe.open(is_down(asks) || (mark() && is_down(asks)));
            if OPEN.swap(open, Relaxed) != open {
                tracing::info!(open, "mods: Menyoo's menu; the game's input is held back while it is open");
            }
            std::thread::sleep(Duration::from_millis(8));
        }
    });
    if let Err(e) = begun {
        tracing::warn!("mods: Menyoo's menu cannot be watched: {e}");
    }
}

/// Marks [`NO_KEY`] as down in this thread's key table.
fn mark() -> bool {
    let mut table = [0u8; 256];
    table[NO_KEY] = 0x80;
    // SAFETY: a table of the size it reads.
    unsafe { SetKeyboardState(table.as_ptr()) != 0 }
}

fn is_down(asks: KeyState) -> bool {
    // SAFETY: a plain question.
    unsafe { asks(NO_KEY as i32) < 0 }
}

#[cfg(test)]
mod tests {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetKeyState;

    use super::*;

    #[test]
    fn the_menu_counts_as_closed_until_the_key_was_seen_down() {
        let mut probe = Probe::default();
        assert_eq!([false, true, false, true].map(|down| probe.open(down)), [false, false, true, false]);
    }

    #[test]
    fn the_made_up_key_stays_down_in_one_thread_alone() {
        std::thread::spawn(|| {
            let is_down = || is_down(GetKeyState);
            assert!(!is_down());
            assert!(mark());
            for _ in 0..20 {
                assert!(is_down());
                std::thread::sleep(Duration::from_millis(8));
            }
            assert!(!std::thread::spawn(is_down).join().unwrap());
        })
        .join()
        .unwrap();
    }
}
