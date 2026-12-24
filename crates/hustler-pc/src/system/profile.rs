//! What a build made with `-Cprofile-generate` counted (feature `profile`): the compiler makes the usual build again with it, the ways most
//! often taken kept short. The process ends without its runtime's own last steps ([`super::ending::gone`]), so the counts are written here;
//! where to, `LLVM_PROFILE_FILE` says. In any other build this is nothing.
//!
//! The build made with the counts needs the feature too: without it the crate is another one, and the names of its functions, by which the
//! counts are found, are others. `--cfg profile_used` then says that nothing is to be counted.

#[cfg(all(feature = "profile", not(profile_used)))]
unsafe extern "C" {
    fn __llvm_profile_write_file() -> i32;
    fn __llvm_profile_reset_counters();
}

/// The world is there: what the start did does not count. (Said again and again; the third time it is taken, for much is loaded in the first seconds.)
#[inline(always)]
pub(crate) fn begins() {
    #[cfg(all(feature = "profile", not(profile_used)))]
    {
        static TOLD: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        if TOLD.fetch_add(1, std::sync::atomic::Ordering::Relaxed) == 2 {
            // SAFETY: the runtime's own function; what other threads count meanwhile may be lost.
            unsafe { __llvm_profile_reset_counters() };
            tracing::info!("profile: counted from here on");
        }
    }
}

pub(super) fn write() {
    #[cfg(all(feature = "profile", not(profile_used)))]
    {
        // SAFETY: the runtime's own function.
        let failed = unsafe { __llvm_profile_write_file() };
        tracing::info!("profile: {}", if failed == 0 { "written" } else { "could not be written" });
    }
}
