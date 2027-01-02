//! Finds texts by the words that somebody types into a search box.

use glint_plugin::js;
use glint_plugin::letters::{folded, is_space};

/// What somebody pastes into the box can be longer than any text that is searched.
const LONGEST: usize = 1_000;

/// Looks for words, whatever their capitals are.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Finder {
    words: Vec<String>,
}

impl Finder {
    /// That for the `words` that somebody typed.
    #[must_use]
    pub fn of(words: &str) -> Self {
        let words = js::first(words, LONGEST)
            .split(is_space)
            .filter(|word| !word.is_empty());
        Self {
            words: words.map(folded).collect(),
        }
    }

    /// Whether all the words stand somewhere in the `texts` of a thing.
    #[must_use]
    pub fn finds<'a>(&self, texts: impl IntoIterator<Item = &'a str>) -> bool {
        if self.words.is_empty() {
            return true;
        }
        let texts: Vec<String> = texts.into_iter().map(folded).collect();
        self.words
            .iter()
            .all(|word| texts.iter().any(|text| text.contains(word.as_str())))
    }
}
