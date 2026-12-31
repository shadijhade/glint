//! The effects that have something live on the window: they leave the colors and what the theme has stuck on it, bring
//! only what Glint can draw, and little of it with a little of them. And each makes of a theme what the script made of
//! it, to the last letter of a drawing: the files in `gold` have that.

use super::ALIVE;
use crate::making::chance::hash_of;
use crate::making::effects::living::{Alive, Living, More};
use crate::making::effects::{EFFECTS, Effect, Group, Sides};
use crate::making::js;
use crate::making::options::before;
use crate::making::seen::seen_of;
use crate::making::theme::{Theme, drawings_of, most_drawings, most_stickers, plain, style_of, theme_of, with_style};
use serde_json::{Map, Value as Json, json};
use std::collections::HashSet;

/// The effects that have something live on the window.
fn living() -> Vec<&'static Effect> {
    EFFECTS.iter().filter(|effect| effect.group == Group::Life).collect()
}

fn seen(theme: &Theme) -> Sides {
    Sides {
        light: seen_of(theme, false),
        dark: seen_of(theme, true),
    }
}

/// `theme` with so much of the effect that is known by `id`.
fn made(id: &str, theme: &Theme, strength: f64) -> Theme {
    let effect = living()
        .into_iter()
        .find(|effect| effect.id == id)
        .unwrap_or_else(|| panic!("no effect {id}"));
    effect.make(theme, strength, &seen(theme))
}

/// What is stuck on the window of `theme`, each thing as the theme says it.
fn stuck(theme: &Theme) -> Vec<Json> {
    let stickers = style_of(theme).get("stickers").and_then(Json::as_array);
    stickers.cloned().unwrap_or_default()
}

/// The number that `value` is, as a script takes it.
fn number(value: &Json) -> f64 {
    value.as_f64().unwrap_or(f64::NAN)
}

/// A theme with a cat of its own, which is still there afterwards.
fn cat() -> Theme {
    with_style(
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
    )
}

fn name_of(theme: &Theme) -> &str {
    theme.get("name").and_then(Json::as_str).unwrap_or_default()
}

fn text_of(theme: &Theme) -> String {
    js::stringify(&Json::Object(theme.clone()))
}

fn same(one: &Theme, other: &Theme) -> bool {
    js::same(&Json::Object(one.clone()), &Json::Object(other.clone()))
}

/// Whether Glint takes `name` for a drawing: a small letter, and then up to 39 small letters, digits and hyphens.
fn is_name(name: &str) -> bool {
    let mut signs = name.chars();
    signs.next().is_some_and(|first| first.is_ascii_lowercase())
        && signs.clone().count() <= 39
        && signs.all(|sign| sign.is_ascii_lowercase() || sign.is_ascii_digit() || sign == '-')
}

/// What the script printed, line by line.
fn gold(printed: &str) -> String {
    printed.trim().replace("\r\n", "\n")
}

/// The themes that the script tried the effects on, in its order: `scratchpad/gold/alive_themes.ts` under Deno.
fn gold_themes() -> Vec<Theme> {
    gold(include_str!("../../gold/alive_themes.txt"))
        .lines()
        .map(|line| theme_of(&serde_json::from_str(line).expect("a theme as JSON")).expect("a theme"))
        .collect()
}

/// Where two texts begin to differ, with what is around it.
fn differing(made: &str, gold: &str) -> String {
    let (made, gold): (Vec<char>, Vec<char>) = (made.chars().collect(), gold.chars().collect());
    let at = made.iter().zip(&gold).take_while(|(one, other)| one == other).count();
    let around = |all: &[char]| all.iter().skip(at.saturating_sub(70)).take(200).collect::<String>();
    format!("from {at} on:\n  made {}\n  gold {}", around(&made), around(&gold))
}

/// Fails unless each line is what the script made, and says the first that isn't.
fn assert_lines(made: &[String], gold: &str) {
    let gold: Vec<&str> = gold.lines().collect();
    for (nth, (made, gold)) in made.iter().zip(&gold).enumerate() {
        assert!(made == gold, "line {}, {}", nth + 1, differing(made, gold));
    }
    assert_eq!(made.len(), gold.len());
}

/// One thing as a line of the script has it: what its sticker says, then how well it is seen, and then what else is
/// said of it, in the order in which it is said.
fn said_of(thing: &Living) -> String {
    let more: Map<String, Json> = thing
        .more
        .iter()
        .map(|more| match *more {
            More::Turn(turn) => ("turn".to_owned(), js::num(turn)),
            More::Flip(flips) => ("flip".to_owned(), Json::from(flips)),
            More::Room(room) => ("room".to_owned(), js::num(room)),
            More::KeepsClear(keeps) => ("keepsClear".to_owned(), Json::from(keeps)),
        })
        .collect();
    [
        "thing".to_owned(),
        thing.draw.to_owned(),
        thing.on.name().to_owned(),
        thing.at.to_owned(),
        js::text(thing.x),
        js::text(thing.y),
        js::text(thing.size),
        thing.moves.name().to_owned(),
        thing.strength.map_or_else(|| "-".to_owned(), js::text),
        js::stringify(&Json::Object(more)),
    ]
    .join("\t")
}

