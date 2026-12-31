//! The signs of a theme that can be drawings of its own: what is stuck on the window and on its folders, what falls over
//! it, and what kinds of places have behind their head.

use super::modes::says;
use super::options::{is_before, place_of};
use super::theme::{PARTS, Part, Theme, drawings_of, part_of, part_of_drawing, taken, with_style};
use serde_json::{Map, Value as Json};

/// What the names of a drawing's versions end in: that for both sides, and those for one of them alone.
fn ends() -> &'static [&'static str] {
    if is_before() { &[""] } else { &["", "-dark", "-light"] }
}

/// The name of the theme's own drawing that a sign shows, if it shows one.
#[must_use]
pub fn own_of(sign: &Json) -> Option<&str> {
    sign.as_str()?.strip_prefix("own:")
}

/// Where the style of `theme` has signs, as a pointer in JSON says it, and the part that each of them is in.
fn places_of(theme: &Theme) -> Vec<(Part, String)> {
    let Some(style) = theme.get("style") else {
        return Vec::new();
    };
    let many = |place: &str| style.pointer(place).and_then(Json::as_array).map_or(0, Vec::len);
    let mut all = Vec::new();
    for sign in ["emblem", "folderSign"] {
        if let Some((part, has_sides)) = place_of(sign) {
            let sides: &[&str] = if has_sides { &["", "/light", "/dark"] } else { &[""] };
            all.extend(sides.iter().map(|side| (part, format!("{side}/{sign}"))));
        }
    }
    for nth in 0..many("/stickers") {
        let frames = format!("/stickers/{nth}/frames");
        all.push((Part::Stickers, format!("/stickers/{nth}/draw")));
        all.extend((0..many(&frames)).map(|frame| (Part::Stickers, format!("{frames}/{frame}"))));
    }
    let falls = |part: Part, under: &str| {
        let emitters = format!("{under}/emitters");
        let one = |nth: usize| (part, format!("{emitters}/{nth}/draw"));
        (0..many(&emitters)).map(one).collect::<Vec<_>>()
    };
    if let Some(part) = part_of("emitters") {
        all.extend(falls(part, ""));
    }
    if let Some(part) = part_of("moods") {
        let kinds = style.get("moods").and_then(Json::as_object);
        for kind in kinds.into_iter().flat_map(Map::keys) {
            let under = format!("/moods/{kind}");
            all.push((part, format!("{under}/headDrawing")));
            all.extend(falls(part, &under));
        }
    }
    all.retain(|(_, place)| style.pointer(place).is_some());
    all
}

/// The names of its own drawings that a theme shows as signs in these `parts` of it.
#[must_use]
pub fn shown_in<'theme>(theme: &'theme Theme, parts: &[Part]) -> Vec<&'theme str> {
    let places = places_of(theme);
    let of = |part: &Part| {
        let own = places.iter().filter(|(of, _)| of == part);
        own.filter_map(|(_, place)| own_of(theme.get("style")?.pointer(place)?))
            .collect::<Vec<_>>()
    };
    parts.iter().flat_map(of).collect()
}

/// Whether the drawing `name` is one of those that are `shown`, or is one of them on one side alone.
fn is_among(shown: &[&str], name: &str) -> bool {
    ends()
        .iter()
        .filter_map(|end| name.strip_suffix(end))
        .any(|name| shown.contains(&name))
}

/// The drawing `name` in each of its versions that there are.
fn versions_of<'all>(drawings: &'all Map<String, Json>, name: &str) -> Vec<(&'static str, &'all Json)> {
    let one = |end: &'static str| Some((end, drawings.get(&format!("{name}{end}"))?));
    let all = ends().iter().copied().filter_map(one);
    all.filter(|(_, drawing)| says(drawing)).collect()
}

