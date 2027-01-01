//! How much of the card's memory the game may take, and what goes beside it when that is not enough (`docs/PC_RENDER.md`, "A limit for the card's
//! memory").
//!
//! Windows says what it gives us of the card. The player may want the game to stay under less ([`set_most`]). And with [`set_beside`] the textures of the
//! files go into ordinary memory where the card would come nearer than a tenth to that: the card reads them there over the bus, which is slow, but
//! what it draws into and its structures for rays keep their places. (Without it Windows chooses what goes, and brings it back late.)
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};

use windows::Win32::Graphics::Direct3D12::{D3D12_CPU_PAGE_PROPERTY_NOT_AVAILABLE, D3D12_HEAP_PROPERTIES, D3D12_HEAP_TYPE_CUSTOM, D3D12_MEMORY_POOL_L0};
use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

/// Bytes the player lets the game have (0: what Windows gives).
static MOST: AtomicU64 = AtomicU64::new(0);
static BESIDE: AtomicBool = AtomicBool::new(false);
/// Bytes of the PC's memory that pictures nobody uses have by now.
static IDLE: AtomicU64 = AtomicU64::new(0);
/// So much stays free under the limit at the least.
const FREE: u64 = 512 << 20;
/// The card's memory is short when less than this is free of what Windows gives us.
pub(super) const SHORT: u64 = 768 << 20;
/// The most `FRUKI_MOTOR_CARD_RESERVE_MB` may ask for in place of it, in MiB.
const RESERVE_MOST: u64 = 4096;
/// So much of the PC's memory, and of what Windows can promise of it, is left to others.
const OTHERS: u64 = 2 << 30;
/// So much Windows can promise as things are when pictures nobody uses go there on the strength of what its page files may grow by
/// ([`super::stale::by_growth`]): a picture has its memory twice for a few frames, and that is not to be what makes a page file grow in the middle of play.
const AS_THINGS_ARE: u64 = 512 << 20;

/// The game is to stay under so many MiB of the card's memory; none: under what Windows gives it. Counts at once.
pub(crate) fn set_most(mib: Option<u64>) {
    let bytes = mib.unwrap_or(0) << 20;
    if MOST.swap(bytes, Relaxed) != bytes {
        tracing::info!("PC renderer: the card's memory: {}", mib.map_or("as much as Windows gives".into(), |mib| format!("{mib} MiB at the most")));
    }
}

/// Textures of the files go into ordinary memory when the card's comes near its limit. Counts at once.
pub(crate) fn set_beside(on: bool) {
    if BESIDE.swap(on, Relaxed) != on {
        tracing::info!("PC renderer: textures go beside the card when its memory comes near the limit: {}", if on { "yes" } else { "no" });
    }
}

pub(crate) fn beside() -> bool {
    BESIDE.load(Relaxed)
}

/// Of so many bytes that there are, those the game may have.
pub(crate) fn of(bytes: u64) -> u64 {
    match MOST.load(Relaxed) {
        0 => bytes,
        most => bytes.min(most),
    }
}

/// Of so many bytes that Windows gives, those that whoever keeps some of the card free counts on. With `FRUKI_MOTOR_CARD_RESERVE_MB` it is less: the card is
/// short sooner by that ([`SHORT`]), and textures nobody shows leave as much more (`files.rs`). (What Windows gives is no promise. Close to it Windows
/// first puts away memory of ours or of other programs, and whoever makes a heap waits for that, up to 126 ms.)
pub(super) fn room(bytes: u64) -> u64 {
    of(bytes.saturating_sub(more()))
}

/// What `FRUKI_MOTOR_CARD_RESERVE_MB` asks for beyond [`SHORT`].
pub(super) fn more() -> u64 {
    static MORE: OnceLock<u64> = OnceLock::new();
    *MORE.get_or_init(|| {
        let Some(said) = std::env::var("FRUKI_MOTOR_CARD_RESERVE_MB").ok().filter(|said| !said.trim().is_empty()) else { return 0 };
        beyond(&said).unwrap_or_else(|| {
            tracing::warn!("FRUKI_MOTOR_CARD_RESERVE_MB={said}: it has to be a number from {} to {RESERVE_MOST}; it stays at {0}", SHORT >> 20);
            0
        })
    })
}

