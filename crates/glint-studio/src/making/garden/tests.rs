//! Children can be read however wild they are, have what is locked from their first parent, and are as much like their
//! parents as they are asked to be. And what each step makes of a look is what it always was: the lists in `gold` have
//! that, a line for each time.

use super::bud::{Blend, Bud, Change, Look, Options, Second, Shift, Shifted, World, clamp, look_of, shown, worked_out};
use super::colors::{drawings_turned, is_far, recolored};
use super::genes::{GENES, Gene};
use super::options::{BESIDE, dressed, is_drawn, settled, value_of};
use super::together::{CHARACTERS, CORE, Character, LAYOUTS, SCENERIES, SHAPES, scenery, thrown};
use super::{How, children, likeness, orders_of};
use crate::making::chance::{Dice, dice, dice_of, hash_of};
use crate::making::check::text_of;
use crate::making::color::{Lch, color_of, colors_of, contrast, is_dark};
use crate::making::js;
use crate::making::modes::{of, plainly, sides_of};
use crate::making::options::{before, option, options};
use crate::making::seen::seen_of;
use crate::making::theme::{
    FILLS, PARTS, Palette, Part, SIGNS, Theme, drawings_of, is_same, palette_of, plain, style_of, taken, text_of_look,
    theme_of, with_colors, with_style,
};
use glint_model::num::nearest_f64;
use serde_json::{Value as Json, json};
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

fn drawn(color: &str) -> String {
    format!("<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 40 20'><path fill='{color}' d='M0 9h40v9z'/></svg>")
}

fn theme(value: &Json) -> Theme {
    theme_of(value).expect("a theme")
}

fn name_of(theme: &Theme) -> &str {
    theme.get("name").and_then(Json::as_str).unwrap_or_default()
}

/// For both sides, with round shapes and a boat as its emblem.
fn bay() -> Theme {
    theme(&json!({
        "glint": "theme", "version": 1, "name": "Bay", "font": "Corbel",
        "style": {
            "light": { "window": "#d7e8ef to #f6efe2 at 120", "sheet": "#fbfdff", "text": "#17293b", "accent": "#1f6fa8" },
            "dark": {
                "window": "#0d1c2b", "sheet": "#12263a", "text": "#e6f0f7", "accent": "#7cc4ee", "quiet": "#9fb4c4",
            },
            "scene": "sea",
            "corners": "round",
            "icons": "glass",
            "emblem": "own:boat",
            "stickers": [{ "draw": "own:boat", "at": "bottom-end", "x": 20, "y": 6, "size": 60 }],
            "drawings": { "boat": drawn("#1f6fa8") },
        },
    }))
}

/// For the dark alone, with hard shapes and something drawn behind the window.
fn ember() -> Theme {
    theme(&json!({
        "glint": "theme", "version": 1, "name": "Ember", "mode": "dark", "headFont": "Georgia",
        "style": {
            "dark": {
                "window": "#1d1116",
                "sheet": "#26171c",
                "text": "#f7e9e4",
                "accent": "#ff5c7a to #ffb347 at 90",
                "pink": "#ff7fa0",
            },
            "scene": "own",
            "corners": "square",
            "icons": "line",
            "bar": "bottom",
            "drawings": { "scene": drawn("#3a1a22") },
        },
    }))
}

/// For the light alone, with light files in a dark window.
fn den() -> Theme {
    theme(&json!({
        "glint": "theme", "version": 1, "name": "Den", "mode": "light",
        "style": {
            "light": {
                "window": "#241a12", "sheet": "#f6eddc", "text": "#2a1f16", "accent": "#2f6b4a", "red": "#a83a2a",
            },
            "pattern": "waves",
            "sheet": "islands",
        },
    }))
}

fn families() -> [Vec<Theme>; 7] {
    [
        vec![bay()],
        vec![ember()],
        vec![den()],
        vec![plain("")],
        vec![bay(), ember()],
        vec![ember(), den()],
        vec![den(), bay(), plain("")],
    ]
}

/// A dozen children. Glint says the colors of the parents alone, as those of the children aren't known before.
fn dozen(parents: &[Theme], wild: f64, seed: f64, locked: &[Part]) -> Vec<Theme> {
    let colors_on = |theme: &Theme, is_dark_side: bool| {
        assert!(parents.iter().any(|parent| std::ptr::eq(parent, theme)));
        seen_of(theme, is_dark_side)
    };
    let how = How {
        count: 12,
        seed,
        wild,
        locked,
        seen: &colors_on,
    };
    children(parents, &how)
}

