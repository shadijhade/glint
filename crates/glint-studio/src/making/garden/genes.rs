//! The genes. Each says something about a child: about its colors, or about options that go together.

use super::bud::{Blend, Bud, Change, Look, Options, Second, World, clamp, shown};
use super::colors::is_far;
use super::options::{is_drawn, number_of, value_of};
use super::together::{CORE, Character, SHAPES, scenery, thrown};
use crate::making::check::text_of;
use crate::making::color::{colors_of, lch_of, middle, way_round};
use crate::making::js;
use crate::making::modes::{of, says, sides_of};
use crate::making::options::option;
use crate::making::theme::{Part, drawings_of};
use glint_model::num::{nearest_f64, saturating_usize};
use serde_json::Value as Json;
use std::cmp::Reverse;

/// One gene.
#[derive(Debug, Clone, Copy)]
pub struct Gene {
    /// What it is known by.
    pub name: &'static str,
    /// What it changes. It rests where all of these are locked.
    pub parts: &'static [Part],
    /// How often it moves where nothing is wild, and where anything goes.
    pub often: (f64, f64),
    /// From how wild on it moves at all.
    pub from: Option<f64>,
    /// Changes a child, by so much from 0 to 1.
    pub moves: fn(&mut Change, f64, &mut Bud<'_>),
}

/// From how much on a gene brings something new, and from how much on something altogether other.
const SOME: f64 = 0.5;
const ALL: f64 = 0.72;

/// The genes, in the order in which they move. What one has said, the next ones leave as it is.
pub static GENES: [Gene; 11] = [
    Gene {
        name: "character",
        parts: &LETTERS,
        often: (0.0, 0.8),
        from: Some(0.3),
        moves: character,
    },
    Gene {
        name: "scenery",
        parts: &[Part::Background],
        often: (0.15, 0.9),
        from: None,
        moves: scenery_of,
    },
    Gene {
        name: "layout",
        parts: &[Part::Bars],
        often: (0.0, 0.3),
        from: Some(0.55),
        moves: layout,
    },
    Gene {
        name: "softness",
        parts: &[Part::Shapes],
        often: (0.15, 0.4),
        from: None,
        moves: softness,
    },
    Gene {
        name: "hue",
        parts: &[Part::Colors],
        often: (0.15, 0.9),
        from: None,
        moves: hue,
    },
    Gene {
        name: "partner",
        parts: &[Part::Colors],
        often: (0.1, 0.45),
        from: None,
        moves: partner,
    },
    Gene {
        name: "warmth",
        parts: &[Part::Colors],
        often: (0.12, 0.35),
        from: None,
        moves: warmth,
    },
    Gene {
        name: "light",
        parts: &[Part::Colors],
        often: (0.12, 0.5),
        from: None,
        moves: light,
    },
    Gene {
        name: "strength",
        parts: &[Part::Colors],
        often: (0.1, 0.4),
        from: None,
        moves: strength,
    },
    Gene {
        name: "contrast",
        parts: &[Part::Colors],
        often: (0.08, 0.3),
        from: None,
        moves: contrast,
    },
    Gene {
        name: "blend",
        parts: &[Part::Colors],
        often: (0.12, 0.4),
        from: None,
        moves: blend,
    },
];

/// The parts that a character is seen in.
const LETTERS: [Part; 3] = [Part::Files, Part::Shapes, Part::Text];

fn character(change: &mut Change, much: f64, bud: &mut Bud<'_>) {
    let is_whole = much > ALL;
    let all = characters_for(bud, is_whole);
    let Some(one) = all.get(bud.nth % all.len().max(1)) else {
        return;
    };
    let mut said = thrown(one.options, &mut bud.throws);
    if !is_whole {
        said.retain(|key, _| CORE.contains(&key.as_str()));
    }
    add(change, said);
    if !is_whole {
        return;
    }
    change.is_other = true;
    change.is_turned = one.is_of_night && !sides_of(&bud.look.theme).contains(&true);
    change.colors = change.colors.with(one.colors);
    let behind: Vec<&str> = one.behind.split('|').collect();
    let behind = bud.throws.one_of(&behind).copied().unwrap_or_default();
    set_in(change, behind, bud);
}

fn scenery_of(change: &mut Change, much: f64, bud: &mut Bud<'_>) {
    if change.world.is_some() {
        return;
    }
    let is_new = much > ALL || (much > SOME && bud.throws.does(0.6));
    if is_new {
        let names = &bud.orders.sceneries;
        let name = names.get(bud.nth % names.len().max(1)).copied().unwrap_or_default();
        set_in(change, name, bud);
    } else {
        add(change, other_levels(bud, much));
    }
}

fn layout(change: &mut Change, _: f64, bud: &mut Bud<'_>) {
    let layouts = &bud.orders.layouts;
    let layout = layouts.get(bud.nth % layouts.len().max(1)).copied().unwrap_or_default();
    add(change, thrown(layout, &mut bud.throws));
}

fn softness(change: &mut Change, much: f64, bud: &mut Bud<'_>) {
    if change.options.contains_key("corners") {
        return;
    }
    let throws = &mut bud.throws;
    let own = format!("corners:{} ", text_of(&value_of(&bud.look.theme, "corners")));
    let at = SHAPES
        .iter()
        .position(|shapes| shapes.starts_with(&own))
        .map_or(-1.0, nearest_f64);
    let steps = (1.0 + js::round(throws.next() * 3.0 * much)) * throws.one(&[-1.0, 1.0]);
    let last = nearest_f64(SHAPES.len()) - 1.0;
    let to = if (0.0..=last).contains(&(at + steps)) {
        at + steps
    } else {
        clamp(at - steps, 0.0, last)
    };
    let shapes = SHAPES.get(saturating_usize(to)).copied().unwrap_or_default();
    let mut more = thrown(shapes, throws);
    let [corners, depth, lines] = ["corners", "depth", "lines"].map(|key| more.shift_remove(key));
    let lines = lines.filter(|_| much > SOME);
    let mut said = js::object([("corners", corners), ("depth", depth), ("lines", lines)]);
    if much > ALL {
        said.extend(more);
    }
    add(change, said);
}

fn hue(change: &mut Change, much: f64, bud: &mut Bud<'_>) {
    if change.colors.turn != 0.0 {
        return;
    }
    // The golden section spreads the children round the wheel, however many there are.
    let far = ((nearest_f64(bud.nth) * 0.618_034 + bud.orders.turn) % 1.0) * 2.0 - 1.0;
    let way = if far == 0.0 { 0.0 } else { far.signum() };
    let turn = way * (0.45 + 0.55 * far.abs()) * (8.0 + 172.0 * (much * much));
    turn_by(change, turn, bud.look);
}

fn partner(change: &mut Change, much: f64, bud: &mut Bud<'_>) {
    let steps = [20.0, 30.0, 45.0, 60.0, 90.0, 120.0, 150.0, 180.0];
    let room = 60.0 * (much * much)..=22.0 + 170.0 * (much * much);
    let near: Vec<f64> = steps.into_iter().filter(|step| room.contains(step)).collect();
    let step = bud.throws.one_of(&near).copied().unwrap_or(f64::NAN);
    change.colors.apart += step * bud.throws.one(&[-1.0, 1.0]);
}

fn warmth(change: &mut Change, much: f64, bud: &mut Bud<'_>) {
    change.colors.warmth += bud.throws.one(&[-1.0, 1.0]) * (0.8 + much);
}

fn light(change: &mut Change, much: f64, bud: &mut Bud<'_>) {
    if much > ALL && can_turn(bud) && bud.throws.does(0.5) {
        change.is_turned = true;
    }
    change.colors.light += bud.throws.one(&[-1.0, 1.0]) * (0.9 + 0.4 * much);
}

fn strength(change: &mut Change, much: f64, bud: &mut Bud<'_>) {
    let more = bud.throws.one(&[-1.0, 1.0, 1.0]) * (0.5 + much);
    change.colors.tint += more;
    change.colors.strength += 0.4 * more;
}

fn contrast(change: &mut Change, much: f64, bud: &mut Bud<'_>) {
    change.colors.contrast += bud.throws.one(&[-1.0, 1.0]) * (0.8 + 0.4 * much);
}

fn blend(change: &mut Change, much: f64, bud: &mut Bud<'_>) {
    let throws = &mut bud.throws;
    if colors_of(of(shown(bud.look), "window")).len() > 1 && throws.does(0.35) {
        change.blend = Some(Second::Gone);
        return;
    }
    change.blend = Some(Second::There(Blend {
        by: throws.one(&[-1.0, 1.0]) * throws.between(25.0, 40.0 + 60.0 * much),
        light: throws.one(&[-1.0, 1.0]) * throws.between(0.03, 0.05 + 0.05 * much),
        at: throws.one(&[180.0, 180.0, 135.0, 160.0, 90.0, 225.0, 200.0]),
    }));
}

/// Says something about options that nobody has said anything about yet.
fn add(change: &mut Change, mut options: Options) {
    options.extend(std::mem::take(&mut change.options));
    change.options = options;
}

/// Turns all colors. Gray grounds get a color with it, as the turn could not be seen on them.
fn turn_by(change: &mut Change, turn: f64, look: &Look) {
    let colors = &mut change.colors;
    colors.turn = turn;
    if lch_of(&middle(of(shown(look), "window"))).c < 0.01 && is_far(turn) {
        colors.tint = colors.tint.max(1.2);
    }
}

/// Whether a theme for the light can have children for the dark, or the other way round.
fn can_turn(bud: &Bud<'_>) -> bool {
    let theme = &bud.look.theme;
    let is_free = bud.free.contains(&Part::Background) || !is_drawn(Part::Background, drawings_of(theme));
    is_free && bud.free.contains(&Part::Colors) && sides_of(theme).len() == 1
}

/// The characters that a child can have. Where much of its parent stays, they are those that are more like it.
fn characters_for(bud: &Bud<'_>, is_whole: bool) -> Vec<&'static Character> {
    let theme = &bud.look.theme;
    let can_be_dark = sides_of(theme).contains(&true) || (is_whole && can_turn(bud));
    let mut all = bud.orders.characters.clone();
    all.retain(|one| !one.is_of_night || can_be_dark);
    if is_whole && LETTERS.iter().all(|part| bud.free.contains(part)) {
        return all;
    }
    let in_common = |one: &Character| {
        let said = one.options.split(' ').filter(|option| {
            let (key, values) = option.split_once(':').unwrap_or((option, ""));
            let own = text_of(&value_of(theme, key));
            values.split('|').any(|value| value == own)
        });
        said.count()
    };
    all.sort_by_cached_key(|one| Reverse(in_common(one)));
    all.truncate(all.len() / 2);
    all
}

/// Puts a child into a scenery, with the light, the weather and the colors that it has there.
fn set_in(change: &mut Change, name: &str, bud: &mut Bud<'_>) {
    if !bud.free.contains(&Part::Background) {
        return;
    }
    let (look, wild, throws) = (bud.look, bud.wild, &mut bud.throws);
    let mut options = thrown(scenery(name).unwrap_or_default(), throws);
    let [day, night, hue, guest, pattern_strength] =
        ["day", "night", "hue", "guest", "patternStrength"].map(|key| options.shift_remove(key));
    let is_scene = options.get("scene").is_some_and(says);
    // Where the files lie on the window itself, all that is behind it is behind their names too.
    let sheet = change.options.get("sheet").cloned();
    let is_open = sheet.unwrap_or_else(|| value_of(&look.theme, "sheet")) == "open";
    let calm = if is_open { 0.65 } else { 1.0 };
    let calmed = |much: f64| js::num(js::round(calm * much));
    let nothing = || Json::from("");
    let mut said = Options::new();
    said.insert("scene".into(), Json::from("none"));
    said.insert("pattern".into(), Json::from("none"));
    let scene_strength = is_scene.then(|| calmed(throws.whole(65.0, 90.0)));
    said.insert("sceneStrength".into(), scene_strength.unwrap_or_else(nothing));
    let pattern_strength = pattern_strength.map(|much| calmed(number_of(&much)));
    said.insert("patternStrength".into(), pattern_strength.unwrap_or_else(nothing));
    let (least, most) = if is_scene { (50.0, 80.0) } else { (30.0, 60.0) };
    said.insert("seeThrough".into(), js::num(throws.whole(least, most)));
    said.insert("weatherStrength".into(), js::num(throws.whole(10.0, 30.0)));
    said.insert("glowFrom".into(), Json::from("own"));
    said.insert("glowStrength".into(), js::num(throws.whole(35.0, 65.0)));
    said.extend(options);
    add(change, said);
    let guest = guest.filter(|_| wild > 0.6 && throws.does(0.4));
    let weather = |said: Option<Json>| said.map_or_else(|| "none".to_owned(), |weather| text_of(&weather));
    change.world = Some(World {
        day: weather(day),
        night: weather(night),
        glow: throws.one(&[0.0, 25.0, 40.0, -25.0, -40.0]),
        guest: guest.map(|guest| text_of(&guest)),
    });
    if is_scene {
        change.is_other = true;
    }
    let Some(hue) = hue.filter(|_| wild >= 0.45 && !throws.does(0.3)) else {
        return;
    };
    let colors = shown(look);
    let (ground, light) = (
        lch_of(&middle(of(colors, "window"))),
        lch_of(&middle(of(colors, "accent"))),
    );
    let from = if ground.c > 0.02 { ground.h } else { light.h };
    turn_by(
        change,
        way_round(from, number_of(&hue)) + throws.between(-8.0, 8.0),
        look,
    );
}

/// The light, the pattern, the scene and the weather that there are, somewhat stronger or weaker.
fn other_levels(bud: &mut Bud<'_>, much: f64) -> Options {
    let (theme, throws) = (&bud.look.theme, &mut bud.throws);
    let is_there = |key: &str| {
        if key == "glow" {
            says(&value_of(theme, "glowStrength"))
        } else {
            value_of(theme, key) != "none"
        }
    };
    let mut kinds = vec!["glow", "scene", "pattern", "weather"];
    kinds.retain(|kind| is_there(kind));
    let mut keys: Vec<String> = kinds.iter().map(|kind| format!("{kind}Strength")).collect();
    if kinds.contains(&"scene") {
        keys.push("seeThrough".into());
    }
    let mut levels = Options::new();
    for key in keys {
        let now = number_of(&value_of(theme, &key));
        let by = throws.one(&[-1.0, 1.0]) * throws.whole(15.0, js::round(22.0 + 40.0 * much));
        let to = if now + by > 100.0 || now + by < 8.0 {
            now - by
        } else {
            now + by
        };
        levels.insert(key, js::num(clamp(to, 5.0, 100.0)));
    }
    if kinds.contains(&"glow") {
        let own = value_of(theme, "glowShape");
        let shapes = option("glowShape").and_then(|option| option.of.as_ref());
        let others: Vec<&str> = shapes
            .into_iter()
            .flatten()
            .copied()
            .filter(|shape| own != *shape)
            .collect();
        let shape = throws.one_of(&others).copied().unwrap_or_default();
        levels.insert("glowShape".into(), Json::from(shape));
    }
    levels
}
