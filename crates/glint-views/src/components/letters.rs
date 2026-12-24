//! How wide a text is, about: for a table's columns, which get their width before they are drawn.

use crate::kit::prelude::*;
use glint_model::text::is_wide_letter;
use std::collections::HashMap;

/// How wide texts are in a font, by the widths of its letters.
pub(crate) struct Widths<'a> {
    text: &'a TextSystem,
    font: FontId,
    of_letters: HashMap<char, f32>,
}

impl<'a> Widths<'a> {
    /// Those of the font called `family`.
    pub(crate) fn new(family: SharedString, cx: &'a App) -> Self {
        let text = cx.text_system();
        Self {
            text,
            font: text.resolve_font(&font(family)),
            of_letters: HashMap::new(),
        }
    }

    /// How wide the first `most` letters of `text` are together, in parts of the size that they are written in.
    pub(crate) fn of(&mut self, text: &str, most: usize) -> f32 {
        text.chars().take(most).map(|letter| self.of_letter(letter)).sum()
    }

    fn of_letter(&mut self, letter: char) -> f32 {
        // Another font has a Chinese, Japanese or Korean character, which is as wide as it is high in all of them.
        if is_wide_letter(letter) {
            return 1.;
        }
        let (text, font) = (self.text, self.font);
        let measured = || {
            text.advance(font, px(1.), letter)
                .map_or(0.56, |step| f32::from(step.width))
        };
        *self.of_letters.entry(letter).or_insert_with(measured)
    }
}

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