#[test]
fn with_all_of_an_effect_all_of_it_is_there_and_before_that_the_first_of_it() {
    for Alive { id, things, .. } in ALIVE.iter() {
        let count = |strength: f64| stuck(&made(id, &plain(""), strength)).len();
        assert_eq!([count(0.0), count(1.0), count(100.0)], [0, 1, things.len()], "{id}");
        let steps = [20.0, 40.0, 60.0, 80.0, 100.0].map(count);
        let mut sorted = steps;
        sorted.sort_unstable();
        assert_eq!(sorted, steps, "{id}");
        let little = stuck(&made(id, &plain(""), 5.0));
        let all = stuck(&made(id, &plain(""), 100.0));
        assert_eq!(little[0]["draw"], all[0]["draw"], "{id}");
        assert!(number(&little[0]["strength"]) < number(&all[0]["strength"]), "{id}");
    }
}

#[test]
fn the_colors_the_shapes_and_what_is_stuck_on_the_window_already_stay() {
    let cat = cat();
    let rest = |theme: &Theme| {
        let mut style = style_of(theme).clone();
        style.shift_remove("stickers");
        style.shift_remove("drawings");
        Json::Object(style)
    };
    for Alive { id, things, .. } in ALIVE.iter() {
        let after = made(id, &cat, 100.0);
        assert!(js::same(&rest(&after), &rest(&cat)), "{id}");
        let stickers = stuck(&after);
        let over = stickers.get(things.len()..).unwrap_or_default();
        assert!(
            js::same(&Json::from(over), &Json::from(stuck(&cat))),
            "{id}: what was there lies over it"
        );
        assert_eq!(drawings_of(&after).get("cat"), drawings_of(&cat).get("cat"), "{id}");
    }
}

#[test]
fn an_effect_that_is_put_on_again_is_there_once() {
    let cat = cat();
    for Alive { id, .. } in ALIVE.iter() {
        let again = made(id, &made(id, &cat, 100.0), 60.0);
        let once = with_style::<&str>(&made(id, &cat, 60.0), []);
        assert!(same(&again, &once), "{id}");
    }
}

#[test]
fn no_two_effects_have_drawings_of_the_same_name_and_each_drawing_is_shown() {
    let names: Vec<&str> = ALIVE.iter().flat_map(|alive| alive.drawings.keys()).collect();
    assert_eq!(names.iter().collect::<HashSet<_>>().len(), names.len());
    // What the names are held against refuses what Glint refuses.
    let refused = ["", "Cat", "1a", "a_b", "a b", "ä", &"a".repeat(41)];
    assert!(is_name(&"a".repeat(40)) && !refused.into_iter().any(is_name));
    for Alive {
        id, drawings, things, ..
    } in ALIVE.iter()
    {
        let side = |name: &'static str| name.strip_suffix("-dark").or_else(|| name.strip_suffix("-light"));
        let drawn: HashSet<&str> = drawings.keys().map(|name| side(name).unwrap_or(name)).collect();
        let shown: HashSet<&str> = things.iter().map(|thing| thing.draw).collect();
        assert_eq!(drawn, shown, "{id}");
        for (name, svg) in drawings.iter() {
            assert!(is_name(name), "{name}");
            assert!(js::length(svg) < 9_000, "{name} has {} bytes", js::length(svg));
            let is_whole = !["NaN", "undefined", "Infinity"]
                .into_iter()
                .any(|word| svg.contains(word));
            assert!(is_whole, "{name}");
        }
    }
}

#[test]
fn glint_can_read_all_that_is_said_of_them() {
    for Alive { id, .. } in ALIVE.iter() {
        let all = [5.0, 55.0, 100.0]
            .into_iter()
            .flat_map(|strength| stuck(&made(id, &plain(""), strength)));
        for one in all {
            for key in ["x", "y", "size", "turn", "strength", "room"] {
                let is_whole = |value: &Json| value.as_f64().is_some_and(|number| number.fract() == 0.0);
                assert!(one.get(key).is_none_or(is_whole), "{id}: {key} is {}", one[key]);
            }
            let (size, strength) = (number(&one["size"]), number(&one["strength"]));
            assert!((12.0..=1000.0).contains(&size), "{id}: size {size}");
            assert!(strength > 0.0 && strength <= 100.0, "{id}: strength {strength}");
        }
    }
}

