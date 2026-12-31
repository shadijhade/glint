//! What a theme says that is more than one choice: a material, what falls, the day. What can stand in each place of it is
//! in one table here, made of the names and the limits that Glint has. Whether a theme is right, what an agent is told and
//! what chance throws all come from that.

use super::along::color_of_whole;
use super::color::{is_color, is_fill};
use super::theme::{FILLS, PAPERS};
use glint_model::style::{
    BackdropPreset, BevelProfile, Bloom, Crt, CycleStop, DayCycle, Dither, DitherKind, Emitter, Emitters, FadeCurve,
    Finish, Frames, Ink, Inks, LightMode, MaterialSpec, Materials, ModeFilter, MoodOverride, Mote, Motif, Palette,
    Parallax, Pattern, PlaceKind, PrintKind, Scene, ShaderProgram, SpawnEdge, Spot, StickOn, Sticker, SyntaxColors,
    TreemapTone, Weather,
};
use serde_json::Value as Json;
use std::sync::LazyLock;

/// What can stand in one place of a theme.
#[derive(Debug, Clone, PartialEq)]
pub enum Takes {
    /// One of these words.
    Word(Vec<&'static str>),
    /// A whole number from the first of these to the second.
    Whole(i32, i32),
    /// An hour of the day, and parts of one after the point: 6.5 is half past six.
    Hour,
    /// Yes or no.
    Flag,
    /// One color.
    Color,
    /// A color, or several that go over into each other.
    Fill,
    /// A color, or the name of one that the window has.
    Ink,
    /// What a speck is: one of a few shapes, or what a sticker can show.
    Mote,
    /// What a sticker can show: one of the theme's drawings, a sign, an emoji or words.
    Motif,
    /// One of the theme's drawings by its name: "own:head-music".
    Drawing,
    /// The steps that a picture is made in.
    Steps,
    /// As many of these as there are, each in its place.
    Row(Vec<Self>),
    /// Of the first at least so many, and at the most so many.
    List(Box<Self>, usize, usize),
    /// Some of these, each by its name.
    Object(Object),
    /// The same, or `true` for all of it as it comes.
    Effect(Object),
    /// One of these ways to say it.
    Either(Vec<Self>),
}

/// What is said by names.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Object {
    /// Each name, and what can stand there.
    pub fields: Vec<(&'static str, Takes)>,
    /// The names without which it is nothing. Where there are none, each thing in it stands by itself.
    pub needs: &'static [&'static str],
}

/// How much of something there is, from nothing to all.
pub const LEVEL: Takes = Takes::Whole(0, 100);

impl Object {
    /// What can stand by the name `key`.
    #[must_use]
    pub fn at(&self, key: &str) -> Option<&Takes> {
        self.fields
            .iter()
            .find(|(name, _)| *name == key)
            .map(|(_, takes)| takes)
    }

    /// Whether Glint knows all that `said` says.
    fn knows(&self, said: &Json) -> bool {
        let Some(said) = said.as_object() else {
            return false;
        };
        let is_whole = self.needs.iter().all(|needed| said.contains_key(*needed));
        is_whole
            && said
                .iter()
                .all(|(key, value)| self.at(key).is_some_and(|takes| takes.knows(value)))
    }
}

impl Takes {
    /// Whether Glint knows all that `said` says here, and takes it as it is said.
    #[must_use]
    pub fn knows(&self, said: &Json) -> bool {
        let is_text = |is: fn(&str) -> bool| said.as_str().is_some_and(is);
        match self {
            Self::Word(all) => said.as_str().is_some_and(|word| all.contains(&word)),
            Self::Whole(least, most) => {
                let number = said.as_i64();
                number.is_some_and(|number| (i64::from(*least)..=i64::from(*most)).contains(&number))
            }
            Self::Hour => said.as_f64().is_some_and(|hour| (0.0..24.0).contains(&hour)),
            Self::Flag => said.is_boolean(),
            Self::Color => is_text(is_color),
            Self::Fill => is_text(is_fill),
            Self::Ink => is_text(|text| Ink::parse(text).is_some()),
            Self::Mote => is_text(|text| Mote::parse(text).is_some()),
            Self::Motif => is_text(|text| Motif::parse(text).is_some()),
            Self::Drawing => is_text(|text| matches!(Motif::parse(text), Some(Motif::Own(_)))),
            Self::Steps => ShaderProgram::read(said).is_ok(),
            Self::Row(all) => said
                .as_array()
                .is_some_and(|row| row.len() == all.len() && all.iter().zip(row).all(|(takes, one)| takes.knows(one))),
            Self::List(takes, least, most) => said
                .as_array()
                .is_some_and(|list| (*least..=*most).contains(&list.len()) && list.iter().all(|one| takes.knows(one))),
            Self::Object(object) => object.knows(said),
            Self::Effect(object) => said.as_bool() == Some(true) || object.knows(said),
            Self::Either(ways) => ways.iter().any(|way| way.knows(said)),
        }
    }
}

