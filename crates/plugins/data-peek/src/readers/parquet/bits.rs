//! Numbers that take only as many bits as they need, one right behind the other. The lowest bits come first.

use crate::data::broken::broken;
use glint_plugin::fault::Done;

/// Up to 64 bits that begin so many bits behind the beginning. What isn't there is 0.
#[must_use]
pub fn bits_at(bytes: &[u8], from: usize, width: u32) -> u64 {
    let (at, shift) = (from / 8, from % 8);
    let rest = bytes.get(at..).unwrap_or_default();
    let eight = rest.first_chunk::<8>().map_or_else(
        || {
            let mut eight = [0; 8];
            eight.iter_mut().zip(rest).for_each(|(to, from)| *to = *from);
            u64::from_le_bytes(eight)
        },
        |eight| u64::from_le_bytes(*eight),
    );
    let low = eight >> shift;
    // Where they don't begin with a byte, the last ones can stand in a ninth.
    let bits = if shift == 0 {
        low
    } else {
        low | (u64::from(rest.get(8).copied().unwrap_or(0)) << (64 - shift))
    };
    if width >= 64 { bits } else { bits & ((1 << width) - 1) }
}

/// A number in groups of seven bits, and where it ends. All of its bytes but the last one are above 127.
pub fn groups_at(bytes: &[u8], at: usize) -> Done<(u64, usize)> {
    let mut number = 0_u64;
    let mut shift = 0;
    for (place, byte) in bytes.iter().enumerate().skip(at) {
        number |= u64::from(byte & 127).checked_shl(shift).unwrap_or(0);
        if *byte < 128 {
            return Ok((number, place + 1));
        }
        shift += 7;
    }
    Err(broken())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_have_any_number_of_bits() {
        let bytes: Vec<u8> = (1..=12).map(|at| at * 21).collect();
        let bit = |at: usize| u64::from((bytes.get(at / 8).copied().unwrap_or(0) >> (at % 8)) & 1);
        for from in 0..100 {
            for width in 0..=64 {
                let slow = (0..width).fold(0, |number, at| number | (bit(from + at as usize) << at));
                assert_eq!(bits_at(&bytes, from, width), slow, "{from}, {width}");
            }
        }
    }

    #[test]
    fn groups_of_seven_bits_are_a_number() {
        assert_eq!(groups_at(&[9, 0xac, 2], 1), Ok((300, 3)));
        assert_eq!(groups_at(&[&[0xff; 9][..], &[1]].concat(), 0), Ok((u64::MAX, 10)));
        assert!(groups_at(&[0x80], 0).is_err() && groups_at(&[], 0).is_err() && groups_at(&[1], 9).is_err());
    }
}
