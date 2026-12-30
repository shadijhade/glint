//! Which family a theme is of, told from its options and its colors: what is thrown for one facet of it then goes with
//! the rest, whoever made that.

use super::super::ThemeFile;
use super::Facet;
use super::cuts::{Cut, Files, Header, Scenery, Shapes, Toolbar};
use super::dice::Dice;
use super::families::{FAMILIES, Family};
use super::oklch::Oklch;
use super::story::{Story, Tint};

/// A family that `theme` could be of, told without `facet`: what is about to be thrown again has no say in it, so
/// throwing it a hundred times doesn't lead away from the theme. Mostly the likeliest one.
pub(super) fn family_of(theme: &ThemeFile, facet: Facet, dice: &mut Dice) -> &'static Family {
    let scores: Vec<f64> = FAMILIES.iter().map(|family| likeness(family, theme, facet)).collect();
    let best = scores.iter().copied().fold(0., f64::max);
    let near = |at: usize| {
        let score = scores.get(at).copied().unwrap_or(0.);
        // A tenth less alike is one in thirty.
        (score / best.max(0.01)).powi(32)
    };
    dice.weighed(FAMILIES, |at, _| near(at)).copied().unwrap_or(FAMILIES[0])
}

/// How much `theme` is like `family`, from 0 to 1, whatever its `facet` is.
fn likeness(family: &Family, theme: &ThemeFile, facet: Facet) -> f64 {
    let of = |own: Facet, counts: f64, alike: f64| {
        if own == facet {
            (0., 0.)
        } else {
            (counts * alike, counts)
        }
    };
    let parts = [
        of(Facet::Colors, 3., colors(family, theme)),
        of(Facet::Background, 2., nearest::<Scenery>(family, theme)),
        of(Facet::Shapes, 1.5, nearest::<Shapes>(family, theme)),
        of(Facet::Files, 2., nearest::<Files>(family, theme)),
        of(Facet::Header, 2., nearest::<Header>(family, theme)),
        of(Facet::Bar, 0.5, nearest::<Toolbar>(family, theme)),
    ];
    let (alike, all) = parts
        .iter()
        .fold((0., 0.), |(alike, all), (part, counts)| (alike + part, all + counts));
    alike / f64::max(all, 1.)
}

/// How much of the cut of `family` that is the most like `theme` that has.
fn nearest<C: Cut>(family: &Family, theme: &ThemeFile) -> f64 {
    C::all(family).iter().map(|cut| cut.likeness(theme)).fold(0., f64::max)
}

/// How near the colors of `theme` are to the nearest story of `family`. Half, where it names none.
fn colors(family: &Family, theme: &ThemeFile) -> f64 {
    let of_mode = |dark: bool| {
        let palette = theme.style.palette(dark);
        let (window, accent) = (palette.window?, palette.accent?);
        let own = (Oklch::of(window.middle()), Oklch::of(accent.first()));
        let near = |story: &Story| {
            let ground = if dark { story.night } else { story.day };
            f64::midpoint(alike(own.0, ground), alike(own.1, story.accent_in(dark)))
        };
        Some(family.stories.iter().map(near).fold(0., f64::max))
    };
    let (by_day, by_night) = (of_mode(false), of_mode(true));
    let named: Vec<f64> = by_day.into_iter().chain(by_night).collect();
    match *named.as_slice() {
        [one] => one,
        [one, other] => f64::midpoint(one, other),
        _ => 0.5,
    }
}

/// How alike `color` and `tint` are in hue and chroma, from 0 to 1, whatever their lightness is.
fn alike(color: Oklch, tint: Tint) -> f64 {
    let own = tint.shade().at(color.light);
    // Two grays are alike whatever hue is written down for them.
    (1. - color.apart(own) * 6.).max(0.)
}
