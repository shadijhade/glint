//! Several stickers at once, put on the window as somebody with an eye for it would: along its foot, in a corner,
//! scattered over it or beside the name of the folder. Chance deals out what a way leaves open.

use super::uses::{MOST_STICKERS, with};
use crate::english;
use crate::making::chance::{Dice, dice};
use crate::making::js::{self, larger, smaller};
use crate::making::theme::{Theme, style_of};
use glint_model::num::nearest_f64;
use serde_json::{Map, Value as Json, json};

/// A sticker as a theme has it, but for what it is on.
#[derive(Debug, Clone, PartialEq, Default)]
struct Sticker {
    draw: String,
    at: String,
    x: f64,
    y: f64,
    size: f64,
    turn: Option<f64>,
    flip: Option<bool>,
    strength: Option<f64>,
    /// Whether nothing of the sidebar is written over it.
    keeps_clear: bool,
}

impl Sticker {
    /// As a theme says it, for what it is `on`.
    fn said(self, on: &str) -> Json {
        let mut said = Map::new();
        said.insert("draw".into(), json!(self.draw));
        said.insert("at".into(), json!(self.at));
        for (key, number) in [("x", self.x), ("y", self.y), ("size", self.size)] {
            said.insert(key.into(), js::num(number));
        }
        if let Some(turn) = self.turn {
            said.insert("turn".into(), js::num(turn));
        }
        if let Some(flip) = self.flip {
            said.insert("flip".into(), json!(flip));
        }
        if let Some(strength) = self.strength {
            said.insert("strength".into(), js::num(strength));
        }
        if self.keeps_clear {
            said.insert("keepsClear".into(), json!(true));
        }
        said.insert("on".into(), json!(on));
        Json::Object(said)
    }
}

/// A sign that stands on something: what it is drawn as, and how many times as wide as high it is.
pub type Large = (String, f64);

/// What is stuck on.
#[derive(Debug, Clone, PartialEq)]
pub struct Signs {
    /// Those that stand on something.
    pub large: Vec<Large>,
    /// Those that are strewn about.
    pub small: Vec<String>,
    /// What their size is a multiple of, so that no cell of a drawing is wider than another.
    pub cells: f64,
}

