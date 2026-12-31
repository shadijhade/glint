//! What lives on a window: lights, clouds, fish. An effect of this kind leaves the colors as they are, and sticks
//! drawings on the window that move by themselves. They lie behind everything that the theme has stuck on it.

use crate::making::js;
use crate::making::record::Record;
use crate::making::theme::{Theme, drawings_of, style_of, with_style};
use glint_model::num::{nearest_f64, saturating_usize};
use serde_json::{Map, Value as Json};

/// The part of the window that something is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layer {
    /// The window itself.
    Window,
    /// The sidebar.
    Sidebar,
    /// What the files lie on.
    Files,
    /// The head over the files.
    Head,
}

impl Layer {
    /// As a theme writes it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Window => "window",
            Self::Sidebar => "sidebar",
            Self::Files => "files",
            Self::Head => "head",
        }
    }

    /// How much of its strength something has on this layer. Under the files it is paler: their words are read over
    /// it.
    const fn seen(self) -> f64 {
        match self {
            Self::Window | Self::Sidebar => 0.95,
            Self::Files => 0.65,
            Self::Head => 0.9,
        }
    }
}

/// How something moves by itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Moves {
    /// It stays where it is.
    Still,
    /// It floats.
    Floats,
    /// It drifts.
    Drifts,
    /// It glows.
    Glows,
    /// It passes.
    Passes,
}

impl Moves {
    /// As a theme writes it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Still => "still",
            Self::Floats => "floats",
            Self::Drifts => "drifts",
            Self::Glows => "glows",
            Self::Passes => "passes",
        }
    }
}

/// What else can be said of one thing that is there.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum More {
    /// How far it is turned, in degrees round the clock.
    Turn(f64),
    /// Whether it looks the other way than it was drawn, and goes there too.
    Flip(bool),
    /// How wide its part of the window has to be for it to be there.
    Room(f64),
    /// Whether nothing of the sidebar is written over it.
    KeepsClear(bool),
}

impl More {
    /// As a theme writes it: its key, and what stands there.
    fn said(self) -> (&'static str, Json) {
        match self {
            Self::Turn(turn) => ("turn", js::num(turn)),
            Self::Flip(flips) => ("flip", Json::from(flips)),
            Self::Room(room) => ("room", js::num(room)),
            Self::KeepsClear(keeps) => ("keepsClear", Json::from(keeps)),
        }
    }
}

/// One thing that is there: what it shows, where it is, and how it moves.
#[derive(Debug, Clone, PartialEq)]
pub struct Living {
    /// The name of its drawing.
    pub draw: &'static str,
    /// The part of the window that it is on.
    pub on: Layer,
    /// The corner, side or middle that it keeps to.
    pub at: &'static str,
    /// How far it is from there, to the side.
    pub x: f64,
    /// How far it is from there, down or up.
    pub y: f64,
    /// How large it is.
    pub size: f64,
    /// How it moves.
    pub moves: Moves,
    /// How well it is seen with all of the effect, from 0 to 100: all of it, where nothing is said.
    pub strength: Option<f64>,
    /// What else is said of it, in the order in which its sticker says it.
    pub more: Vec<More>,
}

impl Living {
    /// One thing that shows the drawing `draw` on a part of the window, so far from where it keeps to.
    #[must_use]
    pub const fn new(draw: &'static str, on: Layer, at: &'static str, x: f64, y: f64, size: f64, moves: Moves) -> Self {
        Self {
            draw,
            on,
            at,
            x,
            y,
            size,
            moves,
            strength: None,
            more: Vec::new(),
        }
    }

    /// The same, seen so well with all of the effect.
    #[must_use]
    pub const fn strength(mut self, strength: f64) -> Self {
        self.strength = Some(strength);
        self
    }

    /// The same, turned so far.
    #[must_use]
    pub fn turn(self, degrees: f64) -> Self {
        self.with(More::Turn(degrees))
    }

    /// The same, looking the other way than it was drawn if `flips` says so.
    #[must_use]
    pub fn flip(self, flips: bool) -> Self {
        self.with(More::Flip(flips))
    }

    /// The same, there only where its part of the window is so wide.
    #[must_use]
    pub fn room(self, wide: f64) -> Self {
        self.with(More::Room(wide))
    }

