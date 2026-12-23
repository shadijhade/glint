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

use num_traits::{Bounded, FromPrimitive};

// Glint is built for 64-bit Windows only, so a `u64` always fits in a `usize`.
const _: () = assert!(usize::BITS == 64, "Glint is built for 64-bit targets only");

/// `n` as a `usize`, which always holds it (64 bits wide, checked when this compiles).
#[must_use]
#[expect(
    clippy::cast_possible_truncation,
    reason = "a usize is 64 bits wide, which the assert above checks when this compiles"
)]
pub fn usize_from_u64(n: u64) -> usize {
    n as usize
}

/// The size of `T` in bytes as a `u32`, the type Windows takes structure sizes in. A larger type fails to
/// compile.
#[must_use]
#[expect(
    clippy::cast_possible_truncation,
    reason = "the assert in the function keeps the size within a u32 when it compiles"
)]
pub fn size_u32<T>() -> u32 {
    const { assert!(size_of::<T>() <= u32::MAX as usize, "a Windows structure size is a u32") };
    size_of::<T>() as u32
}

/// `x` as the nearest `f32`. An integer is exact up to 2^24 and rounded beyond. A float outside `f32`'s range
/// becomes the infinity of its sign.
#[must_use]
pub fn nearest_f32(x: impl Nearest) -> f32 {
    x.nearest_f32()
}

/// `x` as the nearest `f64`: exact up to 2^53, rounded past it.
#[must_use]
pub fn nearest_f64(x: impl Nearest) -> f64 {
    x.nearest_f64()
}

/// A primitive number, which always has a nearest `f32` and `f64`: Rust rounds an integer to the nearest float, ties
/// to even, and an `f64` past `f32`'s range to the infinity of its sign. Only this crate implements it.
pub trait Nearest: Copy + sealed::Sealed {
    /// `self` as the nearest `f32`.
    fn nearest_f32(self) -> f32;
    /// `self` as the nearest `f64`.
    fn nearest_f64(self) -> f64;
}

mod sealed {
    /// Keeps [`Nearest`](super::Nearest) to the primitive numbers.
    pub trait Sealed {}
}

/// Numbers that both floats hold exactly.
macro_rules! exact {
    ($($t:ty),*) => {$(
        impl sealed::Sealed for $t {}
        impl Nearest for $t {
            fn nearest_f32(self) -> f32 {
                f32::from(self)
            }
            fn nearest_f64(self) -> f64 {
                f64::from(self)
            }
        }
    )*};
}

/// Numbers an `f64` holds exactly and an `f32` may round.
macro_rules! exact_in_f64 {
    ($($t:ty),*) => {$(
        impl sealed::Sealed for $t {}
        impl Nearest for $t {
            #[expect(clippy::cast_precision_loss, reason = "the nearest f32 is what is asked for")]
            fn nearest_f32(self) -> f32 {
                self as f32
            }
            fn nearest_f64(self) -> f64 {
                f64::from(self)
            }
        }
    )*};
}

/// Numbers both floats may round.
macro_rules! rounded {
    ($($t:ty),*) => {$(
        impl sealed::Sealed for $t {}
        impl Nearest for $t {
            #[expect(clippy::cast_precision_loss, reason = "the nearest f32 is what is asked for")]
            fn nearest_f32(self) -> f32 {
                self as f32
            }
            #[expect(clippy::cast_precision_loss, reason = "the nearest f64 is what is asked for")]
            fn nearest_f64(self) -> f64 {
                self as f64
            }
        }
    )*};
}

exact!(u8, u16, i8, i16);
exact_in_f64!(u32, i32);
rounded!(u64, i64, u128, i128, usize, isize);

impl sealed::Sealed for f32 {}
impl Nearest for f32 {
    fn nearest_f32(self) -> f32 {
        self
    }
    fn nearest_f64(self) -> f64 {
        f64::from(self)
    }
}

impl sealed::Sealed for f64 {}
impl Nearest for f64 {
    #[expect(
        clippy::cast_possible_truncation,
        reason = "the nearest f32, or the infinity of its sign, is what is asked for"
    )]
    fn nearest_f32(self) -> f32 {
        self as f32
    }
    fn nearest_f64(self) -> f64 {
        self
    }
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

/// `x` as an `i16`, saturating (see the crate's notes).
#[must_use]
pub fn saturating_i16(x: impl Into<f64>) -> i16 {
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
        assert_eq!(saturating_i16(-70_000), i16::MIN);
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
        assert_eq!(nearest_f32(1e300), f32::INFINITY);
        assert_eq!(nearest_f32(-1e300), f32::NEG_INFINITY);
        assert!(nearest_f32(f64::NAN).is_nan());
        assert_eq!(nearest_f32(u128::MAX), f32::INFINITY, "2^128 is past f32's range");
        assert_eq!(nearest_f64(i64::MIN), -(2f64.powi(63)));
        assert_eq!(nearest_f32(u8::MAX), 255.0);
        assert_eq!(nearest_f64(-7i8), -7.0);
        assert_eq!(nearest_f32(16_777_217i32), 16_777_216.0, "ties go to even");
        assert_eq!(nearest_f64(usize::MAX), 2f64.powi(64));
        assert_eq!(nearest_f32(0.5f64), 0.5);
        assert_eq!(nearest_f32(16_777_217u32), 16_777_216.0);
        assert_eq!(nearest_f64(9_007_199_254_740_993u64), 9_007_199_254_740_992.0);
        assert_eq!(nearest_f64(-3i64), -3.0);
    }
}
