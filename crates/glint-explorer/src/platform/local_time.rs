//! This PC's local time, by Windows' own time zone rules.

use windows::Win32::Foundation::SYSTEMTIME;

/// Unix milliseconds as a local calendar time (what JS's `getFullYear()`, `getMonth()` and `getDate()` read). `None`
/// when Windows can't convert it.
#[must_use]
pub fn local_system_time(ms: i64) -> Option<SYSTEMTIME> {
    glint_win::time::local_time(ms).ok()
}