    /// The same, with nothing of the sidebar written over it if `keeps` says so.
    #[must_use]
    pub fn keeps_clear(self, keeps: bool) -> Self {
        self.with(More::KeepsClear(keeps))
    }

    fn with(mut self, more: More) -> Self {
        self.more.push(more);
        self
    }
}

/// What such an effect is called, what it draws, and where that is.
#[derive(Debug, Clone, PartialEq)]
pub struct Alive {
    /// What it is known by.
    pub id: &'static str,
    /// What it is called.
    pub label: &'static str,
    /// What it does, in a few words.
    pub detail: &'static str,
    /// Its drawings, by names that no other effect has.
    pub drawings: Record<String>,
    /// The first of them is there with a little of the effect, and the last only with all of it.
    pub things: Vec<Living>,
}

/// The most stickers that a theme can have.
const MOST_STICKERS: f64 = 24.0;

/// The most drawings that a theme can have.
const MOST_DRAWINGS: usize = 64;

/// What a sticker says that shows the drawing `name`.
fn own(name: &str) -> String {
    format!("own:{name}")
}

/// `theme` with so much of an effect on it, from 0 to 100: the more, the more there is, and the plainer that is.
#[must_use]
pub fn enlivened(theme: &Theme, alive: &Alive, strength: f64) -> Theme {
    let Alive { drawings, things, .. } = alive;
    let far = (strength / 100.0).clamp(0.0, 1.0);
    if far == 0.0 {
        return theme.clone();
    }
    let stuck = style_of(theme).get("stickers").and_then(Json::as_array);
    // Where it was there before, it is so once more and not twice.
    let names: Vec<String> = things.iter().map(|thing| own(thing.draw)).collect();
    let is_other = |sticker: &&Json| {
        let draw = sticker.get("draw").and_then(Json::as_str).unwrap_or_default();
        !names.iter().any(|name| name == draw)
    };
    let others: Vec<Json> = stuck.into_iter().flatten().filter(is_other).cloned().collect();
    // `max` and `min` would count one thing for a strength that is no number. Compared, none of them is there then.
    let wanted = js::round(nearest_f64(things.len()) * far);
    let wanted = if wanted < 1.0 { 1.0 } else { wanted };
    let room = MOST_STICKERS - nearest_f64(others.len());
    let count = if room < wanted { room } else { wanted };
    let mut all = drawings_of(theme).clone();
    for (name, drawing) in drawings.iter() {
        all.insert(name.to_owned(), Json::from(drawing.as_str()));
    }
    if count <= 0.0 || all.len() > MOST_DRAWINGS {
        return theme.clone();
    }
    let first = things.iter().take(saturating_usize(count));
    let stickers: Vec<Json> = first.map(|thing| sticker_of(thing, far)).chain(others).collect();
    with_style(
        theme,
        [
            ("stickers", Some(Json::Array(stickers))),
            ("drawings", Some(Json::Object(all))),
        ],
    )
}

