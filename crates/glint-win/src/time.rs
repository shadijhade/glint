//! Calendar times by this PC's time zone, and `FILETIME`s as Unix time.

use crate::error::{CallError, Named};
use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime;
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

/// The time now, as a `FILETIME`'s count of 100 ns ticks since 1601.
#[must_use]
pub fn now() -> u64 {
    // SAFETY: the call takes nothing and gives the time by value.
    ticks(unsafe { GetSystemTimeAsFileTime() })
}

/// A `FILETIME`'s count of 100 ns ticks since 1601.
fn ticks(time: FILETIME) -> u64 {
    (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime)
}

/// A `FILETIME`'s count of 100 ns ticks since 1601 as milliseconds since 1970, negative before 1970. `None` for 0,
/// which means no time, and for 2^63 ticks or more, which Windows doesn't take as a time.
#[must_use]
pub fn unix_ms(ticks: u64) -> Option<i64> {
    let ticks = i64::try_from(ticks).ok().filter(|&ticks| ticks > 0)?;
    Some(ticks / 10_000 - UNIX_EPOCH_MS)
}

/// `time` as [`unix_ms`] gives its ticks.
pub(crate) fn file_time_ms(time: FILETIME) -> Option<i64> {
    unix_ms(ticks(time))
}

/// [`unix_ms`], saturating at 0, the start of 1970: no time and every time before 1970 are 0.
#[must_use]
pub fn unix_ms_saturating(ticks: u64) -> i64 {
    unix_ms(ticks).map_or(0, |ms| ms.max(0))
}

/// Unix milliseconds as a calendar time in UTC.
///
/// # Errors
///
/// [`TimeError::OutOfRange`] when the time is before 1601 or too late for a `FILETIME`, and [`TimeError::Call`] when
/// Windows can't convert it.
pub fn utc_time(unix_ms: i64) -> Result<SYSTEMTIME, TimeError> {
    let file_time = file_time(unix_ms).ok_or(TimeError::OutOfRange)?;
    let mut utc = SYSTEMTIME::default();
    // SAFETY: both pointers are to live locals. The call reads the first and writes the second.
    unsafe { FileTimeToSystemTime(&raw const file_time, &raw mut utc) }.named("FileTimeToSystemTime")?;
    Ok(utc)
}

/// Unix milliseconds as a calendar time in this PC's time zone, with its daylight saving rules for that date.
///
/// # Errors
///
/// As [`utc_time`].
pub fn local_time(unix_ms: i64) -> Result<SYSTEMTIME, TimeError> {
    let (utc, mut local) = (utc_time(unix_ms)?, SYSTEMTIME::default());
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

    #[test]
    fn now_is_what_the_standard_library_says() {
        let before = std::time::SystemTime::now();
        let now = unix_ms(now()).expect("a time");
        let since = before.duration_since(std::time::UNIX_EPOCH).expect("after 1970");
        let expected = i64::try_from(since.as_millis()).expect("it fits");
        assert!((now - expected).abs() < 60_000, "{now} and {expected}");
    }

    #[test]
    fn unix_time_starts_at_its_offset_from_1601() {
        assert_eq!(file_time(0).map(ticks), Some(116_444_736_000_000_000));
        assert_eq!(file_time(-UNIX_EPOCH_MS).map(ticks), Some(0));
        assert_eq!(file_time(1).map(ticks), Some(116_444_736_000_010_000));
    }

    /// The start of 1970 as a `FILETIME`'s ticks.
    const UNIX_EPOCH_TICKS: u64 = 116_444_736_000_000_000;

    #[test]
    fn ticks_are_unix_ms_and_no_time_is_none() {
        assert_eq!(unix_ms(0), None, "no time");
        assert_eq!(unix_ms(1), Some(-UNIX_EPOCH_MS), "1601");
        assert_eq!(unix_ms(UNIX_EPOCH_TICKS - 1), Some(-1));
        assert_eq!(unix_ms(UNIX_EPOCH_TICKS), Some(0));
        assert_eq!(
            unix_ms(UNIX_EPOCH_TICKS + 9_999),
            Some(0),
            "less than a millisecond is dropped"
        );
        assert_eq!(unix_ms(UNIX_EPOCH_TICKS + 10_000), Some(1));
        assert_eq!(
            unix_ms(i64::MAX.cast_unsigned()),
            Some(i64::MAX / 10_000 - UNIX_EPOCH_MS)
        );
        assert_eq!(unix_ms(1 << 63), None, "past what Windows takes as a time");
        assert_eq!(unix_ms(u64::MAX), None);
    }

    #[test]
    fn saturating_ticks_are_never_before_1970() {
        for ticks in [0, 1, UNIX_EPOCH_TICKS - 1, 1 << 63, u64::MAX] {
            assert_eq!(unix_ms_saturating(ticks), 0, "{ticks}");
        }
        assert_eq!(unix_ms_saturating(UNIX_EPOCH_TICKS + 10_000), 1);
        assert_eq!(
            unix_ms_saturating(133_617_168_000_000_000),
            1_717_243_200_000,
            "2024-06-01 12:00 UTC"
        );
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
        for utc in [1_700_000_000_000, 1_686_780_800_000] {
            let local = local_time(utc).expect("Windows converts a time from 2023");
            let offset = utc_offset_ms(&local).expect("and back");
            let read_as_utc = file_time_of(&local).expect("the local time's FILETIME");
            let read_as_utc = unix_ms(ticks(read_as_utc)).expect("a time from 2023");
            assert_eq!(read_as_utc - utc, offset);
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
