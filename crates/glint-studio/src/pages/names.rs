//! Names for a look, as Glint gives them to themes that it thinks up: by the color of the look, and by what is seen in
//! it.

use super::work::Work;
use crate::making::chance::new_seed;
use crate::making::color::{lch_of, middle};
use crate::making::letters::trimmed;
use crate::making::modes::whole_of;
use crate::making::theme::{Seen, Theme, palette_of, side_of, style_of};
use crate::sdk::fault::Done;
use crate::sdk::looks::{self, Ideas};
use crate::sdk::run;
use crate::sdk::talk::Going;
use glint_model::num::nearest_f64;
use serde_json::Value as Json;
use std::collections::HashSet;

/// How many are thought up at once.
const MANY: usize = 12;

/// How many are thought up for one of several looks, so that no two of these are called the same.
const FEW: usize = 4;

/// Where on the wheel each color ends that Glint knows by its word.
const HUES: [(f64, &str); 9] = [
    (10.0, "pink"),
    (40.0, "red"),
    (74.0, "orange"),
    (112.0, "yellow"),
    (163.0, "green"),
    (232.0, "teal"),
    (285.0, "blue"),
    (322.0, "purple"),
    (360.0, "pink"),
];

/// From how strong on a color is one, and not a gray that leans to it.
const COLORED: f64 = 0.04;

/// What a scene or a weather is called as Glint knows it, which for some is another word than the option has. It is
/// nothing for one that says nothing about a place.
fn sight_of(option: &str) -> &str {
    match option {
        "none" | "own" | "rays" | "shapes" | "ribbons" => "",
        "bubbles" => "reef",
        "fireflies" => "forest",
        other => other,
    }
}

/// The word for the color that a look is known by: that of its accent, or else of its window.
fn color_in(seen: &Seen) -> &'static str {
    let known = ["accent", "window"]
        .into_iter()
        .map(|key| lch_of(&middle(seen.get(key).map_or("", String::as_str))))
        .find(|color| color.c >= COLORED);
    let word = known.and_then(|known| HUES.iter().find(|(end, _)| known.h <= *end));
    word.map_or("gray", |(_, word)| *word)
}

/// So many names that go with a look, each of them once. The same `seed` gives the same ones.
async fn thought_up(theme: &Theme, is_dark: bool, colors: &Seen, count: usize, seed: f64) -> Done<Vec<String>> {
    let option = |key: &str| {
        let said = side_of(theme, is_dark).get(key).or_else(|| style_of(theme).get(key));
        said.and_then(Json::as_str).unwrap_or_default()
    };
    let sights = ["scene", "weather"].map(|key| sight_of(option(key)));
    let sight = sights.into_iter().find(|sight| !sight.is_empty()).unwrap_or_default();
    let words = trimmed(&format!("{} {sight}", color_in(colors))).to_owned();
    let ideas = looks::ideas(Ideas {
        count,
        seed,
        is_dark: Some(is_dark),
        words: Some(words.clone()),
        colors: None,
    });
    let mut once = HashSet::new();
    let names = ideas.await?;
    let names = names.iter().map(super::work::name_of);
    // One of them is called just what it was asked for.
    let others = names.filter(|name| name.to_lowercase() != words && once.insert((*name).to_owned()));
    Ok(others.map(str::to_owned).collect())
}

/// Names that go with the look that there is.
pub async fn names_for(work: &Work) -> Done<Vec<String>> {
    thought_up(&work.theme(), work.is_dark(), &work.seen(), MANY, new_seed()).await
}

/// `themes`, each with a name of its own that goes with it.
pub async fn named(themes: &[Theme], is_dark: bool, seed: f64) -> Done<Vec<Theme>> {
    let asks = themes.iter().enumerate().map(|(nth, theme)| {
        let theme = theme.clone();
        let is_dark = theme
            .get("mode")
            .and_then(Json::as_str)
            .map_or(is_dark, |mode| mode == "dark");
        Box::pin(async move {
            let colors = whole_of(&palette_of(&theme, is_dark), is_dark);
            thought_up(&theme, is_dark, &colors, FEW, seed + nearest_f64(nth)).await
        }) as Going<Done<Vec<String>>>
    });
    let all = run::all(asks.collect()).await;
    let mut taken = HashSet::new();
    let mut named = Vec::new();
    for (theme, names) in themes.iter().zip(all) {
        let name = names?.into_iter().find(|name| !taken.contains(name));
        let name = name.unwrap_or_else(|| super::work::name_of(theme).to_owned());
        taken.insert(name.clone());
        let mut theme = theme.clone();
        theme.insert("name".into(), Json::from(name));
        named.push(theme);
    }
    Ok(named)
}