/// `parts` of `theme` and the rest of `base`, each with the drawings that its signs show.
#[must_use]
pub fn joined(base: &Theme, theme: &Theme, parts: &[Part]) -> Theme {
    // A theme with parts of itself is only itself, with its drawings in the order that they have.
    let is_itself = std::ptr::eq(base, theme);
    let mut made = taken(base, theme, if is_itself { &[] } else { parts });
    let mut all = drawings_of(&made).clone();
    for name in shown_in(theme, parts) {
        for (end, drawing) in versions_of(drawings_of(theme), name) {
            all.insert(format!("{name}{end}"), drawing.clone());
        }
    }
    for (part, place) in places_of(&made) {
        let drawings = drawings_of(if parts.contains(&part) { theme } else { base });
        let Some(shown) = made.get_mut("style").and_then(|style| style.pointer_mut(&place)) else {
            continue;
        };
        let Some(called) = own_of(shown).map(str::to_owned) else {
            continue;
        };
        let own = versions_of(drawings, &called);
        if own.is_empty() {
            continue;
        }
        // What is taken keeps its name, and so the base can have another drawing by it.
        let is_free = |name: &str| {
            let taken = versions_of(&all, name);
            taken.is_empty() || taken == own
        };
        let others = (2..).map(|nth: u32| format!("{called}-{nth}"));
        let free = std::iter::once(called.clone()).chain(others).find(|name| is_free(name));
        let free = free.unwrap_or(called);
        for (end, drawing) in own {
            all.insert(format!("{free}{end}"), drawing.clone());
        }
        *shown = Json::from(format!("own:{free}"));
    }
    let shown = shown_in(&made, &PARTS);
    let before = [base, theme].map(|from| shown_in(from, &PARTS)).concat();
    all.retain(|name, _| part_of_drawing(name) != Part::Stickers || is_among(&shown, name) || !is_among(&before, name));
    with_style(&made, [("drawings", (!all.is_empty()).then_some(Json::Object(all)))])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::making::chance::dice;
    use crate::making::js;
    use crate::making::theme::{plain, style_of};
    use crate::making::wholes::thrown::look;
    use glint_model::style::{Part as Taken, Parts, ThemeFile};
    use serde_json::json;

    fn read(theme: &Theme) -> ThemeFile {
        ThemeFile::parse(&js::stringify(&Json::Object(theme.clone()))).expect("a theme")
    }

    /// What a theme looks like, whatever its signs are called: each of them is what it shows.
    fn as_seen(file: &ThemeFile) -> Json {
        let text = file.clone().labeled("-", "", "", "").text().expect("a text");
        let mut theme: Theme = serde_json::from_str(&text).expect("a theme");
        let named = theme.clone();
        for (_, place) in places_of(&named) {
            let shown = theme.get_mut("style").and_then(|style| style.pointer_mut(&place));
            let shown = shown.expect("a sign");
            if let Some(name) = own_of(shown) {
                let versions = versions_of(drawings_of(&named), name);
                *shown = json!(versions);
            }
        }
        // Glint leaves a drawing that no sign shows any more where it is.
        let mut drawings = drawings_of(&theme).clone();
        drawings.retain(|name, _| part_of_drawing(name) != Part::Stickers);
        Json::Object(with_style(&theme, [("drawings", Some(Json::Object(drawings)))]))
    }

    #[test]
    fn a_part_that_is_taken_is_what_glint_takes_as_that_part() {
        let mut throws = dice(7.0);
        for _ in 0..40 {
            let base = look("Base", &mut throws, &["moon", "leaf"]);
            let theme = look("Theme", &mut throws, &["gull", "wave"]);
            let (own_base, own_theme) = (read(&base), read(&theme));
            for part in PARTS {
                let glints = Taken::ALL.iter().find(|one| one.slot() == part.name()).expect("a part");
                let made = read(&joined(&base, &theme, &[part]));
                let glint = own_theme.over(&own_base, Parts::only(*glints));
                assert_eq!(as_seen(&made), as_seen(&glint), "{part:?}");
            }
            let all = joined(&base, &theme, &PARTS);
            assert!(read(&all).looks_like(&own_theme));
        }
    }

    /// A theme with a moon on its window, and one that falls.
    fn with_moon(moon: &str, style: &Json) -> Theme {
        let mut theme = plain("Moon");
        let mut style = style.as_object().cloned().expect("a style");
        let ends = ["", "-dark"].map(|end| (format!("moon{end}"), json!(format!("{moon}{end}"))));
        style.insert("drawings".into(), Json::Object(ends.into_iter().collect()));
        theme.insert("style".into(), Json::Object(style));
        theme
    }

    #[test]
    fn a_sign_that_is_taken_keeps_its_name_and_another_drawing_by_it_gets_one_of_its_own() {
        let stuck = with_moon("full", &json!({ "stickers": [{ "draw": "own:moon" }] }));
        let falls = with_moon(
            "half",
            &json!({
                "emitters": [{ "draw": "ring" }, { "draw": "own:moon" }],
                "moods": { "music": { "headDrawing": "own:moon", "emitters": [{ "draw": "own:moon" }] } },
            }),
        );
        let made = joined(&stuck, &falls, &[Part::Background]);
        let style = style_of(&made);
        assert_eq!(style["emitters"], style_of(&falls)["emitters"]);
        assert_eq!(style["moods"], style_of(&falls)["moods"]);
        assert_eq!(style["stickers"], json!([{ "draw": "own:moon-2" }]));
        assert_eq!(
            style["drawings"],
            json!({ "moon": "half", "moon-dark": "half-dark", "moon-2": "full", "moon-2-dark": "full-dark" })
        );
        // And the same drawing isn't there twice.
        let twice = joined(&stuck, &stuck, &[Part::Stickers]);
        assert_eq!(style_of(&twice)["drawings"], style_of(&stuck)["drawings"]);
        let same = joined(
            &stuck,
            &with_moon("full", &json!({ "emitters": [{ "draw": "own:moon" }] })),
            &[Part::Background],
        );
        assert_eq!(style_of(&same)["drawings"], style_of(&stuck)["drawings"]);
    }

    #[test]
    fn a_sign_that_nothing_shows_any_more_goes() {
        let base = with_moon(
            "full",
            &json!({ "emitters": [{ "draw": "own:moon" }], "corners": "round" }),
        );
        let made = joined(&base, &plain("Bare"), &[Part::Background]);
        assert_eq!(Json::Object(style_of(&made).clone()), json!({ "corners": "round" }));
    }
}
