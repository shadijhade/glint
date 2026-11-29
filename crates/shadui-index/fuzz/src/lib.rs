//! What the fuzz targets share.

/// Makes a panic stop the process in a way libFuzzer sees on Windows. Rust's own abort ends a process there with
/// a fail-fast exception that no handler is given, so the input that panicked was never written to `artifacts/`.
/// The C runtime's `abort` raises SIGABRT first, which libFuzzer catches as it does on other systems.
pub fn report_panics() {
    #[cfg(windows)]
    std::panic::set_hook(Box::new(|info| {
        eprintln!("{info}\n{}", std::backtrace::Backtrace::force_capture());
        unsafe extern "C" {
            fn abort() -> !;
        }
        // SAFETY: the C runtime's `abort` takes nothing and does not return.
        unsafe { abort() }
    }));
}

/// A target that hands its input to `shadui_index::fuzzing::$entry`.
#[macro_export]
macro_rules! target {
    ($entry:ident) => {
        libfuzzer_sys::fuzz_target!(init: $crate::report_panics(), |data: &[u8]| {
            shadui_index::fuzzing::$entry(data)
        });
    };
}
