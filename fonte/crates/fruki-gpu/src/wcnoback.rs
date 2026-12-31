//! the base's skip of big copy-backs (`FRUKI_MOTOR_WC_NO_BACK`; F1 > Memory > Skip
//! big copy-backs): what shaders write into a big title buffer of the
//! title's write-combined heap, whose host copy is in the card's memory,
//! stays on the card. It is not compared, fetched and merged back into
//! title memory after the submission (`crate::shadow::Shadow::gpu_writes`
//! declares no write for it, so `crate::host`'s `declared_writes` has
//! nothing of it to bring back).
//!
//! Why: write-combined memory is what the CPU writes and the GPU reads; read
//! back, it is uncached on the console too, and results the CPU reads go to
//! cacheable memory. In the base's gameplay frame seven of the eight largest
//! compared ranges, about 360 of 730 MB a frame, lay there. Copying it back
//! was also what made skinned clothes and skin stretch and explode (the base
//! #214: the fault with it off, clean with it on).
//!
//! What it risks: the title's CPU reading what shaders wrote there reads
//! older bytes; a page the CPU writes goes up whole from title memory and so
//! takes back what shaders wrote in the same page since. Small buffers
//! (exposure and other results the title reads back lie in copies of 64-256
//! bytes) keep their copy-back: only buffers of the cutoff or more are left
//! ([`cutoff`], 1 MiB as the base's launcher sets it).
//!
//! On unless `FRUKI_MOTOR_WC_NO_BACK=0`, as the base ships it (its launcher sets
//! `1` with `FRUKI_MOTOR_WC_NO_BACK_MIN_KB=1024`). The same cutoff is the one
//! `FRUKI_MOTOR_WC_BAR` places big buffers from (`crate::shadow`).

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

/// the base's launcher's cutoff, in KiB.
const DEFAULT_MIN_KB: u64 = 1024;

/// The smallest buffer whose shader writes stay on the card, in bytes;
/// `None`: the switch is off (`FRUKI_MOTOR_WC_NO_BACK=0`).
/// `FRUKI_MOTOR_WC_NO_BACK_MIN_BYTES`, else `FRUKI_MOTOR_WC_NO_BACK_MIN_KB`, else 1 MiB.
pub(crate) fn cutoff() -> Option<u64> {
    static CUTOFF: OnceLock<Option<u64>> = OnceLock::new();
    *CUTOFF.get_or_init(|| {
        let var = |k: &str| std::env::var(k).ok();
        let cutoff = cutoff_from(
            var("FRUKI_MOTOR_WC_NO_BACK").as_deref(),
            var("FRUKI_MOTOR_WC_NO_BACK_MIN_BYTES").as_deref(),
            var("FRUKI_MOTOR_WC_NO_BACK_MIN_KB").as_deref(),
        );
        match cutoff {
            Some(min) => tracing::info!(
                min_kb = min / 1024,
                "write-combined buffers: what shaders write in a big one's card copy stays on the card (FRUKI_MOTOR_WC_NO_BACK=0 copies it back)"
            ),
            None => tracing::info!("write-combined buffers: what shaders write is copied back, every size (FRUKI_MOTOR_WC_NO_BACK=0)"),
        }
        cutoff
    })
}

/// [`cutoff`] from the variables' values.
fn cutoff_from(switch: Option<&str>, min_bytes: Option<&str>, min_kb: Option<&str>) -> Option<u64> {
    if switch.is_some_and(|v| v.trim() == "0") {
        return None;
    }
    let number = |v: Option<&str>| v.and_then(|v| v.trim().parse::<u64>().ok());
    Some(number(min_bytes).unwrap_or_else(|| number(min_kb).unwrap_or(DEFAULT_MIN_KB) * 1024))
}

/// Whether what shaders write into a title buffer's copy stays on the card:
/// the copy is in the card's memory (`on_card`), of `len` bytes from the
/// cutoff on, and all of `[start, start + len)` lies in the title's
/// write-combined heap.
pub(crate) fn leaves(on_card: bool, start: u64, len: u64) -> bool {
    on_card && leaves_by(cutoff(), len) && crate::regions::in_wc_heap(start as usize, len as usize)
}

fn leaves_by(cutoff: Option<u64>, len: u64) -> bool {
    cutoff.is_some_and(|min| len >= min)
}

/// Bytes shaders were declared to write that stayed on the card (since the
/// start), and the declarations.
static LEFT: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

/// `len` bytes of shader writes stayed on the card.
pub(crate) fn left(len: u64) {
    LEFT[0].fetch_add(len, Relaxed);
    if LEFT[1].fetch_add(1, Relaxed) == 0 {
        tracing::info!("write-combined title memory: shader writes into a big buffer stay on the card (FRUKI_MOTOR_WC_NO_BACK)");
    }
}

/// What [`left`] counted: bytes and declarations since the start.
#[allow(dead_code)]
pub(crate) fn counts() -> [u64; 2] {
    [LEFT[0].load(Relaxed), LEFT[1].load(Relaxed)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn on_by_default_with_frukis_1_mib_cutoff() {
        assert_eq!(cutoff_from(None, None, None), Some(1 << 20));
        assert_eq!(cutoff_from(Some("1"), None, None), Some(1 << 20));
        assert_eq!(cutoff_from(Some(" 0 "), None, Some("64")), None);
        assert_eq!(cutoff_from(None, None, Some("64")), Some(64 << 10));
        // Bytes go before KiB.
        assert_eq!(cutoff_from(None, Some("256"), Some("64")), Some(256));
        assert_eq!(cutoff_from(None, Some("x"), None), Some(1 << 20));
    }

    #[test]
    fn only_buffers_of_the_cutoff_or_more_are_left() {
        assert!(leaves_by(Some(1 << 20), 1 << 20));
        assert!(leaves_by(Some(1 << 20), 200 << 20));
        assert!(!leaves_by(Some(1 << 20), (1 << 20) - 1));
        assert!(!leaves_by(Some(1 << 20), 256));
        assert!(!leaves_by(None, 200 << 20));
    }

    #[test]
    fn not_on_the_card_or_outside_the_heap_is_copied_back() {
        // No copy on the card: never left, whatever its size.
        assert!(!leaves(false, 0x1_0000_0000, 64 << 20));
        // On the card but in no write-combined heap of the title's (none
        // lies at the bottom of the address space): copied back.
        assert!(!leaves(true, 0x1000, 64 << 20));
    }
}
