//! The look of a theme while a poster of it is drawn, and the few shapes that all of the poster is made of.

use super::blend::blended;
use super::cut::{Line, boxed, is_plain, ruled};
use super::frames::frame_round;
use crate::making::check::{ink_on, text_of};
use crate::making::color::{
    Fill, READ, blend_of, colors_of, contrast, fill_of, grounds_in, hex_of, is_dark, middle, readable, rgb_of,
};
use crate::making::js;
use crate::making::kept;
use crate::making::math;
use crate::making::modes::{of, says};
use crate::making::options::{options, place_of};
use crate::making::record::Record;
use crate::making::theme::{Seen, Theme, palette_of, side_of, style_of};
use glint_model::num::nearest_f64;
use serde_json::{Map, Value as Json};
use std::cell::RefCell;
use std::f64::consts::PI;
use std::rc::Rc;

/// What is drawn once and then called by its name, such as the way from one color to another. A look and all that are
/// made from it have the same.
#[derive(Debug, Clone, Default)]
pub struct Defs(Rc<RefCell<Record<String>>>);

impl Defs {
    /// Whether something is called `id`.
    #[must_use]
    pub fn has(&self, id: &str) -> bool {
        self.0.borrow().has(id)
    }

    /// From now on `id` is what was `drawn`. A name that was there keeps its place.
    pub fn set(&self, id: impl Into<String>, drawn: String) {
        self.0.borrow_mut().set(id, drawn);
    }

    /// All of them, one after another.
    #[must_use]
    pub fn all(&self) -> String {
        self.0.borrow().values().map(String::as_str).collect()
    }

    /// Each of them with its name.
    #[cfg(test)]
    pub(super) fn each(&self) -> impl Iterator<Item = (String, String)> {
        let all = self.0.borrow().clone();
        let names: Vec<String> = all.keys().map(str::to_owned).collect();
        let drawn: Vec<String> = all.values().cloned().collect();
        names.into_iter().zip(drawn)
    }
}

/// A theme as it is drawn from. Another look can be made of it in no time: `Look { seen, ..look.clone() }`.
#[derive(Debug, Clone)]
pub struct Look {
    /// The theme.
    pub theme: Rc<Theme>,
    /// All its colors as they are seen.
    pub seen: Rc<Seen>,
    /// All its options. What it says nothing about is as Glint comes.
    pub style: Rc<Map<String, Json>>,
    /// Whether it is the dark side of the theme.
    pub is_dark: bool,
    /// What is drawn once and then called by its name.
    pub defs: Defs,
}

impl Look {
    /// The color that is seen as `key`.
    #[must_use]
    pub fn color(&self, key: &str) -> &str {
        of(&self.seen, key)
    }

    /// The accent, or the color that it begins with where it goes from one to another.
    #[must_use]
    pub fn accent(&self) -> String {
        fill_of(self.color("accent")).from
    }

    /// What is chosen as `key`. It is empty where that is no word.
    #[must_use]
    pub fn chosen(&self, key: &str) -> &str {
        self.style.get(key).and_then(Json::as_str).unwrap_or_default()
    }

    /// Whether `key` is turned on, or something is chosen for it.
    #[must_use]
    pub fn is_on(&self, key: &str) -> bool {
        self.style.get(key).is_some_and(says)
    }

    /// How much there is of `key`, from 0 to 100.
    #[must_use]
    pub fn level(&self, key: &str) -> f64 {
        self.style.get(key).map_or(f64::NAN, number_of)
    }

    /// What is stuck on the window.
    #[must_use]
    pub fn stickers(&self) -> &[Json] {
        self.style
            .get("stickers")
            .and_then(Json::as_array)
            .map_or(&[], Vec::as_slice)
    }

    /// What the theme says beside its style as `key`: its name, or that of a font.
    #[must_use]
    pub fn word(&self, key: &str) -> Option<&str> {
        self.theme.get(key).and_then(Json::as_str)
    }

    /// This look with another `value` chosen as `key`.
    #[must_use]
    pub fn with(&self, key: &str, value: impl Into<Json>) -> Self {
        let mut style = Map::clone(&self.style);
        style.insert(key.to_owned(), value.into());
        Self {
            style: Rc::new(style),
            ..self.clone()
        }
    }
}

