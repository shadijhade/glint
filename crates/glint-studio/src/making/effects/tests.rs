//! The effects: each changes a whole look evenly, leaves it readable, and leaves what the theme draws itself. And each
//! makes of a theme what the script made of it, to the last digit of a color.

use super::alive::ALIVE;
use super::filter::color_in;
use super::{Chosen, EFFECTS, Effect, GROUPS, Group, Sides, applied};
use crate::making::chance::hash_of;
use crate::making::color::{colors_of, contrast, distance, fill_of, is_color, is_dark, middle};
use crate::making::js;
use crate::making::options::option;
use crate::making::seen::seen_of;
use crate::making::theme::{FILLS, PLAIN, SIGNS, Theme, palette_of, plain, side_of, style_of, theme_of, with_style};
use crate::sdk::fault::{Done, Fault};
use crate::sdk::run;
use serde_json::{Value as Json, json};
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::rc::Rc;

/// All effects but those that have something live on the window.
fn effects() -> Vec<&'static Effect> {
    EFFECTS.iter().filter(|effect| effect.group != Group::Life).collect()
}

fn effect(id: &str) -> &'static Effect {
    effects()
        .into_iter()
        .find(|effect| effect.id == id)
        .unwrap_or_else(|| panic!("no effect {id}"))
}

fn seen(theme: &Theme) -> Sides {
    Sides {
        light: seen_of(theme, false),
        dark: seen_of(theme, true),
    }
}

fn made(effect: &Effect, theme: &Theme, strength: f64) -> Theme {
    effect.make(theme, strength, &seen(theme))
}

fn theme(value: &Json) -> Theme {
    theme_of(value).expect("a theme")
}

/// Grounds of two colors, a dark sidebar beside light files, a light one beside dark files, and drawings of its own.
fn harbor() -> Theme {
    theme(&json!({
        "glint": "theme",
        "version": 1,
        "name": "Harbor",
        "author": "Ada",
        "headFont": "Cambria",
        "style": {
            "corners": "round",
            "cornerRows": "square",
            "head": "huge",
            "headCover": "scene",
            "scene": "own",
            "pattern": "waves",
            "patternStrength": 40,
            "emblem": "anchor",
            "stickers": [{ "draw": "gull", "x": 80, "y": 10 }],
            "drawings": { "scene": "<svg/>", "gull": "<svg/>", "head-dark": "<svg/>" },
            "light": {
                "window": "#dbe7f1 to #f7e6d6 at 120",
                "sidebar": "#12283a to #1d1a33",
                "sheet": "#fbfcfe",
                "text": "#14202c",
                "accent": "#0b6aa8 to #8a3f9c at 90",
                "selection": "#cfe3f3",
            },
            "dark": {
                "window": "#0d1822 to #2a1c2e at 120",
                "sidebar": "#f3ead8",
                "sheet": "#121e2a",
                "text": "#e4edf5",
                "accent": "#6cc1f5",
                "toolbar": "#1f6f9f",
            },
        },
    }))
}

fn only_dark() -> Theme {
    theme(&json!({
        "glint": "theme",
        "version": 1,
        "name": "Night",
        "mode": "dark",
        "style": { "dark": { "window": "#101014", "accent": "#ffcc55" } },
    }))
}

fn themes() -> [Theme; 3] {
    [plain("Plain"), harbor(), only_dark()]
}

fn name_of(theme: &Theme) -> &str {
    theme.get("name").and_then(Json::as_str).unwrap_or_default()
}

/// Each effect on each theme, so much of it.
fn each(strengths: &[f64], mut check: impl FnMut(&Theme, &Theme, &str, f64)) {
    for effect in effects() {
        for theme in themes() {
            for strength in strengths {
                let what = format!("{} {} on {}", effect.id, js::text(*strength), name_of(&theme));
                check(&made(effect, &theme, *strength), &theme, &what, *strength);
            }
        }
    }
}

/// How well `text` is read on `ground` where that is hardest.
fn worst(text: &str, ground: &str) -> f64 {
    let grounds = colors_of(ground);
    let each = colors_of(text).into_iter().flat_map(|color| {
        grounds
            .iter()
            .map(move |other| contrast(&color, other))
            .collect::<Vec<_>>()
    });
    each.fold(f64::INFINITY, f64::min)
}

fn same(one: &Theme, other: &Theme) -> bool {
    js::same(&Json::Object(one.clone()), &Json::Object(other.clone()))
}

