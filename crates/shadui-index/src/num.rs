//! Number conversions that `as` would make silently. Each says what it does with a value that doesn't fit.

#![forbid(unsafe_code)]

pub(crate) use glint_query::num::{nearest_f64, size_u32, usize_from_u64};

/// A count or position in the index as a `u32`, which is how the index numbers its records, links and names.
///
/// # Panics
///
/// If `n` is 2^32 or more: the index can't number that many entries, and wrapping around would point into another
/// one.
#[must_use]
pub(crate) fn index_u32(n: usize) -> u32 {
    u32::try_from(n).expect("the index holds fewer than 2^32 entries")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positions_fit() {
        assert_eq!(index_u32(7), 7);
    }

    #[test]
    #[should_panic(expected = "fewer than 2^32")]
    fn a_position_past_32_bits_stops() {
        let _ = index_u32(1 << 32);
    }
}
