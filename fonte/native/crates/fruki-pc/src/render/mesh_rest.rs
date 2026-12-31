//! No mesh pipeline stays in place behind its draws, by itself on Intel's cards alone (`FRUKI_MOTOR_MESH_REST`: `0` or `1`).
//!
//! An Arc B580 stopped (`DXGI_ERROR_DEVICE_HUNG`) where a mesh pipeline was still in place while copies, clears, dispatches, barriers or the end of
//! the list were recorded behind it. So a plain pipeline, a vertex program of ours that nothing is ever drawn with, takes its place before any of
//! those, and the mesh pipeline comes back before its next draw, behind that draw's barriers: the layouts', and those that have draws wait for each
//! other ([`super::super::drain`], [`super::super::spared`]). Mesh draws in a row with nothing between them keep theirs. The picture is the same. On
//! other cards there is no plain pipeline, and every list is as it was.
//!
//! It takes room in a list: [`super::list_cut`] ends lists in time.
//!
//! After OreoFR (Mandy), GPL-3.0-or-later.
use super::super::desc::Stage;
use super::*;

fn wanted(said: Option<&str>) -> bool {
    match said.map(str::trim) {
        Some("0") => false,
        Some("1") => true,
        _ => super::super::card::is_intel(),
    }
}

#[cfg(test)]
thread_local! {
    /// What the switch says on this thread (tests).
    pub(super) static TEST: std::cell::Cell<Option<&'static str>> = const { std::cell::Cell::new(None) };
}

/// The plain pipeline; `None` where mesh pipelines may stay, or if it cannot be made (the log says so).
pub(super) fn pipeline(device: &ID3D12Device) -> Option<ID3D12PipelineState> {
    let said = std::env::var("FRUKI_MOTOR_MESH_REST").ok();
    let said = said.as_deref();
    #[cfg(test)]
    let said = TEST.get().or(said);
    if !wanted(said) {
        return None;
    }
    match super::super::screen::draws_nothing(device) {
        Ok(made) => {
            tracing::info!("PC renderer: no mesh pipeline stays in place behind its draws (FRUKI_MOTOR_MESH_REST=0: they do)");
            Some(made)
        }
        Err(why) => {
            tracing::warn!("PC renderer: mesh pipelines stay in place behind their draws: {why}");
            None
        }
    }
}

impl Recorder {
    /// Something other than a draw is recorded next, or the list ends: the plain pipeline takes the place of a mesh pipeline, if one is there.
    #[inline]
    pub(super) fn rest(&mut self) {
        if self.mesh
            && let (Some(plain), Some(open)) = (&self.r.mesh_rest, &self.open)
        {
            // SAFETY: a list that is being recorded, a pipeline that lives as long as the renderer.
            unsafe { open.list.SetPipelineState(plain) };
            (self.mesh, self.state) = (false, 0);
        }
    }

    /// Whether the pipeline of a draw is put in place right before it ([`Self::set_mesh`]), and not with its arguments.
    #[inline]
    pub(super) fn sets_later(&self, made: &Made) -> bool {
        self.r.mesh_rest.is_some() && made.plan.stages.iter().any(|s| s.stage == Stage::Mesh)
    }

    /// Right before a draw, behind everything that goes into the list for it: puts a mesh pipeline in place that must not stand in front of that.
    #[inline]
    pub(super) fn set_mesh(&mut self, list: &ID3D12GraphicsCommandList7, made: &Made) {
        if self.sets_later(made)
            && let Some(state) = made.state()
            && self.state != state.as_raw() as usize
        {
            (self.state, self.mesh) = (state.as_raw() as usize, true);
            self.units += MESH - DRAW;
            made.set(list);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_there_on_intels_cards_or_if_asked_for() {
        use super::super::super::card::{Intel, TEST_INTEL};
        let said = || [None, Some(""), Some("0"), Some(" 1 ")].map(wanted);
        assert_eq!(said(), [false, false, false, true]);
        TEST_INTEL.set(Some(Intel::Second));
        assert_eq!(said(), [true, true, false, true]);
        TEST_INTEL.set(None);
    }
}