/// The words that a choice of Glint's has in a file.
macro_rules! words {
    ($of:ty) => {
        Takes::Word(<$of>::ALL.iter().map(|one| one.slot()).collect())
    };
}

/// From nothing to `most`.
fn up_to(most: impl Into<i32>) -> Takes {
    Takes::Whole(0, most.into())
}

/// As far as `most` either way.
fn either_way(most: impl Into<i32>) -> Takes {
    let most = most.into();
    Takes::Whole(-most, most)
}

const fn object(fields: Vec<(&'static str, Takes)>) -> Object {
    Object { fields, needs: &[] }
}

/// All of `names`, each of which takes the same.
fn each(names: &[&'static str], takes: impl Fn(&str) -> Takes) -> Object {
    object(names.iter().map(|name| (*name, takes(name))).collect())
}

fn material() -> Object {
    let (narrowest, widest) = MaterialSpec::RIM_WIDTHS;
    object(vec![
        ("blur", up_to(MaterialSpec::MOST_BLUR)),
        ("refraction", either_way(MaterialSpec::MOST_REFRACTION)),
        ("bevelDepth", up_to(MaterialSpec::MOST_BEVEL)),
        ("bevelProfile", words!(BevelProfile)),
        ("dispersion", up_to(MaterialSpec::MOST_DISPERSION)),
        ("saturation", up_to(MaterialSpec::MOST_SATURATION)),
        ("rimIntensity", up_to(MaterialSpec::MOST_RIM)),
        ("rimWidth", Takes::Whole(narrowest.into(), widest.into())),
        ("causticShadow", LEVEL),
        ("finish", words!(Finish)),
        ("lightMode", words!(LightMode)),
    ])
}

fn backdrop() -> Takes {
    let presets: Vec<&'static str> = BackdropPreset::ALL.iter().map(|preset| preset.slot()).collect();
    let much = [("strength", LEVEL), ("speed", LEVEL), ("scale", LEVEL)];
    let fields = [("kind", Takes::Word(presets.clone()))].into_iter().chain(much.clone());
    let one_of_them = Object {
        fields: fields.collect(),
        needs: &["kind"],
    };
    let fields = [("kind", Takes::Word(vec![CUSTOM])), ("ops", Takes::Steps)];
    let its_own = Object {
        fields: fields.into_iter().chain(much).collect(),
        needs: &["kind", "ops"],
    };
    Takes::Either(vec![
        Takes::Word(presets),
        Takes::Object(one_of_them),
        Takes::Object(its_own),
    ])
}

/// The kind of a picture behind the window that has steps of its own.
pub const CUSTOM: &str = "custom";

fn finish() -> Object {
    let (fewest, most) = (Dither::LEVELS.start(), Dither::LEVELS.end());
    let wash = || object(vec![("strength", LEVEL), ("tint", Takes::Ink)]);
    let print = vec![
        ("kind", words!(PrintKind)),
        ("angle", Takes::Whole(0, 179)),
        ("frequency", LEVEL),
        ("offset", Takes::Flag),
    ];
    let dither = vec![
        ("kind", words!(DitherKind)),
        ("levels", Takes::Whole((*fewest).into(), (*most).into())),
    ];
    object(vec![
        ("crt", Takes::Effect(each(Crt::FIELDS, |_| LEVEL))),
        ("print", Takes::Effect(object(print))),
        ("dither", Takes::Effect(object(dither))),
        ("bloom", Takes::Effect(each(Bloom::FIELDS, |_| LEVEL))),
        ("grain", Takes::Effect(wash())),
        ("vignette", Takes::Effect(wash())),
    ])
}

fn emitters() -> Takes {
    let (smallest, largest) = (Emitter::SIZES.start(), Emitter::SIZES.end());
    let size = || Takes::Whole((*smallest).into(), (*largest).into());
    let fast = || either_way(Emitter::FASTEST);
    let fields = vec![
        ("draw", Takes::Mote),
        ("on", words!(StickOn)),
        ("from", words!(SpawnEdge)),
        ("amount", LEVEL),
        ("size", Takes::Either(vec![Takes::Row(vec![size(), size()]), size()])),
        ("planes", Takes::Whole(1, Emitter::PLANES.into())),
        ("velocity", Takes::Row(vec![fast(), fast()])),
        ("spread", LEVEL),
        ("sway", Takes::Row(vec![up_to(Emitter::WIDEST), LEVEL])),
        ("tumble", Takes::Flag),
        ("spin", either_way(Emitter::QUICKEST)),
        ("life", words!(FadeCurve)),
        ("halo", Takes::Flag),
        ("colors", Takes::List(Box::new(Takes::Ink), 0, Inks::MOST)),
        ("mode", words!(ModeFilter)),
    ];
    let needs = &["draw"];
    Takes::List(Box::new(Takes::Object(Object { fields, needs })), 0, Emitters::MOST)
}

fn moods() -> Object {
    let mood = each(MoodOverride::FIELDS, |key| match key {
        "headDrawing" => Takes::Drawing,
        "scene" => words!(Scene),
        "weather" => words!(Weather),
        "emitters" => emitters(),
        "backdropFx" => backdrop(),
        _ => Takes::Fill,
    });
    let kinds = PlaceKind::ALL.iter().map(|kind| kind.slot());
    object(kinds.map(|kind| (kind, Takes::Object(mood.clone()))).collect())
}

fn side() -> Object {
    each(Palette::FIELDS, |key| match key {
        "syntax" => Takes::Object(syntax()),
        "treemap" => words!(TreemapTone),
        "scene" => words!(Scene),
        "pattern" => words!(Pattern),
        "weather" => words!(Weather),
        _ if FILLS.contains(&key) || PAPERS.contains(&key) || color_of_whole(key).is_some() => Takes::Fill,
        _ => Takes::Color,
    })
}

fn cycle() -> Object {
    let fields = each(CycleStop::FIELDS, |key| match key {
        "hour" => Takes::Hour,
        "light" | "dark" => Takes::Object(side()),
        _ => LEVEL,
    });
    let stop = Object {
        needs: &["hour"],
        ..fields
    };
    let (fewest, most) = (DayCycle::STOPS.start(), DayCycle::STOPS.end());
    object(vec![(
        "stops",
        Takes::List(Box::new(Takes::Object(stop)), *fewest, *most),
    )])
}

fn syntax() -> Object {
    each(SyntaxColors::FIELDS, |_| Takes::Color)
}

/// What can stand in what a theme says as `key`, where that is more than one choice.
#[must_use]
pub fn what(key: &str) -> Option<&'static Takes> {
    static ALL: LazyLock<Object> = LazyLock::new(|| {
        object(vec![
            ("material", Takes::Object(material())),
            (
                "materials",
                Takes::Object(each(Materials::FIELDS, |_| Takes::Object(material()))),
            ),
            ("backdropFx", backdrop()),
            ("postFx", Takes::Object(finish())),
            ("emitters", emitters()),
            ("moods", Takes::Object(moods())),
            ("cycle", Takes::Object(cycle())),
            ("syntax", Takes::Object(syntax())),
            ("treemap", words!(TreemapTone)),
        ])
    });
    ALL.at(key)
}

/// What the light or the dark can say for `key` among its colors.
#[must_use]
pub fn color(key: &str) -> Option<&'static Takes> {
    static ALL: LazyLock<Object> = LazyLock::new(side);
    ALL.at(key)
}