#[test]
fn the_same_seed_gives_the_same_children_and_another_one_gives_others() {
    for parents in families() {
        let before = parents.clone();
        let made = dozen(&parents, 50.0, 1.0, &[]);
        assert_eq!(made.iter().map(text_of_look).collect::<HashSet<_>>().len(), 12);
        assert_eq!(dozen(&parents, 50.0, 1.0, &[]), made);
        assert_ne!(dozen(&parents, 50.0, 2.0, &[]), made);
        assert_eq!(parents, before);
    }
    assert_eq!(dozen(&[], 50.0, 1.0, &[]), Vec::<Theme>::new());
}

fn assert_read(theme: &Theme, is_dark_side: bool, what: &str) {
    let (seen, named) = (seen_of(theme, is_dark_side), palette_of(theme, is_dark_side));
    let [sheet, text, quiet, window] = ["sheet", "text", "quiet", "window"].map(|key| of(&seen, key));
    assert_eq!(is_dark(sheet), is_dark_side, "{what}");
    let mut grounds = colors_of(window);
    grounds.retain(|color| is_dark(color) == is_dark_side);
    grounds.push(sheet.to_owned());
    for ground in grounds {
        assert!(contrast(text, &ground) >= 7.0, "{text} on {ground}, {what}");
    }
    assert!(contrast(quiet, sheet) >= 4.5, "{quiet} on {sheet}, {what}");
    for fill in std::iter::once("accent").chain(SIGNS).filter_map(|key| named.get(key)) {
        for color in colors_of(fill) {
            assert!(contrast(&color, sheet) >= 3.0, "{color} on {sheet}, {what}");
        }
    }
}

/// Whether an option can be what a theme says. It can also show one of the theme's own drawings.
fn is_known(key: &str, value: &Json) -> bool {
    let Some(setting) = option(key) else {
        return true;
    };
    if setting.is_level {
        return value.as_i64().is_some_and(|level| (0..=100).contains(&level));
    }
    let (text, choices) = (text_of(value), setting.of.as_ref());
    choices.is_none_or(|choices| choices.contains(&text.as_str()) || text.starts_with("own:"))
}

#[test]
fn however_wild_children_are_they_can_be_read_and_each_option_is_one_that_there_is() {
    for parents in families() {
        let names: Vec<&str> = parents.iter().map(name_of).collect();
        for wild in [0.0, 40.0, 70.0, 100.0] {
            for seed in [1.0, 2.0, 3.0] {
                for (nth, child) in dozen(&parents, wild, seed, &[]).iter().enumerate() {
                    let what = format!("{} wild {wild} seed {seed} child {nth}", names.join(","));
                    for is_dark_side in sides_of(child) {
                        assert_read(child, *is_dark_side, &what);
                    }
                    let unknown = style_of(child).iter().filter(|(key, value)| !is_known(key, value));
                    assert_eq!(unknown.collect::<Vec<_>>(), [], "{what}");
                }
            }
        }
    }
}

#[test]
fn what_is_locked_stays_as_the_first_parent_has_it() {
    for parents in families() {
        let first = &parents[0];
        for part in PARTS {
            for child in dozen(&parents, 90.0, 4.0, &[part]) {
                let is_kept = is_same(&child, &taken(&child, first, &[part]));
                assert!(is_kept, "{} of {}", part.name(), name_of(first));
            }
        }
        for child in dozen(&parents, 90.0, 4.0, &PARTS) {
            assert!(is_same(&child, first), "{}", name_of(first));
        }
    }
}

#[test]
fn each_sign_that_a_child_shows_has_its_drawing() {
    let mut all = dozen(&[bay(), ember()], 40.0, 1.0, &[]);
    all.extend(dozen(&[den(), bay()], 90.0, 1.0, &[]));
    let mut count = 0;
    for child in &all {
        let style = style_of(child);
        let stickers = style.get("stickers").and_then(Json::as_array).into_iter().flatten();
        let signs = stickers.map(|sticker| &sticker["draw"]).chain(style.get("emblem"));
        for name in signs.filter_map(|sign| sign.as_str()?.strip_prefix("own:")) {
            assert!(drawings_of(child).contains_key(name), "{name}");
            count += 1;
        }
    }
    assert!(count > 0);
}

