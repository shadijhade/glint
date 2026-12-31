//! The picture of a window is what the script drew of the same theme, on each side of it and in each view.

use super::{OnSide, Sides, View, drawing_in, moved_on, sheet_of, shown_in, unsaid_in};
use crate::making::agent::names::{is_name, named_by, names};
use crate::making::chance::hash_of;
use crate::making::js::{num, text};
use crate::making::options::before;
use crate::making::poster::tests::{THEMES, compare, print_of, theme_in};
use crate::making::seen::seen_of;
use crate::making::theme::{Seen, Theme, plain, with_style};
use glint_model::num::saturating_usize;
use serde_json::{Value as Json, json};

const GOLD: &str = include_str!("../../gold/agent_window.txt");

fn view_in(said: &Json) -> View {
    match said.as_str() {
        Some("window") => View::Window,
        Some("tiles") => View::Tiles,
        Some("head") => View::Head,
        Some("narrow") => View::Narrow,
        Some("icons") => View::Icons,
        _ => panic!("no view: {said}"),
    }
}

/// A picture as a list has it: how long it is and its number, how large it is, and what is hinted at.
fn seen_as(shown: &super::Shown) -> Json {
    let [long, hash] = [0, 1].map(|nth| print_of(&shown.svg)[nth].clone());
    json!([long, hash, num(shown.wide), num(shown.high), shown.hinted])
}

fn sides_of(theme: &Theme) -> Sides {
    Sides {
        light: seen_of(theme, false),
        dark: seen_of(theme, true),
    }
}

/// The window without its words, and what is said of these.
fn unsaid_as(theme: &Theme, is_dark: bool, is_narrow: bool) -> Json {
    let shown = unsaid_in(theme, is_dark, &seen_of(theme, is_dark), is_narrow);
    let said = shown.words.iter().map(|one| {
        let super::Written {
            text: words,
            part,
            room,
            color,
            size,
            weight,
        } = &one.written;
        let room = [room.x, room.y, room.wide, room.high].map(text).join("|");
        let [size, weight] = [*size, *weight].map(text);
        format!("{words}|{part}|{room}|{color}|{size}|{weight}|{}", one.is_quiet)
    });
    let said: Vec<String> = said.collect();
    let print = print_of(&shown.svg);
    let head = shown.head;
    json!([
        print[0],
        print[1],
        num(shown.wide),
        num(shown.high),
        said.len(),
        hash_of(&said.join("\n")),
        num(head.x),
        num(head.y),
        num(head.wide),
        num(head.high)
    ])
}

/// The lines of the list that have one of these tags.
fn lines_of(tags: &[&str]) -> String {
    let lines = GOLD
        .lines()
        .filter(|line| line.split_once('\t').is_some_and(|(tag, _)| tags.contains(&tag)));
    lines.collect::<Vec<_>>().join("\n")
}

#[test]
fn what_a_name_stands_for_is_what_it_is_in_the_script() {
    let _before = before::go_back();
    compare(&lines_of(&["names", "named"]), |tag, asked| {
        if tag == "names" {
            return json!([names().len(), hash_of(&names().join(","))]);
        }
        let name = asked.as_str().expect("a name");
        let named = named_by(name);
        json!([named.used.name(), named.base, named.side, named.kind, is_name(name)])
    });
}

fn view_of(asked: &Json) -> Json {
    let (theme, is_dark) = theme_in(asked);
    let seen = seen_of(theme, is_dark);
    seen_as(&shown_in(theme, is_dark, &seen, view_in(&asked[2])))
}

#[test]
fn windows_are_what_the_script_drew() {
    compare(&lines_of(&["view"]), |_, asked| view_of(asked));
}

#[test]
fn windows_without_their_words_are_what_the_script_drew() {
    compare(&lines_of(&["unsaid"]), |_, asked| {
        let (theme, is_dark) = theme_in(asked);
        unsaid_as(theme, is_dark, asked[2] == true)
    });
}

#[test]
fn colors_that_a_window_moves_are_the_same() {
    compare(&lines_of(&["moved"]), |_, asked| {
        let (theme, is_dark) = theme_in(asked);
        json!(moved_on(theme, is_dark, &seen_of(theme, is_dark)))
    });
}

/// Several looks beside each other, each on the side that its place in the list says.
fn sheet_with(asked: &Json) -> Json {
    let all = asked.as_array().expect("a list").iter();
    let looks: Vec<(&Theme, bool, Seen)> = all
        .map(|at| {
            let at = saturating_usize(at.as_f64().expect("a place"));
            let is_dark = at % 2 == 1;
            (&THEMES[at], is_dark, seen_of(&THEMES[at], is_dark))
        })
        .collect();
    let looks: Vec<OnSide> = looks
        .iter()
        .map(|(theme, is_dark, seen)| OnSide {
            theme,
            is_dark: *is_dark,
            seen,
        })
        .collect();
    seen_as(&sheet_of(&looks))
}

#[test]
fn drawings_sheets_and_whole_windows_are_the_same() {
    compare(&lines_of(&["drawing", "sheet", "whole"]), |tag, asked| match tag {
        "drawing" => {
            let theme = &THEMES[saturating_usize(asked[0].as_f64().expect("a place"))];
            let name = asked[1].as_str().expect("a name");
            seen_as(&drawing_in(theme, &sides_of(theme), name, &named_by(name)))
        }
        "sheet" => sheet_with(asked),
        _ => {
            let (theme, is_dark) = theme_in(asked);
            let view = if is_dark { View::Head } else { View::Window };
            json!(shown_in(theme, is_dark, &seen_of(theme, is_dark), view).svg)
        }
    });
}

#[test]
fn the_icons_of_a_theme_have_a_row_for_what_it_has_drawn_beside_them() {
    let high = |drawings: Json| {
        let theme = with_style(&plain("Own"), [("drawings", Some(drawings))]);
        let shown = shown_in(&theme, false, &seen_of(&theme, false), View::Icons);
        (shown.high, shown.svg)
    };
    let svg = |color: &str| format!("<svg viewBox='0 0 48 48'><path d='M8 8h32v32z' fill='{color}'/></svg>");
    let (usual, _) = high(json!({ "folder": svg("#ff8800") }));
    let half = json!({ "folder-back": svg("#ff8800") });
    assert_eq!(text(high(half).0), text(usual), "one half is no open folder");
    let own = json!({
        "folder-back": svg("#ff8800"), "folder-front": svg("#ffaa22"), "ext-rs": svg("#aa3311"),
        "ext-rs-dark": svg("#ffffff"), "btn-close": svg("@text"),
    });
    let (more, drawn) = high(own);
    assert!(more > usual);
    for color in ["#ffaa22", "#aa3311"] {
        assert!(drawn.contains(color), "{color}");
    }
    assert!(!drawn.contains("#ffffff\" d=\"M8"), "the dark's is for the dark");
}