/// What a sticker can say for `key` of the drawings that it shows one after another, of how it moves, and of the mode
/// that it is there in.
#[must_use]
pub fn sticker(key: &str) -> Option<&'static Takes> {
    static ALL: LazyLock<Object> = LazyLock::new(|| {
        object(vec![
            ("frames", Takes::List(Box::new(Takes::Motif), 0, Frames::MOST)),
            ("fps", up_to(Sticker::FASTEST)),
            ("pingPong", Takes::Flag),
            ("pivot", words!(Spot)),
            ("speed", LEVEL),
            ("reach", LEVEL),
            ("parallax", Takes::Object(each(Parallax::FIELDS, |_| either_way(100)))),
            ("mode", words!(ModeFilter)),
        ])
    });
    ALL.at(key)
}

/// Whether Glint knows all that a theme says as `key`, where that is more than one choice.
#[must_use]
pub fn is_known(key: &str, said: &Json) -> bool {
    // Two times of a day that are the same are one.
    let are_apart = || {
        let day = serde_json::from_value::<DayCycle>(said.clone());
        let stops = said.get("stops").and_then(Json::as_array).map(Vec::len);
        day.is_ok_and(|day| Some(day.stops().len()) == stops)
    };
    what(key).is_some_and(|takes| takes.knows(said)) && (key != "cycle" || are_apart())
}

