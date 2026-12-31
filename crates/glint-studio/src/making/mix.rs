//! Two themes become one: each part from either of them, and the colors as far on the way from the first to the second
//! as the person wants.

use super::check;
use super::color::{Fill, Lch, color_of, fill_of, lch_of, text_of, way_round};
use super::garden::bud::clamp;
use super::modes::{legible, of, other_side, repainted, says, sides_of, whole_of, with_scene};
use super::theme::{
    PARTS, Palette, Part, Seen, Theme, drawings_of, palette_of, part_of_drawing, style_of, taken, with_one, with_style,
};
use serde_json::Value as Json;
use std::borrow::Cow;
use std::collections::BTreeMap;

/// Which of two themes something is from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Which {
    /// The first one.
    One,
    /// The second one.
    Other,
}

/// What of two themes there is in one.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Mix {
    /// How far all colors are on their way: 0 is the first theme, and 100 the second.
    pub colors: f64,
    /// Which theme a part is from: the first one, if it isn't named. Of the colors, only the number above decides, but
    /// the second theme's background brings those of its own light, pattern and weather with it.
    pub parts: BTreeMap<Part, Which>,
}

/// The colors that are named together, as each is seen beside the others.
const TOGETHER: [&str; 3] = ["window", "sheet", "text"];

/// One theme of two. `seen` says all colors of one side of a theme as Glint shows them. It is asked about `one` and
/// `other` themselves, and about no copy of them.
#[must_use]
pub fn blended(one: &Theme, other: &Theme, mix: &Mix, seen: &dyn Fn(&Theme, bool) -> Seen) -> Theme {
    let far = clamp(mix.colors / 100.0, 0.0, 1.0);
    let is_from_other = |part: &Part| match part {
        Part::Colors => far >= 0.5,
        _ => mix.parts.get(part) == Some(&Which::Other),
    };
    let parts: Vec<Part> = PARTS.into_iter().filter(is_from_other).collect();
    // Where the colors stay as they are, those behind the window are still the background's.
    let start = if far == 0.0 && parts.contains(&Part::Background) {
        Cow::Owned(taken(one, other, &[Part::Background]))
    } else {
        Cow::Borrowed(one)
    };
    let [light, dark] = [false, true].map(|side| palette_between(&start, other, side, far, seen));
    let whole = unsmeared(joined(one, other, &parts), &parts);
    let painted = repainted(&repainted(&whole, false, &light), true, &dark);
    let is_at_an_end = far <= 0.0 || far >= 1.0;
    let made = if is_at_an_end {
        painted
    } else {
        [false, true]
            .into_iter()
            .fold(painted, |made, side| legible(&made, side))
    };
    let from = if parts.contains(&Part::Background) { other } else { one };
    sides_of(&made).iter().fold(made, |theme, side| {
        let good = if sides_of(from).contains(side) { *side } else { !*side };
        with_scene(&theme, *side, good, of(&seen(from, good), "window"))
    })
}

/// Whether the font of a head is black by itself and gets heavier still, which only smears it.
#[must_use]
pub fn is_smeared(theme: &Theme) -> bool {
    let said = |key: &str| style_of(theme).get(key).or_else(|| theme.get(key));
    let has = |text: &str, words: &[&str]| words.iter().any(|word| text.contains(word));
    let font = said("headFont").or_else(|| said("font")).map(check::text_of);
    let weight = said("headWeight").map(check::text_of).unwrap_or_default();
    has(
        &font.unwrap_or_default().to_ascii_lowercase(),
        &["impact", "black", "heavy"],
    ) && !has(&weight, &["thin", "regular"])
}

/// `theme` with a head that isn't smeared, where one theme gave it the font and another one the weight.
fn unsmeared(theme: Theme, parts: &[Part]) -> Theme {
    let is_mixed = parts.contains(&Part::Text) != parts.contains(&Part::Bars);
    if is_mixed && is_smeared(&theme) {
        with_one(&theme, "headWeight", "thin")
    } else {
        theme
    }
}

