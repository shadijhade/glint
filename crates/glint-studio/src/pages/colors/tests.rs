//! The tab "Colors": what a drag on the wheel and a press make of the look, that all of it can be taken back, and that a
//! look that wasn't made here stays what it is.

use super::handles::{Handles, handles_of};
use crate::making::chance::dice;
use crate::making::color::{Lch, is_dark, middle};
use crate::making::harmony::{HARMONIES, Harmony};
use crate::making::js;
use crate::making::modes::plainly;
use crate::making::palette::KINDS;
use crate::making::poster::tests::{compare, print_of, theme_in};
use crate::making::seen::seen_of;
use crate::making::theme::{Theme, is_same, palette_of, plain, theme_of, with_colors, with_style};
use crate::pages::begun::begun;
use crate::pages::studio::Tab;
use crate::sdk::test::{Look, Page, Window};
use glint_model::num::{nearest_f64, saturating_usize};
use serde_json::{Value as Json, json};

/// A black bar over a dark window, a pattern in the color of the folders, two signs of its own, and a light side.
fn harbor() -> Theme {
    let mut theme = plain("Harbor");
    let style = json!({
        "corners": "round",
        "pattern": "waves",
        "light": { "window": "#dbe7f1", "accent": "#0b6aa8" },
        "dark": {
            "window": "#0d1822 to #2a1c2e at 120",
            "title": "#000000",
            "sheet": "#1b2430",
            "text": "#e4edf5",
            "accent": "#6cc1f5",
            "folder": "#f0c25a",
            "patternColor": "#f0c25a",
            "red": "#ff6b6b",
            "green": "#5ad68a",
        },
    });
    theme.insert("style".into(), style);
    theme_of(&json!(theme)).expect("a theme")
}

/// The numbers of two handles, and two places on the wheel.
const ACCENT: usize = 1;
const FOLDERS: usize = 2;
const LEFT: (f64, f64) = (0.15, 0.5);
const TOP: (f64, f64) = (0.5, 0.15);

fn opened(theme: &Theme, is_dark: bool) -> (Window, Page) {
    let look = Look {
        theme: theme.clone(),
        is_dark,
        ..Look::default()
    };
    begun(look, Some(Tab::Colors))
}

fn wheel_on(page: &Page) -> Json {
    let blocks = page.blocks();
    let mut wheels = blocks.iter().filter(|block| block["surface"]["kind"] == "wheel");
    wheels.next().expect("a wheel")["surface"].clone()
}

/// Where the handles are, in hundredths of the wheel.
fn places_on(page: &Page) -> Vec<[f64; 2]> {
    let wheel = wheel_on(page);
    let handles = wheel["handles"].as_array().expect("handles");
    let place = |handle: &Json| ["across", "down"].map(|key| (handle[key].as_f64().unwrap() * 100.0).round());
    handles.iter().map(place).collect()
}

/// The small windows of the kinds.
fn kinds_on(page: &Page) -> Json {
    let blocks = page.blocks();
    json!(blocks.iter().find(|block| block["id"] == "kinds"))
}

/// The names of the colors on the dark side that differ.
fn changed_in(one: &Theme, other: &Theme) -> Vec<String> {
    let [before, after] = [one, other].map(|theme| palette_of(theme, true));
    let keys = before.keys().chain(after.keys().filter(|key| !before.has(key)));
    let changed = keys.filter(|key| before.get(key) != after.get(key));
    let mut changed: Vec<String> = changed.map(str::to_owned).collect();
    changed.sort();
    changed
}

#[test]
fn a_drag_changes_what_goes_along_with_the_handle_and_nothing_else() {
    let (window, page) = opened(&harbor(), true);
    assert!(is_same(&window.theme(), &harbor()));
    page.move_to(FOLDERS, LEFT.0, LEFT.1);
    let now = window.theme();
    assert_eq!(changed_in(&harbor(), &now), ["folder", "patternColor"]);
    assert_eq!(palette_of(&now, false), palette_of(&harbor(), false));
    assert_eq!([&window.at("/style/corners"), &window.at("/name")], ["round", "Harbor"]);
    let wheel = wheel_on(&page);
    assert_eq!(wheel["held"], FOLDERS);
    assert_eq!(wheel["handles"][FOLDERS]["label"], "Folders");
}