#[test]
fn a_theme_that_has_no_room_for_more_stays_as_it_is() {
    let (stickers, drawings) = (most_stickers(), most_drawings());
    let cats: Json = (2..stickers)
        .map(|nth| json!({ "draw": "cat", "x": nth, "y": 0 }))
        .collect();
    let full = with_style(&plain("Full"), [("stickers", Some(cats))]);
    let drawn: Json = (0..drawings).map(|nth| (format!("a{nth}"), json!("<svg/>"))).collect();
    let crowded = with_style(&plain("Crowded"), [("drawings", Some(drawn))]);
    for Alive { id, .. } in ALIVE.iter() {
        assert_eq!(stuck(&made(id, &full, 100.0)).len(), stickers, "{id}");
        assert!(same(&made(id, &crowded, 100.0), &crowded), "{id}");
    }
}

#[test]
fn the_themes_of_these_tests_are_those_that_the_script_tried() {
    let script = gold_themes();
    let names: Vec<&str> = script.iter().map(name_of).collect();
    assert_eq!(
        names,
        [
            "Plain", "Harbor", "Night", "Levels", "Cat", "Odd", "Known", "Full", "Fuller", "Fullest", "Over",
            "Drawn60", "Drawn61", "Drawn62", "Drawn63", "Drawn64", "Both"
        ]
    );
    let written = |name: &str| script.iter().find(|theme| name_of(theme) == name).map(text_of);
    assert_eq!(written("Plain"), Some(text_of(&plain("Plain"))));
    assert_eq!(written("Cat"), Some(text_of(&cat())));
}

#[test]
fn each_effect_is_called_placed_and_drawn_as_the_script_has_it() {
    // What the script says of the same: `scratchpad/gold/alive_said.ts` under Deno. A line for each effect with what
    // it is known by and called, one for each of its things, and one for each of its drawings with how long it is and
    // a number that stands for it.
    let mut lines = Vec::new();
    for Alive {
        id,
        label,
        detail,
        drawings,
        things,
    } in ALIVE.iter()
    {
        let counts = format!("{}\t{}", things.len(), drawings.len());
        lines.push(format!("effect\t{id}\t{label}\t{detail}\t{counts}"));
        lines.extend(things.iter().map(said_of));
        for (name, svg) in drawings.iter() {
            lines.push(format!("drawing\t{name}\t{}\t{}", js::length(svg), hash_of(svg)));
        }
    }
    assert_lines(&lines, &gold(include_str!("../../gold/alive_said.txt")));
}

#[test]
fn each_effect_makes_of_each_theme_what_the_script_made_of_it() {
    let _before = before::go_back();
    // What the script made of the same: `scratchpad/gold/alive_made.ts` under Deno. A line for each effect, theme and
    // strength with a number that stands for the theme that comes of it and how long that is, and one for some of the
    // effect put on again over all of itself.
    let wanted = gold(include_str!("../../gold/alive_made.txt"));
    let mut wanted = wanted.lines();
    let mut differing = Vec::new();
    let themes = gold_themes();
    for effect in living() {
        for theme in &themes {
            let mut check = |what: &str, made: &Theme| {
                let text = text_of(made);
                let what = format!("{} {what} {}", effect.id, name_of(made));
                let line = format!("{what} {} {}", hash_of(&text), js::length(&text));
                if wanted.next() != Some(line.as_str()) {
                    differing.push(what);
                }
            };
            let colors = seen(theme);
            for strength in [
                0.0,
                0.4,
                1.0,
                5.0,
                20.0,
                40.0,
                55.0,
                60.0,
                80.0,
                94.0,
                100.0,
                250.0,
                -5.0,
                f64::NAN,
            ] {
                check(&js::text(strength), &effect.make(theme, strength, &colors));
            }
            let all = effect.make(theme, 100.0, &colors);
            check("again", &effect.make(&all, 60.0, &seen(&all)));
        }
    }
    assert_eq!(wanted.next(), None);
    assert!(
        differing.is_empty(),
        "{} differ, the first of them:\n{}",
        differing.len(),
        differing.iter().take(40).cloned().collect::<Vec<_>>().join("\n")
    );
}

#[test]
fn the_whole_of_what_an_effect_makes_is_what_the_script_made() {
    let _before = before::go_back();
    // What the script made of the same: `scratchpad/gold/alive_whole.ts` under Deno. All of each effect on the theme
    // with a cat, and of the four whose things say the most also some of it over all of itself on a theme with odd
    // stickers, and some of it on one with little room.
    let themes = gold_themes();
    let named = |name: &str| themes.iter().find(|theme| name_of(theme) == name).expect("a theme");
    let mut whole = Vec::new();
    for effect in living() {
        let make = |theme: &Theme, strength: f64| effect.make(theme, strength, &seen(theme));
        whole.push(text_of(&make(named("Cat"), 100.0)));
        if ["fireflies", "aquarium", "butterflies", "little-train"].contains(&effect.id) {
            whole.push(text_of(&make(&make(named("Odd"), 100.0), 45.0)));
            whole.push(text_of(&make(named("Both"), 70.0)));
        }
    }
    assert_lines(&whole, &gold(include_str!("../../gold/alive_whole.txt")));
}
