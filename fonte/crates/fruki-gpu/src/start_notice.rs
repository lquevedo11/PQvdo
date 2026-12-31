//! Lines the start adds to the notice at the top of the picture for the first
//! 30 seconds of a run (`overlay::display`), above frame generation's lines
//! (the base's start notice, F3's part left out until now).

use std::sync::Mutex;

static LINES: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Adds `lines` to the start's notice. Call before the title's first frame is
/// shown: the notice is put together once, then.
pub fn add(lines: &[&str]) {
    LINES.lock().unwrap_or_else(|e| e.into_inner()).extend(lines.iter().map(|l| (*l).to_owned()));
}

/// What [`add`] was given, in order.
pub(crate) fn lines() -> Vec<String> {
    LINES.lock().unwrap_or_else(|e| e.into_inner()).clone()
}