#[test]
fn the_wilder_children_are_the_less_they_are_like_their_parent() {
    for parent in [bay(), ember(), den(), plain("")] {
        let [tame, some, wild] = [5.0, 45.0, 95.0].map(|wild| {
            let all = dozen(std::slice::from_ref(&parent), wild, 1.0, &[]);
            let alike = all.iter().map(|child| likeness(&parent, child, &seen_of));
            alike.sum::<f64>() / nearest_f64(all.len())
        });
        let is_so = tame > 0.8 && tame > some && some > wild && wild < 0.6;
        assert!(is_so, "{}: {tame} {some} {wild}", name_of(&parent));
    }
}

#[test]
fn children_of_two_have_something_of_each_of_them() {
    let made = dozen(&[bay(), ember()], 0.0, 1.0, &[]);
    for key in ["corners", "icons"] {
        for parent in [bay(), ember()] {
            let own = style_of(&parent).get(key);
            let has_it = made.iter().any(|child| style_of(child).get(key) == own);
            assert!(has_it, "{key} of {}", name_of(&parent));
        }
    }
}

/// Whether two numbers are the same.
fn assert_near(one: f64, other: f64, what: &str) {
    assert!((one - other).abs() < f64::EPSILON, "{one} and {other}, {what}");
}

#[test]
fn a_look_is_like_itself_and_as_much_like_another_one_as_that_is_like_it() {
    let looks = [bay(), ember(), den(), plain("")];
    for (at, one) in looks.iter().enumerate() {
        assert_near(likeness(one, one, &seen_of), 1.0, name_of(one));
        for other in looks.iter().skip(at + 1) {
            let names = format!("{} and {}", name_of(one), name_of(other));
            let alike = likeness(one, other, &seen_of);
            assert_near(alike, likeness(other, one, &seen_of), &names);
            assert!((0.0..0.8).contains(&alike), "{names}: {alike}");
        }
    }
}

/// Two looks that hide the same signs of the bar are alike in that, wherever each of them has its list from.
#[test]
fn a_list_is_like_another_one_that_says_the_same() {
    let hiding = |signs: Json| with_style(&bay(), [("barHides", Some(signs))]);
    let [one, same, other] = [json!(["new", "disk"]), json!(["new", "disk"]), json!(["disk"])].map(hiding);
    assert_near(likeness(&one, &same, &seen_of), 1.0, "the same list");
    assert_near(
        likeness(&one, &other, &seen_of),
        1.0 - 0.45 * 0.7 / 16.0,
        "another list",
    );
}

/// A sign whose drawing isn't there brings none with it, and nothing stops at it.
#[test]
fn a_child_can_have_a_sign_without_its_drawing() {
    let lost = with_style(&bay(), [("drawings", None)]);
    for locked in [&[][..], &[Part::Stickers], &[Part::Bars, Part::Stickers], &PARTS] {
        for child in dozen(&[lost.clone(), ember()], 90.0, 4.0, locked) {
            assert!(
                drawings_of(&child).values().all(Json::is_string),
                "{}",
                text_of_look(&child)
            );
        }
    }
}

/// The looks that the lists are about, by their keys.
static LOOKS: LazyLock<Vec<(&str, Theme)>> = LazyLock::new(|| {
    let lines = lines_of(include_str!("../gold/garden_looks.txt"));
    let looks = lines.map(|(key, theme)| (key, serde_json::from_str(theme).unwrap()));
    looks.collect()
});

/// The look that is called by this key: one of the list, or `any:` and the seed of one with any colors.
pub(in crate::making) fn look_by(key: &str) -> Theme {
    if let Some(seed) = key.strip_prefix("any:") {
        return any_theme(seed);
    }
    let look = LOOKS.iter().find(|(name, _)| *name == key);
    look.unwrap_or_else(|| panic!("no look {key}")).1.clone()
}

/// Each line of a list: what it is about, and what is made then.
pub(in crate::making) fn lines_of(gold: &str) -> impl Iterator<Item = (&str, &str)> {
    gold.lines().map(|line| line.split_once('\t').expect("a tab"))
}

/// A theme as a list has it: as JSON where its line says that it is whole, or else shortly.
pub(in crate::making) fn told(theme: &Theme, is_whole: bool) -> String {
    let text = js::stringify(&Json::Object(theme.clone()));
    if is_whole { plainly(&text) } else { shortly(&text) }
}

/// The length of a text, and a number that stands for it.
fn shortly(text: &str) -> String {
    format!("{}:{}", js::length(text), hash_of(text))
}

/// The parts that are named with a "+" between them, in this order.
pub(in crate::making) fn parts_in(names: &str) -> Vec<Part> {
    names.split('+').filter_map(Part::of).collect()
}