/// `parts` of `theme` and the rest of `base`, each with the drawings that its signs show.
#[must_use]
pub fn joined(base: &Theme, theme: &Theme, parts: &[Part]) -> Theme {
    // A theme with parts of itself is only itself, with its drawings in the order that they have.
    let is_itself = std::ptr::eq(base, theme);
    let made = taken(base, theme, if is_itself { &[] } else { parts });
    let mut all = drawings_of(&made).clone();
    for name in own_signs_of(theme, parts) {
        if let Some(drawing) = drawings_of(theme).get(name).filter(|drawing| !drawing.is_null()) {
            all.insert(name.to_owned(), drawing.clone());
        }
    }
    let mut brought = |sign: &Json, part: Part| -> Json {
        let drawings = drawings_of(if parts.contains(&part) { theme } else { base });
        let drawn = own_of(sign).and_then(|name| Some((name, drawings.get(name).filter(|drawing| says(drawing))?)));
        let Some((name, drawing)) = drawn else {
            return sign.clone();
        };
        // What is taken keeps its name, and so the base can have another drawing by it.
        let mut free = name.to_owned();
        let mut nth = 2;
        while all.get(&free).is_some_and(|there| says(there) && there != drawing) {
            free = format!("{name}-{nth}");
            nth += 1;
        }
        let sign = Json::from(format!("own:{free}"));
        all.insert(free, drawing.clone());
        sign
    };
    let style = style_of(&made);
    let emblem = style.get("emblem").map(|sign| brought(sign, Part::Bars));
    let folder_sign = style.get("folderSign").map(|sign| brought(sign, Part::Files));
    let stickers = style.get("stickers").cloned().map(|mut stickers| {
        for draw in stickers
            .as_array_mut()
            .into_iter()
            .flatten()
            .filter_map(|sticker| sticker.get_mut("draw"))
        {
            *draw = brought(draw, Part::Stickers);
        }
        stickers
    });
    let signed = with_style(
        &made,
        [("emblem", emblem), ("folderSign", folder_sign), ("stickers", stickers)],
    );
    let shown = own_signs_of(&signed, &PARTS);
    let before = [base, theme].map(|from| own_signs_of(from, &PARTS)).concat();
    all.retain(|name, _| {
        let name = name.as_str();
        part_of_drawing(name) != Part::Stickers || shown.contains(&name) || !before.contains(&name)
    });
    with_style(&signed, [("drawings", (!all.is_empty()).then_some(Json::Object(all)))])
}

/// The name of the theme's own drawing that a sign shows, if it shows one.
pub(super) fn own_of(sign: &Json) -> Option<&str> {
    sign.as_str()?.strip_prefix("own:")
}

/// The names of its own drawings that a theme shows as signs in these `parts` of it.
fn own_signs_of<'theme>(theme: &'theme Theme, parts: &[Part]) -> Vec<&'theme str> {
    let style = style_of(theme);
    let signs = parts.iter().flat_map(|part| match part {
        Part::Bars => style.get("emblem").into_iter().collect(),
        Part::Files => style.get("folderSign").into_iter().collect(),
        Part::Stickers => {
            let stickers = style.get("stickers").and_then(Json::as_array);
            let draws = stickers.into_iter().flatten().filter_map(|sticker| sticker.get("draw"));
            draws.collect()
        }
        _ => Vec::new(),
    });
    signs.filter_map(own_of).collect()
}

/// The colors of one side of both themes, so far on their way from the first to the second.
fn palette_between(
    one: &Theme,
    other: &Theme,
    is_dark_side: bool,
    far: f64,
    seen: &dyn Fn(&Theme, bool) -> Seen,
) -> Palette {
    if far <= 0.0 {
        return palette_of(one, is_dark_side);
    }
    if far >= 1.0 {
        return palette_of(other, is_dark_side);
    }
    let [from, to] = [one, other].map(|theme| side_for(theme, is_dark_side, seen));
    let mut named = from.named.merged(&to.named);
    if TOGETHER.iter().any(|key| named.has(key)) {
        for key in TOGETHER {
            named.set(key, String::new());
        }
    }
    named
        .keys()
        .map(|key| (key, fill_between(of(&from.all, key), of(&to.all, key), far)))
        .collect()
}

/// The colors on one side of a theme.
struct Side {
    /// Those that it names.
    named: Palette,
    /// All that are seen.
    all: Seen,
}

