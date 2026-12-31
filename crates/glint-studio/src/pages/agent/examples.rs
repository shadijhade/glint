//! What one could ask an agent for. A press writes the words into the field, where they can be changed. In each language
//! these are ideas of its own, and no translations.

use crate::t;

/// A wish, and what it is called on its button.
#[derive(Clone)]
pub struct Example {
    /// What it is called.
    pub name: String,
    /// What it says.
    pub wish: String,
}

/// A few of them.
#[must_use]
pub fn examples() -> [Example; 4] {
    [
        Example {
            // For translators: an idea for a look, of your own if another one is nearer to people who speak your language.
            name: t!("Harbor at night"),
            // For translators: the words that ask for it, for the idea of the name before.
            wish: t!("A small harbor at night: ink-blue water, warm windows, one green lamp at the end of the pier"),
        },
        Example {
            // For translators: an idea for a look, of your own if another one is nearer to people who speak your language.
            name: t!("Grandmother's kitchen"),
            // For translators: the words that ask for it, for the idea of the name before.
            wish: t!("My grandmother's kitchen on a summer morning: blue and white tiles, lemons, a lace curtain"),
        },
        Example {
            // For translators: an idea for a look, of your own if another one is nearer to people who speak your language.
            name: t!("Neon in the rain"),
            // For translators: the words that ask for it, for the idea of the name before.
            wish: t!("A narrow street in the rain, long after midnight: pink and turquoise neon on wet asphalt"),
        },
        Example {
            // For translators: an idea for a look, of your own if another one is nearer to people who speak your language.
            name: t!("Station on the moon"),
            // For translators: the words that ask for it, for the idea of the name before.
            wish: t!("A small station on the moon: white panels, thin orange lines, the earth low over the horizon"),
        },
    ]
}
