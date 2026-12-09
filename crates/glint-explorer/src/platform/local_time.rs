//! This PC's local time, by Windows' own time zone rules.

use windows::Win32::Foundation::SYSTEMTIME;

/// Unix milliseconds as this PC's local calendar time: the date and time Windows shows for that moment. `None` when
/// Windows can't convert it.
#[must_use]
pub fn local_system_time(ms: i64) -> Option<SYSTEMTIME> {
    glint_win::time::local_time(ms).ok()
}