/// The parts that the bits of a number stand for.
fn parts_of_bits(bits: usize) -> Vec<Part> {
    let all = PARTS.into_iter().enumerate();
    all.filter(|(at, _)| (bits >> at) % 2 == 1)
        .map(|(_, part)| part)
        .collect()
}

fn any_color(throws: &mut Dice) -> String {
    let [l, c, h] = [1.0, 0.25, 360.0].map(|most| throws.between(0.0, most));
    color_of(Lch { l, c, h })
}

fn any_ground(throws: &mut Dice) -> String {
    let from = any_color(throws);
    if !throws.does(0.4) {
        return from;
    }
    let to = any_color(throws);
    format!("{from} to {to} at {}", js::text(throws.whole(0.0, 359.0)))
}

/// Any colors for one side of a theme.
fn any_side(throws: &mut Dice) -> Palette {
    let mut colors = Palette::new();
    for key in FILLS {
        if throws.does(0.35) {
            colors.set(key, any_ground(throws));
        }
    }
    for key in ["sheet", "card", "text", "quiet", "folder"].into_iter().chain(SIGNS) {
        if throws.does(0.3) {
            colors.set(key, any_color(throws));
        }
    }
    colors
}

/// Some of what a style can say, and signs with their drawings.
fn any_style(throws: &mut Dice) -> Options {
    let mut style = Options::new();
    for (key, setting) in options() {
        if throws.does(0.4) {
            let said = match &setting.of {
                _ if setting.is_level => js::num(throws.whole(0.0, 100.0)),
                Some(choices) => json!(throws.one_of(choices)),
                None => json!(throws.does(0.5)),
            };
            style.insert((*key).into(), said);
        }
    }
    let mut drawings = Options::new();
    for name in "scene scene-dark pattern head head-light folder file-pdf place-home star moon".split(' ') {
        if throws.does(0.3) {
            drawings.insert(name.into(), json!(drawn(&any_color(throws))));
        }
    }
    let own = drawings.keys().map(|name| format!("own:{name}"));
    let signs: Vec<String> = ["cat", "fox"].map(str::to_owned).into_iter().chain(own).collect();
    for key in ["emblem", "folderSign"] {
        if throws.does(0.3) {
            style.insert(key.into(), json!(throws.one_of(&signs)));
        }
    }
    let shown: Vec<&String> = signs.iter().filter(|_| throws.does(0.25)).collect();
    let stickers = shown
        .into_iter()
        .map(|draw| json!({ "draw": draw, "at": "bottom-end", "size": js::num(throws.whole(10.0, 90.0)) }));
    let stickers: Vec<Json> = stickers.collect();
    if !stickers.is_empty() {
        style.insert("stickers".into(), json!(stickers));
    }
    if !drawings.is_empty() {
        style.insert("drawings".into(), json!(drawings));
    }
    style
}

/// A theme of any colors at all on one side or on both, with some of what a style can say.
fn any_theme(seed: &str) -> Theme {
    let mut throws = dice_of(&format!("any {seed}"));
    let mut theme = plain(&format!("Any {seed}"));
    for is_dark_side in [false, true] {
        if throws.does(0.75) {
            let colors = any_side(&mut throws).into_iter().map(|(key, color)| (key, Some(color)));
            theme = with_colors(&theme, is_dark_side, colors.collect::<Vec<_>>());
        }
    }
    let style = any_style(&mut throws)
        .into_iter()
        .map(|(key, value)| (key, Some(value)));
    let mut made = with_style(&theme, style.collect::<Vec<_>>());
    let fonts = ["Impact", "Georgia", "Segoe UI Black", "Consolas", "Corbel"];
    let sides = ["light", "dark"];
    for (key, often, choices) in [
        ("font", 0.4, &fonts[..]),
        ("headFont", 0.4, &fonts),
        ("mode", 0.6, &sides),
    ] {
        if throws.does(often) {
            made.insert(key.into(), json!(throws.one_of(choices)));
        }
    }
    if throws.does(0.2) {
        made.insert("stripes".into(), json!(true));
    }
    made
}

#[test]
fn a_theme_of_any_colors_is_the_same_for_the_same_seed() {
    let _before = before::go_back();
    for seed in 1..=4 {
        let made = any_theme(&seed.to_string());
        assert_eq!(told(&made, true), told(&look_by(&format!("any{seed}")), true));
    }
}

