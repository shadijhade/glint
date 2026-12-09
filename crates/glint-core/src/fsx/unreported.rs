//! The one way to drop a file-system failure without reporting it, with the reason in the call.

use std::fmt::Display;

/// Why a file-system failure is left out of what Glint reports.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unreported {
    /// The step that follows fails, and is reported, when this one did.
    NextStepReports,
    /// It only tidies files of Glint's own that nothing reads again.
    Scratch,
    /// It only keeps a cache, which is made again when it is missing.
    Cache,
    /// It only changes how a folder of Glint's own is shown, and nothing depends on that.
    Cosmetic,
    /// The report would go through the file that failed, as with the crash log.
    NowhereToReport,
}

/// Drops the failure of `result` for the reason `why` names. A debug build prints it.
pub fn unreported<T, E: Display>(result: Result<T, E>, why: Unreported) {
    if cfg!(debug_assertions)
        && let Err(e) = result
    {
        eprintln!("glint: not reported ({why:?}): {e}");
    }
}