/// Signs that go together: pictures of Glint with how wide each is for its height, and small signs.
#[derive(Clone, Copy)]
struct Together {
    large: [(&'static str, f64); 5],
    small: [&'static str; 5],
}

/// A few signs that go together.
const TOGETHER: [Together; 8] = [
    Together {
        large: [
            ("monstera", 1.05),
            ("cactus", 0.83),
            ("bonsai", 1.16),
            ("fern", 1.11),
            ("poppies", 1.06),
        ],
        small: ["leaf", "flower-2", "sprout", "clover", "flower"],
    },
    Together {
        large: [
            ("lighthouse", 1.2),
            ("sailboat", 1.25),
            ("whale", 1.68),
            ("turtle", 1.48),
            ("octopus", 1.81),
        ],
        small: ["fish", "anchor", "shell", "sailboat", "waves-horizontal"],
    },
    Together {
        large: [
            ("rocket", 0.98),
            ("astronaut", 1.35),
            ("ringed-planet", 1.73),
            ("robot", 1.04),
            ("moon", 0.93),
        ],
        small: ["star", "rocket", "moon", "orbit", "sparkles"],
    },
    Together {
        large: [
            ("fox", 1.89),
            ("mushroom", 1.05),
            ("owl", 0.72),
            ("snail", 1.23),
            ("fern", 1.11),
        ],
        small: ["leaf", "tree-pine", "squirrel", "feather", "clover"],
    },
    Together {
        large: [
            ("cat-sitting", 0.9),
            ("teacup", 1.08),
            ("cat-sleeping", 1.44),
            ("bookshelf", 1.24),
            ("monstera", 1.05),
        ],
        small: ["cat", "paw-print", "heart", "fish", "coffee"],
    },
    Together {
        large: [
            ("record-player", 1.35),
            ("cassette", 1.43),
            ("typewriter", 1.26),
            ("computer", 1.2),
            ("cactus", 0.83),
        ],
        small: ["music", "headphones", "guitar", "disc-3", "coffee"],
    },
    Together {
        large: [
            ("crane-origami", 1.28),
            ("lantern", 0.76),
            ("koi", 1.06),
            ("bonsai", 1.16),
            ("teacup", 1.08),
        ],
        small: ["cherry", "flower", "bird", "cloud", "moon"],
    },
    Together {
        large: [
            ("hot-air-balloon", 0.8),
            ("paper-plane", 1.51),
            ("sailboat", 1.25),
            ("moon", 0.93),
            ("crane-origami", 1.28),
        ],
        small: ["cloud", "plane", "wind", "bird", "sun"],
    },
];

/// Signs that go together, by chance.
#[must_use]
pub fn signs_by_chance(seed: f64) -> Signs {
    let Together { large, small } = dice(seed).one(&TOGETHER);
    Signs {
        large: large.map(|(name, wide)| (format!("art:{name}"), wide)).to_vec(),
        small: small.map(str::to_owned).to_vec(),
        cells: 1.0,
    }
}

/// A way to put them on.
#[derive(Clone, Copy)]
pub struct Way {
    /// What it is known by.
    pub id: &'static str,
    /// What it is called, in English.
    pub label: &'static str,
    /// What it puts them on: the sheet behind the files, the head over them, or the sidebar.
    pub on: &'static str,
    put: fn(&mut Dice, &Signs) -> Vec<Sticker>,
}

/// The ways to put them on.
pub static WAYS: [Way; 6] = [
    Way {
        id: "foot",
        label: english!("Along the bottom"),
        on: "files",
        put: along_the_foot,
    },
    Way {
        id: "corner",
        label: english!("In a corner"),
        on: "files",
        put: in_a_corner,
    },
    Way {
        id: "scattered",
        label: english!("Scattered"),
        on: "files",
        put: scattered,
    },
    Way {
        id: "name",
        label: english!("Beside the name"),
        on: "head",
        put: beside_the_name,
    },
    Way {
        id: "out",
        label: english!("Out of the header"),
        on: "breakout",
        put: out_of_the_head,
    },
    Way {
        id: "sidebar",
        label: english!("In the sidebar"),
        on: "sidebar",
        put: in_the_sidebar,
    },
];

/// `theme` with `signs` put on in this way, in the place of the stickers that were on the same ground.
#[must_use]
pub fn arranged(theme: &Theme, way: &Way, signs: &Signs, seed: f64) -> Theme {
    let made = (way.put)(&mut dice(seed), signs);
    let made = made.into_iter().map(|sticker| sticker.said(way.on));
    let mut stickers = others_than(theme, way);
    stickers.extend(made);
    stickers.truncate(MOST_STICKERS);
    // A small head has no room for a sticker.
    let head = style_of(theme).get("head").and_then(Json::as_str);
    let is_in_the_way = ["head", "breakout"].contains(&way.on) && matches!(head, Some("small" | "hidden"));
    let theme = with(theme, "stickers", Some(Json::Array(stickers)));
    if is_in_the_way {
        with(&theme, "head", None)
    } else {
        theme
    }
}

/// `theme` without the stickers on the ground of this way.
#[must_use]
pub fn cleared(theme: &Theme, way: &Way) -> Theme {
    let left = others_than(theme, way);
    with(theme, "stickers", (!left.is_empty()).then_some(Json::Array(left)))
}

fn others_than(theme: &Theme, way: &Way) -> Vec<Json> {
    let all = style_of(theme).get("stickers").and_then(Json::as_array).into_iter();
    let is_other = |sticker: &&Json| sticker.get("on").and_then(Json::as_str).unwrap_or("files") != way.on;
    all.flatten().filter(is_other).cloned().collect()
}

/// What gives the next of all with each call, in an order by chance, and from the beginning again after the last.
struct InTurn<Of> {
    order: Vec<Of>,
    next: usize,
}

impl<Of: Clone> InTurn<Of> {
    fn new(chance: &mut Dice, all: &[Of]) -> Self {
        Self {
            order: chance.mixed(all),
            next: 0,
        }
    }

    fn next(&mut self) -> Option<Of> {
        let next = self.order.get(self.next % self.order.len().max(1)).cloned();
        self.next += 1;
        next
    }
}

/// The size that is nearest to `size` for these signs.
fn whole(size: f64, signs: &Signs) -> f64 {
    larger(12.0, js::round(size / signs.cells) * signs.cells)
}

/// Signs that stand side by side, from a side of the window inwards. `sizes` says how high each is.
fn row(
    (at, mut x): (&str, f64),
    sizes: &[f64],
    next: &mut InTurn<Large>,
    signs: &Signs,
    chance: &mut Dice,
) -> Vec<Sticker> {
    let mut all = Vec::new();
    for high in sizes {
        let Some((draw, wide)) = next.next() else { break };
        let size = whole(*high, signs);
        all.push(Sticker {
            draw,
            at: at.into(),
            x: js::round(x),
            size,
            flip: Some(chance.does(0.5)),
            ..Sticker::default()
        });
        x += size * wide + chance.between(4.0, 22.0);
    }
    all
}

/// Two on the one side and three on the other, so that there is room for them in a narrow window.
fn along_the_foot(chance: &mut Dice, signs: &Signs) -> Vec<Sticker> {
    let mut next = InTurn::new(chance, &signs.large);
    let mut all = Vec::new();
    for (at, many) in [("bottom-start", 2), ("bottom-end", 3)] {
        let sizes: Vec<f64> = (0..many).map(|_| chance.between(64.0, 116.0)).collect();
        all.extend(row((at, 16.0), &sizes, &mut next, signs, chance));
    }
    all
}

/// A large one with two small ones at its feet.
fn in_a_corner(chance: &mut Dice, signs: &Signs) -> Vec<Sticker> {
    let sizes = [(190.0, 240.0), (90.0, 120.0), (56.0, 80.0)].map(|(least, most)| chance.between(least, most));
    let mut next = InTurn::new(chance, &signs.large);
    row(("bottom-end", 12.0), &sizes, &mut next, signs, chance)
}

/// Where the small ones are that are scattered: the corners of the sheet, the middle of its sides, and its middle.
const SPOTS: [&str; 9] = [
    "top-start",
    "top",
    "top-end",
    "start",
    "middle",
    "end",
    "bottom-start",
    "bottom",
    "bottom-end",
];

/// Small ones all over the sheet, faint, as they are behind the names of the files.
fn scattered(chance: &mut Dice, signs: &Signs) -> Vec<Sticker> {
    let mut next = InTurn::new(chance, &signs.small);
    let mut all = Vec::new();
    for round in [0.0, 1.0] {
        for at in SPOTS {
            let is_middle = ["top", "middle", "bottom"].contains(&at);
            let across = chance.between(12.0, 90.0) + round * 110.0;
            let down = chance.between(10.0, 70.0) + round * 90.0;
            let is_between = ["start", "middle", "end"].contains(&at);
            let Some(draw) = next.next() else { break };
            let mut turned = |is_free: bool, far: f64| if is_free && chance.does(0.5) { -far } else { far };
            let (x, y) = (turned(is_middle, across), turned(is_between, down));
            all.push(Sticker {
                draw,
                at: at.into(),
                x: js::round(x),
                y: js::round(y),
                size: whole(chance.between(24.0, 52.0), signs),
                turn: Some(chance.whole(-28.0, 28.0)),
                strength: Some(chance.whole(16.0, 30.0)),
                ..Sticker::default()
            });
        }
    }
    all
}

/// A few in the middle of the head: the name is on the one side of them, and what it says of the files on the other.
fn beside_the_name(chance: &mut Dice, signs: &Signs) -> Vec<Sticker> {
    let sizes = [(50.0, 64.0), (38.0, 50.0), (28.0, 38.0)].map(|(least, most)| chance.between(least, most));
    let mut next = InTurn::new(chance, &signs.large);
    let mut all = row(("bottom", 0.0), &sizes, &mut next, signs, chance);
    // From the middle it goes to the right only, and by the middle of each.
    let far = all.last().map_or(0.0, |last| last.x + last.size);
    for sticker in &mut all {
        sticker.x = js::round(sticker.x + sticker.size / 2.0 - far / 2.0);
    }
    all
}

/// A large one that stands in the head and goes out over its top, left of the window's buttons, and one at its feet.
fn out_of_the_head(chance: &mut Dice, signs: &Signs) -> Vec<Sticker> {
    let sizes = [(104.0, 122.0), (40.0, 54.0)].map(|(least, most)| chance.between(least, most));
    let mut next = InTurn::new(chance, &signs.large);
    row(("bottom-end", 164.0), &sizes, &mut next, signs, chance)
}

/// One that stands at the foot of the sidebar, in its middle, with Settings over it.
fn in_the_sidebar(chance: &mut Dice, signs: &Signs) -> Vec<Sticker> {
    let Some((draw, wide)) = chance.mixed(&signs.large).into_iter().next() else {
        return Vec::new();
    };
    let size = whole(smaller(chance.between(120.0, 150.0), 200.0 / wide), signs);
    vec![Sticker {
        draw,
        at: "bottom".into(),
        size,
        flip: Some(chance.does(0.5)),
        strength: Some(90.0),
        keeps_clear: true,
        ..Sticker::default()
    }]
}

/// The seed of the way with this number, where `seed` is that of the first.
#[must_use]
pub fn seed_of(seed: f64, way: usize) -> f64 {
    seed + nearest_f64(way)
}
