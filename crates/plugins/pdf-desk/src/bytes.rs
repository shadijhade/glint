//! Bytes, and what is done with them all over: parts of them, and the numbers that they are.

use glint_num::nearest_f64;

/// What stands between two places, as far as that is there.
#[must_use]
pub fn part(bytes: &[u8], from: usize, to: usize) -> &[u8] {
    let to = to.min(bytes.len());
    bytes.get(from.min(to)..to).unwrap_or_default()
}

/// What stands from a place on.
#[must_use]
pub fn rest(bytes: &[u8], from: usize) -> &[u8] {
    bytes.get(from..).unwrap_or_default()
}

/// The number that `length` bytes from `at` on are, the greatest first. Those behind the end don't count.
#[must_use]
pub fn number_at(bytes: &[u8], at: usize, length: usize) -> f64 {
    let own = part(bytes, at, at.saturating_add(length));
    own.iter().fold(0.0, |number, byte| number * 256.0 + f64::from(*byte))
}

/// The same for two bytes.
#[must_use]
pub fn short_at(bytes: &[u8], at: usize) -> usize {
    let own = part(bytes, at, at.saturating_add(2));
    own.iter().fold(0, |number, byte| number * 256 + usize::from(*byte))
}

/// How many bytes there are, as a number.
#[must_use]
pub fn size_of(bytes: &[u8]) -> f64 {
    nearest_f64(bytes.len())
}

/// Where the first of these is from `at` on.
#[must_use]
pub fn find(bytes: &[u8], what: &[u8], at: usize) -> Option<usize> {
    memchr::memmem::find(rest(bytes, at), what).map(|found| at + found)
}

/// Where the first byte of this kind is from `at` on.
#[must_use]
pub fn find_byte(bytes: &[u8], byte: u8, at: usize) -> Option<usize> {
    memchr::memchr(byte, rest(bytes, at)).map(|found| at + found)
}
