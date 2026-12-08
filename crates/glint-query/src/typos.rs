//! How many edits still count as a typo.

/// How many edits a search word may differ from a name's word in a close-match search. One edit from 4 letters
/// and two from 8, as search engines allow. A shorter word must match as typed.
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