#[test]
fn the_handle_that_was_moved_last_is_made_lighter_where_it_is() {
    let (window, page) = opened(&harbor(), true);
    page.move_to(FOLDERS, LEFT.0, LEFT.1);
    let before = window.at("/style/dark/folder");
    page.relight(0.95);
    assert_ne!(window.at("/style/dark/folder"), before);
    assert_eq!(wheel_on(&page)["handles"][FOLDERS]["light"], 0.95);
    page.press("All steps");
    assert_eq!(page.titles(), ["Light of the folders", "Colors", "As it was"]);
}

#[test]
fn a_drag_is_one_step_and_the_handles_go_back_with_the_look() {
    let (window, page) = opened(&harbor(), true);
    let (first, small) = (places_on(&page), kinds_on(&page));
    for (across, down) in [LEFT, TOP, LEFT] {
        page.move_to(ACCENT, across, down);
    }
    let (after, moved) = (places_on(&page), window.theme());
    assert_eq!(after[ACCENT], [15.0, 50.0]);
    assert_eq!(
        kinds_on(&page),
        small,
        "small windows are made anew while the hand moves"
    );
    window.pass(300.0);
    assert_ne!(kinds_on(&page), small);
    page.press("Undo");
    assert!(is_same(&window.theme(), &harbor()));
    assert_eq!(places_on(&page), first);
    page.press("Redo");
    assert!(is_same(&window.theme(), &moved));
    assert_eq!(places_on(&page), after);
}

#[test]
fn by_a_rule_all_go_with_the_handle_that_is_dragged_also_after_another_option_has_changed() {
    let (window, page) = opened(&harbor(), true);
    page.fill("Harmony", "opposite");
    window.wear(&with_style(&window.theme(), [("corners", Some(json!("square")))]), None);
    assert_eq!(page.held("Harmony"), "opposite");
    let before = places_on(&page);
    page.move_to(ACCENT, TOP.0, TOP.1);
    for (at, (place, before)) in places_on(&page).iter().zip(&before).enumerate() {
        assert_ne!(place, before, "handle {at}");
    }
    assert_eq!(window.at("/style/corners"), "square");
}

#[test]
fn a_kind_makes_all_of_the_window_and_turns_it_to_the_side_that_it_is_for() {
    let (window, page) = opened(&plain(""), false);
    let night = page.list("kinds").number("Night");
    page.list("kinds").tick(night);
    assert!(window.is_dark());
    assert_eq!(page.list("kinds").ticked(), [night]);
    let ground = palette_of(&window.theme(), true).get("window").cloned();
    assert!(is_dark(&middle(&ground.expect("a ground"))));
    page.press("Undo");
    assert!(!window.is_dark());
    assert!(is_same(&window.theme(), &plain("")));
}

#[test]
fn a_look_keeps_its_own_drawings_though_the_small_windows_of_the_kinds_are_without_them() {
    let drawings = json!({ "scene": "<svg viewBox=\"0 0 8 8\"><path d=\"M0 0h8v8z\"/></svg>" });
    let (window, page) = opened(&with_style(&harbor(), [("drawings", Some(drawings.clone()))]), true);
    let kinds = kinds_on(&page).to_string();
    assert!(
        !kinds.contains("<svg"),
        "a drag has all of them sent to Glint at each step"
    );
    page.list("kinds").tick(0);
    assert_eq!(window.at("/style/drawings"), drawings);
}

#[test]
fn the_die_throws_colors_that_a_plain_window_shows() {
    let (window, page) = opened(&plain(""), false);
    page.press("Other colors");
    let thrown = window.theme();
    assert!(palette_of(&thrown, false).has("window"));
    assert!(page.held("tint").as_f64().expect("a number") >= 40.0);
    page.press("Other colors");
    assert!(!is_same(&window.theme(), &thrown));
    page.press("Undo");
    assert!(is_same(&window.theme(), &thrown));
}

