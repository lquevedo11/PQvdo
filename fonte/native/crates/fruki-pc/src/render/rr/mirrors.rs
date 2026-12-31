//! The movements for the pictures in between, where a place shows nothing but what it mirrors.
//!
//! Generators get one movement for each place, and the engine's is that of the surface. A mirror's picture went along with the mirror in every generated
//! picture and was back where it belongs in the next of the engine's: it jumped as the camera went by. With Ray Reconstruction it is known how
//! what is mirrored moves ([`super::motion`]). `shaders/mirror_motion.hlsl` puts that into a copy of the movements that only the generators get, and
//! says which places have it: flat, smooth ones that mirror half of the light and more and have next to no colour of their own, and not those of a surface
//! that mirrors less right beside them, nor glass, nor a mirror that moves itself. A place has one movement, so what mirrors and has a colour too goes on as it did.
use super::super::generate::{self, Inputs};
use super::*;

const PROGRAM: &[u8] = include_bytes!("../../../shaders/mirror_motion.dxil");
const WORDS: usize = 20;

static PASS: Mutex<Option<Pass>> = Mutex::new(None);

/// Whether generators are told of it: not with `FRUKI_MOTOR_REFLECTION_MOTION=0`, which shows whether something seen in a mirror comes from this.
pub(in super::super) fn wanted() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = glass::guides_for(std::env::var("FRUKI_MOTOR_REFLECTION_MOTION").ok().as_deref());
        if !on {
            tracing::info!("frame generation: what is mirrored moves with its mirror (FRUKI_MOTOR_REFLECTION_MOTION)");
        }
        on
    })
}

/// What Ray Reconstruction knows of the picture it made: its guides, how what is mirrored moves, and the camera of the picture before.
pub(in super::super) type Known = (Guides, ID3D12Resource, View);

/// Behind the picture and the copies `inputs` names, all of which are at home: the generators get other movements for the places that only mirror.
/// If that fails they keep the engine's.
pub(in super::super) fn tell(list: &ID3D12GraphicsCommandList7, found: &Found, known: &Known, inputs: &mut Inputs) {
    let depth = found.depth.view_format(0, false, 0).unwrap_or(found.depth.format);
    let glass = found.glass.as_ref().map(|pane| &pane.layer.resource);
    let said = inputs.said;
    let done = generate::other_movements(list, inputs, |device, own, to| record(device, list, own, (&found.depth.resource, DXGI_FORMAT(depth as i32)), (known, &found.view), glass, (said.render, said.vectors_scale), to));
    match done {
        Ok(()) => has("how mirrored light moves, for the pictures in between"),
        Err(why) => _ = lacks::<()>("how mirrored light moves, for the pictures in between", &why),
    }
}

/// Records it into `to`, which programs write now. `own`: the engine's movements. `drawn`: how large the picture is, and what makes pixels of a movement.
#[allow(clippy::too_many_arguments)]
pub(super) fn record(device: &ID3D12Device, list: &ID3D12GraphicsCommandList7, own: Seen, depth: Seen, ((guides, motion, before), now): (&Known, &View), glass: Option<&ID3D12Resource>, drawn: ([u32; 2], [f32; 2]), to: Seen) -> Result<(), String> {
    clock::part("how mirrored light moves in between");
    let mut pass = held(&PASS);
    if pass.is_none() {
        *pass = Some(Pass::new(device, PROGRAM, WORDS as u32, 7, 1)?);
    }
    let ([wide, high], scale) = drawn;
    let [x, y] = scale.map(|v| if v == 0.0 { 1f32 } else { v }.to_bits());
    let [colours, mirrors, faces, _] = guides;
    let mut words = [wide, high, x, y].into_iter().chain(motion::to_before(now, before).into_iter().flatten().map(f32::to_bits));
    let words: [u32; WORDS] = std::array::from_fn(|_| words.next().unwrap_or_default());
    let reads = [
        Some(own),
        Some((motion, motion::FORMAT)),
        Some((colours, FORMATS[0])),
        Some((mirrors, FORMATS[1])),
        Some((faces, FORMATS[2])),
        Some(depth),
        glass.map(|layer| (layer, DXGI_FORMAT_R32G32_UINT)),
    ];
    // SAFETY: a plain question. (All of the texture: what lies beside the picture stays the engine's too.)
    let all = unsafe { to.0.GetDesc() };
    pass.as_mut().ok_or("no program")?.run(device, list, &words, &reads, &[to], [(all.Width as u32).div_ceil(8), all.Height.div_ceil(8)]);
    Ok(())
}

#[cfg(test)]
#[path = "mirrors_tests.rs"]
mod tests;