/// How much more than [`SHORT`] so many MiB are; none: that is no number we take.
fn beyond(said: &str) -> Option<u64> {
    let mib = said.trim().parse::<u64>().ok()?;
    (SHORT >> 20..=RESERVE_MOST).contains(&mib).then(|| (mib << 20) - SHORT)
}

/// What is left until textures go beside the card (below nought: what is over), with `used` bytes of a limit of `room`.
pub(super) fn left([used, room]: [u64; 2]) -> i64 {
    let line = room.saturating_sub((room / 10).max(FREE));
    line as i64 - used as i64
}

/// Memory of the PC's own that only the card uses.
pub(super) fn ordinary() -> D3D12_HEAP_PROPERTIES {
    D3D12_HEAP_PROPERTIES {
        Type: D3D12_HEAP_TYPE_CUSTOM,
        CPUPageProperty: D3D12_CPU_PAGE_PROPERTY_NOT_AVAILABLE,
        MemoryPoolPreference: D3D12_MEMORY_POOL_L0,
        ..Default::default()
    }
}

/// Bytes of the PC's memory: all there are, those that are free, and those Windows can still promise.
fn pcs() -> Option<[u64; 3]> {
    // SAFETY: a plain question with a structure that says how large it is.
    let said = unsafe {
        let mut all: MEMORYSTATUSEX = std::mem::zeroed();
        all.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
        (GlobalMemoryStatusEx(&mut all) != 0).then_some(all)
    };
    said.map(|all| [all.ullTotalPhys, all.ullAvailPhys, all.ullAvailPageFile])
}

/// Pictures nobody uses have so many bytes of it now ([`super::textures::Textures::moves`]).
pub(super) fn set_idle(bytes: u64) {
    IDLE.store(bytes, Relaxed);
}

/// Whether the PC has so many bytes of its memory for the card, with enough left for everybody else.
pub(super) fn ordinary_has(bytes: u64) -> bool {
    pcs().is_some_and(|pc| fits(pc, IDLE.load(Relaxed), bytes))
}

/// `idle`: what pictures nobody uses have. They may go below [`OTHERS`], and as much of it as they may take counts as free here: else nobody would have
/// room for anything more once they are there, and the engine's textures would stay small on a card that has room again ([`super::card_memory_left`]).
fn fits([all, free, promise]: [u64; 3], idle: u64, bytes: u64) -> bool {
    (free + idle.min(OTHERS - free_beside_idle(all))).min(promise) >= bytes + OTHERS
}

/// The same for pictures nobody uses any more ([`super::textures::Textures::moves`]), which may take what [`super::host_cache`] leaves free. `None`: it has
/// not; and whether it has only with what the page files may grow by ([`super::stale::by_growth`]).
pub(super) fn ordinary_has_for_idle(bytes: u64) -> Option<bool> {
    let pc = pcs()?;
    let only = !fits_idle(pc, None, bytes);
    (!only || fits_idle(pc, Some(grown()?), bytes)).then_some(only)
}

/// What Windows can promise with what its page files may grow by, where that counts for those pictures: they take nothing of it for good, because what lies on
/// the card has its place there as well ([`super::promise`]).
fn grown() -> Option<u64> {
    super::stale::by_growth().then(super::promise::left).flatten()
}

fn fits_idle([all, free, promise]: [u64; 3], grown: Option<u64>, bytes: u64) -> bool {
    // (What Windows can promise is another matter: at the end of that the game stops, however much is free.)
    let promised = match grown {
        Some(grown) => promise >= bytes + AS_THINGS_ARE && grown >= bytes + OTHERS,
        None => promise >= bytes + OTHERS,
    };
    free >= bytes + free_beside_idle(all) && promised
}

/// So much of a PC's memory stays free beside those: a sixteenth, 1 GiB of 16 and [`OTHERS`] from 32 on. (Textures kept for later fill the memory until
/// [`OTHERS`] are free, so on a PC with 16 GB there is hardly ever room by that line. They give way to what comes here, and Windows begins to write memory to
/// the disk far below 1 GiB. It says a little less than what is built in.)
fn free_beside_idle(all: u64) -> u64 {
    (all.next_multiple_of(4 << 30) / 16).clamp(1 << 30, OTHERS)
}

