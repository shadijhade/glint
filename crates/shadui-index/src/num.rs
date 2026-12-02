//! Number conversions that `as` would make silently. Each says what it does with a value that doesn't fit.

use num_traits::ToPrimitive;

// The index is built for 64-bit Windows only, so a `u64` always fits in a `usize`.
const _: () = assert!(usize::BITS == 64, "the index is built for 64-bit targets only");

/// `n` as the nearest `f64`: exact up to 2^53, rounded past it.
#[must_use]
pub fn nearest_f64(n: impl ToPrimitive + Copy) -> f64 {
    n.to_f64().unwrap_or(f64::INFINITY)
}

/// `n` as a `usize`, which always holds it (64 bits wide, checked when this compiles).
#[must_use]
pub fn usize_from_u64(n: u64) -> usize {
    usize::try_from(n).unwrap_or(usize::MAX)
}

/// The size of `T` in bytes as a `u32`, the type Windows takes structure sizes in. A type too big for that doesn't
/// compile.
#[must_use]
pub fn size_u32<T>() -> u32 {
    const { assert!(size_of::<T>() <= u32::MAX as usize, "a Windows structure size is a u32") };
    u32::try_from(size_of::<T>()).unwrap_or(u32::MAX)
}

/// A count or position in the index as a `u32`, which is how the index numbers its records, links and names.
///
/// # Panics
///
/// If `n` is 2^32 or more: the index can't number that many entries, and wrapping around would point into another
/// one.
#[must_use]
pub fn index_u32(n: usize) -> u32 {
    u32::try_from(n).expect("the index holds fewer than 2^32 entries")
}

/// `x` as a `u64`: the fraction is dropped, a value past either end becomes that end, and NaN becomes 0.
#[must_use]
pub fn saturating_u64(x: f64) -> u64 {
    x.to_u64().unwrap_or(if x > 0.0 { u64::MAX } else { 0 })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn floats_drop_the_fraction_and_stop_at_the_ends() {
        assert_eq!(saturating_u64(2.9), 2);
        assert_eq!(saturating_u64(-3.0), 0);
        assert_eq!(saturating_u64(f64::NAN), 0);
        assert_eq!(saturating_u64(1e30), u64::MAX);
    }

    #[test]
    fn sizes_and_positions_fit() {
        assert_eq!(size_u32::<[u16; 260]>(), 520);
        assert_eq!(usize_from_u64(u64::MAX), usize::MAX);
        assert_eq!(index_u32(7), 7);
    }

    #[test]
    #[should_panic(expected = "fewer than 2^32")]
    fn a_position_past_32_bits_stops() {
        let _ = index_u32(1 << 32);
    }
}