/// What a theme says of one thing, so far on the way to all of the effect.
fn sticker_of(thing: &Living, far: f64) -> Json {
    let strength = thing.strength.unwrap_or(100.0);
    let mut said = Map::new();
    said.insert("on".into(), Json::from(thing.on.name()));
    said.insert("at".into(), Json::from(thing.at));
    said.insert("x".into(), js::num(thing.x));
    said.insert("y".into(), js::num(thing.y));
    said.insert("size".into(), js::num(thing.size));
    said.insert("moves".into(), Json::from(thing.moves.name()));
    for (key, value) in thing.more.iter().map(|more| more.said()) {
        said.insert(key.into(), value);
    }
    said.insert("draw".into(), Json::from(own(thing.draw)));
    said.insert(
        "strength".into(),
        js::num(js::round(strength * thing.on.seen() * (0.5 + far / 2.0))),
    );
    Json::Object(said)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::making::chance::hash_of;
    use crate::making::theme::plain;
    use serde_json::json;

    /// An effect that only these tests have, with all that can be said of a thing.
    fn pond() -> Alive {
        let drawings = [
            ("fish-light", "<svg a/>"),
            ("fish-dark", "<svg b/>"),
            ("reed", "<svg c/>"),
            ("cat", "<svg d/>"),
        ];
        Alive {
            id: "pond",
            label: "Pond",
            detail: "Fish among reeds",
            drawings: drawings
                .into_iter()
                .map(|(name, drawing)| (name, drawing.to_owned()))
                .collect(),
            things: vec![
                Living::new("fish", Layer::Files, "bottom-end", 96.0, 120.0, 52.0, Moves::Drifts).strength(85.0),
                Living::new("reed", Layer::Window, "bottom-start", -4.0, 0.0, 140.0, Moves::Still),
                Living::new("fish", Layer::Sidebar, "bottom", 10.0, 30.0, 44.0, Moves::Floats)
                    .flip(true)
                    .strength(70.0),
                Living::new("fish", Layer::Head, "top-end", 64.0, 18.0, 40.0, Moves::Passes)
                    .strength(33.0)
                    .turn(-12.0),
                Living::new("reed", Layer::Sidebar, "top-start", 0.0, 12.5, 90.0, Moves::Glows)
                    .room(700.0)
                    .keeps_clear(true),
                Living::new("fish", Layer::Window, "end", 60.0, -40.0, 32.0, Moves::Drifts)
                    .keeps_clear(false)
                    .turn(7.0)
                    .strength(61.0),
            ],
        }
    }

    /// Themes with nothing on them, with something of their own, with what the effect left there before, and with
    /// little or no room for more.
    fn themes() -> Vec<Theme> {
        let cats = |count: u32| -> Json {
            (0..count)
                .map(|nth| json!({ "draw": "cat", "x": nth, "y": 0 }))
                .collect()
        };
        let drawn = |count: u32| -> Json { (0..count).map(|nth| (format!("a{nth}"), json!("<svg/>"))).collect() };
        let stuck = |name: &str, stickers: Json| with_style(&plain(name), [("stickers", Some(stickers))]);
        let crowded = |name: &str, drawings: Json| with_style(&plain(name), [("drawings", Some(drawings))]);
        let cat = with_style(
            &plain("Cat"),
            [
                ("corners", Some(json!("round"))),
                ("light", Some(json!({ "accent": "#0b6aa8" }))),
                (
                    "stickers",
                    Some(json!([{ "draw": "own:cat", "at": "bottom-start", "x": 4, "y": 0 }])),
                ),
                ("drawings", Some(json!({ "cat": "<svg/>" }))),
            ],
        );
        let odd = with_style(
            &plain("Odd"),
            [
                (
                    "stickers",
                    Some(json!([
                        { "draw": "own:fish", "x": 1 }, { "draw": 5 }, { "x": 2 }, { "draw": "own:reed" },
                        { "draw": "reed" }, { "draw": "" },
                    ])),
                ),
                ("drawings", Some(json!({ "reed": "<svg old/>", "moon": "<svg/>" }))),
            ],
        );
        vec![
            plain("Plain"),
            cat,
            odd,
            stuck("Full", cats(22)),
            stuck("Fuller", cats(23)),
            stuck("Fullest", cats(24)),
            crowded("Nearly", drawn(60)),
            crowded("Crowded", drawn(61)),
        ]
    }

    #[test]
    fn what_lives_on_a_window_is_what_the_script_made_of_it() {
        let pond = pond();
        // A theme that is full of stickers or drawings is long: its hash and its length stand for it.
        let printed = |theme: &Theme| {
            let text = js::stringify(&Json::Object(theme.clone()));
            let name = theme.get("name").and_then(Json::as_str).unwrap_or_default();
            if ["Plain", "Cat", "Odd"].contains(&name) {
                text
            } else {
                format!("{name} {} {}", hash_of(&text), js::length(&text))
            }
        };
        let mut lines = Vec::new();
        for theme in themes() {
            for strength in [0.0, 0.4, 1.0, 5.0, 20.0, 40.0, 55.0, 60.0, 80.0, 100.0, 250.0, -5.0] {
                lines.push(printed(&enlivened(&theme, &pond, strength)));
            }
            // With a strength that is no number, nothing of the effect is there but its drawings.
            lines.push(printed(&enlivened(&theme, &pond, f64::NAN)));
            lines.push(printed(&enlivened(&enlivened(&theme, &pond, 100.0), &pond, 60.0)));
        }
        assert_eq!(
            lines.join("\n"),
            include_str!("../gold/effects_living.txt").trim().replace("\r\n", "\n")
        );
    }
}
