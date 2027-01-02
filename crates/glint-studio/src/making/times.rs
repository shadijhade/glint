//! A look as Glint wears it at one time of the day, and in one kind of place.

use super::js;
use super::theme::{Theme, style_of};
use glint_model::style::{MoodOverride, PlaceKind, Style};
use serde_json::Value as Json;

/// The style of `theme` as Glint reads it.
fn read(theme: &Theme) -> Option<Style> {
    serde_json::from_value(Json::Object(style_of(theme).clone())).ok()
}

/// `theme` with `style` in the place of its own.
fn wearing(theme: &Theme, style: &Style) -> Theme {
    let mut made = theme.clone();
    if let Ok(style) = serde_json::to_value(style) {
        made.insert("style".to_owned(), style);
    }
    made
}

/// The minutes after midnight at which `theme` says what it is like then, the earliest first. There are none where it
/// is the same all day.
#[must_use]
pub fn times_of(theme: &Theme) -> Vec<u16> {
    let Some(cycle) = style_of(theme).get("cycle").and_then(|_| read(theme)?.cycle) else {
        return Vec::new();
    };
    cycle.stops().iter().map(|stop| stop.minute).collect()
}

/// What `theme` is like so many minutes after midnight, in the light or in the dark. It says nothing of the other side,
/// and nothing of the day any more.
#[must_use]
pub fn at_time(theme: &Theme, is_dark: bool, minute: u16) -> Theme {
    let Some(style) = read(theme) else { return theme.clone() };
    let style = style.resolved_for(is_dark);
    match &style.cycle {
        Some(cycle) => wearing(theme, &cycle.at(&style, minute)),
        None => theme.clone(),
    }
}

/// The kinds of places where `theme` is another than elsewhere.
#[must_use]
pub fn places_of(theme: &Theme) -> Vec<PlaceKind> {
    if !style_of(theme).contains_key("moods") {
        return Vec::new();
    }
    let has_one = |(kind, mood): (PlaceKind, &MoodOverride)| (!mood.is_empty()).then_some(kind);
    read(theme).map_or_else(Vec::new, |style| style.moods.iter().filter_map(has_one).collect())
}

/// What `theme` is like in a place of this `kind`, in the light or in the dark.
#[must_use]
pub fn in_place(theme: &Theme, is_dark: bool, kind: PlaceKind) -> Theme {
    let Some(style) = read(theme) else { return theme.clone() };
    let mut style = style.resolved_for(is_dark).in_place(kind, is_dark).into_owned();
    style.moods = Style::default().moods;
    wearing(theme, &style)
}

/// The minute of a day at `hour`, which can have parts of an hour.
#[must_use]
pub fn minute_at(hour: f64) -> u16 {
    glint_model::num::saturating_u16(js::round(hour * 60.0)) % (24 * 60)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::making::theme::{is_same, palette_of, plain, with_style};
    use serde_json::json;

    fn theme() -> Theme {
        let style = json!({
            "dark": { "window": "#101820", "sheet": "#182028", "glowStrength": 20 },
            "light": { "window": "#f0f4f8" },
            "cycle": { "stops": [
                { "hour": 6.5, "dark": { "window": "#302018" }, "glowStrength": 80 },
                { "hour": 18, "light": { "window": "#ffe0c0" }, "glowStrength": 40 },
            ] },
            "moods": { "music": { "accent": "#ff8800" }, "pictures": {} },
        });
        with_style(
            &plain("Mine"),
            style
                .as_object()
                .expect("a style")
                .iter()
                .map(|(key, value)| (key.clone(), Some(value.clone()))),
        )
    }

    #[test]
    fn a_look_is_what_it_says_at_its_own_times_and_between_them_on_its_way() {
        let theme = theme();
        assert_eq!(times_of(&theme), [390, 1080]);
        let dawn = at_time(&theme, true, 390);
        assert_eq!(
            palette_of(&dawn, true).get("window").map(String::as_str),
            Some("#302018")
        );
        assert_eq!(
            style_of(&dawn)["glowStrength"],
            json!(80),
            "the time says it, and not the side"
        );
        let dusk = at_time(&theme, true, 1080);
        assert_eq!(
            palette_of(&dusk, true).get("window").map(String::as_str),
            Some("#101820")
        );
        let between = at_time(&theme, true, 735);
        assert_ne!(
            palette_of(&between, true).get("window"),
            palette_of(&dawn, true).get("window")
        );
        assert_eq!(times_of(&dawn), [0; 0]);
        assert!(is_same(&at_time(&plain("Mine"), true, 100), &plain("Mine")));
    }

    #[test]
    fn a_look_has_another_accent_among_the_music() {
        let theme = theme();
        assert_eq!(places_of(&theme), [PlaceKind::Music]);
        let among = in_place(&theme, false, PlaceKind::Music);
        assert_eq!(
            palette_of(&among, false).get("accent").map(String::as_str),
            Some("#ff8800")
        );
        let elsewhere = in_place(&theme, false, PlaceKind::Videos);
        assert_eq!(palette_of(&elsewhere, false).get("accent"), None);
        assert_eq!(minute_at(6.5), 390);
        assert_eq!(minute_at(24.0), 0);
    }
}
