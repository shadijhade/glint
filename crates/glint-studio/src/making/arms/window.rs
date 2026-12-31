//! A theme for the whole window from a coat of arms.

use super::blazon::Arms;
use super::colors::{day_of, deep, livery_of, night_of};
use super::draw::{GIVEN, charge_of, shield_of};
use super::manners::{MANNERS, Manner};
use crate::making::chance::dice_of;
use crate::making::js;
use crate::making::record::Record;
use crate::making::theme::Theme;
use serde_json::{Map, Value as Json, json};

/// The fonts for a folder's name, each with its weight. Windows has all of them since its version 10.
const FONTS: [(&str, &str); 5] = [
    ("Constantia", "regular"),
    ("Cambria", "semibold"),
    ("Georgia", "regular"),
    ("Palatino Linotype", "regular"),
    ("Sitka Heading", "semibold"),
];

/// What a theme from a coat of arms is called when nobody gives it a name.
pub const NAME: &str = "A coat of arms";

/// A theme for both the light and the dark in the colors of a house, with its shield, its charge and its field.
#[must_use]
pub fn theme_of(arms: &Arms, name: &str) -> Theme {
    let livery = livery_of(arms);
    // One after another, the arms of a name have other windows and other fonts too.
    let mut first = dice_of(&format!("{} window", arms.name));
    let manner = first.mixed(&MANNERS)[arms.nth % MANNERS.len()];
    let Manner {
        is_deep,
        style: own,
        day,
        night,
        drawings,
        stickers,
    } = manner(arms, &livery);
    let is_deep = is_deep.unwrap_or(false);
    let (head_font, head_weight) = first.mixed(&FONTS)[arms.nth % FONTS.len()];
    // The sign on a folder is white, unless that would be on gold or on nothing.
    let on_folder = if own.get("icons").and_then(Json::as_str) == Some("line") {
        "@accent".to_owned()
    } else if livery.is_gold {
        deep(&livery.colour, 0.42, 1.0)
    } else {
        "@color".to_owned()
    };
    let light = day_of(&livery, is_deep).merged(&day.unwrap_or_default());
    let dark = night_of(&livery, is_deep).merged(&night.unwrap_or_default());
    let mut style: Map<String, Json> = js::object([
        ("light", Some(Json::Object(light.to_json()))),
        ("dark", Some(Json::Object(dark.to_json()))),
        ("headWeight", Some(json!(head_weight))),
        // The name has the head for itself and the shield.
        ("headPicture", Some(json!(false))),
        ("headChips", Some(json!(false))),
        ("headBand", Some(json!(false))),
        ("glowFrom", Some(json!("own"))),
        ("glowStrength", Some(json!(28))),
    ]);
    style.extend(own);
    let drawn: Record<String> = [
        ("shield", shield_of(arms)),
        ("charge", charge_of(arms, GIVEN)),
        ("sign", charge_of(arms, &on_folder)),
    ]
    .into_iter()
    .collect();
    let drawn = drawn.merged(&drawings.unwrap_or_default());
    style.insert("emblem".into(), json!("own:charge"));
    style.insert("folderSign".into(), json!("own:sign"));
    style.insert("stickers".into(), Json::Array(stickers));
    style.insert("drawings".into(), Json::Object(drawn.to_json()));
    js::object([
        ("glint", Some(json!("theme"))),
        ("version", Some(json!(1))),
        ("name", Some(json!(name))),
        ("headFont", Some(json!(head_font))),
        ("style", Some(Json::Object(style))),
    ])
}
