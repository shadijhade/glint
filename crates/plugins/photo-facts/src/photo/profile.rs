//! The name that a color profile (ICC) has for itself.

use super::bytes::{number_at, part, rest};
use super::texts::{all_wide, text_of};
use glint_num::usize_from_u64;
use glint_plugin::letters::trimmed;

/// Behind the head of a profile stand how many parts it has, and then where each of them is.
const PARTS_AT: usize = 128;

/// The most parts that are looked through. Real ones have about twenty.
const MOST_PARTS: usize = 100;

/// What a profile says of itself: "Display P3". It is empty when it says nothing.
#[must_use]
pub fn name_of_profile(profile: &[u8]) -> String {
    let number = |bytes: &[u8], at| usize_from_u64(number_at(bytes, at, 4, false));
    let count = number(profile, PARTS_AT).min(MOST_PARTS);
    let places = (0..count).map(|number| PARTS_AT + 4 + number * 12);
    let Some(at) = places.into_iter().find(|at| part(profile, *at, at + 4) == b"desc") else {
        return String::new();
    };
    let own = rest(profile, number(profile, at + 4));
    // The older kind is in plain letters, and the newer one in several languages, of which the first will do.
    if own.starts_with(b"desc") {
        return text_of(part(own, 12, 12 + number(own, 8)));
    }
    let (length, start) = (number(own, 20), number(own, 24));
    trimmed(&all_wide(part(own, start, start + length), false)).to_owned()
}