/// The children that a line of a list is about: whether they are whole there, their parents, how many there are, the
/// seed, how wild they are, and what is locked.
fn brood(tag: &str) -> String {
    let words: Vec<&str> = tag.split(' ').collect();
    let parents: Vec<Theme> = words[1].split(',').filter(|key| *key != "-").map(look_by).collect();
    let how = How {
        count: words[2].parse().unwrap(),
        seed: js::number(words[3]),
        wild: js::number(words[4]),
        locked: &parts_in(words[5]),
        seen: &seen_of,
    };
    let made = children(&parents, &how);
    if words[0] == "whole" {
        return plainly(&js::stringify(&json!(made)));
    }
    made.iter()
        .map(|child| told(child, false))
        .collect::<Vec<_>>()
        .join(" ")
}

#[test]
fn children_are_what_they_always_were() {
    let _before = before::go_back();
    for (tag, gold) in lines_of(include_str!("../gold/garden_children.txt")) {
        assert_eq!(brood(tag), gold, "{tag}");
    }
}

/// What a list has as JSON for `key`.
fn table(gold: &str, key: &str) -> Json {
    let mut lines = lines_of(gold).filter(|(tag, _)| *tag == key);
    serde_json::from_str(lines.next().expect("a table").1).unwrap()
}

/// Whether two values are the same, but for the order in which the keys of an object stand.
fn assert_same_in_any_order(one: &Json, other: &Json) {
    let [one, other] = [one, other].map(|value| {
        let mut value = value.clone();
        value.sort_all_objects();
        value
    });
    assert!(js::same(&one, &other), "{one}\n{other}");
}

fn object_of(colors: &Shifted) -> Options {
    js::object([
        ("turn", colors.turn.map(js::num)),
        ("apart", colors.apart.map(js::num)),
        ("warmth", colors.warmth.map(js::num)),
        ("light", colors.light.map(js::num)),
        ("tint", colors.tint.map(js::num)),
        ("strength", colors.strength.map(js::num)),
        ("contrast", colors.contrast.map(js::num)),
    ])
}

#[test]
fn the_tables_are_what_they_always_were() {
    let gold = include_str!("../gold/garden_genes.txt");
    for (key, made) in [
        ("table sceneries", json!(SCENERIES)),
        ("table core", json!(CORE)),
        ("table shapes", json!(SHAPES)),
        ("table layouts", json!(LAYOUTS)),
        ("table beside", json!(BESIDE.map(|(key, part)| (key, part.name())))),
    ] {
        assert!(js::same(&table(gold, key), &made), "{key}: {made}");
    }
    let characters = CHARACTERS.iter().map(|one| {
        let colors = object_of(&one.colors);
        json!({ "options": one.options, "colors": colors, "behind": one.behind, "isOfNight": one.is_of_night })
    });
    assert_same_in_any_order(&table(gold, "table characters"), &characters.collect());
    let genes = GENES.iter().map(|gene| {
        let parts: Vec<&str> = gene.parts.iter().map(|part| part.name()).collect();
        let (tame, wild) = gene.often;
        Json::Object(js::object([
            ("name", Some(json!(gene.name))),
            ("parts", Some(json!(parts))),
            ("often", Some(json!([js::num(tame), js::num(wild)]))),
            ("from", gene.from.map(js::num)),
        ]))
    });
    let genes: Json = genes.collect();
    assert!(js::same(&table(gold, "table genes"), &genes), "{genes}");
}

#[test]
fn a_character_is_in_front_of_sceneries_that_there_are() {
    for character in &CHARACTERS {
        for name in character.behind.split('|') {
            assert!(scenery(name).is_some(), "{name}");
        }
    }
    assert_eq!(scenery("nowhere"), None);
}

