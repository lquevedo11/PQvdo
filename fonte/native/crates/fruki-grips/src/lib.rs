//! The vibration of a Steam Controller of 2026 over its dongle: the engine's haptics and the two motors a game speaks of, played by the actuators in
//! its grips, and the vibration of a trigger, played by its touchpads. SDL knows the pad's ordinary rumble alone, and that stops the stream.
//!
//! From SMT's patch for the base (GPL-3.0-or-later). What the reports hold is known from iczero/steam-controller-stuff (MIT) and SDL's driver (zlib).
//!
//! The engine's mixer thread hands its blocks over ([`push`]); a thread of ours, which begins when such a pad is there, makes packets of them.
mod capture;
mod config;
mod dsp;
mod engine;
mod feedback;
mod hid;
mod protocol;
mod ring;
mod runtime;
mod servo;
mod trackpad;

pub use capture::{capturing, push, ready};
pub use feedback::set_generation as set_feedback_generation;
pub use runtime::{Rumble, begin, closed, has_pad, is_one, opened, rumble, stop, trigger_positions};
pub use trackpad::TriggerVibration;
