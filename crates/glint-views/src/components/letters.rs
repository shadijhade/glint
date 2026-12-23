//! How wide a text is, about: for a table's columns, which get their width before there is a window to measure in.

/// How many letters wide the first `most` characters of `text` are, in a font that has them all as wide.
pub(crate) fn letters(text: &str, most: usize) -> usize {
    text.chars().take(most).map(|c| if is_wide(c) { 2 } else { 1 }).sum()
}

/// About how many rems wide the first `most` characters of a column's name are. Names are in the window's font,
/// larger and heavier than the cells: a Chinese, Japanese or Korean character is as wide as that is high, a letter a
/// good half of it.
pub(crate) fn name_rems(name: &str, most: usize) -> f32 {
    name.chars()
        .take(most)
        .map(|c| if is_wide(c) { 0.9 } else { 0.55 })
        .sum()
}

/// Whether `c` is as wide as two letters in a font that has all letters as wide: a Chinese, Japanese or Korean
/// character.
fn is_wide(c: char) -> bool {
    matches!(c,
        '\u{1100}'..='\u{115F}' | '\u{2E80}'..='\u{A4CF}' | '\u{AC00}'..='\u{D7A3}' | '\u{F900}'..='\u{FAFF}'
        | '\u{FE30}'..='\u{FE6F}' | '\u{FF00}'..='\u{FF60}' | '\u{FFE0}'..='\u{FFE6}'
        | '\u{20000}'..='\u{3FFFD}')
}