#[test]
fn what_is_thrown_of_a_text_is_what_it_always_was() {
    let sceneries = SCENERIES.iter().map(|(_, options)| *options);
    let characters = CHARACTERS.iter().map(|character| character.options);
    let texts: Vec<&str> = sceneries.chain(characters).chain(SHAPES).chain(LAYOUTS).collect();
    let mut count = 0;
    for (tag, gold) in lines_of(include_str!("../gold/garden_genes.txt")) {
        let words: Vec<&str> = tag.split(' ').collect();
        let made = match words[0] {
            "thrown" => {
                let mut throws = dice_of(&format!("{} {}", words[1], words[2]));
                let at: usize = words[2].parse().unwrap();
                let said = json!(thrown(texts[at], &mut throws));
                format!("{}\t{}", js::stringify(&said), js::text(throws.next()))
            }
            "odd" => {
                let mut throws = dice_of(tag);
                let (both, _) = gold.split_once('\t').unwrap();
                let both: Json = serde_json::from_str(both).unwrap();
                let options = both[0].as_str().unwrap();
                let said = json!([options, thrown(options, &mut throws)]);
                format!("{}\t{}", js::stringify(&said), js::text(throws.next()))
            }
            "clamp" => {
                let [value, least, most] = [1, 2, 3].map(|at| js::number(words[at]));
                js::text(clamp(value, least, most))
            }
            _ => continue,
        };
        assert_eq!(made, gold, "{tag}");
        count += 1;
    }
    assert_eq!(count, 3 * texts.len() + 11 + 7);
}

#[test]
fn what_a_look_says_and_shows_is_what_it_always_was() {
    let _before = before::go_back();
    let options = options().iter().map(|(key, _)| *key).chain(BESIDE.map(|(key, _)| key));
    let keys: Vec<&str> = options
        .chain(["stickers", "drawings", "nothing", "mode", "light"])
        .collect();
    let mut count = 0;
    for (tag, gold) in lines_of(include_str!("../gold/garden_genes.txt")) {
        let (what, key) = tag.split_once(' ').unwrap();
        let made = match what {
            "values" => {
                let theme = look_by(key);
                let values: Vec<Json> = keys.iter().map(|key| value_of(&theme, key)).collect();
                plainly(&js::stringify(&json!(values)))
            }
            "drawn" => {
                let theme = look_by(key);
                let parts = PARTS.into_iter().filter(|part| is_drawn(*part, drawings_of(&theme)));
                parts.map(Part::name).collect::<Vec<_>>().join(" ")
            }
            "looks" => {
                let looks = [look_of(&look_by(key), &seen_of), worked_out(look_by(key))];
                let all = looks
                    .iter()
                    .flat_map(|look| [shown(look), look.on(false), look.on(true)]);
                let hashes = all.map(|seen| hash_of(&js::stringify(&Json::Object(seen.to_json()))).to_string());
                hashes.collect::<Vec<_>>().join("\t")
            }
            _ => continue,
        };
        assert_eq!(made, gold, "{tag}");
        count += 1;
    }
    assert_eq!(count, 3 * LOOKS.len());
}

/// What was said about a child before a gene moves.
fn change_before(what: &str) -> Change {
    let mut change = Change::default();
    if what == "much" {
        change.colors = Shift {
            turn: 12.0,
            apart: 3.0,
            warmth: 0.5,
            light: -0.25,
            tint: 0.125,
            strength: 1.0,
            contrast: -1.0,
        };
        change.blend = Some(Second::Gone);
        change.is_turned = true;
        change.is_other = true;
        let said = json!({ "corners": "full", "scene": "peaks", "glowStrength": 7, "sheet": "open", "film": "grain" });
        change.options = said.as_object().unwrap().clone();
        change.world = Some(World {
            day: "none".into(),
            night: "snow".into(),
            glow: 25.0,
            guest: None,
        });
    }
    if what == "tint" {
        change.colors.tint = 2.0;
        change.options.insert("sheet".into(), json!("card"));
    }
    change
}

/// A change as the list has it. A turn that was reckoned from a hue has nine digits after the point.
fn text_of_change(change: &Change) -> String {
    let Shift {
        turn,
        apart,
        warmth,
        light,
        tint,
        strength,
        contrast,
    } = change.colors;
    let turn = js::round(turn * 1e9) / 1e9;
    let colors = [turn, apart, warmth, light, tint, strength, contrast].map(js::num);
    let blend = change.blend.map(|blend| match blend {
        Second::Gone => json!("none"),
        Second::There(Blend { by, light, at }) => json!([by, light, at].map(js::num)),
    });
    let world = change.world.as_ref();
    let world = world.map(|world| json!([world.day, world.night, js::num(world.glow), world.guest]));
    let said = js::object([
        ("colors", Some(json!(colors))),
        ("blend", blend),
        ("isTurned", Some(json!(change.is_turned))),
        ("isOther", Some(json!(change.is_other))),
        ("options", Some(json!(change.options))),
        ("world", world),
    ]);
    plainly(&js::stringify(&Json::Object(said)))
}

