//! Cars and people stay in what rays see, in a full street too, where the quality of the structures for rays is Low.
//!
//! What moves has the corners of its triangles worked out anew in each frame, for the structures rays are traced through, and all of them share one room
//! ([`ROOM`]). The first object that does not fit fills the room up ([`TAKES`]), so nothing behind it gets any either, not even its coarse model: until
//! there is room again it is in no reflection and in no traced shadow. Low has room for 1,048,576 corners, Medium and High for three times as many,
//! Ultra for six. Here Low gets Medium's. The engine makes its two buffers from the number right after it has set it, so that is all there is to change.
//! It takes 40 MiB more, at Low alone.
//!
//! The log says how full the room gets, at every quality ([`line`]). `FRUKI_MOTOR_RT_ROOM=0`: the engine's own room, and nothing is counted.
//!
//! From clancy-larp (ka1qux, 83e65e8) and Tequila (recompdev, f98d88b, after Ememas07's ff6eb5b0), GPL-3.0-or-later.
use std::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering::Relaxed};

use crate::engine::title_code::{self, Site};

/// Sets how much of everything structures have, by their quality (0: Low). [`CALL`] is the only call of it.
const SETS: usize = 0x325_E740;
const CALLS: [u8; 5] = [0xE8, 0x63, 0x36, 0x66, 0x02];
const CALL: Site = Site { at: 0xBF_B0D8, bytes: &CALLS };
/// For how many corners there is room in a frame, and how many are taken.
const ROOM: usize = 0x842_07DC;
const TAKEN: usize = 0x840_D90C;
/// Takes some of it, or fills it up.
const TAKES: Site = Site {
    at: 0x7_51C0,
    bytes: &[0x03, 0x0D, 0x46, 0x87, 0x39, 0x08, 0x8B, 0x05, 0x10, 0xB6, 0x3A, 0x08, 0x39, 0xC1, 0x76, 0x08, 0x89, 0x05, 0x36, 0x87, 0x39, 0x08],
};
/// All that has to be as it is known: the call; the number for Low and that for Medium and High; the two buffers made from it; who takes corners, and who
/// counts them.
const SITES: [&Site; 8] = [
    &CALL,
    &Site { at: 0x325_E759, bytes: &[0xC7, 0x05, 0x79, 0x20, 0x1C, 0x05, 0x00, 0x00, 0x10, 0x00] },
    &Site { at: 0x325_E7D0, bytes: &[0xC7, 0x05, 0x02, 0x20, 0x1C, 0x05, 0x00, 0x00, 0x30, 0x00] },
    &Site { at: 0xBF_B18E, bytes: &[0x8B, 0x15, 0x48, 0x56, 0x82, 0x07] },
    &Site { at: 0xBF_B1FC, bytes: &[0x8B, 0x1D, 0xDA, 0x55, 0x82, 0x07] },
    &TAKES,
    &Site { at: 0x4EE_032A, bytes: &[0x8B, 0x3D, 0xDC, 0xD5, 0x52, 0x03] },
    &Site { at: 0x4EE_03B0, bytes: &[0x03, 0x7E, 0x1C, 0x89, 0x3D, 0x53, 0xD5, 0x52, 0x03] },
];
/// The room at Low, and at Medium and High.
const LOW: u32 = 0x10_0000;
const MEDIUM: u32 = 0x30_0000;

/// Where the program is mapped, once the call is ours.
static BASE: AtomicUsize = AtomicUsize::new(0);
static FILL: Fill = Fill::new();

/// The room at quality `level` where the engine has set `own`, if it is to be another.
fn more(level: u32, own: u32) -> Option<u32> {
    (level == 0 && own == LOW).then_some(MEDIUM)
}

/// In place of the engine's [`SETS`], at its only call.
extern "system" fn sets(level: u32) {
    let base = BASE.load(Relaxed);
    // SAFETY: the engine's function, which this was called for, and its number, on the thread that sets it. The buffers are made after this returns.
    unsafe {
        std::mem::transmute::<usize, extern "system" fn(u32)>(base + SETS)(level);
        let room = (base + ROOM) as *mut u32;
        let own = room.read();
        if let Some(now) = more(level, own) {
            room.write(now);
            tracing::info!("the engine: rays at Low have room for {now} corners of moving objects in a frame, as at Medium (the game's own: {own})");
        }
    }
}

/// How full the room was seen.
struct Fill {
    looks: AtomicU64,
    /// With more in it than Low's own room has, and with no room left.
    past: AtomicU64,
    full: AtomicU64,
    most: AtomicU32,
    room: AtomicU32,
}

impl Fill {
    const fn new() -> Fill {
        Fill { looks: AtomicU64::new(0), past: AtomicU64::new(0), full: AtomicU64::new(0), most: AtomicU32::new(0), room: AtomicU32::new(0) }
    }

