//! Memory of the game's that the card can be shown where it lies ("Memory" in docs/PC_SYSTEM.md).
//!
//! The console's processors see the same memory. Here the card sees of the game's what the renderer opens for it (`render::space`), and
//! Windows opens memory in two ways, each with a catch. By its address: then it reads the first byte of every page and writes it back, and
//! what another thread wrote there in between is lost. (The engine's heap for small blocks keeps its books in just those places. It lost a
//! step of them now and then, and two threads had the same block.) By the handle of a section: then nobody's bytes are touched, but Windows
//! keeps the section for good, whatever is closed and even when the process is gone: each start of the game cost the PC 2 GB until its next.
//!
//! So a piece is opened by its address when it is new. Before anybody has it, there is nothing in it to lose.
//!
//! Not so with an AMD card under Wine ([`later`]): there nothing is opened before the card is shown it, and of a large piece no more than the parts it
//! needs (`render::space`). Opening takes the pages as they are and writes nothing, so nothing can be lost. And what is open costs: vkd3d-proton cannot
//! put such memory away (`Evict` is for the card's own), and the kernel's driver looks through every page of it each time work is handed to the card.
//! With all 3.7 GB open that took 100 ms a frame, in the menus too.
use std::collections::BTreeMap;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock, PoisonError, RwLock};
use std::time::Instant;

use windows::Win32::Graphics::Direct3D12::{ID3D12Device, ID3D12Device13, ID3D12Heap, ID3D12Pageable};
use windows::core::Interface;

use super::memory::{PAGE, commit, range};
use crate::d3d::err;
use crate::render::slow::{self, On};

/// Whole pages of 64 KiB, and the heap they are for the card (none: there was no card when they were new). They stay as long as the process does.
#[derive(Clone, Debug)]
pub(crate) struct Piece {
    pub(crate) from: usize,
    pub(crate) to: usize,
    pub(crate) heap: Option<ID3D12Heap>,
}

/// By where they begin.
static PIECES: RwLock<BTreeMap<usize, Piece>> = RwLock::new(BTreeMap::new());
/// Who opens them.
static CARD: OnceLock<ID3D12Device13> = OnceLock::new();

/// What is new from here on is opened with this device.
pub(crate) fn open_with(device: &ID3D12Device) -> Result<(), String> {
    let device = device.cast().map_err(err("a device that opens memory in place"))?;
    CARD.get_or_init(|| device);
    Ok(())
}

/// The piece an address lies in. (None: nothing is there, or it came from somewhere else.)
pub(crate) fn around(address: usize) -> Option<Piece> {
    let pieces = PIECES.read().unwrap_or_else(PoisonError::into_inner);
    pieces.range(..=address).next_back().map(|(_, piece)| piece).filter(|piece| address < piece.to).cloned()
}

/// New memory in one piece, whole pages of 64 KiB. Its addresses begin on `align` (0: on such a page).
pub(crate) fn new(bytes: usize, align: usize) -> Option<usize> {
    let bytes = bytes.next_multiple_of(PAGE);
    range(bytes, align, false).filter(|&at| fill(at, bytes))
}

/// Memory that is no piece and that the card has open by its address all the same: where such openings begin, and where they end. Under Wine the
/// kernel's driver goes through all that is open whenever a list goes out, and from the moment pages of it are gone it refuses every list, whatever
/// that one uses: the picture stands still for good. So the pages stay for as long as they are in here ([`super::memory::empty`]).
static LENT: Mutex<BTreeMap<(usize, usize), u32>> = Mutex::new(BTreeMap::new());

/// The card is about to open memory that is no piece. Whoever does that looks afterwards whether the memory is there: from here on it stays.
pub(crate) fn lend(from: usize, to: usize) {
    *LENT.lock().unwrap_or_else(PoisonError::into_inner).entry((from, to)).or_default() += 1;
}

/// It does not have it open any more.
pub(crate) fn returned(from: usize, to: usize) {
    let mut lent = LENT.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(times) = lent.get_mut(&(from, to)) {
        *times -= 1;
        if *times == 0 {
            lent.remove(&(from, to));
        }
    }
}

/// Does something with what the card does not have open of some memory, run by run. (It opens nothing more meanwhile.)
pub(super) fn not_lent(at: usize, bytes: usize, mut each: impl FnMut(usize, usize)) {
    let lent = LENT.lock().unwrap_or_else(PoisonError::into_inner);
    let (mut from, end) = (at, at + bytes);
    // (In the order of where they begin. There are a handful.)
    for &(begin, to) in lent.keys() {
        if begin < end && to > from {
            if begin > from {
                each(from, begin - from);
            }
            from = to;
        }
    }
    if from < end {
        each(from, end - from);
    }
}