/// Each gene moves in many looks, with other dice each time. The throw after its own ones tells how many these were.
#[test]
fn each_gene_says_what_it_always_said_and_throws_as_often() {
    let looks = LOOKS.iter().map(|(key, theme)| (*key, look_of(theme, &seen_of)));
    let looks: HashMap<&str, Look> = looks.collect();
    let mut moved = HashSet::new();
    for (tag, gold) in lines_of(include_str!("../gold/garden_genes.txt")) {
        let words: Vec<&str> = tag.split(' ').collect();
        if words[0] != "gene" {
            continue;
        }
        let gene: &Gene = GENES.iter().find(|gene| gene.name == words[1]).unwrap();
        let locked = parts_in(words[8]);
        let free: Vec<Part> = PARTS.into_iter().filter(|part| !locked.contains(part)).collect();
        let look = &looks[words[2]];
        let mut change = change_before(words[9]);
        let mut bud = Bud {
            look,
            parents: &[&look.theme],
            nth: words[3].parse().unwrap(),
            wild: js::number(words[4]),
            free: &free,
            throws: dice_of(&format!("gene {}", words[6])),
            orders: &orders_of(&mut dice(js::number(words[7]))),
        };
        (gene.moves)(&mut change, js::number(words[5]), &mut bud);
        let made = format!("{}\t{}", text_of_change(&change), js::text(bud.throws.next()));
        assert_eq!(made, gold, "{tag}");
        moved.insert(gene.name);
    }
    assert_eq!(moved.len(), GENES.len());
}

/// A shift that has some of all that one can have.
fn any_shift(throws: &mut Dice) -> Shift {
    let mut some = |least: f64, most: f64| {
        let is = throws.does(0.55);
        let much = throws.between(least, most);
        if is { much } else { 0.0 }
    };
    Shift {
        turn: some(-200.0, 200.0),
        apart: some(-180.0, 180.0),
        warmth: some(-1.8, 1.8),
        light: some(-1.5, 1.5),
        tint: some(-1.5, 2.4),
        strength: some(-1.0, 1.2),
        contrast: some(-1.3, 1.3),
    }
}

fn any_blend(throws: &mut Dice) -> Option<Second> {
    let kind = throws.whole(0.0, 4.0);
    let blend = Blend {
        by: throws.between(-100.0, 100.0),
        light: throws.between(-0.1, 0.1),
        at: throws.one(&[180.0, 135.0, 160.0, 90.0, 225.0, 200.0, 0.0, -45.0]),
    };
    if kind < 1.0 {
        Some(Second::Gone)
    } else {
        (kind < 2.0).then_some(Second::There(blend))
    }
}

/// A shift of only one thing, by this much.
fn only(name: &str, much: f64) -> Shift {
    let mut shift = Shift::default();
    let place = match name {
        "turn" => &mut shift.turn,
        "apart" => &mut shift.apart,
        "warmth" => &mut shift.warmth,
        "light" => &mut shift.light,
        "tint" => &mut shift.tint,
        "strength" => &mut shift.strength,
        "contrast" => &mut shift.contrast,
        _ => panic!("no shift {name}"),
    };
    *place = much;
    shift
}

/// The shift and the second color of a window that a line of the list is about.
fn shift_in(words: &[&str]) -> (Shift, Option<Second>) {
    let still = Shift::default();
    match words {
        ["still"] => (still, None),
        ["gone"] => (still, Some(Second::Gone)),
        ["blend"] => {
            let blend = Blend {
                by: 40.0,
                light: 0.05,
                at: 135.0,
            };
            (still, Some(Second::There(blend)))
        }
        ["any", nth] => {
            let mut throws = dice_of(&format!("colors {nth}"));
            let shift = any_shift(&mut throws);
            (shift, any_blend(&mut throws))
        }
        [name, much] => (only(name, js::number(much)), None),
        _ => panic!("no shift {words:?}"),
    }
}

#[test]
fn moved_colors_are_what_they_always_were() {
    let mut count = 0;
    for (tag, gold) in lines_of(include_str!("../gold/garden_steps.txt")) {
        let words: Vec<&str> = tag.split(' ').collect();
        let made = match words[..] {
            ["far", turn] => is_far(js::number(turn)).to_string(),
            ["colors", key, ..] => {
                let (shift, blend) = shift_in(&words[2..]);
                told(&recolored(&look_of(&look_by(key), &seen_of), shift, blend), false)
            }
            ["drawings", key, turn, bits] => {
                let free = parts_of_bits(bits.parse().unwrap());
                told(&drawings_turned(look_by(key), js::number(turn), &free), false)
            }
            _ => continue,
        };
        assert_eq!(made, gold, "{tag}");
        count += 1;
    }
    assert_eq!(count, 6 + (21 + 5) * LOOKS.len());
}