fn same_value(one: Option<&Json>, other: Option<&Json>) -> bool {
    match (one, other) {
        (Some(one), Some(other)) => js::same(one, other),
        (None, None) => true,
        _ => false,
    }
}

/// What the script printed, line by line.
fn gold(printed: &str) -> String {
    printed.trim().replace("\r\n", "\n")
}

/// The themes that the script made something of, in its order: the three of these tests first.
fn gold_themes() -> Vec<Theme> {
    gold(include_str!("../gold/effects_themes.txt"))
        .lines()
        .map(|line| theme(&serde_json::from_str(line).expect("a theme as JSON")))
        .collect()
}

fn text_of(theme: &Theme) -> String {
    js::stringify(&Json::Object(theme.clone()))
}

/// `theme` with these effects on it, once all that it waits for is there.
fn applied_to(theme: &Theme, chosen: &[Chosen<'static>]) -> Theme {
    run::stand_still(0.0);
    let got = Rc::new(RefCell::new(None));
    let (gives, theme, chosen) = (Rc::clone(&got), theme.clone(), chosen.to_vec());
    run::spawn(async move {
        let made = applied(&theme, &chosen, async |theme: &Theme| Ok(seen(theme))).await;
        *gives.borrow_mut() = Some(made);
    });
    run::until_idle();
    got.take().expect("it has ended").expect("nothing fails")
}

#[test]
fn each_effect_has_a_name_of_its_own_and_a_group() {
    let count = effects().len();
    assert!((24..=31).contains(&count), "{count} effects");
    let is_own = |key: &str, of: fn(&Effect) -> &'static str| {
        let all: HashSet<&str> = EFFECTS.iter().map(of).collect();
        assert_eq!(all.len(), EFFECTS.len(), "{key}");
    };
    is_own("id", |effect| effect.id);
    is_own("label", |effect| effect.label);
    is_own("detail", |effect| effect.detail);
    let mut groups: Vec<Group> = Vec::new();
    for effect in EFFECTS.iter() {
        if !groups.contains(&effect.group) {
            groups.push(effect.group);
        }
    }
    // The last group has only what lives on a window, and is there once something does.
    let shown = GROUPS
        .into_iter()
        .map(|(group, _)| group)
        .filter(|group| *group != Group::Life || !ALIVE.is_empty());
    assert_eq!(groups, shown.collect::<Vec<_>>());
    assert!(
        GROUPS
            .into_iter()
            .all(|(group, _)| Group::of(group.name()) == Some(group))
    );
}

#[test]
fn all_can_be_read_however_much_of_an_effect_there_is() {
    each(&[1.0, 30.0, 55.0, 80.0, 100.0], |theme, _, what, _| {
        for is_dark_side in [false, true] {
            let named = palette_of(theme, is_dark_side);
            let of = |key: &str| color_in(&named, key);
            if of("sheet").is_empty() {
                continue;
            }
            let grounds = ["window", "sheet", "panel", "sidebar"]
                .into_iter()
                .filter(|key| !of(key).is_empty() && is_dark(&middle(of(key))) == is_dark_side);
            for ground in grounds {
                for key in ["text", "quiet"] {
                    let read = worst(of(key), of(ground));
                    assert!(
                        read >= 4.48,
                        "{what}: {key} {} on {ground} {}: {read}",
                        of(key),
                        of(ground)
                    );
                }
            }
            for key in std::iter::once("accent").chain(SIGNS) {
                let read = worst(of(key), of("sheet"));
                assert!(read >= 2.98, "{what}: {key} {} on {}: {read}", of(key), of("sheet"));
            }
        }
    });
}

#[test]
fn the_files_of_an_open_sheet_can_be_read_on_the_window_which_they_lie_on() {
    let open = with_style(&harbor(), [("sheet", Some(json!("open")))]);
    for effect in effects() {
        for is_dark_side in [false, true] {
            let colors = palette_of(&made(effect, &open, 100.0), is_dark_side);
            let of = |key: &str| color_in(&colors, key);
            for key in ["text", "quiet", "accent"].into_iter().chain(SIGNS) {
                let read = worst(of(key), &middle(of("window")));
                assert!(
                    read >= 2.98,
                    "{}: {key} {} on {}: {read}",
                    effect.id,
                    of(key),
                    of("window")
                );
            }
        }
    }
}

