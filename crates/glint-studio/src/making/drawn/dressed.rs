//! Puts a drawing into a theme so that it is seen. Some options are the same for the light and the dark: where only one
//! of them gets a drawing, the other is told to stay as it was.

use super::maker::Use;
use crate::making::theme::{Theme, side_of, style_of, with_colors, with_side, with_style};
use serde_json::{Map, Value as Json};

/// The light or the dark side of a theme.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Side {
    /// As it is in the light.
    Light,
    /// As it is in the dark.
    Dark,
}

impl Side {
    /// As a theme names it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }

    /// The side by this name.
    #[must_use]
    pub fn of(name: &str) -> Option<Self> {
        SIDES.into_iter().find(|one| one.name() == name)
    }

    /// The dark side if `is_dark`, else the light one.
    #[must_use]
    pub const fn of_dark(is_dark: bool) -> Self {
        if is_dark { Self::Dark } else { Self::Light }
    }

    /// Whether it is the dark one.
    #[must_use]
    pub const fn is_dark(self) -> bool {
        matches!(self, Self::Dark)
    }
}

/// Both of them.
pub const SIDES: [Side; 2] = [Side::Light, Side::Dark];

/// Nothing that can be seen, for the head of a side without a drawing there: or else it would have the scene.
pub const NOTHING: &str = "<svg viewBox='0 0 20 1'><path d='M0 0h20v1z' fill='@sheet' fill-opacity='.01'/></svg>";

/// `theme` with the drawing `svg` behind its window, all over it, or behind the folder's name: in the light and in the
/// dark, or on one `side` alone. What would hide the drawing is taken out of the theme.
#[must_use]
pub fn dressed(theme: &Theme, what: Use, svg: &str, side: Option<Side>) -> Theme {
    let mut drawings = match style_of(theme).get("drawings") {
        Some(Json::Object(drawings)) => drawings.clone(),
        _ => Map::new(),
    };
    let name = side.map_or_else(
        || what.name().to_owned(),
        |side| format!("{}-{}", what.name(), side.name()),
    );
    drawings.insert(name, Json::from(svg));
    // One for a side alone goes before the one for both.
    if side.is_none() {
        for one in SIDES {
            drawings.shift_remove(&format!("{}-{}", what.name(), one.name()));
        }
    }
    let made = match what {
        Use::Head => with_head(theme, drawings, side),
        Use::Scene => with_ground(&without_cover(theme, drawings, side), what, side),
        Use::Pattern => with_ground(
            &with_style(theme, [("drawings", Some(Json::Object(drawings)))]),
            what,
            side,
        ),
    };
    unhidden(made, what, side)
}

/// `theme` where nothing that a side says for itself alone hides `what` was put there: on both sides, or on one.
fn unhidden(theme: Theme, what: Use, side: Option<Side>) -> Theme {
    let sides = SIDES.into_iter().filter(|one| side.is_none_or(|side| side == *one));
    sides.fold(theme, |theme, side| {
        let own = side_of(&theme, side.is_dark());
        let strength = format!("{}Strength", what.name());
        let is_none = own.get(&strength).and_then(Json::as_i64) == Some(0);
        let (key, said) = match what {
            Use::Head if own.contains_key("headCover") => ("headCover", Some("scene".into())),
            Use::Scene | Use::Pattern if is_none => (strength.as_str(), None),
            _ => return theme,
        };
        with_side(&theme, side.is_dark(), [(key, said)])
    })
}

/// Whether a drawing called so is among `drawings`. One without anything in it is none.
fn has(drawings: &Map<String, Json>, name: &str) -> bool {
    drawings.get(name).is_some_and(is_something)
}

/// What a script takes for true.
fn is_something(value: &Json) -> bool {
    match value {
        Json::Null => false,
        Json::Bool(is_so) => *is_so,
        Json::Number(number) => number.as_f64().is_some_and(|number| number != 0.0 && !number.is_nan()),
        Json::String(text) => !text.is_empty(),
        Json::Array(_) | Json::Object(_) => true,
    }
}

/// `theme` with its `drawings` behind the head.
fn with_head(theme: &Theme, mut drawings: Map<String, Json>, side: Option<Side>) -> Theme {
    let style = style_of(theme);
    let head = style.get("head");
    if let Some(side) = side
        && style.get("headCover").and_then(Json::as_str) != Some("scene")
    {
        drawings.shift_remove("head");
        let other = if side.is_dark() { "head-light" } else { "head-dark" };
        drawings.insert(other.into(), Json::from(NOTHING));
    }
    let head = head.filter(|head| head.as_str() != Some("hidden")).cloned();
    with_style(
        theme,
        [
            ("drawings", Some(Json::Object(drawings))),
            ("headCover", Some(Json::from("scene"))),
            ("head", head),
        ],
    )
}

/// `theme` with its own scene or pattern, on both sides or on one.
fn with_ground(theme: &Theme, what: Use, side: Option<Side>) -> Theme {
    let style = style_of(theme);
    let strength = format!("{}Strength", what.name());
    let is_hidden = style
        .get(&strength)
        .and_then(Json::as_f64)
        .is_some_and(|strength| strength == 0.0);
    let shown = with_style(
        theme,
        [
            (
                what.name().to_owned(),
                if side.is_some() {
                    style.get(what.name()).cloned()
                } else {
                    Some("own".into())
                },
            ),
            (
                strength.clone(),
                if is_hidden { None } else { style.get(&strength).cloned() },
            ),
        ],
    );
    let of_side = |one: Side| -> Option<String> {
        let side = side?;
        if one == side {
            return Some("own".into());
        }
        if is_hidden {
            return Some("none".into());
        }
        side_of(theme, one.is_dark())
            .get(what.name())
            .and_then(Json::as_str)
            .map(str::to_owned)
    };
    SIDES.into_iter().fold(shown, |theme, one| {
        with_colors(&theme, one.is_dark(), [(what.name(), of_side(one))])
    })
}

/// `theme` with its `drawings`, and with a scene that stays behind the window, where the head would have taken it.
fn without_cover(theme: &Theme, mut drawings: Map<String, Json>, side: Option<Side>) -> Theme {
    let with = |drawings: Map<String, Json>| with_style(theme, [("drawings", Some(Json::Object(drawings)))]);
    if style_of(theme).get("headCover").and_then(Json::as_str) != Some("scene") || has(&drawings, "head") {
        return with(drawings);
    }
    let sides = side.map_or_else(|| SIDES.to_vec(), |side| vec![side]);
    let bare: Vec<Side> = sides
        .into_iter()
        .filter(|one| !has(&drawings, &format!("head-{}", one.name())))
        .collect();
    if bare.len() == SIDES.len() {
        return with_style(theme, [("drawings", Some(Json::Object(drawings))), ("headCover", None)]);
    }
    for one in bare {
        drawings.insert(format!("head-{}", one.name()), Json::from(NOTHING));
    }
    with(drawings)
}
