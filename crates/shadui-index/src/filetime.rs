//! FILETIME, the 100 ns ticks since 1601 that the disk and the index keep, to and from the Unix milliseconds that
//! the protocol and the app use.

/// The FILETIME of the Unix epoch.
const UNIX_EPOCH: i64 = 116_444_736_000_000_000;
/// FILETIME ticks in a millisecond.
const TICKS_PER_MS: i64 = 10_000;

/// The Unix milliseconds of `filetime`, rounded down, or `None` for 0 or less, which holds no time. Rounding down,
/// as glint-win's `time::unix_ms` does, gives a time before 1970 that isn't a whole millisecond the same value in
/// the service and in the app.
#[must_use]
pub(crate) fn to_unix_ms(filetime: i64) -> Option<i64> {
    (filetime > 0).then(|| (filetime - UNIX_EPOCH).div_euclid(TICKS_PER_MS))
}

/// The FILETIME of `ms`, in Unix milliseconds, saturating at `i64::MIN` or `i64::MAX` when it is out of range.
#[must_use]
#[cfg(windows)]
pub(crate) fn from_unix_ms(ms: i64) -> i64 {
    ms.checked_mul(TICKS_PER_MS)
        .and_then(|ticks| ticks.checked_add(UNIX_EPOCH))
        .unwrap_or(if ms < 0 { i64::MIN } else { i64::MAX })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_filetime_of_0_or_less_holds_no_time() {
        for filetime in [0, -1, i64::MIN] {
            assert_eq!(to_unix_ms(filetime), None, "{filetime}");
        }
    }

    #[test]
    fn filetimes_become_unix_ms_rounded_down() {
        assert_eq!(to_unix_ms(UNIX_EPOCH), Some(0));
        assert_eq!(to_unix_ms(133_000_000_000_000_000), Some(1_655_526_400_000));
        assert_eq!(to_unix_ms(UNIX_EPOCH + 9_999), Some(0));
        assert_eq!(to_unix_ms(UNIX_EPOCH - 9_999), Some(-1));
        assert_eq!(to_unix_ms(UNIX_EPOCH - 10_000), Some(-1));
        // The first tick after 1601 began.
        assert_eq!(to_unix_ms(1), Some(-11_644_473_600_000));
        assert_eq!(to_unix_ms(i64::MAX), Some(910_692_730_085_477));
    }

    #[test]
    #[cfg(windows)]
    fn unix_ms_become_filetimes_and_saturate_out_of_range() {
        assert_eq!(from_unix_ms(0), UNIX_EPOCH);
        assert_eq!(from_unix_ms(1_655_526_400_000), 133_000_000_000_000_000);
        assert_eq!(from_unix_ms(-1), UNIX_EPOCH - 10_000);
        assert_eq!(from_unix_ms(-11_644_473_600_000), 0);
        // The last and first times in range, and one past each.
        assert_eq!(from_unix_ms(910_692_730_085_477), 9_223_372_036_854_770_000);
        assert_eq!(from_unix_ms(910_692_730_085_478), i64::MAX);
        assert_eq!(from_unix_ms(i64::MAX), i64::MAX);
        assert_eq!(from_unix_ms(-922_337_203_685_477), -9_106_927_300_854_770_000);
        assert_eq!(from_unix_ms(-922_337_203_685_478), i64::MIN);
        assert_eq!(from_unix_ms(i64::MIN), i64::MIN);
    }
}