#[test]
fn a_ground_that_is_light_stays_light_and_a_dark_one_dark() {
    each(&[50.0, 100.0], |theme, was, what, _| {
        for is_dark_side in [false, true] {
            let before = palette_of(was, is_dark_side);
            let after = palette_of(theme, is_dark_side);
            for key in ["window", "sidebar", "sheet"] {
                let Some(ground) = before.get(key).filter(|ground| !ground.is_empty()) else {
                    continue;
                };
                assert_eq!(
                    is_dark(&middle(color_in(&after, key))),
                    is_dark(&middle(ground)),
                    "{what}: {key}"
                );
            }
        }
    });
}

#[test]
fn at_0_a_theme_is_as_it_was_and_from_there_its_colors_go_evenly() {
    for effect in effects() {
        for theme in themes() {
            assert!(same(&made(effect, &theme, 0.0), &theme));
            for is_dark_side in [false, true] {
                let start = seen_of(&theme, is_dark_side);
                let steps: Vec<_> = (1..=10_u8)
                    .map(|tenth| palette_of(&made(effect, &theme, f64::from(tenth) * 10.0), is_dark_side))
                    .collect();
                if steps.first().is_none_or(|first| color_in(first, "sheet").is_empty()) {
                    continue;
                }
                for key in ["window", "sheet", "text", "quiet", "folder"] {
                    let way: Vec<String> = std::iter::once(&start)
                        .chain(&steps)
                        .map(|colors| fill_of(color_in(colors, key)).from)
                        .collect();
                    let whole = distance(&way[0], &way[way.len() - 1]);
                    for (at, pair) in way.windows(2).enumerate() {
                        let step = distance(&pair[0], &pair[1]);
                        // Near black, the next color that there is can be 0.05 away.
                        assert!(
                            step <= whole * 0.2 + 0.05,
                            "{} on {}: {key} at {}",
                            effect.id,
                            name_of(&theme),
                            at * 10
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn up_to_half_of_the_way_there_is_nothing_new_but_colors_and_then_there_is_more() {
    let keys_of = |theme: &Theme| {
        let mut keys: Vec<String> = Vec::new();
        for key in theme.keys().chain(style_of(theme).keys()) {
            if !keys.contains(key) {
                keys.push(key.clone());
            }
        }
        keys
    };
    let is_more =
        |key: &str| !["style", "light", "dark"].contains(&key) && !option(key).is_some_and(|option| option.is_level);
    for effect in effects() {
        let usual = keys_of(&plain(""));
        let after = keys_of(&made(effect, &plain(""), 49.0));
        let more: Vec<&String> = after
            .iter()
            .filter(|key| !usual.contains(key) && is_more(key))
            .collect();
        assert!(more.is_empty(), "{}: {more:?}", effect.id);
    }
    let brings = |effect: &Effect| {
        keys_of(&made(effect, &plain(""), 100.0))
            .iter()
            .any(|key| option(key).is_some())
    };
    let count = effects().into_iter().filter(|effect| brings(effect)).count();
    assert!(count >= 24, "{count} bring something");
}

#[test]
fn what_a_theme_says_of_itself_and_what_it_draws_stays() {
    each(&[60.0, 100.0], |theme, was, what, _| {
        for key in ["glint", "version", "name", "author", "mode"] {
            assert!(same_value(theme.get(key), was.get(key)), "{what}: {key}");
        }
        for key in ["drawings", "stickers", "emblem"] {
            assert!(
                same_value(style_of(theme).get(key), style_of(was).get(key)),
                "{what}: {key}"
            );
        }
    });
    for effect in effects() {
        let harbor = made(effect, &harbor(), 100.0);
        let said = ["scene", "head", "headCover"].map(|key| style_of(&harbor).get(key).and_then(Json::as_str));
        assert_eq!(said, [Some("own"), Some("huge"), Some("scene")], "{}", effect.id);
        assert!(
            side_of(&made(effect, &only_dark(), 100.0), false).is_empty(),
            "{}: a side that nobody sees",
            effect.id
        );
    }
}

#[test]
fn an_effect_over_that_of_windows_11_is_seen_as_it_is_on_any_other_look() {
    let fog = theme(&json!({
        "glint": "theme", "version": 1, "name": "Dunes", "style": { "scene": "dunes", "sceneStrength": 80 },
    }));
    let over = |theme: &Theme, id: &str| made(effect(id), &made(effect("windows-11"), theme, 100.0), 100.0);
    let said = |theme: &Theme, key: &str| style_of(theme).get(key).cloned();
    // Of the window's color something is to be seen, and its icons are flat ones as on Glint's own look.
    let windows = made(effect("windows-11"), &plain("Plain"), 100.0);
    assert!(same_value(said(&windows, "desktop").as_ref(), Some(&json!(100))));
    let sepia = over(&plain("Plain"), "sepia");
    assert!(same_value(said(&sepia, "desktop").as_ref(), Some(&json!(18))));
    assert_eq!(said(&sepia, "icons"), Some(json!("flat")));
    // The scene that Windows' look has put away makes room for the effect's own.
    let under = over(&fog, "under-water");
    let alone = made(effect("under-water"), &plain("Plain"), 100.0);
    for key in ["scene", "sceneStrength"] {
        assert!(said(&alone, key).is_some(), "{key}");
        assert!(
            same_value(said(&under, key).as_ref(), said(&alone, key).as_ref()),
            "{key}"
        );
    }
    assert_eq!(
        said(&made(effect("under-water"), &fog, 100.0), "scene"),
        Some(json!("dunes"))
    );
}

#[test]
fn a_sheet_that_comes_with_an_effect_has_the_effects_color_and_not_the_windows_that_it_lay_on() {
    let windows = effect("windows-11");
    let open = theme(&json!({ "glint": "theme", "version": 1, "name": "Open", "style": { "sheet": "open" } }));
    let sheets =
        [open, plain("Plain")].map(|theme| palette_of(&made(windows, &theme, 100.0), true).get("sheet").cloned());
    assert!(sheets[0].is_some());
    assert_eq!(sheets[0], sheets[1]);
}

#[test]
fn glint_knows_all_that_an_effect_writes() {
    let beside = ["light", "dark", "stickers", "drawings"];
    each(&[1.0, 50.0, 75.0, 100.0], |theme, _, what, _| {
        for (key, value) in style_of(theme)
            .iter()
            .filter(|(key, _)| !beside.contains(&key.as_str()))
        {
            let setting = option(key).unwrap_or_else(|| panic!("{what}: Glint knows no {key}"));
            let of = setting.of.as_deref().unwrap_or_default();
            let is_known = if setting.is_level {
                value
                    .as_f64()
                    .is_some_and(|level| level.fract() == 0.0 && (0.0..=100.0).contains(&level))
            } else {
                of.len() < 2 || value.as_str().is_some_and(|value| of.contains(&value))
            };
            assert!(is_known, "{what}: {key} is {value}");
        }
        for is_dark_side in [false, true] {
            for (key, fill) in palette_of(theme, is_dark_side).iter() {
                let is_one = PLAIN.contains(&key);
                assert!(
                    if is_one { is_color(fill) } else { FILLS.contains(&key) },
                    "{what}: {key} is {fill}"
                );
                assert!(
                    colors_of(fill).iter().all(|color| is_color(color)),
                    "{what}: {key} is {fill}"
                );
            }
        }
    });
}

#[test]
fn the_same_gives_the_same_and_nothing_that_is_given_is_changed() {
    let theme = harbor();
    let colors = seen(&theme);
    for effect in effects() {
        assert!(
            same(&effect.make(&theme, 70.0, &colors), &effect.make(&theme, 70.0, &colors)),
            "{}",
            effect.id
        );
    }
    assert_eq!((text_of(&theme), colors), (text_of(&harbor()), seen(&harbor())));
}

#[test]
fn effects_go_one_after_another_and_what_isnt_known_is_left_out() {
    let (warmer, noir) = (effect("warmer"), effect("noir"));
    let chosen = [
        ("warmer", 40.0),
        ("no such effect", 100.0),
        ("vapor", 0.0),
        ("noir", 70.0),
    ]
    .map(|(id, strength)| Chosen { id, strength });
    assert!(same(
        &applied_to(&harbor(), &chosen),
        &made(noir, &made(warmer, &harbor(), 40.0), 70.0)
    ));
    assert!(same(&applied_to(&harbor(), &chosen[1..3]), &harbor()));
}

#[test]
fn what_a_theme_looks_like_is_asked_anew_for_each_effect_and_a_fault_ends_it() {
    run::stand_still(0.0);
    let asked = Rc::new(Cell::new(0));
    let got: Rc<RefCell<Vec<Done<Theme>>>> = Rc::default();
    let (asks, gives) = (Rc::clone(&asked), Rc::clone(&got));
    run::spawn(async move {
        let theme = harbor();
        let chosen =
            [("warmer", 40.0), ("nothing", 50.0), ("noir", 70.0)].map(|(id, strength)| Chosen { id, strength });
        let all = applied(&theme, &chosen, async |so_far: &Theme| {
            // The first is asked about the very theme that was given, which its caller may know the colors of.
            assert_eq!(std::ptr::eq(so_far, &raw const theme), asks.get() == 0);
            asks.set(asks.get() + 1);
            run::pause().await;
            Ok(seen(so_far))
        });
        let whole = all.await;
        let failed = applied(&theme, &chosen, async |_: &Theme| Err(Fault::Stopped)).await;
        gives.borrow_mut().extend([whole, failed]);
    });
    run::until_idle();
    let wanted = made(effect("noir"), &made(effect("warmer"), &harbor(), 40.0), 70.0);
    assert_eq!((asked.get(), got.take()), (2, vec![Ok(wanted), Err(Fault::Stopped)]));
}

#[test]
fn the_themes_of_these_tests_are_those_that_the_script_tried() {
    let script = gold_themes();
    let names: Vec<&str> = script.iter().map(name_of).collect();
    assert_eq!(
        names,
        ["Plain", "Harbor", "Night", "Open", "Every", "Dunes", "Levels", "Mixed"]
    );
    for (theme, script) in themes().iter().zip(&script) {
        assert_eq!(text_of(theme), text_of(script));
    }
}

#[test]
fn each_effect_makes_of_each_theme_what_the_script_made_of_it() {
    let wanted = gold(include_str!("../gold/effects_made.txt"));
    let mut wanted = wanted.lines();
    let mut differing = Vec::new();
    for effect in effects() {
        for theme in gold_themes() {
            let colors = seen(&theme);
            for strength in [0.0, 1.0, 35.0, 70.0, 100.0] {
                let text = text_of(&effect.make(&theme, strength, &colors));
                let what = format!("{} {} {}", effect.id, js::text(strength), name_of(&theme));
                let line = format!("{what} {} {}", hash_of(&text), js::length(&text));
                if wanted.next() != Some(line.as_str()) {
                    differing.push(format!("{what} {text}"));
                }
            }
        }
    }
    assert_eq!(wanted.next(), None);
    assert!(
        differing.is_empty(),
        "{} differ:\n{}",
        differing.len(),
        differing.join("\n")
    );
}

#[test]
fn the_whole_of_what_an_effect_makes_is_what_the_script_made() {
    let themes = gold_themes();
    let made: Vec<String> = effects()
        .into_iter()
        .flat_map(|effect| {
            let of = |name: &str| themes.iter().find(|theme| name_of(theme) == name).expect("a theme");
            ["Harbor", "Levels"].map(|name| text_of(&effect.make(of(name), 70.0, &seen(of(name)))))
        })
        .collect();
    assert_eq!(made.join("\n"), gold(include_str!("../gold/effects_whole.txt")));
}

#[test]
fn effects_one_after_another_make_what_the_script_made() {
    let chosen = |name: &str| -> &'static [(&'static str, f64)] {
        match name {
            "Harbor" => &[
                ("warmer", 40.0),
                ("no such effect", 100.0),
                ("vapor", 0.0),
                ("noir", 70.0),
            ],
            "Plain" => &[("windows-11", 100.0), ("sepia", 100.0)],
            "Dunes" => &[("windows-11", 100.0), ("under-water", 100.0)],
            "Every" => &[
                ("neon", 55.0),
                ("pastel", 80.0),
                ("colors-turned", 33.0),
                ("easier-to-read", 100.0),
            ],
            "Levels" => &[
                ("by-candlelight", 100.0),
                ("calmer", 50.0),
                ("first-snow", 64.5),
                ("bolder", 250.0),
            ],
            "Night" => &[("two-inks", 61.0), ("heat-map", 12.0), ("only-the-accent", 100.0)],
            "Mixed" => &[
                ("swiss-poster", 100.0),
                ("swiss-poster", 100.0),
                ("autumn", -5.0),
                ("blueprint", 49.9),
            ],
            _ => &[],
        }
    };
    let made: Vec<String> = gold_themes()
        .iter()
        .map(|theme| {
            let chosen: Vec<Chosen<'static>> = chosen(name_of(theme))
                .iter()
                .map(|(id, strength)| Chosen {
                    id,
                    strength: *strength,
                })
                .collect();
            text_of(&applied_to(theme, &chosen))
        })
        .collect();
    assert_eq!(made.join("\n"), gold(include_str!("../gold/effects_applied.txt")));
}