/// What there is for those, for the log.
pub(super) fn idle_line() -> String {
    pcs().map_or_else(
        || "nobody says what the PC has".into(),
        |[all, free, promise]| {
            let grown = grown();
            let stays = if grown.is_some() { AS_THINGS_ARE } else { OTHERS };
            format!(
                "of the PC's {} MiB {} are free and {} have to stay so; Windows can promise {}, and {} have to stay{}",
                all >> 20,
                free >> 20,
                free_beside_idle(all) >> 20,
                promise >> 20,
                stays >> 20,
                grown.map_or(String::new(), |grown| format!("; {} with larger page files, and {} have to stay", grown >> 20, OTHERS >> 20))
            )
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn more_may_stay_free_and_never_less() {
        assert_eq!(["768", " 1600 ", "4096"].map(beyond), [Some(0), Some(832 << 20), Some(3328 << 20)]);
        assert_eq!(["767", "4097", "0", "-1", "", "1.5", "1600 MB"].map(beyond), [None; 7]);
        // (Tests run without the variable.)
        assert_eq!(room(10 << 30), of(10 << 30));
    }

    /// Pictures nobody uses may go into the memory of a PC with 16 GB as well, and never into the last of what Windows can promise.
    #[test]
    fn a_pc_with_less_memory_keeps_less_of_it_free_beside_idle_pictures() {
        const MIB: u64 = 1 << 20;
        // (Windows says a little less than what is built in.)
        for (built_in, stays) in [(8, 1024), (16, 1024), (24, 1536), (32, 2048), (64, 2048)] {
            let all = built_in * 1024 * MIB - 150 * MIB;
            let fits = |free: u64, promise: u64| fits_idle([all, free * MIB, promise * MIB], None, 32 * MIB);
            assert_eq!([fits(stays + 31, 8192), fits(stays + 32, 8192)], [false, true], "{built_in} GB");
            assert_eq!([fits(6144, 2048 + 31), fits(6144, 2048 + 32)], [false, true], "{built_in} GB, by what Windows promises");
            // Where larger page files count, too: no less of the memory stays free, and none has to grow for it at once.
            let fits = |free: u64, promise: u64, grown: u64| fits_idle([all, free * MIB, promise * MIB], Some(grown * MIB), 32 * MIB);
            assert_eq!([fits(stays + 31, 8192, 8192), fits(stays + 32, 8192, 8192)], [false, true], "{built_in} GB");
            assert_eq!([fits(6144, 512 + 31, 8192), fits(6144, 512 + 32, 8192)], [false, true], "{built_in} GB, by what Windows promises as things are");
            assert_eq!([fits(6144, 1024, 2048 + 31), fits(6144, 1024, 2048 + 32)], [false, true], "{built_in} GB, with larger page files");
        }
    }

    /// What those pictures have does not count against anybody else, down to where they stop themselves and no further.
    #[test]
    fn idle_pictures_take_no_room_from_others() {
        const MIB: u64 = 1 << 20;
        for (built_in, idle, stays) in [(16, 0, 2048), (16, 512, 1536), (16, 1024, 1024), (16, 4096, 1024), (24, 4096, 1536), (32, 4096, 2048)] {
            let has = |free: u64, promise: u64| fits([built_in * 1024 * MIB - 150 * MIB, free * MIB, promise * MIB], idle * MIB, 32 * MIB);
            assert_eq!([has(stays + 31, 8192), has(stays + 32, 8192)], [false, true], "{built_in} GB, {idle} MiB of them");
            assert_eq!([has(6144, 2048 + 31), has(6144, 2048 + 32)], [false, true], "{built_in} GB, by what Windows promises");
        }
    }

    #[test]
    fn a_tenth_stays_free_and_half_a_gigabyte_at_the_least() {
        const GIB: u64 = 1 << 30;
        assert_eq!(left([4 * GIB, 10 * GIB]), 5 * GIB as i64);
        assert_eq!(left([4 * GIB, 4 * GIB]), -(FREE as i64));
        assert_eq!(left([GIB, 0]), -(GIB as i64));
    }
}
