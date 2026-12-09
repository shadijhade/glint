//! Number conversions that `From` can't make, for every Glint crate that needs one, the service and glint-win
//! included. Each says what it does with a value that doesn't fit, so call sites don't have to.
//!
//! The `saturating_` functions convert a float as `as` does. The fraction is dropped, a value past either end
//! becomes that end, and NaN becomes 0. They accept anything that widens to an `f64` without loss.

#![forbid(unsafe_code)]
#![warn(missing_docs)]
// A test panics when it fails. clippy.toml's check-private-items also makes missing_panics_doc ask every test
// function for a section saying so.
#![cfg_attr(test, expect(clippy::missing_panics_doc, reason = "tests panic when they fail"))]

use num_traits::{Bounded, FromPrimitive, ToPrimitive};

// Glint is built for 64-bit Windows only, so a `u64` always fits in a `usize`.
const _: () = assert!(usize::BITS == 64, "Glint is built for 64-bit targets only");

/// `n` as a `usize`, which always holds it (64 bits wide, checked when this compiles).
#[must_use]
pub fn usize_from_u64(n: u64) -> usize {
    usize::try_from(n).unwrap_or(usize::MAX)
}

/// The size of `T` in bytes as a `u32`, the type Windows takes structure sizes in. A larger type fails to
/// compile.
#[must_use]
pub fn size_u32<T>() -> u32 {
    const { assert!(size_of::<T>() <= u32::MAX as usize, "a Windows structure size is a u32") };
    u32::try_from(size_of::<T>()).unwrap_or(u32::MAX)
}

/// `x` as the nearest `f32`. An integer is exact up to 2^24 and rounded beyond. A float outside `f32`'s range
/// becomes the infinity of its sign.
#[must_use]
pub fn nearest_f32(x: impl ToPrimitive + Copy) -> f32 {
    x.to_f32().unwrap_or_else(|| {
        if x.to_f64().is_some_and(f64::is_sign_negative) {
            f32::NEG_INFINITY
        } else {
            f32::INFINITY
        }
    })
}

/// `n` as the nearest `f64`: exact up to 2^53, rounded past it.
#[must_use]
pub fn nearest_f64(n: impl ToPrimitive + Copy) -> f64 {
    n.to_f64().unwrap_or(f64::INFINITY)
}

/// `x` as a `T`, saturating (see the crate's notes).
fn saturate<T: FromPrimitive + Bounded + Default>(x: f64) -> T {
    T::from_f64(x).unwrap_or_else(|| {
        if x > 0.0 {
            T::max_value()
        } else if x < 0.0 {
            T::min_value()
        } else {
            T::default()
        }
    })
}

/// `x` as a `u8`, saturating (see the crate's notes).
#[must_use]
pub fn saturating_u8(x: impl Into<f64>) -> u8 {
    saturate(x.into())
}

/// `x` as a `u16`, saturating (see the crate's notes).
#[must_use]
pub fn saturating_u16(x: impl Into<f64>) -> u16 {
    saturate(x.into())
}

/// `x` as a `u32`, saturating (see the crate's notes).
#[must_use]
pub fn saturating_u32(x: impl Into<f64>) -> u32 {
    saturate(x.into())
}

/// `x` as a `u64`, saturating (see the crate's notes).
#[must_use]
pub fn saturating_u64(x: impl Into<f64>) -> u64 {
    saturate(x.into())
}

/// `x` as a `usize`, saturating (see the crate's notes).
#[must_use]
pub fn saturating_usize(x: impl Into<f64>) -> usize {
    saturate(x.into())
}

/// `x` as an `i32`, saturating (see the crate's notes).
#[must_use]
pub fn saturating_i32(x: impl Into<f64>) -> i32 {
    saturate(x.into())
}

/// `x` as an `i64`, saturating (see the crate's notes).
#[must_use]
pub fn saturating_i64(x: impl Into<f64>) -> i64 {
    saturate(x.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn floats_drop_the_fraction_and_stop_at_the_ends() {
        assert_eq!(saturating_u8(255.9f32), 255);
        assert_eq!(saturating_u8(256.0), 255);
        assert_eq!(saturating_u8(-3.0), 0);
        assert_eq!(saturating_u8(-0.5), 0);
        assert_eq!(saturating_u16(70_000), u16::MAX);
        assert_eq!(saturating_u32(f64::NAN), 0);
        assert_eq!(saturating_u64(1e30), u64::MAX);
        assert_eq!(saturating_usize(f64::INFINITY), usize::MAX);
        assert_eq!(saturating_i32(-1e12), i32::MIN);
        assert_eq!(saturating_i32(f64::NAN), 0);
        assert_eq!(saturating_i64(-2.7), -2);
    }

    #[test]
    fn sizes_and_wide_numbers_fit() {
        assert_eq!(size_u32::<u64>(), 8);
        assert_eq!(size_u32::<[u16; 260]>(), 520);
        assert_eq!(usize_from_u64(u64::MAX), usize::MAX);
    }

    #[test]
    fn floats_come_out_nearest() {
        assert!(nearest_f32(1e300).is_infinite());
        assert!(nearest_f32(-1e300).is_sign_negative());
        assert_eq!(nearest_f32(0.5f64), 0.5);
        assert_eq!(nearest_f32(16_777_217u32), 16_777_216.0);
        assert_eq!(nearest_f64(9_007_199_254_740_993u64), 9_007_199_254_740_992.0);
        assert_eq!(nearest_f64(-3i64), -3.0);
    }
}
