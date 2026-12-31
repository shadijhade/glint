//! How the ways of a part are seen: in a small window of Glint, from close by where that would be too small, and as
//! words.

use super::near::{as_svg, look_at};
use super::small::nothing;
use crate::making::color::{each_of, is_dark as is_dark_color, mixed};
use crate::making::poster::look::{Look, ink_of};
use crate::making::theme::{Seen, Theme, plain, side_key, with_style};
use crate::pages::ways::{Says, with_keys};
use crate::sdk::fault::Done;
use crate::sdk::looks::{self, Shows};
use crate::sdk::picture::Seen as Picture;
use crate::sdk::talk::Going;
use serde_json::json;
use std::rc::Rc;

/// What makes the picture of a look, seen on its dark side or on its light one.
pub type Pictures = Rc<dyn Fn(Theme, bool) -> Going<Done<Picture>>>;

/// A look in a small window that `shows` these. Options that would only hide what it is about are as `pose` has them.
#[must_use]
pub fn small(shows: Shows, pose: Says) -> Pictures {
    Rc::new(move |look, is_dark| {
        let picture = looks::picture(&with_keys(&look, &pose), is_dark, shows);
        Box::pin(async move { Ok(picture) })
    })
}

/// A part of the window from close by, which `draws` it. `corner` says the color that there is where its first corner
/// is.
#[must_use]
pub fn near(draws: fn(&Look) -> String, corner: fn(&Look) -> String) -> Pictures {
    Rc::new(move |theme, is_dark| {
        Box::pin(async move {
            let seen = Seen::of_texts(&looks::colors(&theme, is_dark).await?);
            let look = look_at(&theme, &seen);
            let drawing = as_svg(&look, &draws(&look));
            let ground = corner(&look);
            let covered = covered(&drawing, &ground, &ink_of(&look, &ground), is_dark);
            Ok(looks::picture(&covered, is_dark, Shows::Cover))
        })
    })
}

/// A look with nothing but `drawing` to be seen. So a tile has it as large as it has a small window, and Glint turns it
/// round where one reads from the right.
fn covered(drawing: &str, window: &str, text: &str, is_dark: bool) -> Theme {
    // Of a color in the middle between light and dark, Glint would take light text for dark text.
    let end = if is_dark_color(text) { "#ffffff" } else { "#000000" };
    let ground = each_of(window, |color| mixed(color, end, 0.06));
    with_style(
        &plain(""),
        [
            ("scene", Some(json!("own"))),
            ("sceneStrength", Some(json!(100))),
            ("glowStrength", Some(json!(0))),
            ("stickers", Some(json!([nothing()]))),
            ("drawings", Some(json!({ "scene": drawing }))),
            (
                side_key(is_dark),
                Some(json!({ "window": ground, "text": text, "quiet": text })),
            ),
        ],
    )
}
