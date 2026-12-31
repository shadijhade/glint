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
            name: t!("Harbor at night"),
            wish: t!("A small harbor at night: ink-blue water, warm windows, one green lamp at the end of the pier"),
        },
        Example {
            name: t!("Grandmother's kitchen"),
            wish: t!("My grandmother's kitchen on a summer morning: blue and white tiles, lemons, a lace curtain"),
        },
        Example {
            name: t!("Neon in the rain"),
            wish: t!("A narrow street in the rain, long after midnight: pink and turquoise neon on wet asphalt"),
        },
        Example {
            name: t!("Station on the moon"),
            wish: t!("A small station on the moon: white panels, thin orange lines, the earth low over the horizon"),
        },
    ]
}
