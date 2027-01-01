//! Effects that change a whole look at once, as a filter does a photo, each as far as one wants. They start from the
//! colors as they are seen, so that they change a theme that names none too. Those of the last group leave the colors
//! as they are: they have something live on the window.

pub mod alive;
pub mod brought;
pub mod dyes;
pub mod filter;
pub mod legible;
pub mod light;
pub mod living;
pub mod mood;
pub mod print;
pub mod screen;
#[cfg(test)]
mod tests;
pub mod time;

use crate::english;
pub use crate::making::theme::Sides;
use crate::making::theme::Theme;
use crate::sdk::fault::Done;
use alive::ALIVE;
use filter::{Recipe, filtered};
use light::LIGHT;
use living::{Alive, enlivened};
use mood::MOOD;
use print::PRINT;
use screen::SCREEN;
use std::borrow::Cow;
use std::sync::LazyLock;
use time::TIME;

/// What an effect is sorted into.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Group {
    /// Those that put a theme in another light.
    Light,
    /// Those that change the mood of a theme.
    Mood,
    /// Those that put a theme on paper or on a board.
    Print,
    /// Those that show a theme on another screen.
    Screen,
    /// Those that put a theme in another season, or in another year.
    Time,
    /// Those that have something live on the window.
    Life,
}

impl Group {
    /// As a script names it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Light => "light",
            Self::Mood => "mood",
            Self::Print => "print",
            Self::Screen => "screen",
            Self::Time => "time",
            Self::Life => "life",
        }
    }

    /// The group that has this name.
    #[must_use]
    pub fn of(name: &str) -> Option<Self> {
        GROUPS
            .into_iter()
            .map(|(group, _)| group)
            .find(|group| group.name() == name)
    }
}

/// How an effect changes a theme.
enum Way {
    /// It gives the theme other colors, and what its recipe brings beside them.
    Filter(&'static Recipe),
    /// It leaves the colors, and has something live on the window.
    Living(&'static Alive),
}

/// One effect.
pub struct Effect {
    /// What it is known by.
    pub id: &'static str,
    /// What it is called.
    pub label: &'static str,
    /// What it does, in a few words.
    pub detail: &'static str,
    /// What it is sorted into.
    pub group: Group,
    way: Way,
}

impl Effect {
    /// `theme` with so much of the effect on it, from 0 to 100. `seen` is what the theme looks like.
    #[must_use]
    pub fn make(&self, theme: &Theme, strength: f64, seen: &Sides) -> Theme {
        match self.way {
            Way::Filter(recipe) => filtered(theme, recipe, strength, seen),
            Way::Living(alive) => enlivened(theme, alive, strength),
        }
    }
}

/// What the effects are sorted into, in the order in which they are shown: each group, and what it is called.
pub const GROUPS: [(Group, &str); 6] = [
    (Group::Light, english!("Lighting")),
    (Group::Mood, english!("Mood")),
    (Group::Print, english!("Printed and drawn")),
    (Group::Screen, english!("Screens")),
    (Group::Time, english!("Seasons and years")),
    (Group::Life, english!("Alive")),
];

/// The effects of one group, each from its recipe.
fn of(group: Group, recipes: &'static [Recipe]) -> impl Iterator<Item = Effect> {
    recipes.iter().map(move |recipe| Effect {
        id: recipe.id,
        label: recipe.label,
        detail: recipe.detail,
        group,
        way: Way::Filter(recipe),
    })
}

/// The effect that has this live on the window.
fn living(alive: &'static Alive) -> Effect {
    Effect {
        id: alive.id,
        label: alive.label,
        detail: alive.detail,
        group: Group::Life,
        way: Way::Living(alive),
    }
}

/// All effects, group by group.
pub static EFFECTS: LazyLock<Vec<Effect>> = LazyLock::new(|| {
    of(Group::Light, &LIGHT)
        .chain(of(Group::Mood, &MOOD))
        .chain(of(Group::Print, &PRINT))
        .chain(of(Group::Screen, &SCREEN))
        .chain(of(Group::Time, &TIME))
        .chain(ALIVE.iter().map(living))
        .collect()
});

/// One of the effects that are on a theme, and how much of it there is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Chosen<'id> {
    /// What the effect is known by.
    pub id: &'id str,
    /// How much of it, from 0 to 100.
    pub strength: f64,
}

/// `theme` with these effects on it, one after another. `seen` says what a theme looks like, and is asked anew for
/// each: first about `theme` itself and no copy of it, which its caller may know the colors of. An effect that isn't
/// known is left out.
pub async fn applied(
    theme: &Theme,
    effects: &[Chosen<'_>],
    mut seen: impl AsyncFnMut(&Theme) -> Done<Sides>,
) -> Done<Theme> {
    let mut made = Cow::Borrowed(theme);
    for Chosen { id, strength } in effects {
        let effect = EFFECTS.iter().find(|one| one.id == *id).filter(|_| *strength > 0.0);
        if let Some(effect) = effect {
            let sides = seen(&made).await?;
            made = Cow::Owned(effect.make(&made, *strength, &sides));
        }
    }
    Ok(made.into_owned())
}
