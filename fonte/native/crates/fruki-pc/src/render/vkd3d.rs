//! What vkd3d-proton, which is Direct3D 12 under Wine, is asked for before there is a device. On Windows nothing of this is done.
//!
//! By itself it keeps a cache of its own beside the program, and then what `GetCachedBlob` gives of a pipeline is without what the graphics driver
//! compiled (its `device_workarounds.c`: "shader_cache is used, global_pipeline_cache is enforced"). So what we keep ([`super::compiled`]) was taken
//! at the next start and compiled again all the same, unless the driver's own cache still had it: Mesa's holds 1 GiB by itself, for all programs.
//! With [`APP_CACHE`] what we keep has what was compiled in it. Fruki Classic asks for the same by itself (`pipeline/blobs.rs`), where 11 compute programs
//! took up to 1.7 to 2.6 s each without it and 1 to 23 ms with it, on an RTX 5090 with the driver's cache off (its first author's figures).
//!
//! Only with `FRUKI_MOTOR_VKD3D_APP_CACHE=1`: with Mesa's RADV on RDNA2 pipelines from such blobs drew corrupted geometry and hung the card in Classic
//! (#732), and nobody has tried it with this program. A `VKD3D_CONFIG` of the player's stays, and this is put behind it.
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

const APP_CACHE: &str = "pipeline_library_app_cache";
const SWITCH: &str = "FRUKI_MOTOR_VKD3D_APP_CACHE";

static ASKED: AtomicBool = AtomicBool::new(false);

/// `VKD3D_CONFIG` as it has to be, from what it is. `None`: nothing is asked for.
fn config(wine: bool, switch: Option<&str>, now: &str) -> Option<String> {
    if !wine || !matches!(switch.map(str::trim), Some("1" | "on")) {
        return None;
    }
    let there = now.split([',', ';']).any(|option| option.trim() == APP_CACHE);
    Some(match now.trim() {
        now if there => now.into(),
        "" => APP_CACHE.into(),
        now => format!("{now},{APP_CACHE}"),
    })
}

/// Before the first device of the process: it is read once, then.
pub(super) fn ask() {
    let now = std::env::var("VKD3D_CONFIG").unwrap_or_default();
    let Some(config) = config(crate::panels::on_wine(), std::env::var(SWITCH).ok().as_deref(), &now) else { return };
    // SAFETY: SetEnvironmentVariableW, which other threads may read beside; nobody holds a pointer into the environment.
    unsafe { std::env::set_var("VKD3D_CONFIG", &config) };
    ASKED.store(true, Relaxed);
    tracing::info!("PC renderer: under Wine what the driver compiled is kept with our pipelines (VKD3D_CONFIG={config}), as {SWITCH} asks");
}

/// What is kept of pipelines has what the driver compiled in it, other than before: the two are not taken for each other.
pub(super) fn whole() -> bool {
    ASKED.load(Relaxed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_done_under_wine_alone_if_asked_for_and_the_players_options_stay() {
        for switch in [None, Some("0"), Some("1")] {
            for now in ["", "fault", APP_CACHE] {
                assert_eq!(config(false, switch, now), None, "Windows: {switch:?} {now:?}");
            }
        }
        assert_eq!(config(true, Some("1"), "").as_deref(), Some(APP_CACHE));
        assert_eq!(config(true, Some(" on "), "fault;dxr").as_deref(), Some("fault;dxr,pipeline_library_app_cache"));
        assert_eq!(config(true, Some("1"), "pipeline_library_app_cache,fault").as_deref(), Some("pipeline_library_app_cache,fault"));
        assert_eq!([None, Some(""), Some("0")].map(|switch| config(true, switch, "fault")), [None, None, None]);
    }
}
