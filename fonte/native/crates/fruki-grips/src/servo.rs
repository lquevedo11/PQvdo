//! Keeps the buffer between the game's mixer clock and the stream clock as
//! shallow as is safe by trimming the resampling ratio (at most +-0.5 %,
//! imperceptible on an actuator), so the two clocks never drift apart and no
//! packet is ever sent in a burst.
//!
//! The buffer's fill is a sawtooth: the mixer lands 256 frames (or several
//! blocks) at once, each packet takes ~372. What must not reach zero is the
//! headroom (frames buffered beyond what the next packet takes, measured just
//! before it is rendered), so the servo tracks its low point with a floor that
//! drops at once and creeps up at 10 ms/s, and holds that floor at the margin.

pub struct Servo {
    margin: f64,
    floor: f64,
    integral: f64,
    primed: bool,
}

/// Ratio change per ms of error, its integral per ms*second, and the limit.
const KP: f64 = 0.0006;
const KI: f64 = 0.0002;
const LIMIT: f64 = 0.005;
/// Frames per second the floor rises without a lower sample.
const RISE: f64 = 480.0;

impl Servo {
    pub fn new(margin_frames: f64) -> Self {
        Self { margin: margin_frames, floor: margin_frames, integral: 0.0, primed: false }
    }

    pub fn margin(&self) -> f64 {
        self.margin
    }

    pub fn floor(&self) -> f64 {
        self.floor
    }

    /// Forget the floor (the buffer restarts); the learned clock offset in
    /// the integral stays.
    pub fn restart(&mut self) {
        self.primed = false;
    }

    /// Forget everything (a new device).
    pub fn reset(&mut self) {
        self.primed = false;
        self.integral = 0.0;
    }

    /// The headroom before a packet is rendered; `dt` seconds since the last.
    pub fn observe(&mut self, headroom: f64, dt: f64) {
        if !self.primed {
            self.floor = headroom;
            self.primed = true;
        } else {
            self.floor = (self.floor + RISE * dt).min(headroom);
        }
    }

    /// The ratio for the next packet (>1 consumes faster).
    pub fn ratio(&mut self, dt: f64) -> f64 {
        if !self.primed {
            return 1.0;
        }
        let err_ms = (self.floor - self.margin) / 48.0;
        self.integral = (self.integral + KI * err_ms * dt).clamp(-LIMIT, LIMIT);
        1.0 + (KP * err_ms + self.integral).clamp(-LIMIT, LIMIT)
    }
}
