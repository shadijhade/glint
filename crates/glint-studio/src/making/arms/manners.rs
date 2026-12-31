//! The kinds of windows that a house can have. Each shows the arms in its own way, so that six coats of arms have six
//! windows, and not one window with six shields.

use super::behind::{rules_of, scene_of, strewn_of, strip_of};
use super::blazon::Arms;
use super::colors::{Livery, deep};
use super::draw::box_of;
use crate::making::color::{Fill, Lch, changed, text_of};
use crate::making::js;
use crate::making::record::Record;
use crate::making::theme::Palette;
use serde_json::{Map, Value as Json, json};

/// What a window has beside the colors of its house.
#[derive(Debug, Clone, PartialEq)]
pub struct Manner {
    /// Whether the window has the full color of the house round its files, by day too.
    pub is_deep: Option<bool>,
    /// What its style says.
    pub style: Map<String, Json>,
    /// The colors that it has of its own by day.
    pub day: Option<Palette>,
    /// The colors that it has of its own by night.
    pub night: Option<Palette>,
    /// Its drawings, by their names.
    pub drawings: Option<Record<String>>,
    /// What is stuck on it.
    pub stickers: Vec<Json>,
}

/// A style of these keys, in this order.
fn style_of<const COUNT: usize>(says: [(&str, Json); COUNT]) -> Map<String, Json> {
    says.into_iter().map(|(key, value)| (key.to_owned(), value)).collect()
}

/// Colors of these keys, in this order.
fn colors_of<const COUNT: usize>(colors: [(&str, String); COUNT]) -> Palette {
    colors.into_iter().collect()
}

/// The shield at the end of a head, so far from its side and with its `middle` so far down. It is at most so `wide` and
/// `high`: a long name takes three fifths of a head, which is only 300 wide in a small window, and is to be clear of
/// it.
fn shield_in(arms: &Arms, [wide, high]: [f64; 2], x: f64, middle: f64) -> Map<String, Json> {
    let own = box_of(arms);
    let size = js::round(high.min((wide * own.high) / own.wide));
    style_of([
        ("draw", json!("own:shield")),
        ("on", json!("head")),
        ("at", json!("top-end")),
        ("x", js::num(x)),
        ("y", js::num(js::round(middle - size / 2.0))),
        ("size", js::num(size)),
    ])
}

/// The shield on a head that is huge.
fn on_huge(arms: &Arms) -> Json {
    Json::Object(shield_in(arms, [84.0, 94.0], 16.0, 54.0))
}

/// The shield on a head as on a poster.
fn on_poster(arms: &Arms) -> Json {
    Json::Object(shield_in(arms, [99.0, 118.0], 16.0, 69.0))
}

/// A ground that gets a little darker toward the shield.
fn toward(color: &str) -> String {
    let darker = changed(color, |lch| Lch { l: lch.l * 0.86, ..lch });
    text_of(&Fill {
        from: color.to_owned(),
        to: Some(darker),
        at: Some(90.0),
    })
}

/// The full color of a house on a dark window. A black one is lighter there than on its shield.
fn by_night(livery: &Livery) -> String {
    if livery.is_black {
        changed(&livery.colour, |lch| Lch { l: 0.31, ..lch })
    } else {
        deep(&livery.colour, 0.4, 1.0)
    }
}

/// The head is a banner in the color of the house, strewn with the charge.
fn banner(arms: &Arms, livery: &Livery) -> Manner {
    let strip = style_of([
        ("draw", json!("own:strip")),
        ("on", json!("head")),
        ("at", json!("top-end")),
        ("x", json!(0)),
        ("y", json!(0)),
        ("size", json!(140)),
        ("strength", json!(26)),
        ("color", json!(livery.metal)),
    ]);
    Manner {
        is_deep: None,
        style: style_of([
            ("sheet", json!("joined")),
            ("tabs", json!("sidebar")),
            ("head", json!("poster")),
            ("headCover", json!("block")),
            ("corners", json!("slight")),
            ("lines", json!("soft")),
            ("rows", json!("plain")),
            ("pattern", json!("none")),
        ]),
        day: Some(colors_of([("head", toward(&livery.colour))])),
        night: Some(colors_of([("head", toward(&by_night(livery)))])),
        drawings: Some([("strip", strip_of(arms))].into_iter().collect()),
        stickers: vec![Json::Object(strip), on_poster(arms)],
    }
}

