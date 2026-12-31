//! What a drawing of the pad is for in a look. The look has it under a name of its own, by which stickers and signs
//! show it. A pattern and the icon of a kind of files have it once more, under the name of that use.

use crate::making::chance::new_seed;
use crate::making::drawn::dressed::dressed;
use crate::making::drawn::maker::Use;
use crate::making::js;
use crate::making::pixels::drawing::svg_of;
use crate::making::pixels::pad::{Pad, is_alike};
use crate::making::pixels::read;
use crate::making::theme::{Theme, drawings_of, style_of, with_style};
use crate::pages::icons::{FILES, FOLDERS, Icon};
use crate::sdk::fault::{Done, Fault};
use crate::sdk::words::plural_sentence;
use glint_model::num::{nearest_f64, saturating_u32};
use serde_json::{Map, Value as Json, json};
use std::fmt::Write as _;

/// What is on the pad, and the name that a look has it by. It stays the same drawing whatever is changed on it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Drawing {
    /// The name.
    pub name: String,
    /// What is on the pad.
    pub pad: Pad,
}

/// What a drawing can stand for all over the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sign {
    /// What is on every folder.
    Folders,
    /// What is in the title bar in place of Glint's own mark.
    Emblem,
}

impl Sign {
    /// What a look calls it.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Folders => "folderSign",
            Self::Emblem => "emblem",
        }
    }
}

/// The icons that a drawing of the pad can take the place of.
pub fn icons() -> impl Iterator<Item = &'static Icon> {
    FOLDERS.iter().take(1).chain(&FILES)
}

/// What the names begin with that drawings of the pad have in a look.
const DRAWN: &str = "drawn-";

/// How many stickers a look can have.
pub const MOST_STICKERS: usize = 24;

/// Where a sticker is that says nothing of it, and how large.
const AT: &str = "bottom-end";
const USUAL: Spot = Spot {
    x: 24.0,
    y: 24.0,
    size: 120.0,
};

/// How large a drawing is that is stuck on, and how far one is from the next.
const HIGH: f64 = 128.0;
const APART: f64 = 12.0;

/// How many letters at the end of a name are for its number.
const DIGITS: u32 = 4;

/// A name for a drawing, which no look has yet. `id` says in the look's file what it was at first.
#[must_use]
pub fn new_name(id: &str) -> String {
    let mut number = saturating_u32(new_seed()) % 36_u32.pow(DIGITS);
    let mut digits = Vec::new();
    for _ in 0..DIGITS {
        digits.push(char::from_digit(number % 36, 36).unwrap_or('0'));
        number /= 36;
    }
    let number: String = digits.into_iter().rev().collect();
    format!("{DRAWN}{id}-{number}")
}

/// `pad` as a drawing that no look has yet.
#[must_use]
pub fn new_drawing(id: &str, pad: Pad) -> Drawing {
    let name = new_name(id);
    Drawing { name, pad }
}

/// Whether the drawing was at first what `id` says.
#[must_use]
pub fn is_from(drawing: &Drawing, id: &str) -> bool {
    drawing.name.starts_with(&format!("{DRAWN}{id}-"))
}

/// The number that the name of a drawing ends with.
fn number_of(name: &str) -> u32 {
    let last = name.rsplit('-').next().unwrap_or_default();
    let digits = last.chars().filter_map(|letter| letter.to_digit(36));
    let number = digits.fold(0, |number: u32, digit| number.wrapping_mul(36).wrapping_add(digit));
    number % 36_u32.pow(DIGITS)
}

/// The drawing as a look has it. An icon and a pattern are known as one of its uses by the same text, and two drawings
/// can look alike. So it says which one it is: its first path ends with moves to places of its own, where nothing is
/// drawn.
fn text_of(drawing: &Drawing) -> String {
    let digits = format!("{:08o}", number_of(&drawing.name));
    let mut moves = String::new();
    let mut places = digits.chars();
    while let (Some(across), Some(down)) = (places.next(), places.next()) {
        let _ = write!(moves, "M{across} {down}");
    }
    svg_of(&drawing.pad).replacen("z'/>", &format!("z{moves}'/>"), 1)
}

