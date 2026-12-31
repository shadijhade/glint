//! What an agent can read about themes, by topics: each is short enough to be read at once.

pub mod colors;
pub mod drawing;
pub mod example;
pub mod figures;
pub mod frames;
pub mod icons;
pub mod living;
pub mod masterpiece;
pub mod options;
pub mod railway;
pub mod start;
pub mod station;
pub mod steps;
pub mod stickers;
#[cfg(test)]
mod tests;

use self::colors::colors;
use self::drawing::DRAWING;
use self::example::{example, night};
use self::figures::FIGURES;
use self::frames::frames;
use self::icons::icons;
use self::living::living;
use self::masterpiece::masterpiece;
use self::options::options;
use self::start::START;
use self::stickers::stickers;
use crate::making::options::is_before;

/// A topic: what it is called, when it is to be read, and what it says.
pub struct Topic {
    /// What it is called.
    pub name: &'static str,
    /// When it is to be read.
    pub when: &'static str,
    text: fn() -> String,
}

impl Topic {
    /// What it says.
    #[must_use]
    pub fn text(&self) -> String {
        (self.text)()
    }
}

/// The topics about what the studio's script couldn't say.
const LATER: [&str; 2] = ["living", "frames"];

/// All topics that there are, in the order in which they are needed.
pub fn topics() -> impl Iterator<Item = &'static Topic> {
    GUIDE
        .iter()
        .filter(|topic| !is_before() || !LATER.contains(&topic.name))
}

/// All topics, in the order in which they are needed.
static GUIDE: [Topic; 12] = [
    Topic {
        name: "start",
        when: "first of all: what the window is made of, how to find an idea, and in which order to work",
        text: || START.to_owned(),
    },
    Topic {
        name: "colors",
        when: "before the first colors: what each is for, and how a palette holds together",
        text: colors,
    },
    Topic {
        name: "options",
        when: "with the colors: every other option, what each does, and which go together",
        text: options,
    },
    Topic {
        name: "drawing",
        when: "before you draw behind the header or the window: what Glint takes, and where it is seen",
        text: || DRAWING.to_owned(),
    },
    Topic {
        name: "figures",
        when: "before you draw a person, an animal or a machine, wherever it goes",
        text: || FIGURES.to_owned(),
    },
    Topic {
        name: "icons",
        when: "before you draw folders, files and places",
        text: icons,
    },
    Topic {
        name: "stickers",
        when: "before you put something on the window, or make its emblem",
        text: stickers,
    },
    Topic {
        name: "living",
        when: "for what lives and shines: moving backdrops, glass, specks that fall, other places and hours, old screens",
        text: living,
    },
    Topic {
        name: "frames",
        when: "before you draw frames round parts of the window or its buttons, and for how edges are cut and lined",
        text: frames,
    },
    Topic {
        name: "example",
        when: "before your first head: a whole theme with its drawings, call by call, a painted toy by day",
        text: example,
    },
    Topic {
        name: "example_night",
        when: "the same for a theme of the night, with lamps, beams and depth",
        text: night,
    },
    Topic {
        name: "masterpiece",
        when: "when the person wants the most that a theme can be, and gives you the time for it",
        text: masterpiece,
    },
];
