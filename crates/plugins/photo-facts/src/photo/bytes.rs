//! Bytes, and what is done with them all over: parts of them, and the numbers that they are.

/// What stands between two places, as far as it is there.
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

/// The number that `length` bytes from `at` on are. The greatest comes first, or last when it `is_little`. Those behind the end
/// don't count.
#[must_use]
pub fn number_at(bytes: &[u8], at: usize, length: usize, is_little: bool) -> u64 {
    let own = part(bytes, at, at.saturating_add(length));
    let add = |number: u64, byte: &u8| number.saturating_mul(256).saturating_add(u64::from(*byte));
    if is_little {
        own.iter().rev().fold(0, add)
    } else {
        own.iter().fold(0, add)
    }
}

/// `number` as `length` bytes, the greatest first, or last when it `is_little`.
#[must_use]
pub fn number_bytes(number: u64, length: usize, is_little: bool) -> Vec<u8> {
    let mut bytes: Vec<u8> = number.to_le_bytes().into_iter().take(length).collect();
    if !is_little {
        bytes.reverse();
    }
    bytes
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
