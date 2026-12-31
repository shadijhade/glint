//! Puts a drawing into a theme with what shows it. Most drawings are seen where their names say as soon as they are there.
//! Some are not until a theme chooses them: a scene, a frame round what is selected, the window's own buttons.

use super::agent::changes::with_drawing;
use super::agent::names::{Named, Use, named_by};
use super::drawn::dressed::{NOTHING, SIDES, Side, dressed};
use super::drawn::maker::Use as Ground;
use super::theme::{Theme, drawings_of, side_of, style_of, with_side, with_style};
use glint_model::style::Drawing;
use serde_json::Value as Json;

/// `theme` with `value` chosen as `key` for one `side` alone, or for both.
fn choosing(theme: &Theme, key: &str, value: &str, side: Option<Side>) -> Theme {
    let own = |side: Side| side_of(theme, side.is_dark()).get(key).and_then(Json::as_str);
    let on_side = |theme: &Theme, side: Side| with_side(theme, side.is_dark(), [(key, Some(value.into()))]);
    if let Some(side) = side {
        let seen = own(side).or_else(|| style_of(theme).get(key)?.as_str());
        return if seen == Some(value) {
            theme.clone()
        } else {
            on_side(theme, side)
        };
    }
    let chosen = with_style(theme, [(key, Some(value.into()))]);
    // What a side has for itself would go before that.
    let otherwise = SIDES.into_iter().filter(|side| own(*side).is_some());
    otherwise.fold(chosen, |theme, side| on_side(&theme, side))
}

/// `theme` with the drawing `svg` by this `name`, which is seen then where a drawing called so is.
#[must_use]
pub fn with_shown(theme: &Theme, name: &str, svg: &str) -> Theme {
    let named = named_by(name);
    let side = named.side.and_then(Side::of);
    if let Some(ground) = Ground::of(named.used.name()) {
        return dressed(theme, ground, svg, side);
    }
    let drawn = with_drawing(theme, name, Some(svg));
    let says = |key: &str| style_of(theme).get(key).and_then(Json::as_str);
    let is_of_islands = says("sheet") == Some("islands");
    match (named.used, named.kind.as_deref()) {
        (Use::Button, _) => choosing(&drawn, "buttons", "own", None),
        (Use::Frame, Some("selected")) => choosing(&drawn, "marks", "frame", side),
        // Islands are cards as well.
        (Use::Frame, Some("card")) if !is_of_islands => choosing(&drawn, "tiles", "card", side),
        // A toolbar that is flat has no edge, and an address without a box has none either.
        (Use::Frame, Some("bar")) if says("barShape") == Some("flat") => with_style(&drawn, [("barShape", None)]),
        (Use::Frame, Some("field")) if matches!(says("address"), Some("line" | "plain")) => {
            with_style(&drawn, [("address", None)])
        }
        _ => drawn,
    }
}

/// Whether two texts are the same drawing. Glint writes each in a way of its own.
#[must_use]
pub fn is_drawn_as(one: &str, other: &str) -> bool {
    let read = |svg: &str| Drawing::read(svg).ok().map(|drawing| drawing.text().to_owned());
    one == other || read(one).is_some_and(|one| Some(one) == read(other))
}

/// The option that has a drawing be seen, and what that says then.
fn shown_by(named: &Named) -> Option<(&'static str, &'static str)> {
    match (named.used, named.kind.as_deref()) {
        (Use::Scene, _) => Some(("scene", "own")),
        (Use::Pattern, _) => Some(("pattern", "own")),
        (Use::Head, _) => Some(("headCover", "scene")),
        (Use::Button, _) => Some(("buttons", "own")),
        (Use::Frame, Some("selected")) => Some(("marks", "frame")),
        _ => None,
    }
}