/// What chance says, for tests that try whatever a theme can say.
#[cfg(test)]
pub(crate) mod thrown {
    use super::{Object, Takes, color, what};
    use crate::making::along::{color_of_whole, put, whole_key};
    use crate::making::chance::Dice;
    use crate::making::js;
    use crate::making::options::{Setting, options, wholes};
    use crate::making::theme::{FILLS as GROUNDS, PAPERS, PLAIN, Theme, plain, side_key};
    use serde_json::{Map, Value as Json, json};

    const FILLS: [&str; 6] = [
        "#102030",
        "#a0b0c0 to #405060",
        "#fdf7e8 to #ff4d8d at 90",
        "oklch(#1b1030, #7a2060 45%, #ff4d8d) at 135",
        "radial(#ff4d8d, #1b1030 at 25% 20% ellipse in oklab)",
        "conic(#ff4d8d, #40c9ff, #ff4d8d at 50% 40% from 45 in oklch)",
    ];

    /// Something that `takes` knows. `own` are the names of the drawings that there are.
    pub(crate) fn thrown(takes: &Takes, dice: &mut Dice, own: &[&str]) -> Json {
        let named = |dice: &mut Dice, others: &[&str]| -> Json {
            let own: Vec<String> = own.iter().map(|name| format!("own:{name}")).collect();
            let all: Vec<&str> = own.iter().map(String::as_str).chain(others.iter().copied()).collect();
            json!(dice.one_of(&all))
        };
        match takes {
            Takes::Word(all) => json!(dice.one_of(all)),
            Takes::Whole(least, most) => js::num(dice.whole(f64::from(*least), f64::from(*most))),
            Takes::Hour => js::num(dice.whole(0.0, 95.0) / 4.0),
            Takes::Flag => json!(dice.does(0.5)),
            Takes::Color => json!(dice.one(&["#102030", "#a0b0c0", "#ff4d8d"])),
            Takes::Fill => json!(dice.one(&FILLS)),
            Takes::Ink => json!(dice.one(&["#102030", "#ff4d8d", "accent", "second", "folder"])),
            Takes::Mote => named(dice, &["disk", "ring", "streak", "spark", "cat", "words:Hello", "🌸"]),
            Takes::Motif => named(dice, &["cat", "words:Hello", "🌸"]),
            Takes::Drawing => named(dice, &[]),
            Takes::Steps => dice.one_of(&steps()).cloned().unwrap_or_default(),
            Takes::Row(all) => all.iter().map(|takes| thrown(takes, dice, own)).collect(),
            Takes::List(of, least, most) => {
                let many = (*least).max(1) + dice.place(most - (*least).max(1) + 1);
                (0..many).map(|_| thrown(of, dice, own)).collect()
            }
            Takes::Object(object) => some_of(object, dice, own),
            Takes::Effect(object) if dice.does(0.7) => some_of(object, dice, own),
            Takes::Effect(_) => json!(true),
            Takes::Either(ways) => {
                let nth = dice.place(ways.len());
                thrown(&ways[nth], dice, own)
            }
        }
    }

