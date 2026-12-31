//! Puts a drawing into a theme with what shows it. Most drawings are seen where their names say as soon as they are there.
//! Some are not until a theme chooses them: a scene, a frame round what is selected, the window's own buttons.

use super::agent::changes::with_drawing;
use super::agent::names::{Use, named_by};
use super::drawn::dressed::{SIDES, Side, dressed};
use super::drawn::maker::Use as Ground;
use super::theme::{Theme, side_of, style_of, with_side, with_style};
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
    let is_of_islands = style_of(theme).get("sheet").and_then(Json::as_str) == Some("islands");
    match (named.used, named.kind.as_deref()) {
        (Use::Button, _) => choosing(&drawn, "buttons", "own", None),
        (Use::Frame, Some("selected")) => choosing(&drawn, "marks", "frame", side),
        // Islands are cards as well.
        (Use::Frame, Some("card")) if !is_of_islands => choosing(&drawn, "tiles", "card", side),
        _ => drawn,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::making::agent::names::names;
    use crate::making::chance::dice;
    use crate::making::theme::drawings_of;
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
        let plain = super::super::theme::plain("Plain");
        let style = |name: &str| {
            let mut style = style_of(&with_shown(&plain, name, SVG)).clone();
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
}
