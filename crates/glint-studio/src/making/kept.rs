//! What of a sidebar is kept clear for the stickers that nothing is to lie over, just as Glint does it.

use super::js;
use serde_json::Value as Json;

/// What a sticker says of its place, as far as it matters here.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Stuck {
    /// The part of the window that it is on.
    pub on: Option<String>,
    /// The corner, side or middle that it keeps to.
    pub at: Option<String>,
    /// How far it is from there, down or up.
    pub y: Option<f64>,
    /// How wide its part of the window has to be for it.
    pub room: Option<f64>,
    /// Whether nothing is to lie over it.
    pub keeps_clear: Option<bool>,
}

impl Stuck {
    /// What the sticker that a theme writes like this says of its place.
    #[must_use]
    pub fn of(sticker: &Json) -> Self {
        let text = |key: &str| sticker.get(key).and_then(Json::as_str).map(str::to_owned);
        let number = |key: &str| sticker.get(key).and_then(Json::as_f64);
        Self {
            on: text("on"),
            at: text("at"),
            y: number("y"),
            room: number("room"),
            keeps_clear: sticker.get("keepsClear").and_then(Json::as_bool),
        }
    }
}

/// How wide and how high a part of the window is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Room {
    /// How wide.
    pub wide: f64,
    /// How high.
    pub high: f64,
}

/// How much of the top and of the foot of a sidebar is kept clear.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Kept {
    /// From its top.
    pub top: f64,
    /// From its foot.
    pub foot: f64,
}

/// How much of the sidebar's height is kept clear for one at the most: it isn't there where it would need more.
const MOST: f64 = 0.34;

/// How far into the sidebar nothing else is, from its top or from its foot, for a sticker so `tall`.
fn far_of(sticker: &Stuck, tall: f64) -> f64 {
    let at = sticker.at.as_deref().unwrap_or("bottom-end");
    let is_at_an_end = at.starts_with("top") || at.starts_with("bottom");
    let keeps = sticker.keeps_clear.unwrap_or(false) && sticker.on.as_deref() == Some("sidebar") && is_at_an_end;
    if keeps {
        js::larger(0.0, sticker.y.unwrap_or(24.0) + tall)
    } else {
        0.0
    }
}

/// Whether a part of the window that is so wide and high has room for a sticker so `tall`.
#[must_use]
pub fn has_room(sticker: &Stuck, part: Room, tall: f64) -> bool {
    part.wide >= sticker.room.unwrap_or(0.0) && far_of(sticker, tall) <= part.high * MOST
}

/// How much of the top and of the foot of a sidebar is kept clear for those of `all`, where each is as tall as
/// `tall_of` says.
#[must_use]
pub fn kept_clear<One>(
    all: &[One],
    stuck_of: impl Fn(&One) -> Stuck,
    sidebar: Room,
    tall_of: impl Fn(&One) -> f64,
) -> Kept {
    let mut kept = Kept::default();
    for one in all {
        let (sticker, tall) = (stuck_of(one), tall_of(one));
        if !has_room(&sticker, sidebar, tall) {
            continue;
        }
        let far = far_of(&sticker, tall);
        if sticker.at.as_deref().is_some_and(|at| at.starts_with("top")) {
            kept.top = kept.top.max(far);
        } else {
            kept.foot = kept.foot.max(far);
        }
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_sidebar_keeps_clear_what_its_stickers_ask_for_if_it_has_the_room() {
        let stickers = [
            json!({"on": "sidebar", "at": "top-start", "y": 10, "keepsClear": true}),
            json!({"on": "sidebar", "keepsClear": true}),
            json!({"on": "sidebar", "at": "bottom", "y": 400, "keepsClear": true}),
            json!({"on": "sidebar", "at": "bottom-end", "room": 500, "keepsClear": true}),
            json!({"on": "window", "at": "top", "keepsClear": true}),
            json!({"on": "sidebar", "at": "center", "keepsClear": true}),
        ];
        let sidebar = Room {
            wide: 240.0,
            high: 800.0,
        };
        let kept = kept_clear(&stickers, Stuck::of, sidebar, |_| 100.0);
        assert_eq!(
            kept,
            Kept {
                top: 110.0,
                foot: 124.0
            }
        );
        assert!(!has_room(&Stuck::of(&stickers[2]), sidebar, 100.0));
        assert!(has_room(&Stuck::of(&stickers[4]), sidebar, 1_000.0));
    }
}