    fn steps() -> [Json; 2] {
        [
            json!([["set", "r0", "@accent"]]),
            json!([["mul", "r1", "time", 0.1], ["mix", "r0", "@window", "@accent", "r1"]]),
        ]
    }

    fn some_of(object: &Object, dice: &mut Dice, own: &[&str]) -> Json {
        let mut all = Map::new();
        for (name, takes) in &object.fields {
            if object.needs.contains(name) || dice.does(0.5) {
                let value = thrown(takes, dice, own);
                if !value.is_null() {
                    all.insert((*name).to_owned(), value);
                }
            }
        }
        Json::Object(all)
    }

    /// Something that a theme can say as `key`, or that one side of it can.
    pub(crate) fn said_as(key: &str, dice: &mut Dice, own: &[&str]) -> Json {
        let takes = what(key).or_else(|| color(key)).expect("a place in the table");
        loop {
            let said = thrown(takes, dice, own);
            // Two times of a day can be the same by chance.
            if key != "cycle" || super::is_known(key, &said) {
                return said;
            }
        }
    }

    /// The drawings with a use of their own that a thrown look has.
    const USED: [&str; 17] = [
        "scene",
        "scene-dark",
        "pattern",
        "pattern-light",
        "head",
        "head-dark",
        "folder",
        "folder-music",
        "folder-back",
        "folder-music-front",
        "file-code",
        "ext-rs",
        "place-home",
        "place-bin-dark",
        "frame-card",
        "frame-selected-light",
        "btn-close",
    ];

    fn choice(key: &str, setting: &Setting, dice: &mut Dice, own: &[&str]) -> Json {
        match (key, &setting.of) {
            ("emblem" | "folderSign", _) => json!(format!("own:{}", dice.one_of(own).expect("a drawing"))),
            ("barHides", _) => json!(["paste", "views"]),
            (_, Some(of)) => json!(dice.one_of(of)),
            (_, None) if setting.is_level => js::num(dice.whole(0.0, 100.0)),
            (_, None) => json!(dice.does(0.5)),
        }
    }

