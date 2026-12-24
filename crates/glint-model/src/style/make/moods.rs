//! What words mean for a theme: rain is weather and blue grays, a library is oxblood leather and a serif, and midnight
//! is dark. Each is written in all of the app's languages.
//!
//! A mood says as little as it has to. What it leaves open is thrown from the tables of the families it leads to, so a
//! word has as many themes as there are seeds and all of them are of that word.

mod earth;
mod feelings;
mod places;
mod sky;
mod things;

use super::super::{Film, GlassKind, Icons, Pattern, Scene, Weather};
use super::families::Kin;
use super::speech::Tongue;
use super::story::Tints;

/// What a word says of a theme.
#[derive(Debug)]
pub(super) struct Mood {
    /// The words for it in each language, in the order of [`Tongue::ALL`]. The first of the English ones is its name.
    pub says: [&'static str; Tongue::ALL.len()],
    /// How much it counts beside the others of a text: 10 for a thing or a place, less for what only says how one is.
    pub weight: u8,
    /// How dark it is: less than nothing is light, and 3 either way leaves no choice.
    pub dark: i8,
    /// The families it leads to, the nearest first.
    pub kin: &'static [Kin],
    /// Its colors. Those of the family, where it has none of its own.
    pub tints: Option<Tints>,
    /// What is painted behind the window.
    pub scene: Option<Scene>,
    /// What falls or rises behind it.
    pub weather: Option<Weather>,
    /// What the window is papered with.
    pub pattern: Option<Pattern>,
    /// What lies over it.
    pub film: Option<Film>,
    /// How files are drawn.
    pub icons: Option<Icons>,
    /// The glass that the window is made of.
    pub glass: Option<GlassKind>,
    /// The font of the folder's name.
    pub font: Option<&'static str>,
    /// Signs for it, the plainest first.
    pub signs: &'static [&'static str],
}

/// The mood that these words name, which says nothing yet.
const fn mood(says: [&'static str; Tongue::ALL.len()]) -> Mood {
    Mood {
        says,
        weight: 10,
        dark: 0,
        kin: &[],
        tints: None,
        scene: None,
        weather: None,
        pattern: None,
        film: None,
        icons: None,
        glass: None,
        font: None,
        signs: &[],
    }
}

impl Mood {
    /// What it is called in English, as a theme is tagged with it.
    pub(super) fn name(&self) -> String {
        named(self.says)
    }
}

/// What `says` begins with in English, as a tag is written.
pub(super) fn named(says: [&'static str; Tongue::ALL.len()]) -> String {
    let [english, ..] = says;
    let first = english.split(' ').next().unwrap_or_default();
    first.trim_matches('*').replace('_', " ")
}

/// Every mood there is a word for.
pub(super) fn all() -> impl Iterator<Item = &'static Mood> {
    [sky::MOODS, earth::MOODS, places::MOODS, things::MOODS, feelings::MOODS]
        .into_iter()
        .flatten()
}