/// The colors on one side of a theme. If it was made for the other side alone, they are made from what is there.
fn side_for(theme: &Theme, is_dark_side: bool, seen: &dyn Fn(&Theme, bool) -> Seen) -> Side {
    let named = palette_of(theme, is_dark_side);
    let is_made = named.is_empty() && *sides_of(theme) == [!is_dark_side];
    if !is_made {
        return Side {
            named,
            all: seen(theme, is_dark_side),
        };
    }
    let whole = other_side(theme, !is_dark_side, &seen(theme, !is_dark_side));
    let named = palette_of(&whole, is_dark_side);
    Side {
        all: whole_of(&named, is_dark_side),
        named,
    }
}

fn fill_between(one: &str, other: &str, far: f64) -> String {
    let (from, to) = (fill_of(one), fill_of(other));
    let start = from.at.or(to.at).unwrap_or(0.0);
    let end = to.at.or(from.at).unwrap_or(0.0);
    let last = |fill: &Fill| fill.to.clone().unwrap_or_else(|| fill.from.clone());
    text_of(&Fill {
        from: color_between(&from.from, &to.from, far),
        to: Some(color_between(&last(&from), &last(&to), far)),
        at: Some(start + way_round(start, end) * far),
    })
}

/// What is between two colors, the shorter way round the wheel. The stronger one has more of a say in which it is.
fn color_between(one: &str, other: &str, far: f64) -> String {
    let (from, to) = (lch_of(one), lch_of(other));
    let c = from.c + (to.c - from.c) * far;
    let turn = if c > 0.0 { (to.c * far) / c } else { far };
    color_of(Lch {
        l: from.l + (to.l - from.l) * far,
        c,
        h: from.h + way_round(from.h, to.h) * turn,
    })
}