/// The window is a hall in the color of the house, strewn with the charge. The files lie on a sheet of paper in it.
fn hall(arms: &Arms, livery: &Livery) -> Manner {
    Manner {
        is_deep: Some(true),
        style: style_of([
            ("sheet", json!("card")),
            ("seeThrough", json!(0)),
            ("head", json!("huge")),
            ("corners", json!("soft")),
            ("lines", json!("none")),
            ("depth", json!("soft")),
            ("icons", json!("flat")),
            ("pattern", json!("own")),
            ("patternStrength", json!(32)),
        ]),
        day: Some(colors_of([("patternColor", livery.metal.clone())])),
        night: Some(colors_of([("patternColor", livery.metal.clone())])),
        drawings: Some([("pattern", strewn_of(arms))].into_iter().collect()),
        stickers: vec![on_huge(arms)],
    }
}

/// A charter: the name between two shields that face each other, with two lines under it as in a newspaper.
fn charter(arms: &Arms, _: &Livery) -> Manner {
    let right = shield_in(arms, [58.0, 76.0], 11.0, 68.0);
    let mut left = right.clone();
    left.insert("at".into(), json!("top-start"));
    left.insert("flip".into(), json!(true));
    Manner {
        is_deep: None,
        style: style_of([
            ("sheet", json!("joined")),
            ("head", json!("poster")),
            ("headAlign", json!("center")),
            ("headCase", json!("upper")),
            ("headCover", json!("scene")),
            ("corners", json!("square")),
            ("lines", json!("clear")),
            ("rows", json!("ruled")),
            ("marks", json!("line")),
            ("address", json!("line")),
            ("icons", json!("line")),
            ("film", json!("grain")),
        ]),
        day: None,
        night: None,
        drawings: Some([("head", rules_of())].into_iter().collect()),
        stickers: vec![Json::Object(right), Json::Object(left)],
    }
}

/// The field of the shield is as large as the window, and the files lie right on it.
fn field(arms: &Arms, _: &Livery) -> Manner {
    Manner {
        is_deep: None,
        style: style_of([
            ("sheet", json!("open")),
            ("seeThrough", json!(100)),
            ("head", json!("poster")),
            ("corners", json!("round")),
            ("lines", json!("none")),
            ("address", json!("pill")),
            ("scene", json!("own")),
            ("sceneStrength", json!(100)),
        ]),
        day: None,
        night: None,
        drawings: Some([("scene", scene_of(arms))].into_iter().collect()),
        stickers: vec![on_poster(arms)],
    }
}

/// Folders of paper, whose head is a card with the arms on it.
fn ledger(arms: &Arms, livery: &Livery) -> Manner {
    let colour = &livery.colour;
    Manner {
        is_deep: None,
        style: style_of([
            ("sheet", json!("joined")),
            ("tabs", json!("folder")),
            ("seeThrough", json!(0)),
            ("head", json!("huge")),
            ("headCover", json!("card")),
            ("barShape", json!("strip")),
            ("corners", json!("slight")),
            ("lines", json!("clear")),
            ("pattern", json!("own")),
            ("patternStrength", json!(30)),
        ]),
        day: Some(colors_of([
            ("head", colour.clone()),
            ("toolbar", colour.clone()),
            ("patternColor", colour.clone()),
        ])),
        night: Some(colors_of([
            ("head", by_night(livery)),
            ("toolbar", deep(&by_night(livery), 0.32, 0.8)),
        ])),
        drawings: Some([("pattern", strewn_of(arms))].into_iter().collect()),
        stickers: vec![on_huge(arms)],
    }
}

/// Each part of the window is a card of its own on the strewn ground.
fn islands(arms: &Arms, livery: &Livery) -> Manner {
    Manner {
        is_deep: None,
        style: style_of([
            ("sheet", json!("islands")),
            ("seeThrough", json!(0)),
            ("head", json!("huge")),
            ("corners", json!("round")),
            ("lines", json!("none")),
            ("depth", json!("deep")),
            ("marks", json!("solid")),
            ("pattern", json!("own")),
            ("patternStrength", json!(50)),
        ]),
        day: Some(colors_of([("patternColor", livery.colour.clone())])),
        night: None,
        drawings: Some([("pattern", strewn_of(arms))].into_iter().collect()),
        stickers: vec![on_huge(arms)],
    }
}

/// All manners.
pub const MANNERS: [fn(&Arms, &Livery) -> Manner; 6] = [banner, hall, charter, field, ledger, islands];
