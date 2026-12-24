//! How wide a text is, about: for a table's columns, which get their width before there is a window to measure in.

use glint_model::text::is_wide_letter;

/// How many letters wide the first `most` characters of `text` are, in a font that has them all as wide.
pub(crate) fn letters(text: &str, most: usize) -> usize {
    text.chars()
        .take(most)
        .map(|c| if is_wide_letter(c) { 2 } else { 1 })
        .sum()
}

/// About how many rems wide the first `most` characters of a column's name are. Names are in the window's font,
/// larger and heavier than the cells: a Chinese, Japanese or Korean character is as wide as that is high, a letter a
/// good half of it.
pub(crate) fn name_rems(name: &str, most: usize) -> f32 {
    name.chars()
        .take(most)
        .map(|c| if is_wide_letter(c) { 0.9 } else { 0.55 })
        .sum()
}