#[test]
fn what_is_hard_to_read_is_said_and_mended_on_a_press() {
    let faint = with_colors(&harbor(), true, [("text", Some("#2a3440".to_owned()))]);
    let (window, page) = opened(&faint, true);
    assert!(page.has("Make it readable"));
    page.press("Make it readable");
    assert!(!page.has("Make it readable"));
    assert!(page.says("Everything is easy to read"));
    assert_eq!(window.at("/style/dark/title"), "#000000");
}

#[test]
fn the_other_side_is_made_from_the_one_that_is_seen_and_the_two_can_have_each_others_colors() {
    let (window, page) = opened(&harbor(), true);
    page.press("Make the light side from this");
    let made = window.theme();
    assert!(!window.is_dark());
    assert_eq!(palette_of(&made, true), palette_of(&harbor(), true));
    assert_ne!(palette_of(&made, false), palette_of(&harbor(), false));
    page.press("Undo");
    page.press("Swap their colors");
    let grounds = [false, true].map(|side| palette_of(&window.theme(), side).get("window").cloned());
    assert_eq!(grounds.map(|ground| is_dark(&middle(&ground.unwrap()))), [false, true]);
    assert!(changed_in(&harbor(), &window.theme()).contains(&"accent".to_owned()));
}

fn told(theme: &Theme) -> Json {
    print_of(&plainly(&js::stringify(&js::tidy(json!(theme)))))
}

fn placed(handles: &Handles) -> Json {
    let each = |five: &[Lch; 5]| {
        let each = five
            .iter()
            .map(|Lch { l, c, h }| json!({ "l": js::num(*l), "c": js::num(*c), "h": js::num(*h) }));
        each.collect::<Vec<_>>()
    };
    let wish = handles.wish;
    let wish = json!({
        "isDark": wish.is_dark,
        "tint": js::num(wish.tint),
        "depth": js::num(wish.depth),
        "blend": js::num(wish.blend),
    });
    print_of(&plainly(&js::stringify(&json!({
        "five": each(&handles.five),
        "from": each(&handles.from),
        "wish": wish,
        "held": handles.held,
        "by": handles.harmony.id,
    }))))
}

#[test]
fn the_handles_go_and_paint_as_the_script_has_them() {
    let gold = include_str!("../../making/gold/color_handles.txt");
    compare(gold, |tag, asked| {
        assert_eq!(tag, "handles");
        let (theme, is_dark) = theme_in(asked);
        let number = nearest_f64(saturating_usize(asked[0].as_f64().unwrap()));
        let mut chance = dice(number * 2.0 + f64::from(u8::from(is_dark)));
        let rules: Vec<&'static Harmony> = HARMONIES.iter().filter(|rule| !rule.turns.is_empty()).collect();
        let mut handles = handles_of(theme, is_dark, &seen_of(theme, is_dark));
        let first = json!([handles.harmony.id, placed(&handles), told(&handles.painted(theme))]);
        let mut made = vec![first];
        for _ in 0..10 {
            let deed = saturating_usize(chance.whole(0.0, 9.0));
            handles = match deed {
                0..5 => {
                    let which = saturating_usize(chance.whole(0.0, 4.0));
                    let (across, down) = (chance.between(0.0, 1.0), chance.between(0.0, 1.0));
                    handles.dragged(which, across, down)
                }
                5 => handles.relit(chance.between(0.05, 0.97)),
                6 => handles.ruled(chance.one_of(&rules).copied().unwrap()),
                7 => handles.thrown(chance.whole(0.0, 99999.0)),
                8 => handles.in_kind(chance.one_of(&KINDS).unwrap()),
                _ => {
                    let own = handles.painted(theme);
                    handles.with_own(&own)
                }
            };
            if chance.does(0.2) {
                handles.harmony = chance.one_of(&HARMONIES).unwrap();
            }
            made.push(json!([deed, placed(&handles), told(&handles.painted(theme))]));
        }
        json!(made)
    });
}
