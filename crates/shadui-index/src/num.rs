//! Number conversions that `as` would make silently. Each says what it does with a value that doesn't fit.

#![forbid(unsafe_code)]

pub use glint_query::num::nearest_f64;

// The index is built for 64-bit Windows only, so a `u64` always fits in a `usize`.
const _: () = assert!(usize::BITS == 64, "the index is built for 64-bit targets only");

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

#[cfg(test)]
mod tests {
    use super::*;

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