/// What is drawn in `svg`, without the frame around it.
fn shapes_in(svg: &str) -> &str {
    let framed = svg.strip_prefix("<svg").and_then(|rest| rest.split_once('>'));
    let shapes = framed.map_or(svg, |(_, shapes)| shapes);
    shapes.strip_suffix("</svg>").unwrap_or(shapes)
}

/// The drawing that `theme` has under this name.
fn drawn<'theme>(theme: &'theme Theme, name: &str) -> Option<&'theme str> {
    drawings_of(theme).get(name).and_then(Json::as_str)
}

/// The stickers of `theme`.
fn stickers_of(theme: &Theme) -> &[Json] {
    let stickers = style_of(theme).get("stickers").and_then(Json::as_array);
    stickers.map(Vec::as_slice).unwrap_or_default()
}

/// Whether what a look says somewhere is its own drawing `name`.
fn shows(said: Option<&Json>, name: &str) -> bool {
    let said = said.and_then(Json::as_str).and_then(|said| said.strip_prefix("own:"));
    said == Some(name)
}

/// Whether a sticker or a sign of `theme` shows the drawing `name`.
fn is_in_sight(theme: &Theme, name: &str) -> bool {
    let is_sign = [Sign::Folders, Sign::Emblem]
        .iter()
        .any(|sign| is_sign(theme, *sign, name));
    is_sign
        || stickers_of(theme)
            .iter()
            .any(|sticker| shows(sticker.get("draw"), name))
}

/// What the drawing `name` looks like in `theme`, if it is there and one for the pad.
#[must_use]
pub fn pad_in(theme: &Theme, name: &str) -> Option<Pad> {
    read::pad_in(drawn(theme, name)?)
}

/// The drawings in `theme` that the pad can go on with.
#[must_use]
pub fn drawings_for_pad(theme: &Theme) -> Vec<Drawing> {
    let names = drawings_of(theme).keys();
    let names = names.filter(|name| name.starts_with(DRAWN) || is_in_sight(theme, name));
    names
        .filter_map(|name| {
            let pad = pad_in(theme, name)?;
            Some(Drawing {
                name: name.clone(),
                pad,
            })
        })
        .collect()
}

/// The names of the icons that are the drawing `name` in `theme`.
fn icons_of(theme: &Theme, name: &str) -> Vec<&'static str> {
    let Some(svg) = drawn(theme, name) else {
        return Vec::new();
    };
    let names = icons().map(|icon| icon.name).filter(|icon| *icon != name);
    names.filter(|icon| drawn(theme, icon) == Some(svg)).collect()
}

/// The icon in whose place `theme` has the drawing `name`.
#[must_use]
pub fn icon_in(theme: &Theme, name: &str) -> Option<&'static str> {
    icons_of(theme, name).first().copied()
}

/// Whether the pattern of `theme` is the drawing `name`.
#[must_use]
pub fn is_pattern(theme: &Theme, name: &str) -> bool {
    let is_own = style_of(theme).get("pattern").and_then(Json::as_str) == Some("own");
    let (Some(pattern), Some(svg)) = (drawn(theme, "pattern"), drawn(theme, name)) else {
        return false;
    };
    is_own && !svg.is_empty() && pattern.contains(shapes_in(svg))
}

/// Whether `theme` has the drawing `name` as this sign.
#[must_use]
pub fn is_sign(theme: &Theme, sign: Sign, name: &str) -> bool {
    shows(style_of(theme).get(sign.key()), name)
}

/// `theme` with this as one of its options, or without it.
pub(super) fn with(theme: &Theme, key: &str, value: Option<Json>) -> Theme {
    with_style(theme, [(key, value)])
}

/// `theme` with these drawings.
fn with_all(theme: &Theme, drawings: Map<String, Json>) -> Theme {
    with(theme, "drawings", Some(Json::Object(drawings)))
}

