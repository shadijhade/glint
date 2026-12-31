//! The colors of code, and those of a map of the disk, as a look has them. Code goes by the look's own hues until the look
//! says colors for it.

pub mod schemes;
pub mod small;
#[cfg(test)]
mod tests;

use super::color::{grounds_in, is_dark as is_dark_color, middle};
use super::modes::of;
use super::theme::{Seen, Theme, side_of, with_colors, with_side};
use glint_model::style::{Color, Palette, SyntaxColors, TreemapTone};
use serde_json::{Value as Json, json};

/// What a theme says the colors of code by, and those of a map of the disk.
const SYNTAX: &str = "syntax";
const TREEMAP: &str = "treemap";

/// The colors of code that one side of `theme` says.
#[must_use]
pub fn said(theme: &Theme, is_dark: bool) -> SyntaxColors {
    let all = side_of(theme, is_dark).get(SYNTAX).cloned();
    all.and_then(|all| serde_json::from_value(all).ok()).unwrap_or_default()
}

/// `theme` with these `colors` of code on one side, or with none of its own where there are none.
#[must_use]
pub fn with_code(theme: &Theme, is_dark: bool, colors: &SyntaxColors) -> Theme {
    let all = (!colors.is_empty()).then(|| json!(colors));
    with_side(theme, is_dark, [(SYNTAX, all)])
}

/// `theme` with `color` for one part of code on one side. A theme calls the part `key`.
#[must_use]
pub fn with_color(theme: &Theme, is_dark: bool, key: &str, color: &str) -> Theme {
    let key = [SYNTAX, ".", key].concat();
    with_colors(theme, is_dark, [(key, Some(color.to_owned()))])
}

/// What code is made of: what a theme calls each part, what it is called, and its color among `colors`.
pub fn parts(colors: &SyntaxColors) -> impl Iterator<Item = (&'static str, &'static str, Option<Color>)> + use<> {
    let all = SyntaxColors::FIELDS.iter().zip(colors.all());
    all.map(|(key, (name, color))| (*key, name, color))
}

/// The colors that code has on what is previewed, as Glint has them: those that the look says or has hues for, and its own
/// for the rest, each as it can be read there.
#[must_use]
pub fn worn(theme: &Theme, is_dark: bool, seen: &Seen) -> SyntaxColors {
    let side = Json::Object(side_of(theme, is_dark).clone());
    let palette: Palette = serde_json::from_value(side).unwrap_or_default();
    let grounds = grounds_of(seen);
    // A part of the window that is light has the colors for the light, beside a dark one too.
    let usual = SyntaxColors::usual(is_dark_color(&middle(of(seen, "preview"))));
    let usual = if palette.has_grounds() {
        usual.readable_on(&grounds)
    } else {
        usual
    };
    SyntaxColors::of(&palette).readable_on(&grounds).or(usual)
}

/// All that code lies on.
fn grounds_of(seen: &Seen) -> Vec<Color> {
    let all = grounds_in(of(seen, "preview"));
    all.iter().filter_map(|color| Color::parse(color)).collect()
}

/// The colors of a map of the disk that one side of `theme` says.
#[must_use]
pub fn tone_of(theme: &Theme, is_dark: bool) -> TreemapTone {
    let tone = side_of(theme, is_dark).get(TREEMAP).and_then(Json::as_str);
    let mut all = TreemapTone::ALL.iter().copied();
    all.find(|one| Some(one.slot()) == tone).unwrap_or_default()
}

/// `theme` with a map of the disk in these colors, by day and by night.
#[must_use]
pub fn with_tone(theme: &Theme, tone: TreemapTone) -> Theme {
    let value = (tone != TreemapTone::default()).then(|| json!(tone));
    let one = with_side(theme, false, [(TREEMAP, value.clone())]);
    with_side(&one, true, [(TREEMAP, value)])
}