/// `theme` without the drawing by this `name`. Where that was the last one of its kind, nothing asks for one any more.
#[must_use]
pub fn without_shown(theme: &Theme, name: &str) -> Theme {
    let named = named_by(name);
    let bare = with_drawing(theme, name, None);
    let Some((key, value)) = shown_by(&named) else {
        return bare;
    };
    // The window's buttons are chosen together.
    let is_alike = |other: &Named| other.used == named.used && (named.used == Use::Button || other.base == named.base);
    // The names of those that are left, for both sides or for this one. One for a side alone can be there only so that
    // the other side's isn't seen on it.
    let left = |side: Option<Side>| -> Vec<String> {
        let all = drawings_of(&bare).iter().filter(|(name, svg)| {
            let other = named_by(name);
            let is_seen_there = side.is_none() || other.side.is_none() || other.side == side.map(Side::name);
            is_alike(&other) && is_seen_there && !svg.as_str().is_some_and(|svg| is_drawn_as(svg, NOTHING))
        });
        all.map(|(name, _)| name.clone()).collect()
    };
    let mut made = bare.clone();
    if left(None).is_empty() {
        for side in SIDES {
            made = with_drawing(&made, &format!("{}-{}", named.base, side.name()), None);
        }
        if style_of(&made).get(key).and_then(Json::as_str) == Some(value) {
            made = with_style(&made, [(key, None)]);
        }
    }
    for side in SIDES {
        let own = side_of(&made, side.is_dark()).get(key).and_then(Json::as_str);
        if own == Some(value) && left(Some(side)).is_empty() {
            made = with_side(&made, side.is_dark(), [(key, None)]);
        }
    }
    made
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::making::agent::names::names;
    use crate::making::chance::dice;
    use crate::making::theme::{is_same, plain};
    use crate::making::wholes::thrown;
    use glint_model::style::Style;
    use glint_model::style::craft::pad;

    const SVG: &str = "<svg viewBox='0 0 48 48'><path d='M4 4h40v40z' fill='@accent'/></svg>";

    /// The style of a theme as Glint reads it.
    fn read(theme: &Theme) -> Style {
        let style = Json::Object(style_of(theme).clone());
        serde_json::from_value(style).expect("a style")
    }

    #[test]
    fn a_drawing_is_seen_then_as_if_it_was_drawn_in_glint() {
        let mut dice = dice(48.0);
        for name in names() {
            for name in [name.clone(), format!("{name}-dark"), format!("{name}-light")] {
                let theme = thrown::look("Thrown", &mut dice, &["leaf", "moon"]);
                let made = with_shown(&theme, &name, SVG);
                assert_eq!(drawings_of(&made).get(&name), Some(&Json::from(SVG)), "{name}");
                let shown = read(&made);
                let mut again = shown.clone();
                pad::show(&mut again, &name);
                assert_eq!(again, shown, "{name} isn't seen yet");
            }
        }
    }

    #[test]
    fn only_what_shows_it_is_chosen() {
        let bare = plain("Plain");
        let style = |name: &str| {
            let mut style = style_of(&with_shown(&bare, name, SVG)).clone();
            style.shift_remove("drawings");
            Json::Object(style)
        };
        let [none, frame] = [serde_json::json!({}), serde_json::json!({ "marks": "frame" })];
        for name in [
            "folder",
            "folder-back",
            "ext-rs-dark",
            "frame-head",
            "place-home",
            "moon",
        ] {
            assert_eq!(style(name), none, "{name}");
        }
        assert_eq!(style("frame-selected"), frame);
        assert_eq!(style("frame-selected-dark"), serde_json::json!({ "dark": frame }));
        assert_eq!(style("frame-card"), serde_json::json!({ "tiles": "card" }));
        assert_eq!(style("btn-close-dark"), serde_json::json!({ "buttons": "own" }));
    }

    #[test]
    fn a_frame_gets_an_edge_to_be_on() {
        let own = |key: &str, value: &str| with_style(&plain("Plain"), [(key, Some(Json::from(value)))]);
        let said = |theme: &Theme, key: &str| style_of(theme).get(key).cloned();
        assert_eq!(
            said(&with_shown(&own("barShape", "flat"), "frame-bar", SVG), "barShape"),
            None
        );
        let strip = with_shown(&own("barShape", "strip"), "frame-bar", SVG);
        assert_eq!(said(&strip, "barShape"), Some(Json::from("strip")));
        for (address, is_boxed) in [("line", false), ("plain", false), ("pill", true), ("box", true)] {
            let made = with_shown(&own("address", address), "frame-field", SVG);
            assert_eq!(said(&made, "address").is_some(), is_boxed, "{address}");
        }
    }

    #[test]
    fn a_look_is_as_it_was_when_its_drawing_is_taken_away_again() {
        let theme = plain("Plain");
        for name in names() {
            for name in [name.clone(), format!("{name}-dark"), format!("{name}-light")] {
                let back = without_shown(&with_shown(&theme, &name, SVG), &name);
                let side = named_by(&name).side.is_some_and(|side| side == "dark");
                let is_card = name.starts_with("frame-card");
                assert_eq!(is_same(&back, &theme), !is_card, "{name} {side}: {back:?}");
            }
        }
    }

    #[test]
    fn what_is_left_is_still_seen() {
        let theme = plain("Plain");
        let both = with_shown(&with_shown(&theme, "btn-min", SVG), "btn-close", SVG);
        let one = without_shown(&both, "btn-min");
        assert_eq!(style_of(&one).get("buttons"), Some(&Json::from("own")));
        assert!(is_same(&without_shown(&one, "btn-close"), &theme));
        // One side had the other one, which goes on there.
        let scenes = with_shown(&with_shown(&theme, "scene", SVG), "scene-dark", SVG);
        let one = without_shown(&scenes, "scene-dark");
        assert_eq!(style_of(&one).get("scene"), Some(&Json::from("own")));
        assert_eq!(drawings_of(&one).len(), 1);
    }
}
