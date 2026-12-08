//! The float conversions the filter values need, which `as` would make silently.

use num_traits::ToPrimitive;

/// `n` as the nearest `f64`: exact up to 2^53, rounded past it.
#[must_use]
pub fn nearest_f64(n: impl ToPrimitive + Copy) -> f64 {
    n.to_f64().unwrap_or(f64::INFINITY)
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
}