    fn drawing(dice: &mut Dice) -> Json {
        let [x, y] = [0, 0].map(|_| js::text(dice.whole(1.0, 9.0)));
        json!(format!(r#"<svg viewBox="0 0 10 10"><path d="M0 0h{x}v{y}z"/></svg>"#))
    }

    /// The same colors with each blend and what is nearest to it, as whoever writes a theme says them.
    fn as_written(colors: &Map<String, Json>) -> Map<String, Json> {
        let mut made = Map::new();
        for (key, said) in colors {
            match (color_of_whole(key), said.as_str()) {
                (None, Some(color)) if !colors.contains_key(whole_key(key).unwrap_or_default()) => {
                    put(&mut made, key, Some(color));
                }
                (Some(key), color) => put(&mut made, key, color),
                (None, Some(_)) => {}
                (None, None) => {
                    made.insert(key.clone(), said.clone());
                }
            }
        }
        made
    }

    fn side(dice: &mut Dice, own: &[&str]) -> Json {
        let mut side = Map::new();
        for key in GROUNDS.into_iter().chain(PLAIN).chain(["driveBar"]) {
            if dice.does(0.6) {
                let is_ground = GROUNDS.contains(&key) || PAPERS.contains(&key);
                let color = thrown(if is_ground { &Takes::Fill } else { &Takes::Color }, dice, own);
                put(&mut side, key, color.as_str());
            }
        }
        for (key, setting) in options().iter().filter(|(_, setting)| setting.has_sides) {
            if dice.does(0.4) {
                side.insert((*key).to_owned(), choice(key, setting, dice, own));
            }
        }
        for (key, ..) in wholes().iter().filter(|(.., has_sides)| *has_sides) {
            if dice.does(0.5) {
                side.insert((*key).to_owned(), said_as(key, dice, own));
            }
        }
        Json::Object(side)
    }

    /// A look that says something for nearly all that there is. Its signs are drawings by the names in `own`.
    pub(crate) fn look(name: &str, dice: &mut Dice, own: &[&str]) -> Theme {
        let mut style = Map::new();
        for (key, setting) in options() {
            if dice.does(0.7) {
                style.insert((*key).to_owned(), choice(key, setting, dice, own));
            }
        }
        for (key, ..) in wholes() {
            // The colors of code and of the disk map belong to a side.
            if color(key).is_none() && dice.does(0.8) {
                style.insert((*key).to_owned(), said_as(key, dice, own));
            }
        }
        for is_dark in [false, true] {
            style.insert(side_key(is_dark).to_owned(), side(dice, own));
        }
        if let Some(stops) = style.get_mut("cycle").and_then(|cycle| cycle["stops"].as_array_mut()) {
            for said in stops.iter_mut().filter_map(Json::as_object_mut) {
                for side in ["light", "dark"] {
                    if let Some(colors) = said.get_mut(side).and_then(Json::as_object_mut) {
                        *colors = as_written(colors);
                    }
                }
            }
        }
        let sign = |dice: &mut Dice| format!("own:{}", dice.one_of(own).expect("a drawing"));
        let stickers = [(); 2].map(|()| json!({ "draw": sign(dice), "frames": [sign(dice)], "on": "sidebar" }));
        style.insert("stickers".into(), json!(stickers));
        let named = own.iter().copied().chain(USED).map(str::to_owned);
        let drawings = named.map(|name| (name, drawing(dice)));
        style.insert("drawings".into(), Json::Object(drawings.collect()));
        let mut theme = plain(name);
        let beside = [
            ("mode", json!(dice.one(&["light", "dark"]))),
            ("backdrop", json!(dice.one(&["mica", "solid"]))),
            ("font", json!(dice.one(&["Corbel", "Georgia"]))),
            ("headFont", json!(dice.one(&["Impact", "Cambria"]))),
            ("codeFont", json!("Consolas")),
            ("numberFont", json!(dice.one(&["Bahnschrift", "Verdana"]))),
            ("textWeight", json!(dice.one(&["regular", "bold"]))),
            ("stripes", json!(dice.does(0.5))),
            ("style", Json::Object(style)),
        ];
        theme.extend(beside.map(|(key, value)| (key.to_owned(), value)));
        theme
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::making::options::wholes;
    use glint_model::style::{PostFx, Print, Style, Wash};
    use serde_json::{Map, json};

    /// What can stand in one place, with all around it that has to be there.
    #[derive(Clone)]
    struct Tried {
        /// Where that is, for who reads what went wrong.
        at: String,
        /// What Glint has to tell from each other.
        apart: Vec<Json>,
        /// What it doesn't know, and takes for one of those or for nothing.
        beyond: Vec<Json>,
        /// All around it with nothing there.
        without: Json,
    }

    impl Tried {
        fn new(apart: Vec<Json>, beyond: Vec<Json>) -> Vec<Self> {
            vec![Self {
                at: String::new(),
                apart,
                beyond,
                without: Json::Null,
            }]
        }

        /// The same in a larger thing, which `around` puts round it.
        fn within(self, name: &str, around: impl Fn(Json) -> Json) -> Self {
            Self {
                at: format!("{name}{}", self.at),
                apart: self.apart.into_iter().map(&around).collect(),
                beyond: self.beyond.into_iter().map(&around).collect(),
                without: around(self.without),
            }
        }
    }

    /// The one that is `nth` of some that differ from each other.
    fn one(takes: &Takes, nth: usize) -> Json {
        match takes {
            Takes::Ink => json!(format!("#00000{nth}")),
            Takes::Motif => json!(format!("words:{nth}")),
            Takes::Object(object) if object.needs.contains(&"hour") => json!({ "hour": nth }),
            _ => json!({ "draw": "ring", "amount": nth }),
        }
    }

    fn in_object(object: &Object) -> Vec<Tried> {
        let given = object.needs.iter().map(|needed| {
            let value = match (*needed, object.at(needed)) {
                ("hour", _) => json!(12),
                ("ops", _) => json!([["set", "r0", "@accent"]]),
                (_, Some(Takes::Word(all))) => json!(all[0]),
                _ => json!("ring"),
            };
            ((*needed).to_owned(), value)
        });
        let given: Map<String, Json> = given.collect();
        let mut all = Vec::new();
        for (name, takes) in &object.fields {
            for tried in tries(takes) {
                let around = |value: Json| {
                    let mut said = given.clone();
                    if value.is_null() {
                        said.remove(*name);
                    } else {
                        said.insert((*name).to_owned(), value);
                    }
                    Json::Object(said)
                };
                all.push(tried.within(&format!(".{name}"), around));
            }
        }
        all
    }

    fn texts(all: &[&str]) -> Vec<Json> {
        all.iter().map(|text| json!(text)).collect()
    }

    fn tries(takes: &Takes) -> Vec<Tried> {
        match takes {
            Takes::Word(all) => Tried::new(texts(all), texts(&["nothing like that"])),
            Takes::Whole(least, most) => Tried::new(
                vec![json!(least), json!(least + 1), json!(most - 1), json!(most)],
                vec![json!(least - 1), json!(most + 1), json!("many")],
            ),
            Takes::Hour => Tried::new(vec![json!(0), json!(6.5), json!(23.25)], vec![json!(24), json!("noon")]),
            Takes::Flag => Tried::new(vec![json!(false), json!(true)], texts(&["yes"])),
            Takes::Color => Tried::new(texts(&["#102030", "#a0b0c0"]), texts(&["blue", "#102030 to #a0b0c0"])),
            Takes::Fill => Tried::new(
                texts(&[
                    "#102030",
                    "#102030 to #a0b0c0 at 90",
                    "oklch(#1b1030, #7a2060 45%, #ff4d8d) at 135",
                    "radial(#ff4d8d, #1b1030 at 25% 20% ellipse in oklab)",
                ]),
                texts(&["blue", "oklch(#1b1030)"]),
            ),
            Takes::Ink => Tried::new(texts(&["#102030", "text", "second"]), texts(&["bright"])),
            Takes::Mote => Tried::new(texts(&["ring", "own:leaf", "words:Hello", "cat"]), texts(&["Own leaf"])),
            Takes::Motif => Tried::new(texts(&["own:leaf", "words:Hello", "cat", "🌸"]), texts(&["Own leaf"])),
            Takes::Drawing => Tried::new(texts(&["own:moon", "own:head-music"]), texts(&["own:The Moon"])),
            Takes::Steps => Tried::new(
                vec![
                    json!([["set", "r0", "@accent"]]),
                    json!([["mul", "r1", "time", 0.1], ["mix", "r0", "@window", "@accent", "r1"]]),
                ],
                vec![json!([["jump", "r0", "p"]]), json!([])],
            ),
            Takes::Row(all) => {
                let each: Vec<Tried> = all.iter().flat_map(tries).collect();
                let row = |of: fn(&Tried) -> &Vec<Json>| -> Vec<Json> {
                    let many = each.iter().map(|tried| of(tried).len()).min().unwrap_or(0);
                    let nth = |nth: usize| each.iter().map(|tried| of(tried)[nth].clone()).collect();
                    (0..many).map(|at| Json::Array(nth(at))).collect()
                };
                Tried::new(row(|tried| &tried.apart), row(|tried| &tried.beyond))
            }
            Takes::List(of, least, most) => {
                let some = |many: usize| Json::Array((0..many).map(|nth| one(of, nth + 1)).collect());
                let mut all = Tried::new(
                    ((*least).max(1)..=*most).map(some).collect(),
                    vec![some(most + 1), json!({})],
                );
                let first: Vec<Json> = (1..*least).map(|nth| one(of, nth)).collect();
                all.extend(tries(of).into_iter().map(|tried| {
                    tried.within("[]", |value| {
                        let one = (!value.is_null()).then_some(value);
                        Json::Array(first.iter().cloned().chain(one).collect())
                    })
                }));
                all
            }
            Takes::Object(object) => in_object(object),
            Takes::Effect(object) => {
                let mut all = in_object(object);
                all.extend(Tried::new(vec![json!(true)], vec![json!(false), json!(7)]));
                all
            }
            Takes::Either(ways) => ways.iter().flat_map(tries).collect(),
        }
    }

    /// A style that says this, as Glint reads it.
    fn style(key: &str, said: &Json) -> Style {
        let own = if said.is_null() {
            json!({})
        } else {
            json!({ key: said })
        };
        let all = if Style::FIELDS.contains(&key) {
            own
        } else {
            json!({ "light": own })
        };
        serde_json::from_value(all).expect("a style")
    }

    #[test]
    fn what_can_stand_in_a_theme_is_what_glint_reads_there_and_no_more() {
        let mut many = 0;
        for (key, ..) in wholes() {
            for tried in tries(what(key).expect("a table")) {
                let at = format!("{key}{}", tried.at);
                let read: Vec<Style> = tried.apart.iter().map(|said| style(key, said)).collect();
                for (nth, said) in tried.apart.iter().enumerate() {
                    assert!(is_known(key, said), "{at}: {said}");
                    let twin = read.iter().take(nth).position(|other| *other == read[nth]);
                    assert_eq!(
                        twin,
                        None,
                        "{at}: {said} is read as {:?} is",
                        twin.map(|nth| &tried.apart[nth])
                    );
                }
                // One of them can be what is there anyway, and all others are read.
                let without = style(key, &tried.without);
                let unread = read.iter().filter(|style| **style == without).count();
                assert!(unread <= 1, "{at}: {unread} of {} say nothing", read.len());
                for said in &tried.beyond {
                    assert!(!is_known(key, said), "{at}: {said}");
                    let beyond = style(key, said);
                    assert!(
                        beyond == without || read.contains(&beyond),
                        "{at}: {said} is read, and the table doesn't know it"
                    );
                }
                many += tried.apart.len();
            }
        }
        assert!(many > 2000, "only {many} were tried");
    }

    #[test]
    fn each_name_that_glint_reads_is_in_the_table() {
        let names = |takes: Option<&Takes>| -> Vec<&'static str> {
            match takes {
                Some(Takes::Object(object) | Takes::Effect(object)) => {
                    object.fields.iter().map(|(name, _)| *name).collect()
                }
                _ => Vec::new(),
            }
        };
        assert_eq!(names(what("material")), MaterialSpec::FIELDS);
        assert_eq!(names(what("materials")), Materials::FIELDS);
        assert_eq!(names(what("postFx")), PostFx::FIELDS);
        let part = |name: &str| match what("postFx") {
            Some(Takes::Object(object)) => names(object.at(name)),
            _ => Vec::new(),
        };
        assert_eq!(part("print"), Print::FIELDS);
        assert_eq!(part("dither"), Dither::FIELDS);
        assert_eq!(part("grain"), Wash::FIELDS);
        assert_eq!(what("nothing"), None);
        assert!(Palette::FIELDS.iter().all(|key| color(key).is_some()));
        assert_eq!(color("corners"), None);
    }

    #[test]
    fn what_a_sticker_says_of_how_it_moves_is_what_glint_reads_there() {
        let read = |key: &str, said: &Json| {
            let all = json!({ "stickers": [{ "draw": "moon", "size": 130, (key): said }] });
            let read: Style = serde_json::from_value(all).expect("a style");
            read
        };
        for key in [
            "frames", "fps", "pingPong", "pivot", "speed", "reach", "parallax", "mode",
        ] {
            let takes = sticker(key).expect("a table");
            let usual = read("size", &json!(130));
            for tried in tries(takes) {
                let at = format!("{key}{}", tried.at);
                let unread = tried.apart.iter().filter(|said| read(key, said) == usual).count();
                assert!(unread <= 1, "{at}: {unread} say nothing");
                for said in &tried.apart {
                    assert!(takes.knows(said), "{at}: {said}");
                    let style = serde_json::to_value(read(key, said)).expect("a text");
                    let written = style.pointer(&format!("/stickers/0/{key}")).unwrap_or(said);
                    let is_there = written == said;
                    assert!(is_there, "{at}: {said} is written as {written}");
                }
                for said in &tried.beyond {
                    assert!(!takes.knows(said), "{at}: {said}");
                }
            }
        }
        assert_eq!(sticker("draw"), None);
    }

    #[test]
    fn a_day_with_the_same_time_twice_is_not_known() {
        let day = |other: f64| json!({ "stops": [{ "hour": 6 }, { "hour": other }] });
        assert!(is_known("cycle", &day(18.5)));
        assert!(!is_known("cycle", &day(6.0)));
        assert!(!is_known("cycle", &json!({ "stops": [{ "hour": 6 }] })));
        assert!(!is_known(
            "cycle",
            &json!({ "stops": [{ "hour": 6 }, { "hour": 9 }], "speed": 2 })
        ));
    }
}