/// Memory in one piece behind whole pages of a range that have none.
pub(super) fn fill(at: usize, bytes: usize) -> bool {
    if !commit(at, bytes) {
        return false;
    }
    let began = Instant::now();
    let heap = CARD.get().filter(|_| !later()).and_then(|card| match opened(card, at, bytes) {
        Ok(heap) => Some(heap),
        Err(e) => {
            tracing::error!("memory: the card cannot be shown {bytes:#x} bytes at {at:#x}: {e}");
            None
        }
    });
    slow::spent(On::Memory, began.elapsed());
    PIECES.write().unwrap_or_else(PoisonError::into_inner).insert(at, Piece { from: at, to: at + bytes, heap });
    true
}

/// How many bytes of pieces stay in reach of an AMD card from when they are new (`FRUKI_MOTOR_PC_PIECES_STAY`: MiB, `1` for all; unset or `0`:
/// none, and on every other card). An RX 6700 XT was lost reading a piece that was put away and never shown; what stays reads as what is there.
/// It is held in the computer's memory for good, some 1.8 GB of it, which is why there is a limit. (By LFreitag, Hustler-AMD's pull request 3.)
fn stay_for(radeon: bool, asked: Option<&str>) -> u64 {
    match asked.and_then(|a| a.trim().parse::<u64>().ok()).filter(|_| radeon) {
        Some(1) => u64::MAX,
        Some(mib) => mib.saturating_mul(1 << 20),
        None => 0,
    }
}

/// What [`may_stay`] was told.
static RADEON: AtomicBool = AtomicBool::new(false);
/// What [`stay_for`] said.
static MOST: AtomicU64 = AtomicU64::new(0);

/// For the pieces from here on: whether the card is one of AMD's.
pub(crate) fn may_stay(radeon: bool) {
    RADEON.store(radeon, Relaxed);
    let most = stay_for(radeon, std::env::var("FRUKI_MOTOR_PC_PIECES_STAY").ok().as_deref());
    if most != 0 {
        tracing::info!("memory: up to {} MiB of the game's stay in reach of the card from when they are new", most >> 20);
    }
    MOST.store(most, Relaxed);
    if radeon && crate::panels::on_wine() && !waits_for_the_map() {
        let slow = if later() { "" } else { " the game runs at some 5 frames a second, and" };
        tracing::warn!("memory: {WAITS}=true is not set. Without it{slow} the card's driver can crash while the world loads. It goes in front of what starts Proton (in Steam's launch options: {WAITS}=true %command%)");
    }
}

/// Mesa's word for its driver to wait until the card knows where memory lies that was laid somewhere just now. Mesa reads it before the program starts; Wine
/// hands the program what stood there. (An RX 9070 read addresses that led nowhere yet without it: the driver crashed as the world loaded, or the picture stood still.)
const WAITS: &str = "radv_wait_for_vm_map_updates";

/// (Mesa takes no other word for yes.)
fn waits_for_the_map() -> bool {
    std::env::var(WAITS).is_ok_and(|said| said == "true")
}

/// Whether a new piece stays, and counts it.
fn stays(bytes: usize) -> bool {
    static KEPT: AtomicU64 = AtomicU64::new(0);
    let most = MOST.load(Relaxed);
    most != 0 && KEPT.fetch_update(Relaxed, Relaxed, |kept| kept.checked_add(bytes as u64).filter(|&all| all <= most)).is_ok()
}

/// Whether memory is opened when the card is first shown it, and not when it is new: with an AMD card under Wine, where Mesa waits ([`WAITS`]): without
/// that a frame can read something new before it is there. `FRUKI_MOTOR_PC_PIECES_LATER` says otherwise: `1` for it all the same, `0` for never.
/// (An RX 9070 went from 5 to 57 frames a second with it.)
pub(crate) fn later() -> bool {
    static LATER: OnceLock<bool> = OnceLock::new();
    RADEON.load(Relaxed)
        && *LATER.get_or_init(|| opens_later(crate::panels::on_wine(), waits_for_the_map(), std::env::var("FRUKI_MOTOR_PC_PIECES_LATER").ok().as_deref()))
}

/// Whether what was opened so is closed again when nobody has used it for a while (`FRUKI_MOTOR_PC_PIECES_CLOSE=0`: it stays open).
pub(crate) fn closes() -> bool {
    static CLOSES: OnceLock<bool> = OnceLock::new();
    *CLOSES.get_or_init(|| !matches!(std::env::var("FRUKI_MOTOR_PC_PIECES_CLOSE").ok().as_deref().map(str::trim), Some("0" | "off")))
}