    fn saw(&self, taken: u32, room: u32) {
        // (There is none before the engine has set it.)
        if room == 0 {
            return;
        }
        self.looks.fetch_add(1, Relaxed);
        self.past.fetch_add((taken > LOW).into(), Relaxed);
        self.full.fetch_add((taken >= room).into(), Relaxed);
        self.most.fetch_max(taken, Relaxed);
        self.room.store(room, Relaxed);
    }

    fn line(&self) -> Option<String> {
        let [looks, past, full] = [&self.looks, &self.past, &self.full].map(|n| n.load(Relaxed));
        let [most, room] = [&self.most, &self.room].map(|n| n.load(Relaxed));
        (looks != 0).then(|| format!("rays: at most {most} corners of moving objects at once, there is room for {room}; full {full} times, past Low's own {LOW} {past} times, of {looks} looks"))
    }
}

/// Where structures of instances are built, behind what moves in the frame.
pub(crate) fn look() {
    let base = BASE.load(Relaxed);
    if base == 0 {
        return;
    }
    // SAFETY: two numbers of the engine's, in the program whose code was compared.
    let [taken, room] = [TAKEN, ROOM].map(|at| unsafe { (*((base + at) as *const AtomicU32)).load(Relaxed) });
    FILL.saw(taken, room);
}

/// How full the room gets, for the log.
pub(crate) fn line() -> Option<String> {
    FILL.line()
}

/// # Safety
/// `base` is the mapped program of the build, of which nothing runs yet.
unsafe fn place(base: usize) -> Result<(), String> {
    // SAFETY: by contract; the call goes to a function of its own signature.
    unsafe {
        title_code::compare(base, &SITES)?;
        fruki_loader::call_site(base + CALL.at, &CALLS, sets as *const () as usize).map_err(|e| e.to_string())?;
    }
    BASE.store(base, Relaxed);
    Ok(())
}

/// Call before the game runs.
pub(super) fn install(base: usize) {
    // SAFETY: the mapped program of the build, before any thread of the game runs.
    title_code::guard("FRUKI_MOTOR_RT_ROOM", "room for what moves in rays at Low", "in a full street cars can drop out of reflections there", || unsafe { place(base) });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::title_code::image::Image;

    #[test]
    fn low_alone_gets_mediums_room_and_only_in_place_of_its_own() {
        assert_eq!([0, 1, 2, 3].map(|level| more(level, LOW)), [Some(MEDIUM), None, None, None]);
        assert_eq!([0, LOW - 1, MEDIUM, 2 * MEDIUM].map(|own| more(0, own)), [None; 4]);
        assert_eq!(CALL.at + 5 + u32::from_le_bytes([CALLS[1], CALLS[2], CALLS[3], CALLS[4]]) as usize, SETS);
    }

    /// The engine's call, with a stand-in for its function that sets Low's room at every level.
    #[test]
    fn the_room_is_there_when_the_engines_function_returns() {
        let image = Image::new(&SITES);
        image.write(ROOM, &[0; 4]);
        image.write(TAKEN, &[0; 4]);
        // mov dword [ROOM], LOW; ret
        let to = (ROOM - (SETS + 10)) as u32;
        image.write(SETS, &[&[0xC7, 0x05][..], &to.to_le_bytes(), &LOW.to_le_bytes(), &[0xC3]].concat());
        // sub rsp, 28h; (the call); add rsp, 28h; ret
        image.write(CALL.at - 4, &[0x48, 0x83, 0xEC, 0x28]);
        image.write(CALL.at + 5, &[0x48, 0x83, 0xC4, 0x28, 0xC3]);
        // SAFETY: the test's own image.
        unsafe { place(image.base) }.unwrap();
        let room = |level: u32| {
            // SAFETY: the code just written, with this signature.
            unsafe { std::mem::transmute::<usize, extern "system" fn(u32)>(image.base + CALL.at - 4)(level) };
            u32::from_le_bytes(image.read(ROOM, 4).try_into().unwrap())
        };
        let rooms = [0, 1, 2, 3].map(room);
        // (The image goes now.)
        BASE.store(0, Relaxed);
        assert_eq!(rooms, [MEDIUM, LOW, LOW, LOW]);
    }

    #[test]
    fn other_code_is_left_as_it_is() {
        Image::new(&SITES).refuses_other_code(&SITES, place);
    }

    #[test]
    fn the_line_says_how_full_it_was() {
        let fill = Fill::new();
        fill.saw(7, 0);
        assert_eq!(fill.line(), None);
        [10, LOW + 1, MEDIUM, 20].iter().for_each(|&taken| fill.saw(taken, MEDIUM));
        assert_eq!(
            fill.line().unwrap(),
            "rays: at most 3145728 corners of moving objects at once, there is room for 3145728; full 1 times, past Low's own 1048576 2 times, of 4 looks"
        );
    }
}