/// A mix has each part from the theme that was asked for, and it can be read however far its colors are on their way.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::making::color::{colors_of, contrast, is_dark};
    use crate::making::garden::likeness;
    use crate::making::garden::tests::{lines_of, look_by, parts_in, told};
    use crate::making::js;
    use crate::making::seen::seen_of;
    use crate::making::theme::{SIGNS, is_same, plain, theme_of, with_colors};
    use serde_json::json;

    fn drawn(color: &str) -> String {
        format!(
            "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 40 20'><path fill='{color}' d='M0 9h40v9z'/></svg>"
        )
    }

    fn theme(value: &Json) -> Theme {
        theme_of(value).expect("a theme")
    }

    fn name_of(theme: &Theme) -> &str {
        theme.get("name").and_then(Json::as_str).unwrap_or_default()
    }

    /// The color that a drawing is filled with.
    fn paint_of(theme: &Theme, name: &str) -> String {
        let drawing = drawings_of(theme).get(name).and_then(Json::as_str).expect("a drawing");
        let (_, paint) = drawing.split_once("fill='").expect("a paint");
        paint.chars().take_while(|letter| *letter != '\'').collect()
    }

    /// The color that the drawing of a sign is filled with.
    fn paint_of_sign(theme: &Theme, key: &str) -> String {
        paint_of(theme, own_of(&style_of(theme)[key]).expect("an own drawing"))
    }

    /// For both sides, with a boat as its emblem and on its folders.
    fn bay() -> Theme {
        theme(&json!({
            "glint": "theme", "version": 1, "name": "Bay", "font": "Corbel",
            "style": {
                "light": {
                    "window": "#d7e8ef to #f6efe2 at 120", "sheet": "#fbfdff", "text": "#17293b", "accent": "#1f6fa8",
                },
                "dark": {
                    "window": "#0d1c2b", "sheet": "#12263a", "text": "#e6f0f7", "accent": "#7cc4ee", "quiet": "#9fb4c4",
                },
                "corners": "round",
                "emblem": "own:boat",
                "folderSign": "own:boat",
                "drawings": { "boat": drawn("#1f6fa8") },
            },
        }))
    }

    /// For the dark alone, with a boat of its own and something drawn behind the window.
    fn ember() -> Theme {
        theme(&json!({
            "glint": "theme", "version": 1, "name": "Ember", "mode": "dark", "headFont": "Georgia",
            "style": {
                "dark": {
                    "window": "#1d1116", "sheet": "#26171c", "text": "#f7e9e4", "accent": "#ff5c7a to #ffb347 at 90",
                },
                "scene": "own",
                "corners": "square",
                "rows": "ruled",
                "emblem": "own:boat",
                "drawings": { "boat": drawn("#ff5c7a"), "scene": drawn("#3a1a22") },
            },
        }))
    }

    /// For the light alone, with light files in a dark window.
    fn den() -> Theme {
        theme(&json!({
            "glint": "theme", "version": 1, "name": "Den", "mode": "light",
            "style": {
                "light": {
                    "window": "#241a12", "sheet": "#f6eddc", "text": "#2a1f16", "accent": "#2f6b4a", "red": "#a83a2a",
                },
                "pattern": "waves",
                "sheet": "islands",
            },
        }))
    }

    fn looks() -> [Theme; 4] {
        [bay(), ember(), den(), plain("Plain")]
    }

    /// Each of these looks with each other one.
    fn pairs(looks: &[Theme]) -> impl Iterator<Item = (&Theme, &Theme)> {
        let others = move |one| looks.iter().filter(move |other| !std::ptr::eq(*other, one));
        looks
            .iter()
            .flat_map(move |one| others(one).map(move |other| (one, other)))
    }

    /// Two themes as one, with these parts of the second one.
    fn mixed(one: &Theme, other: &Theme, colors: f64, parts: &[Part]) -> Theme {
        let parts = parts.iter().map(|part| (*part, Which::Other)).collect();
        blended(one, other, &Mix { colors, parts }, &seen_of)
    }

    #[test]
    fn at_each_end_of_the_way_there_is_only_one_theme() {
        for (one, other) in pairs(&looks()) {
            let (first, second) = (name_of(one), name_of(other));
            assert!(is_same(&mixed(one, other, 0.0, &[]), one), "{first} before {second}");
            assert!(
                is_same(&mixed(one, other, 100.0, &PARTS), other),
                "{second} after {first}"
            );
        }
    }

    #[test]
    fn a_part_is_from_the_theme_that_was_asked_for() {
        for part in [Part::Shapes, Part::Files, Part::Text] {
            let made = mixed(&ember(), &den(), 0.0, &[part]);
            assert!(is_same(&made, &taken(&ember(), &den(), &[part])), "{}", part.name());
        }
        // A part that is said to be from the first one is as one that isn't named.
        let parts = PARTS.map(|part| (part, Which::One)).into();
        let made = blended(&ember(), &den(), &Mix { colors: 0.0, parts }, &seen_of);
        assert_eq!(made, mixed(&ember(), &den(), 0.0, &[]));
    }

    fn assert_read(theme: &Theme, is_dark_side: bool, what: &str) {
        let (seen, named) = (seen_of(theme, is_dark_side), palette_of(theme, is_dark_side));
        let [sheet, text, quiet] = ["sheet", "text", "quiet"].map(|key| of(&seen, key));
        assert_eq!(is_dark(sheet), is_dark_side, "{what}");
        let is_plain = contrast(text, sheet) >= 7.0 && contrast(quiet, sheet) >= 4.5;
        assert!(is_plain, "{text} and {quiet}, {what}");
        let signs = std::iter::once("accent").chain(SIGNS).filter_map(|key| named.get(key));
        for color in signs.flat_map(|fill| colors_of(fill)) {
            assert!(contrast(&color, sheet) >= 3.0, "{color}, {what}");
        }
    }

    #[test]
    fn on_the_whole_way_from_one_theme_to_another_all_can_be_read() {
        for (one, other) in pairs(&looks()) {
            for colors in (5..100_u32).step_by(5) {
                let made = mixed(one, other, f64::from(colors), &[]);
                for is_dark_side in [false, true] {
                    let what = format!("{} to {} at {colors}", name_of(one), name_of(other));
                    assert_read(&made, is_dark_side, &what);
                }
            }
        }
    }

    #[test]
    fn the_light_behind_the_window_is_in_the_color_that_its_theme_has_for_it() {
        let named = |color: &str| Some(color.to_owned());
        let glowing = with_one(&plain(""), "glowFrom", "own");
        let colors = [("glow", named("#ffbbcc")), ("accent", named("#c81e1e"))];
        let one = with_colors(&glowing, false, colors);
        let other = with_one(&glowing, "scene", "sea");
        let other = with_colors(&other, false, [("glow", named("#8899ff"))]);
        let made = palette_of(&mixed(&one, &other, 0.0, &[Part::Background]), false);
        let made: BTreeMap<&str, &str> = made.iter().map(|(key, color)| (key, color.as_str())).collect();
        assert_eq!(made, BTreeMap::from([("glow", "#8899ff"), ("accent", "#c81e1e")]));
        let made = palette_of(&mixed(&one, &other, 0.0, &[]), false);
        assert_eq!(of(&made, "glow"), "#ffbbcc");
    }

    #[test]
    fn a_color_goes_the_shorter_way_round_the_wheel() {
        let [rose, coral] = [350.0, 20.0].map(|h| {
            let accent = color_of(Lch { l: 0.5, c: 0.15, h });
            with_colors(&plain(""), false, [("accent", Some(accent))])
        });
        let Lch { c, h, .. } = lch_of(of(&palette_of(&mixed(&rose, &coral, 50.0, &[]), false), "accent"));
        assert!(way_round(5.0, h).abs() < 4.0 && c > 0.13, "{c} and {h}");
    }

    #[test]
    fn a_sign_keeps_its_drawing_also_where_the_other_theme_has_one_by_the_same_name() {
        let made = mixed(&bay(), &ember(), 0.0, &[Part::Bars]);
        assert_eq!(paint_of_sign(&made, "emblem"), "#ff5c7a");
        assert_eq!(paint_of_sign(&made, "folderSign"), "#1f6fa8");
    }

    #[test]
    fn a_font_that_is_black_by_itself_gets_no_heavier_from_the_other_themes_head() {
        let mut loud = with_one(&den(), "headWeight", "thin");
        loud.insert("headFont".into(), "Impact".into());
        let made = mixed(&loud, &ember(), 0.0, &[Part::Bars]);
        assert_eq!(style_of(&made)["headWeight"], "thin");
    }

    #[test]
    fn a_scene_that_was_drawn_for_the_dark_is_light_behind_a_light_window() {
        let mut light = bay();
        light.insert("mode".into(), "light".into());
        let made = mixed(&light, &ember(), 0.0, &[Part::Background]);
        assert_eq!(paint_of(&made, "scene"), "#3a1a22");
        assert!(lch_of(&paint_of(&made, "scene-light")).l > 0.75);
    }

    #[test]
    fn nothing_that_is_given_is_changed() {
        let all = looks();
        for (one, other) in pairs(&all) {
            mixed(one, other, 50.0, &PARTS);
        }
        assert_eq!(json!(all), json!(looks()));
    }

    /// What a line of the list is about, as it is made now.
    fn made_of(tag: &str) -> String {
        let is_whole = tag.contains(" whole ");
        let words: Vec<&str> = tag.split(' ').filter(|word| *word != "whole").collect();
        if let Some(("smeared", theme)) = tag.split_once(' ') {
            return is_smeared(&serde_json::from_str(theme).unwrap()).to_string();
        }
        let (one, second) = (look_by(words[1]), look_by(words[2]));
        // Where a look is mixed with itself, it is one theme and no copy.
        let other = if words[1] == words[2] { &one } else { &second };
        match words[..] {
            ["alike", _, _] => js::fixed(likeness(&one, other, &seen_of), 12),
            ["mix", _, _, colors, parts] => told(&mixed(&one, other, js::number(colors), &parts_in(parts)), is_whole),
            ["join", _, _, parts] => told(&joined(&one, other, &parts_in(parts)), is_whole),
            _ => panic!("no line {tag}"),
        }
    }

    #[test]
    fn what_becomes_of_two_looks_and_how_alike_they_are_is_what_it_always_was() {
        for (tag, gold) in lines_of(include_str!("gold/garden_mix.txt")) {
            assert_eq!(made_of(tag), gold, "{tag}");
        }
    }
}