fn opens_later(wine: bool, waits: bool, asked: Option<&str>) -> bool {
    wine && match asked.map(str::trim) {
        Some("1" | "on") => true,
        Some("0" | "off") => false,
        _ => waits,
    }
}

fn opened(card: &ID3D12Device13, at: usize, bytes: usize) -> windows::core::Result<ID3D12Heap> {
    // SAFETY: memory of ours that nobody else knows of yet.
    unsafe {
        let heap: ID3D12Heap = card.OpenExistingHeapFromAddress1(at as *const c_void, bytes)?;
        // (Much of it the card is never shown: until it is, Windows may do with the pages as with any other. See `render::space`.)
        if !stays(bytes) {
            card.Evict(&[Some(heap.cast::<ID3D12Pageable>()?)])?;
        }
        Ok(heap)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pieces_stay_on_a_radeon_that_is_asked_to_keep_them() {
        assert_eq!([None, Some("0"), Some("x"), Some("3072"), Some(" 1 ")].map(|asked| stay_for(true, asked)), [0, 0, 0, 3 << 30, u64::MAX]);
        assert_eq!([None, Some("3072"), Some("1")].map(|asked| stay_for(false, asked)), [0; 3]);
    }

    #[test]
    fn memory_is_opened_later_under_wine_alone_where_mesa_waits_or_it_is_asked_for() {
        let asked = [None, Some("1"), Some(" on "), Some("0"), Some("off"), Some("")];
        assert_eq!(asked.map(|asked| opens_later(true, true, asked)), [true, true, true, false, false, true]);
        assert_eq!(asked.map(|asked| opens_later(true, false, asked)), [false, true, true, false, false, false]);
        assert_eq!(asked.map(|asked| opens_later(false, true, asked)), [false; 6]);
    }

    #[test]
    fn what_is_lent_stays() {
        let runs = |at, bytes| {
            let mut all = Vec::new();
            not_lent(at, bytes, |at, bytes| all.push((at, bytes)));
            all
        };
        // (Addresses nobody has.)
        const A: usize = 0x7000_0000_0000;
        assert_eq!(runs(A, 100), [(A, 100)]);
        lend(A + 20, A + 40);
        lend(A + 20, A + 40);
        lend(A + 60, A + 80);
        assert_eq!(runs(A, 100), [(A, 20), (A + 40, 20), (A + 80, 20)]);
        assert_eq!(runs(A + 30, 40), [(A + 40, 20)]);
        assert_eq!((runs(A + 20, 20), runs(A + 40, 20), runs(A + 80, 5)), (vec![], vec![(A + 40, 20)], vec![(A + 80, 5)]));
        returned(A + 20, A + 40);
        assert_eq!(runs(A, 50), [(A, 20), (A + 40, 10)]);
        returned(A + 20, A + 40);
        returned(A + 60, A + 80);
        assert_eq!(runs(A, 100), [(A, 100)]);
    }

    #[test]
    fn an_address_leads_to_its_piece() {
        let at = new(3 * PAGE + 1, 2 << 20).unwrap();
        assert!(at.is_multiple_of(2 << 20) && at >= 1 << 32 && at + 4 * PAGE < 1 << 40);
        let piece = around(at + 4 * PAGE - 1).unwrap();
        assert_eq!((piece.from, piece.to), (at, at + 4 * PAGE));
        assert!(around(at - 1).is_none_or(|p| p.from != at) && around(at + 4 * PAGE).is_none_or(|p| p.from != at));
        // SAFETY: memory of this test's: it is there to its last byte, and empty.
        unsafe {
            let last = (at + 4 * PAGE - 1) as *mut u8;
            assert_eq!(last.read(), 0);
            last.write(5);
        }
    }

    #[test]
    fn pieces_fill_a_range_in_any_order() {
        let at = range(16 * PAGE, 0, false).unwrap();
        // From the middle, up to its neighbours, at both ends, and one that is all there is between two others.
        for (first, pages) in [(6, 2), (8, 1), (0, 1), (15, 1), (3, 3), (1, 2)] {
            assert!(around(at + first * PAGE).is_none() && fill(at + first * PAGE, pages * PAGE), "pages {first} to {}", first + pages);
            let piece = around(at + (first + pages) * PAGE - 1).unwrap();
            assert_eq!((piece.from, piece.to), (at + first * PAGE, at + (first + pages) * PAGE));
            // SAFETY: memory of this test's.
            unsafe { ((at + first * PAGE) as *mut usize).write(first) };
        }
        assert!(around(at + 9 * PAGE).is_none() && around(at + 14 * PAGE).is_none());
        // SAFETY: as above.
        assert!([0, 1, 3, 6, 8, 15].iter().all(|&first| unsafe { ((at + first * PAGE) as *const usize).read() } == first));
    }
}