/// What a theme says as a number. It can be written as a text.
pub(in crate::making) fn number_of(said: &Json) -> f64 {
    match said {
        Json::Null => 0.0,
        Json::Bool(flag) => f64::from(u8::from(*flag)),
        Json::Number(number) => number.as_f64().unwrap_or(f64::NAN),
        other => js::number(&text_of(other)),
    }
}

/// The options as Glint comes.
fn usual() -> Map<String, Json> {
    let usual = options().iter();
    usual
        .map(|(key, setting)| ((*key).to_owned(), setting.usual.said()))
        .collect()
}

/// What there is to know of a theme to draw one side of it.
#[must_use]
pub fn look_of(theme: &Theme, seen: &Seen) -> Look {
    let is_dark_side = is_dark_in(theme, seen);
    let mut style = usual();
    for (key, value) in style_of(theme) {
        style.insert(key.clone(), value.clone());
    }
    // A side can have much for itself.
    for (key, own) in side_of(theme, is_dark_side) {
        if place_of(key).is_some_and(|(_, has_sides)| has_sides) {
            style.insert(key.clone(), own.clone());
        }
    }
    // What is stuck on the window in the other mode alone isn't there in this one.
    if let Some(Json::Array(all)) = style.get_mut("stickers") {
        let other = if is_dark_side { "light" } else { "dark" };
        all.retain(|sticker| sticker.get("mode").and_then(Json::as_str) != Some(other));
    }
    Look {
        theme: Rc::new(theme.clone()),
        seen: Rc::new(seen.clone()),
        style: Rc::new(style),
        is_dark: is_dark_side,
        defs: Defs::default(),
    }
}

/// Whether these are the colors of the dark side of `theme`: they are if most of what that side names is among them.
#[expect(
    clippy::float_cmp,
    reason = "two sides of which just as much is there: all, nothing, or the same part"
)]
fn is_dark_in(theme: &Theme, seen: &Seen) -> bool {
    let [light, dark] = [false, true].map(|is_dark_side| {
        let own = palette_of(theme, is_dark_side);
        let is_same = |key: &str, fill: &str| colors_of(fill).join(",") == colors_of(of(seen, key)).join(",");
        let count = own.iter().filter(|(key, fill)| is_same(key, fill)).count();
        nearest_f64(count) / nearest_f64(own.len().max(1))
    });
    if dark == light {
        is_dark(of(seen, "sheet"))
    } else {
        dark > light
    }
}

// ---------------------------------------------------------------------------------------------- Shapes

/// Where something is, and how large it is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Room {
    /// Where it begins, from the left.
    pub x: f64,
    /// Where it begins, from the top.
    pub y: f64,
    /// How wide it is.
    pub wide: f64,
    /// How high it is.
    pub high: f64,
}

impl Room {
    /// A room that is as wide as it is high.
    #[must_use]
    pub const fn even(x: f64, y: f64, size: f64) -> Self {
        Self {
            x,
            y,
            wide: size,
            high: size,
        }
    }
}

impl From<Room> for kept::Room {
    fn from(Room { wide, high, .. }: Room) -> Self {
        Self { wide, high }
    }
}

/// How round each corner of a room is, from the upper left on and clockwise.
pub type Corners = [f64; 4];

/// A number as short as it can be written.
#[must_use]
pub fn n(value: f64) -> String {
    js::text(js::round(value * 100.0) / 100.0)
}