/// Any options that go together, and some that don't.
fn any_options(throws: &mut Dice) -> Options {
    let mut said = Options::new();
    if throws.does(0.6) {
        let character: &Character = throws.one_of(&CHARACTERS).unwrap();
        said.extend(thrown(character.options, throws));
    }
    if throws.does(0.5) {
        let layout = throws.one(&LAYOUTS);
        said.extend(thrown(layout, throws));
    }
    if throws.does(0.5) {
        let (_, scenery) = throws.one(&SCENERIES);
        let mut scenery = thrown(scenery, throws);
        for key in ["day", "night", "hue", "guest"] {
            scenery.shift_remove(key);
        }
        said.extend(scenery);
    }
    if throws.does(0.2) {
        said.insert("stripes".into(), json!(true));
    }
    if throws.does(0.2) {
        let more = json!({ "scene": "none", "sceneStrength": "", "glowStrength": 50, "headBand": true });
        said.extend(more.as_object().unwrap().clone());
    }
    said
}

fn any_world(throws: &mut Dice) -> Option<World> {
    let is = throws.does(0.6);
    let world = World {
        day: throws.one(&["none", "none", "snow", "rain", "petals"]).into(),
        night: throws.one(&["none", "stars", "snow", "rain", "code"]).into(),
        glow: throws.one(&[0.0, 25.0, 40.0, -25.0, -40.0]),
        guest: throws
            .one(&[None, Some("fox"), Some("hot-air-balloon")])
            .map(str::to_owned),
    };
    is.then_some(world)
}

#[test]
fn what_a_look_becomes_with_other_options_is_what_it_always_was() {
    let _before = before::go_back();
    let mut count = 0;
    for (tag, gold) in lines_of(include_str!("../gold/garden_steps.txt")) {
        let is_whole = tag.starts_with("dressed whole ");
        let words: Vec<&str> = tag.split(' ').filter(|word| *word != "whole").collect();
        let [what @ ("dressed" | "both"), key, seed, free] = words[..] else {
            continue;
        };
        let (theme, free) = (look_by(key), parts_in(free));
        let mut throws = dice_of(&format!("dressed {seed}"));
        let change = Change {
            options: any_options(&mut throws),
            world: any_world(&mut throws),
            is_other: throws.does(0.4),
            ..Change::default()
        };
        let mut made = dressed(&theme, &change, &free);
        if what == "both" {
            made = settled(made, &[&theme], &free);
        }
        assert_eq!(told(&made, is_whole), gold, "{tag}");
        count += 1;
    }
    assert_eq!(count, 2 * 7 * LOOKS.len());
}

/// Themes of any colors, and some that have exactly one thing that can't be together with another one.
#[test]
fn what_cannot_be_together_goes_as_it_always_went() {
    let _before = before::go_back();
    let (mut count, plain) = (0, plain(""));
    let mut broken: HashMap<&str, Theme> = HashMap::new();
    for (tag, gold) in lines_of(include_str!("../gold/garden_steps.txt")) {
        let words: Vec<&str> = tag.split(' ').collect();
        let made = match words[..] {
            ["settled", seed, free] => {
                let free = parts_in(free);
                let parent = any_theme(&(seed.parse::<u32>().unwrap() + 1000).to_string());
                let theme = any_theme(seed);
                let families: [&[&Theme]; 3] = [&[], &[&parent], &[&parent, &theme]];
                families
                    .map(|parents| told(&settled(theme.clone(), parents, &free), false))
                    .join(" ")
            }
            ["rule", "whole", at, free, _] => {
                let (theme, _) = gold.split_once('\t').unwrap();
                let theme: Theme = serde_json::from_str(theme).unwrap();
                let made = settled(theme.clone(), &[], &parts_in(free));
                let made = format!("{}\t{}", told(&theme, true), told(&made, true));
                broken.insert(at, theme);
                made
            }
            ["rule", at, free, parent] => {
                let theme = &broken[at];
                let parents: &[&Theme] = match parent {
                    "itself" => &[theme],
                    "plain" => &[&plain],
                    _ => &[],
                };
                told(&settled(theme.clone(), parents, &parts_in(free)), false)
            }
            _ => continue,
        };
        assert_eq!(made, gold, "{tag}");
        count += 1;
    }
    assert_eq!(count, 260 + 9 * broken.len());
}
