//! Number conversions that `as` would make silently. Each says what it does with a value that doesn't fit.

// The index is built for 64-bit Windows only, so a `u64` always fits in a `usize`.
const _: () = assert!(usize::BITS == 64, "the index is built for 64-bit targets only");

/// `n` as a `usize`, which always holds it (64 bits wide, checked when this compiles).
#[expect(clippy::cast_possible_truncation, reason = "usize is 64 bits wide, checked above")]
pub const fn usize_from_u64(n: u64) -> usize {
    n as usize
}

/// The size of `T` in bytes as a `u32`, the type Windows takes structure sizes in. A type too big for that doesn't
/// compile.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the assertion stops a size that doesn't fit"
)]
pub const fn size_u32<T>() -> u32 {
    const { assert!(size_of::<T>() <= u32::MAX as usize) };
    size_of::<T>() as u32
}

/// A count or position in the index as a `u32`, which is how the index numbers its records, links and names.
/// More than that is past what it can hold, so this stops instead of wrapping around into another entry.
pub fn index_u32(n: usize) -> u32 {
    u32::try_from(n).expect("the index holds fewer than 2^32 entries")
}

/// `x` as a `u64`: the fraction is dropped, a value past either end becomes that end, and NaN becomes 0.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "saturating is what this does"
)]
pub fn saturating_u64(x: f64) -> u64 {
    x as u64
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
        index_u32(1 << 32);
    }
}