/// `theme` with the drawing as it is on the pad, wherever it has it. None if it has no other.
#[must_use]
pub fn with_drawing(theme: &Theme, drawing: &Drawing) -> Option<Theme> {
    let Drawing { name, pad } = drawing;
    let mut drawings = drawings_of(theme).clone();
    if !drawings.contains_key(name) || pad_in(theme, name).is_some_and(|before| is_alike(&before, pad)) {
        return None;
    }
    let svg = text_of(drawing);
    drawings.insert(name.clone(), json!(svg));
    for icon in icons_of(theme, name) {
        drawings.insert(icon.to_owned(), json!(svg));
    }
    if is_pattern(theme, name) {
        drawings.insert("pattern".into(), json!(tile_of(&svg, pad.size)));
    }
    Some(with_all(theme, drawings))
}

/// `theme` with the drawing among its own, for something that shows it.
#[must_use]
pub fn having(theme: &Theme, drawing: &Drawing) -> Theme {
    if drawings_of(theme).contains_key(&drawing.name) {
        return with_drawing(theme, drawing).unwrap_or_else(|| theme.clone());
    }
    with_svg(theme, &drawing.name, &text_of(drawing))
}

/// `theme` with the drawing `svg` under this `name`.
fn with_svg(theme: &Theme, name: &str, svg: &str) -> Theme {
    let mut drawings = drawings_of(theme).clone();
    drawings.insert(name.to_owned(), json!(svg));
    with_all(theme, drawings)
}

/// `theme` without the drawings of the pad that nothing shows any more.
#[must_use]
pub fn swept(theme: &Theme) -> Theme {
    let is_used = |name: &str| is_in_sight(theme, name) || icon_in(theme, name).is_some() || is_pattern(theme, name);
    with_drawings(theme, |name| !name.starts_with(DRAWN) || is_used(name))
}

/// `theme` with those of its drawings that `stays` says.
fn with_drawings(theme: &Theme, stays: impl Fn(&str) -> bool) -> Theme {
    let left = drawings_of(theme).iter().filter(|(name, _)| stays(name));
    let left: Map<String, Json> = left.map(|(name, svg)| (name.clone(), svg.clone())).collect();
    with(theme, "drawings", (!left.is_empty()).then_some(Json::Object(left)))
}

/// `theme` with the drawing stuck on the window once more, beside those that are there.
///
/// # Errors
///
/// If there is no room for one more.
pub fn stuck(theme: &Theme, drawing: &Drawing) -> Done<Theme> {
    let size = nearest_f64(drawing.pad.size);
    with_sticker(&having(theme, drawing), &drawing.name, js::round(HIGH / size) * size)
}

/// `theme` with the drawing `svg` stuck on the window. It has it under this `name` from now on.
///
/// # Errors
///
/// If there is no room for one more.
pub fn stuck_on(theme: &Theme, name: &str, svg: &str) -> Done<Theme> {
    with_sticker(&with_svg(theme, name, svg), name, HIGH)
}

/// Where a sticker is, from its corner of the window, and how large.
#[derive(Clone, Copy)]
struct Spot {
    x: f64,
    y: f64,
    size: f64,
}

impl Spot {
    /// That of a `sticker` in the corner that they usually are in.
    fn of(sticker: &Json) -> Option<Self> {
        let at = sticker.get("at").and_then(Json::as_str).unwrap_or(AT);
        let number = |key: &str, usual: f64| sticker.get(key).and_then(Json::as_f64).unwrap_or(usual);
        (at == AT).then(|| Self {
            x: number("x", USUAL.x),
            y: number("y", USUAL.y),
            size: number("size", USUAL.size),
        })
    }

    /// Whether the two have no part of the window in common.
    fn is_clear_of(self, other: Self) -> bool {
        let is_beside = self.x >= other.x + other.size || other.x >= self.x + self.size;
        is_beside || self.y >= other.y + other.size || other.y >= self.y + self.size
    }
}

