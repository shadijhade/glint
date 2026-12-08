//! How far a word may be from a name's and still count as a typo of it.

/// How many edits a word of a search for close matches may be from a name's: one from 4 letters, two
/// from 8 (as search engines allow typos); a shorter word must be there as typed.
#[must_use]
pub fn edits(letters: usize) -> u8 {
    match letters {
        0..=3 => 0,
        4..=7 => 1,
        _ => 2,
    }
}

/// Words longer than this aren't matched with typos.
pub const MAX_NEAR: usize = 32;
