//! Number conversions that `From` can't make. Each says what it does with a value that doesn't fit, so a call site
//! doesn't have to.
//!
//! The `saturating_` ones convert the way `as` converts a float: the fraction is dropped, a value past either end
//! becomes that end, and NaN becomes 0. They take anything that widens to an `f64` without loss.

// Glint is built for 64-bit Windows only, so a `u64` always fits in a `usize`.
const _: () = assert!(usize::BITS == 64, "Glint is built for 64-bit targets only");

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

/// `x` as the nearest `f32`. A value past `f32`'s range becomes an infinity.
#[expect(
    clippy::cast_possible_truncation,
    reason = "rounding to the nearest f32 is what this does"
)]
pub fn nearest_f32(x: f64) -> f32 {
    x as f32
}

/// `x` as a `u8`, saturating (see the module's notes).
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "saturating is what this does"
)]
pub fn saturating_u8(x: impl Into<f64>) -> u8 {
    x.into() as u8
}

/// `x` as a `u16`, saturating (see the module's notes).
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "saturating is what this does"
)]
pub fn saturating_u16(x: impl Into<f64>) -> u16 {
    x.into() as u16
}

/// `x` as a `u32`, saturating (see the module's notes).
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "saturating is what this does"
)]
pub fn saturating_u32(x: impl Into<f64>) -> u32 {
    x.into() as u32
}

/// `x` as a `u64`, saturating (see the module's notes).
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "saturating is what this does"
)]
pub fn saturating_u64(x: impl Into<f64>) -> u64 {
    x.into() as u64
}

/// `x` as a `usize`, saturating (see the module's notes).
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "saturating is what this does"
)]
pub fn saturating_usize(x: impl Into<f64>) -> usize {
    x.into() as usize
}

/// `x` as an `i32`, saturating (see the module's notes).
#[expect(clippy::cast_possible_truncation, reason = "saturating is what this does")]
pub fn saturating_i32(x: impl Into<f64>) -> i32 {
    x.into() as i32
}

/// `x` as an `i64`, saturating (see the module's notes).
#[expect(clippy::cast_possible_truncation, reason = "saturating is what this does")]
pub fn saturating_i64(x: impl Into<f64>) -> i64 {
    x.into() as i64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn floats_drop_the_fraction_and_stop_at_the_ends() {
        assert_eq!(saturating_u8(255.9_f32), 255);
        assert_eq!(saturating_u8(256.0), 255);
        assert_eq!(saturating_u8(-3.0), 0);
        assert_eq!(saturating_u16(70_000), u16::MAX);
        assert_eq!(saturating_u32(f64::NAN), 0);
        assert_eq!(saturating_u64(1e30), u64::MAX);
        assert_eq!(saturating_usize(f64::INFINITY), usize::MAX);
        assert_eq!(saturating_i32(-1e12), i32::MIN);
        assert_eq!(saturating_i64(-2.7), -2);
    }

    #[test]
    fn sizes_and_wide_numbers_fit() {
        assert_eq!(size_u32::<u64>(), 8);
        assert_eq!(size_u32::<[u16; 260]>(), 520);
        assert_eq!(usize_from_u64(u64::MAX), usize::MAX);
        assert!(nearest_f32(1e300).is_infinite());
        assert_eq!(nearest_f32(0.5), 0.5);
    }
}