/// `theme` with a sticker so many pixels high that shows its drawing `name`, beside the others.
fn with_sticker(theme: &Theme, name: &str, size: f64) -> Done<Theme> {
    let mut stickers = stickers_of(theme).to_vec();
    if stickers.len() >= MOST_STICKERS {
        return Err(Fault::Said(no_room()));
    }
    let corner: Vec<Spot> = stickers.iter().filter_map(Spot::of).collect();
    let mut spots = (0..=MOST_STICKERS).map(|number| Spot {
        x: USUAL.x + nearest_f64(number % 4) * (size + APART),
        y: USUAL.y + nearest_f64(number / 4) * (size + APART),
        size,
    });
    let free = spots.find(|spot| corner.iter().all(|other| spot.is_clear_of(*other)));
    let Spot { x, y, .. } = free.unwrap_or(Spot { size, ..USUAL });
    stickers.push(json!({
        "draw": format!("own:{name}"),
        "at": AT,
        "x": js::num(x),
        "y": js::num(y),
        "size": js::num(size),
    }));
    Ok(swept(&with(theme, "stickers", Some(Json::Array(stickers)))))
}

/// Why no more stickers go on.
#[must_use]
pub fn no_room() -> String {
    plural_sentence(
        MOST_STICKERS,
        "There is room for one sticker",
        "There is room for {n} stickers",
        &[],
    )
}

/// `theme` with the drawing as this sign, or without a sign.
#[must_use]
pub fn with_sign(theme: &Theme, sign: Sign, drawing: &Drawing, is_on: bool) -> Theme {
    if !is_on {
        return swept(&with(theme, sign.key(), None));
    }
    let own = json!(format!("own:{}", drawing.name));
    swept(&with(&having(theme, drawing), sign.key(), Some(own)))
}

/// `theme` with the drawing as its pattern, or without one.
#[must_use]
pub fn with_pattern(theme: &Theme, drawing: &Drawing, is_on: bool) -> Theme {
    if !is_on {
        let without = with_drawings(theme, |name| name != "pattern");
        return swept(&with(&without, "pattern", None));
    }
    let had = having(theme, drawing);
    let tile = tile_of(drawn(&had, &drawing.name).unwrap_or_default(), drawing.pad.size);
    swept(&dressed(&had, Use::Pattern, &tile, None))
}

/// `theme` with the drawing in the place of the icon that is called `icon`, or of none.
#[must_use]
pub fn with_icon(theme: &Theme, drawing: &Drawing, icon: Option<&str>) -> Theme {
    let before = icons_of(theme, &drawing.name);
    let bare = having(&with_drawings(theme, |name| !before.contains(&name)), drawing);
    match icon {
        Some(icon) => with_icon_of(&bare, icon, drawn(&bare, &drawing.name)),
        None => swept(&bare),
    }
}

/// Whether a look can have the drawing `name` for this `icon`: the one for both sides, and those for one alone.
fn is_for(name: &str, icon: &str) -> bool {
    let side = name.strip_prefix(icon);
    side.is_some_and(|side| ["", "-light", "-dark"].contains(&side))
}

/// Whether `theme` has a drawing in the place of the icon that is called `icon`.
#[must_use]
pub fn has_icon(theme: &Theme, icon: &str) -> bool {
    drawings_of(theme).keys().any(|name| is_for(name, icon))
}

/// `theme` with the drawing `svg` in the place of the icon that is called `icon`, or with Glint's own there.
#[must_use]
pub fn with_icon_of(theme: &Theme, icon: &str, svg: Option<&str>) -> Theme {
    let bare = with_drawings(theme, |name| !is_for(name, icon));
    match svg.filter(|svg| !svg.is_empty()) {
        Some(svg) => swept(&with_svg(&bare, icon, svg)),
        None => swept(&bare),
    }
}

/// How plain a pattern is, which stands behind the names of the files.
const FAINT: f64 = 0.3;

/// The tile of a pattern: the drawing `svg` small, and once more where four of the others meet.
fn tile_of(svg: &str, cells: usize) -> String {
    let cells = nearest_f64(cells);
    let cell = js::larger(1.0, js::round(36.0 / cells));
    let side = cell * cells;
    let [whole, first, second] = [side * 3.0, side / 4.0, side * 1.5].map(js::text);
    let (cell, shapes, faint) = (js::text(cell), shapes_in(svg), js::text(FAINT));
    format!(
        "<svg viewBox='0 0 {whole} {whole}' shape-rendering='crispEdges'>\
         <g id='a' opacity='{faint}' transform='translate({first} {first}) scale({cell})'>{shapes}</g>\
         <use href='#a' transform='translate({second} {second})'/></svg>"
    )
}
