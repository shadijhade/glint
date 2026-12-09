//! Calendar times by this PC's time zone.

use crate::error::{CallError, Named};
use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows::Win32::System::Time::{
    FileTimeToSystemTime, SystemTimeToFileTime, SystemTimeToTzSpecificLocalTime, TzSpecificLocalTimeToSystemTime,
};

/// Milliseconds from 1601-01-01, where a `FILETIME` starts, to 1970-01-01, where Unix time starts.
const UNIX_EPOCH_MS: i64 = 11_644_473_600_000;

/// Why a time couldn't be converted.
#[derive(Debug, thiserror::Error)]
pub enum TimeError {
    /// The time is before 1601, or too late for a `FILETIME`.
    #[error("the time is outside the range of a FILETIME")]
    OutOfRange,
    /// A call to Windows failed.
    #[error(transparent)]
    Call(#[from] CallError),
}

/// Unix milliseconds as a calendar time in this PC's time zone, with its daylight saving rules for that date.
///
/// # Errors
///
/// [`TimeError::OutOfRange`] when the time is before 1601 or too late for a `FILETIME`, and [`TimeError::Call`] when
/// Windows can't convert it.
pub fn local_time(unix_ms: i64) -> Result<SYSTEMTIME, TimeError> {
    let file_time = file_time(unix_ms).ok_or(TimeError::OutOfRange)?;
    let (mut utc, mut local) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    // SAFETY: both pointers are to live locals. The call reads the first and writes the second.
    unsafe { FileTimeToSystemTime(&raw const file_time, &raw mut utc) }.named("FileTimeToSystemTime")?;
    // SAFETY: both pointers are to live locals. The call reads the first and writes the second.
    unsafe { SystemTimeToTzSpecificLocalTime(None, &raw const utc, &raw mut local) }
        .named("SystemTimeToTzSpecificLocalTime")?;
    Ok(local)
}

/// How far ahead of UTC this PC's clock is at the calendar time `local` in its time zone, in milliseconds, which is
/// negative west of Greenwich.
///
/// # Errors
///
/// When Windows can't convert the time, as for a date before 1601.
pub fn utc_offset_ms(local: &SYSTEMTIME) -> Result<i64, CallError> {
    let mut utc = SYSTEMTIME::default();
    // SAFETY: both pointers are to live values. The call reads the first and writes the second.
    unsafe { TzSpecificLocalTimeToSystemTime(None, local, &raw mut utc) }.named("TzSpecificLocalTimeToSystemTime")?;
    let ticks = |time: FILETIME| (i64::from(time.dwHighDateTime) << 32) | i64::from(time.dwLowDateTime);
    Ok((ticks(file_time_of(local)?) - ticks(file_time_of(&utc)?)) / 10_000)
}

/// The calendar time `time` as a `FILETIME`, read as UTC.
///
/// # Errors
///
/// When Windows can't convert it, as for a date before 1601.
fn file_time_of(time: &SYSTEMTIME) -> Result<FILETIME, CallError> {
    let mut file_time = FILETIME::default();
    // SAFETY: both pointers are to live values. The call reads the first and writes the second.
    unsafe { SystemTimeToFileTime(time, &raw mut file_time) }.named("SystemTimeToFileTime")?;
    Ok(file_time)
}

/// Unix milliseconds as a `FILETIME`, which counts 100 ns intervals from 1601-01-01 UTC. `None` when it doesn't fit.
fn file_time(unix_ms: i64) -> Option<FILETIME> {
    let ticks = u64::try_from(unix_ms.checked_add(UNIX_EPOCH_MS)?)
        .ok()?
        .checked_mul(10_000)?;
    Some(FILETIME {
        dwLowDateTime: u32::try_from(ticks & 0xFFFF_FFFF).ok()?,
        dwHighDateTime: u32::try_from(ticks >> 32).ok()?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ticks(time: FILETIME) -> u64 {
        (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime)
    }

    #[test]
    fn unix_time_starts_at_its_offset_from_1601() {
        assert_eq!(file_time(0).map(ticks), Some(116_444_736_000_000_000));
        assert_eq!(file_time(-UNIX_EPOCH_MS).map(ticks), Some(0));
        assert_eq!(file_time(1).map(ticks), Some(116_444_736_000_010_000));
    }

    #[test]
    fn times_a_filetime_cant_hold_are_out_of_range() {
        for unix_ms in [-UNIX_EPOCH_MS - 1, i64::MIN, i64::MAX, i64::MAX - UNIX_EPOCH_MS] {
            assert!(matches!(local_time(unix_ms), Err(TimeError::OutOfRange)), "{unix_ms}");
        }
    }

    #[test]
    fn a_filetime_past_what_windows_converts_is_a_failed_call() {
        // Over 2^63 ticks, which FileTimeToSystemTime refuses.
        let error = local_time(1_000_000_000_000_000);
        assert!(matches!(error, Err(TimeError::Call(_))), "{error:?}");
    }

    #[test]
    fn the_offset_at_a_local_time_is_what_local_time_added() {
        // 2023-11-14 and 2023-06-14, 22:13:20 UTC: one in each half of the year, away from daylight saving changes.
        for unix_ms in [1_700_000_000_000, 1_686_780_800_000] {
            let local = local_time(unix_ms).expect("Windows converts a time from 2023");
            let offset = utc_offset_ms(&local).expect("and back");
            let read_as_utc = file_time_of(&local).expect("the local time's FILETIME");
            let read_as_utc = i64::try_from(ticks(read_as_utc) / 10_000).expect("a time from 2023") - UNIX_EPOCH_MS;
            assert_eq!(read_as_utc - unix_ms, offset);
        }
        let before_1601 = SYSTEMTIME {
            wYear: 1500,
            wMonth: 1,
            wDay: 1,
            ..Default::default()
        };
        assert!(utc_offset_ms(&before_1601).is_err());
    }

    #[test]
    fn local_time_moves_the_hour_and_keeps_the_seconds() {
        // 2023-11-14 22:13:20.123 UTC. Every time zone's offset is whole minutes.
        let local = local_time(1_700_000_000_123).expect("Windows converts a time from 2023");
        assert_eq!((local.wSecond, local.wMilliseconds), (20, 123));
        assert_eq!((local.wYear, local.wMonth), (2023, 11));
        assert!((14..=15).contains(&local.wDay), "{}", local.wDay);
    }
}
