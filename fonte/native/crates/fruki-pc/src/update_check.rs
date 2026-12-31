//! the base asks its site here, once at the start, whether a newer release is out (its `update_check.rs`, GPL-3.0-or-later). This version does not:
//! Fruki's launcher brings its new versions, and nothing is asked of the base's site, with or without `FRUKI_MOTOR_UPDATE_CHECK=0`.

/// Once, at the start: the log says that nothing is asked.
pub(crate) fn start() {
    let build = option_env!("FRUKI_MOTOR_BUILD_ID").unwrap_or("dev").trim();
    // (The switch is still read, as the list of switches says: it has nothing left to turn off.)
    let off = std::env::var("FRUKI_MOTOR_UPDATE_CHECK").is_ok_and(|v| v.trim() == "0");
    tracing::info!("update check: none for {build}{}: Fruki's launcher brings new versions", if off { " (FRUKI_MOTOR_UPDATE_CHECK=0)" } else { "" });
}
