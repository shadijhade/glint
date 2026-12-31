//! A look as it is in a small window that shows only what is behind everything.

use crate::making::drawn::maker::Use;
use crate::making::theme::{Theme, drawings_of, with_style};
use serde_json::{Map, Value as Json, json};

/// A sticker that isn't seen: without any, the cover of a look has a large folder on it.
#[must_use]
pub fn nothing() -> Json {
    json!({ "draw": "circle", "on": "head", "size": 14, "strength": 0 })
}

/// `theme` with nothing in front of what is behind its window, or behind the folder's name where that is the `of`.
#[must_use]
pub fn bare(theme: &Theme, of: Use) -> Theme {
    let mut seen = with_style(theme, [("stickers", Some(json!([nothing()])))]);
    seen.insert("name".into(), Json::from(""));
    if of == Use::Head {
        return seen;
    }
    // A cover has the drawing for the header all over it, whether the window shows that or not.
    let is_other = |name: &str| name != "head" && !name.starts_with("head-");
    let drawings = drawings_of(theme).iter().filter(|(name, _)| is_other(name));
    let drawings: Map<String, Json> = drawings.map(|(name, svg)| (name.clone(), svg.clone())).collect();
    with_style(
        &seen,
        [
            ("headCover", Some(json!("none"))),
            ("drawings", Some(Json::Object(drawings))),
        ],
    )
}