/// What a shape is filled with, where `much` from 0 to 1 is how little is seen through it.
#[must_use]
pub fn filled(color: &str, much: f64) -> String {
    format!(r#"fill="{color}"{}"#, clear("fill", much))
}

/// What the edge of a shape is drawn with.
#[must_use]
pub fn stroked(color: &str, wide: f64, much: f64) -> String {
    format!(
        r#"stroke="{color}" stroke-width="{}"{}"#,
        n(wide),
        clear("stroke", much)
    )
}

pub(super) fn clear(of: &str, much: f64) -> String {
    if much < 1.0 {
        format!(r#" {of}-opacity="{}""#, js::text(js::round(much * 1000.0) / 1000.0))
    } else {
        String::new()
    }
}

/// A line with nothing in it.
#[must_use]
pub fn lined(color: &str, wide: f64, much: f64) -> String {
    format!(r#"fill="none" {}"#, stroked(color, wide, much))
}

/// A box with corners that are all as round as each other.
#[must_use]
pub fn rect(x: f64, y: f64, wide: f64, high: f64, round: f64, paint: &str) -> String {
    let corners = if round > 0.0 {
        format!(r#" rx="{}""#, n(round.min(wide / 2.0).min(high / 2.0)))
    } else {
        String::new()
    };
    format!(
        r#"<rect x="{}" y="{}" width="{}" height="{}"{corners} {paint}/>"#,
        n(x),
        n(y),
        n(wide),
        n(high)
    )
}

/// A circle round (x, y).
#[must_use]
pub fn disc(x: f64, y: f64, round: f64, paint: &str) -> String {
    format!(r#"<circle cx="{}" cy="{}" r="{}" {paint}/>"#, n(x), n(y), n(round))
}

/// Any shape, by the way round it.
#[must_use]
pub fn path(way: &str, paint: &str) -> String {
    format!(r#"<path d="{way}" {paint}/>"#)
}

/// The way round a room whose corners aren't all the same.
#[must_use]
pub fn cornered(room: Room, corners: Corners) -> String {
    let Room { x, y, wide, high } = room;
    let [first, second, third, fourth] = corners;
    let turn = |round: f64, across: f64, down: f64| {
        if round > 0.0 {
            format!("a{} {} 0 0 1 {} {}", n(round), n(round), n(across), n(down))
        } else {
            String::new()
        }
    };
    format!(
        "M{} {}H{}{}V{}{}H{}{}V{}{}z",
        n(x + first),
        n(y),
        n(x + wide - second),
        turn(second, second, second),
        n(y + high - third),
        turn(third, -third, third),
        n(x + fourth),
        turn(fourth, -fourth, -fourth),
        n(y + first),
        turn(first, first, -first)
    )
}

/// What is drawn from 0 on, at another place, in another size and turned by so many degrees.
#[must_use]
#[expect(clippy::float_cmp, reason = "a size of 1 is written nowhere, and any other is")]
pub fn moved(x: f64, y: f64, scale: f64, inside: &str, turn: f64) -> String {
    let turned = if turn == 0.0 || turn.is_nan() {
        String::new()
    } else {
        format!(" rotate({})", n(turn))
    };
    let scaled = if scale == 1.0 {
        String::new()
    } else {
        format!(" scale({})", js::text(js::round(scale * 1e4) / 1e4))
    };
    format!(
        r#"<g transform="translate({} {}){turned}{scaled}">{inside}</g>"#,
        n(x),
        n(y)
    )
}

/// `inside` as far as it is within this way round. Some programs lose a part of what is within three of these.
#[must_use]
pub fn clipped(look: &Look, id: &str, way: &str, inside: &str) -> String {
    let within = path(way, r##"fill="#000000""##);
    look.defs.set(id, format!(r#"<clipPath id="{id}">{within}</clipPath>"#));
    format!(r#"<g clip-path="url(#{id})">{inside}</g>"#)
}

// ---------------------------------------------------------------------------------------------- Colors

/// A color on the way from one to another: where it is from 0 to 1, and how little is seen through it there.
pub type Stop<'color> = (f64, &'color str, f64);

/// Which way a ground of two colors goes, and what [`shaded`] has when nobody says another: down.
pub const DOWN: f64 = 180.0;

/// What to paint a ground with.
#[must_use]
pub fn painted(look: &Look, fill: &str, much: f64) -> String {
    if let Some(blend) = blend_of(fill) {
        return blended(look, blend, much);
    }
    let Fill { from, to, at } = fill_of(fill);
    match to {
        Some(to) => shaded(look, &[(0.0, &from, much), (1.0, &to, much)], at.unwrap_or(DOWN)),
        None => filled(&from, much),
    }
}

/// What to paint with to go through these colors, at so many degrees. 180 is down, and 90 to the right.
#[must_use]
pub fn shaded(look: &Look, stops: &[Stop], at: f64) -> String {
    let named: Vec<String> = stops
        .iter()
        .map(|(at, color, much)| format!("{}{}{}", n(*at), color.get(1..).unwrap_or_default(), n(*much)))
        .collect();
    let id = format!("way-{}-{}", named.join("-"), n(at));
    let turn = (at - 90.0) * PI / 180.0;
    let (x, y) = (math::cos(turn) / 2.0, math::sin(turn) / 2.0);
    let ends = format!(
        r#"x1="{}" y1="{}" x2="{}" y2="{}""#,
        n(0.5 - x),
        n(0.5 - y),
        n(0.5 + x),
        n(0.5 + y)
    );
    let stops: String = stops.iter().map(|stop| stop_of(*stop)).collect();
    look.defs.set(
        id.as_str(),
        format!(r#"<linearGradient id="{id}" {ends}>{stops}</linearGradient>"#),
    );
    format!(r#"fill="url(#{id})""#)
}

fn stop_of((at, color, much): Stop) -> String {
    format!(
        r#"<stop offset="{}" stop-color="{color}"{}/>"#,
        n(at),
        clear("stop", much)
    )
}

/// Whether the files are on a card, and with them all else that is a part of the window.
#[must_use]
pub fn is_on_cards(look: &Look) -> bool {
    ["card", "islands"].contains(&look.chosen("sheet"))
}

/// Whether the tabs are in the title bar and there are rows under that, from one side of the window to the other, of
/// which the open one is a part. No tab goes on into a sheet of glass.
#[must_use]
pub fn has_rows(look: &Look) -> bool {
    look.chosen("tabs") == "title" && (look.chosen("sheet") == "open" || look.chosen("glass") != "all")
}

/// Whether the toolbar is in these rows, under the address: where it is at the top and doesn't float.
#[must_use]
pub fn is_bar_in_rows(look: &Look) -> bool {
    has_rows(look) && look.chosen("bar") == "top" && look.chosen("barShape") != "floating"
}

/// The look that the open tab is drawn in, which can have another mark than the rest.
#[must_use]
pub fn look_of_tabs(look: &Look) -> Look {
    match look.style.get("tabMarks").filter(|marks| says(marks)) {
        Some(marks) => look.with("marks", marks.clone()),
        None => look.clone(),
    }
}

/// The color of what is written on `ground`.
#[must_use]
pub fn ink_of(look: &Look, ground: &str) -> String {
    readable(look.color(ink_on(&look.seen, ground)), &grounds_in(ground), READ)
}

/// The ground of what is selected, as Glint has it: as much of its color as leaves what is written there readable.
#[must_use]
pub fn selection_of(look: &Look) -> String {
    if look.chosen("marks") == "solid" {
        return look.color("selection").to_owned();
    }
    let [sheet, color] = ["sheet", "selection"].map(|key| rgb_of(&middle(look.color(key))));
    let of = |share: f64| hex_of([0, 1, 2].map(|nth| sheet[nth] + (color[nth] - sheet[nth]) * share));
    let reads =
        |ground: &str| contrast(look.color("text"), ground) >= 4.5 && contrast(look.color("quiet"), ground) >= 3.0;
    // However little that is, it is to be seen.
    let mut most = of(0.12);
    for step in 3..=24_u32 {
        let next = of(f64::from(step) / 24.0);
        if !reads(&next) {
            break;
        }
        most = next;
    }
    most
}

/// What the name is painted with: the accent where that goes from one color to another, or else what all words are.
#[must_use]
pub fn name_fill(look: &Look) -> String {
    let (accent, window) = (look.color("accent"), look.color("window"));
    let (colors, grounds) = (colors_of(accent), grounds_in(window));
    let reads = colors
        .iter()
        .all(|color| grounds.iter().all(|ground| contrast(color, ground) > 3.0));
    if colors.len() > 1 && reads {
        accent.to_owned()
    } else {
        ink_of(look, window)
    }
}

// ---------------------------------------------------------------------------------------------- Edges and cards

const TIMES: [(&str, f64); 5] = [
    ("square", 0.0),
    ("slight", 0.5),
    ("soft", 1.0),
    ("round", 1.5),
    ("full", 2.0),
];

/// How round a part is that is `usual` in Glint as it comes, and `most` at the most: "Sheet", "Rows", "Tabs",
/// "Controls" or "Bar".
#[must_use]
pub fn round_of(look: &Look, part: &str, usual: f64, most: f64) -> f64 {
    let own = format!("corner{part}");
    let corners = look.chosen(if look.is_on(&own) { &own } else { "corners" });
    let times = TIMES.iter().find(|(name, _)| *name == corners);
    most.min(usual * times.map_or(1.0, |(_, times)| *times))
}

/// What [`round_of`] has as the most when nobody says another, which is more than any part has.
pub const ANY: f64 = 100.0;

/// What the edges of the window's parts are drawn with, so many `times` as wide as usual: nothing where the theme has
/// no lines.
#[must_use]
pub fn edge_of(look: &Look, times: f64) -> String {
    let wide = edge_width(look);
    if wide > 0.0 {
        stroked(look.color("line"), wide * times, 1.0)
    } else {
        String::new()
    }
}

/// How wide the edges of the window's parts are, or 0 where the theme has no lines.
fn edge_width(look: &Look) -> f64 {
    match look.chosen("lines") {
        "none" => 0.0,
        "bold" => 2.0,
        _ => 1.0,
    }
}

/// A `part` that lies on another, or floats over it, without its edge: its shadow and its ground.
#[must_use]
pub fn laid(look: &Look, part: &str, room: Room, round: f64, paint: &str, over: &Over) -> String {
    [shadow(look, room, round, over), boxed(look, part, room, round, paint)].concat()
}

/// The same with its edge, or with the look's own frame in the place of that.
#[must_use]
pub fn card(look: &Look, part: &str, room: Room, round: f64, paint: &str, over: &Over) -> String {
    let Room { x, y, wide, high } = room;
    let mut drawn = laid(look, part, room, round, paint, over);
    if let Some(frame) = frame_round(look, part, room) {
        drawn += &frame;
        return drawn;
    }
    let edge = edge_of(look, 1.0);
    if edge.is_empty() {
        return drawn;
    }
    if is_plain(look, part, wide.min(high), round) {
        let line = format!(r#"fill="none" {edge}"#);
        drawn += &rect(x + 0.5, y + 0.5, wide - 1.0, high - 1.0, round - 0.5, &line);
    } else {
        drawn += &edge_round(look, part, room, [round; 4]);
    }
    drawn
}

/// The edge of a `part` with these corners, as the look has its lines.
#[must_use]
pub fn edge_round(look: &Look, part: &str, room: Room, corners: Corners) -> String {
    let line = Line {
        color: look.color("line"),
        much: 1.0,
        wide: edge_width(look),
    };
    ruled(look, part, room, corners, line)
}

/// How black a shadow is in the light and in the dark, how low it is, and how soft.
pub type Shade = [f64; 4];

/// How far above the rest something is, by the depth of the theme: how black its shadow is there, how low and how
/// soft.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Over {
    /// Where the theme has a little depth.
    pub soft: Shade,
    /// Where it has much.
    pub deep: Shade,
    /// How far a shadow with a sharp edge is to the side and down.
    pub hard: f64,
}

/// What rests on the window. It is what [`card`] has when nobody says another.
pub const RESTS: Over = Over {
    soft: [0.13, 0.45, 2.0, 4.0],
    deep: [0.26, 0.6, 7.0, 10.0],
    hard: 2.0,
};
/// What floats over it.
pub const FLOATS: Over = Over {
    soft: [0.2, 0.5, 6.0, 9.0],
    deep: [0.4, 0.65, 14.0, 17.0],
    hard: 4.0,
};
/// What stands before all of the poster.
pub const STANDS: Over = Over {
    soft: [0.2, 0.45, 15.0, 27.0],
    deep: [0.55, 0.55, 27.0, 39.0],
    hard: 12.0,
};

/// The shadow of a room.
#[must_use]
pub fn shadow(look: &Look, room: Room, round: f64, over: &Over) -> String {
    let Room { x, y, wide, high } = room;
    let [light, dark, down, soft] = match look.chosen("depth") {
        "none" => return String::new(),
        "hard" => {
            let paint = filled(look.color("text"), 1.0);
            return rect(x + over.hard, y + over.hard, wide, high, round, &paint);
        }
        "deep" => over.deep,
        _ => over.soft,
    };
    let much = if look.is_dark { dark } else { light };
    lit(look, Room { y: y + down, ..room }, round.max(down), soft, much, BLACK)
}

/// What a shadow is made of.
const BLACK: &str = "#000000";

/// So `much` of a color all round a room, and less and less of it further out. The middle of the room is left out, as
/// that is behind something.
#[must_use]
pub fn lit(look: &Look, room: Room, round: f64, soft: f64, much: f64, color: &str) -> String {
    let Room { x, y, wide, high } = room;
    let inner = round.min(wide / 2.0).min(high / 2.0).floor();
    let outer = js::round(soft * 2.2);
    let size = inner + outer;
    let stops = (0..=10_u32).map(|at| {
        let far = f64::from(at);
        let share = if at < 10 {
            1.0 / (1.0 + math::exp((size * far / 10.0 - inner) / (soft * 0.55)))
        } else {
            0.0
        };
        stop_of((far / 10.0, color, 1.0 - math::pow(1.0 - much, share)))
    });
    let stops: String = stops.collect();
    // Its start, its middle and its end, where one goes to the right or down: where each begins and how long it is.
    let parts = |start: f64, long: f64| {
        [
            (start - outer, size),
            (start + inner, long - inner * 2.0),
            (start + long - inner, size),
        ]
    };
    let name = if color == BLACK {
        "dark"
    } else {
        color.trim_start_matches('#')
    };
    let mut drawn = String::new();
    for (column, (left, across)) in (0..3_u32).zip(parts(x, wide)) {
        for (row, (top, down)) in (0..3_u32).zip(parts(y, high)) {
            if column == 1 && row == 1 {
                continue;
            }
            let [from_x, from_y] = [column, row].map(|at| 1.0 - f64::from(at) / 2.0);
            let (kind, way) = if column == 1 || row == 1 {
                let [x1, y1, x2, y2] = [from_x, from_y, 1.0 - from_x, 1.0 - from_y].map(js::text);
                ("linear", format!(r#"x1="{x1}" y1="{y1}" x2="{x2}" y2="{y2}""#))
            } else {
                let [cx, cy] = [from_x, from_y].map(js::text);
                ("radial", format!(r#"cx="{cx}" cy="{cy}" r="1""#))
            };
            let id = format!("{name}-{}-{}-{}-{column}-{row}", n(inner), n(soft), n(much));
            look.defs.set(
                id.as_str(),
                format!(r#"<{kind}Gradient id="{id}" {way}>{stops}</{kind}Gradient>"#),
            );
            // Where two of these meet there is no line, as their edges aren't softened.
            let paint = format!(r#"fill="url(#{id})" shape-rendering="crispEdges""#);
            drawn += &rect(left, top, across, down, 0.0, &paint);
        }
    }
    drawn
}

#[cfg(test)]
mod tests {
    use super::super::tests::{compare, print_of, theme_in};
    use super::*;
    use crate::making::options::before;
    use crate::making::seen::seen_of;
    use crate::making::theme::plain;
    use serde_json::json;

    const GOLD: &str = include_str!("../gold/poster_look.txt");

    fn number(value: &Json) -> f64 {
        value.as_f64().expect("a number")
    }

    fn numbers<const COUNT: usize>(value: &Json) -> [f64; COUNT] {
        let all: Vec<f64> = value.as_array().expect("a list").iter().map(number).collect();
        all.try_into().expect("so many numbers")
    }

    fn bare() -> Look {
        let theme = plain("Tide");
        look_of(&theme, &seen_of(&theme, false))
    }

    /// What something draws, and all that it is called by its name for.
    fn drawn(draw: impl Fn(&Look) -> String) -> Json {
        let look = bare();
        let drawn = draw(&look);
        let defs: Vec<Json> = look.defs.each().map(|(id, def)| json!([id, def])).collect();
        json!([drawn, defs])
    }

    /// What is made of a few numbers and colors.
    fn shape(tag: &str, asked: &Json) -> Json {
        let paint = r#"fill="x""#;
        match tag {
            "n" => json!(n(number(asked))),
            "line" => {
                let wide = number(asked);
                json!([
                    stroked("#102030", wide, 1.0),
                    lined("#102030", 2.0, wide),
                    filled("#102030", wide)
                ])
            }
            "clear" => {
                let much = number(asked);
                json!([
                    filled("#ff8800", much),
                    stroked("#ff8800", 1.234, much),
                    lined("#ff8800", 1.0, much)
                ])
            }
            "usual" => json!([
                filled("#a", 1.0),
                stroked("#a", 1.0, 1.0),
                lined("#a", 1.0, 1.0),
                path("M0 0h4", "")
            ]),
            "box" => {
                let [x, y, wide, high, round] = numbers(asked);
                json!(rect(x, y, wide, high, round, paint))
            }
            "disc" => {
                let [x, y, round] = numbers(asked);
                json!(disc(x, y, round, paint))
            }
            "cornered" => {
                let room = Room {
                    x: -2.5,
                    y: 3.0,
                    wide: 100.126,
                    high: 50.0,
                };
                json!(cornered(room, numbers(asked)))
            }
            "moved" => {
                let [scale, turn] = numbers(asked);
                json!(moved(4.0, 5.678, scale, "<g/>", turn))
            }
            "painted" => drawn(|look| painted(look, asked[0].as_str().expect("a ground"), number(&asked[1]))),
            "shaded" if asked.is_null() => drawn(|look| shaded(look, &[], DOWN)),
            "shaded" => {
                let stops = [(0.0, "#112233", 0.3), (0.705, "#445566", 0.2), (1.0, "#778899", 0.0)];
                drawn(|look| shaded(look, &stops, number(asked)))
            }
            "clipped" => drawn(|look| {
                [
                    clipped(look, "a", "M0 0", "<g/>"),
                    clipped(look, "b", "M1 1", ""),
                    clipped(look, "a", "M2 2", "<g/>"),
                ]
                .concat()
            }),
            _ => panic!("nothing is known of {tag}"),
        }
    }

    const KEYS: [&str; 11] = [
        "window",
        "sheet",
        "title",
        "sidebar",
        "head",
        "toolbar",
        "panel",
        "card",
        "accent",
        "selection",
        "folder",
    ];

    /// What stands for the cards and the shadows of a look, in a small room and in a large one.
    fn cards(look: &Look) -> Vec<Json> {
        let small = Room {
            x: 3.0,
            y: 4.5,
            wide: 30.0,
            high: 12.0,
        };
        let large = Room {
            x: -60.0,
            y: 10.0,
            wide: 700.0,
            high: 420.25,
        };
        let mut all = vec![json!(edge_of(look, 1.0)), json!(edge_of(look, 2.5)), json!(true)];
        for over in [RESTS, FLOATS, STANDS] {
            for (room, round) in [(small, 3.0), (large, 10.0)] {
                let one = Look {
                    defs: Defs::default(),
                    ..look.clone()
                };
                let parts = [
                    card(&one, "Sheet", room, round, r#"fill="x""#, &over),
                    shadow(&one, room, 0.0, &over),
                    one.defs.all(),
                ];
                let print = print_of(&parts.concat());
                all.extend([print[0].clone(), print[1].clone()]);
            }
        }
        all
    }

    /// What a look of a theme is and has.
    fn of_theme(tag: &str, asked: &Json) -> Json {
        let (theme, is_dark_side) = theme_in(asked);
        let look = look_of(theme, &seen_of(theme, is_dark_side));
        match tag {
            "look" => {
                let style = print_of(&js::stringify(&Json::Object(Map::clone(&look.style))));
                json!([look.is_dark, style[0], style[1]])
            }
            "style" => Json::Object(Map::clone(&look.style)),
            "is" => json!([
                is_on_cards(&look),
                has_rows(&look),
                is_bar_in_rows(&look),
                look_of_tabs(&look).chosen("marks")
            ]),
            "colors" => {
                let mut all = vec![
                    name_fill(&look),
                    selection_of(&look),
                    selection_of(&look_of_tabs(&look)),
                ];
                all.extend(KEYS.map(|key| ink_of(&look, look.color(key))));
                json!(all)
            }
            "round" => {
                let parts = ["Sheet", "Rows", "Tabs", "Controls", "Bar"];
                let all = parts.map(|part| [round_of(&look, part, 10.0, ANY), round_of(&look, part, 9.0, 12.0)]);
                json!(all.concat())
            }
            "card" => Json::Array(cards(&look)),
            _ => panic!("nothing is known of {tag}"),
        }
    }

    #[test]
    fn a_look_and_its_shapes_are_what_the_script_makes_of_the_same() {
        let _before = before::go_back();
        compare(GOLD, |tag, asked| {
            if ["look", "style", "is", "colors", "round", "card"].contains(&tag) {
                of_theme(tag, asked)
            } else {
                shape(tag, asked)
            }
        });
    }
}
