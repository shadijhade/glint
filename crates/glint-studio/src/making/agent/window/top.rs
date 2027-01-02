//! What is over the sidebar and the files: the title bar, and where that has the tabs in it, the rows under it that go
//! from one side of the window to the other.

use super::frame::Frame;
use super::frames::{edge_at, frame_at};
use super::glass::{Part, glass_in, is_glass};
use super::hues::told_on;
use super::layout::{
    ADDRESS, BEFORE_TABS, Layout, RAIL, Words, part_of, pill_of, row_of, sheet_round, weights_of, wide_in, write_at,
};
use super::pictures::{button_at, sign_at, sized_sign_at};
use super::shapes::{LIES, fill_with, line_at};
use super::sheet::{Joined, Row, TAB, outline, tab_round, tabs_in};
use super::stickers::{Spot, motif_at, motif_of, wide_of_motif};
use super::tones::{Tone, has_bar, seen_in};
use crate::making::poster::carved::{before_folder, between_folders, has_rail_card, joins_tabs, under_a_folder};
use crate::making::poster::cut::{Tab, boxed, sheet_way};
use crate::making::poster::look::{
    ANY, Room, disc, filled, has_rows, is_bar_in_rows, is_on_cards, laid, lined, n, painted, path, rect, round_of,
};

/// How large the window's sign is.
const SIGN: f64 = 20.0;

/// The title bar: the theme's mark, the buttons of the window, and between them the address or the tabs.
#[must_use]
pub fn title_in(frame: &Frame, layout: &Layout) -> String {
    let Frame { look, tones, wide, .. } = frame;
    let title = &tones.title;
    let high = layout.top.title;
    let is_left = look.chosen("sidebar") != "end";
    let is_apart = title.id != "window";
    // What is over the sidebar's own color goes with that, while the title bar has none and nothing is between them.
    let is_whole = is_apart || has_rows(look) || has_rail_card(look);
    let over = |is_on_rail: bool| if is_on_rail && !is_whole { &tones.rail } else { title };
    let mut drawn = String::new();
    if is_apart {
        drawn += &rect(0.0, 0.0, *wide, high, 0.0, &painted(look, &title.fill, 1.0));
    }
    drawn += &mark_in(frame, over(is_left), high / 2.0);
    drawn += &buttons_in(frame, over(!is_left), high / 2.0);
    drawn += &if let Some(rows) = layout.top.rows {
        rows_in(frame, high, rows)
    } else {
        let start = if is_left { RAIL + 15.0 } else { 143.0 };
        address_in(frame, title, [start, wide - 109.0], high / 2.0)
    };
    drawn
}

/// The rows under a title bar that has the tabs in it: what they are on, the tabs over it, and the address.
fn rows_in(frame: &Frame, title: f64, rows: Room) -> String {
    let Frame { look, tones, .. } = frame;
    // They have the colors of the toolbar where that is a strip of them.
    let is_strip = is_bar_in_rows(look) && look.chosen("barShape") == "strip";
    let tone = if is_strip { &tones.bar } else { &tones.files };
    let tall = row_of(look, 30.0);
    let is_joined = has_rows(look) && joins_tabs(look);
    let row = Row {
        x: BEFORE_TABS,
        y: if is_joined { title - tall } else { (title - tall) / 2.0 },
        on: &tones.title,
        joins: is_joined.then_some(Joined { tone, fill: None }),
    };
    let ground = if has_rows(look) {
        ground_of(frame, rows, tone, is_strip)
    } else {
        String::new()
    };
    let tabs = part_of(frame, "the tabs", || tabs_in(frame, &row));
    let ends = [rows.x + 24.0, rows.x + rows.wide - 8.0];
    let middle = rows.y + ADDRESS / 2.0;
    let address = part_of(frame, "the address", || address_in(frame, tone, ends, middle));
    [ground, tabs, address].concat()
}

/// What the rows are on, of which the open tab is a part: a card where the files are on one, or else a strip.
fn ground_of(frame: &Frame, rows: Room, tone: &Tone, is_strip: bool) -> String {
    let Frame { look, tones, .. } = frame;
    let is_card = is_on_cards(look);
    let round = if is_card { sheet_round(look) } else { 0.0 };
    let paint = if is_strip && has_bar(tones) {
        painted(look, &tone.fill, 1.0)
    } else if is_strip && !is_card {
        filled(&tone.panel, 1.0)
    } else {
        fill_with(&tone.sheet)
    };
    // From one side of the window to the other they have no line at their ends.
    let room = if is_card {
        rows
    } else {
        Room {
            x: -2.0,
            wide: rows.wide + 4.0,
            ..rows
        }
    };
    let tab = Tab {
        x: BEFORE_TABS,
        right: BEFORE_TABS + TAB,
        y: rows.y - row_of(look, 30.0),
        round: tab_round(frame),
    };
    let way = sheet_way(look, room, [round; 4], joins_tabs(look).then_some(tab));
    let mut drawn = String::new();
    if is_card {
        drawn += &laid(look, "Sheet", rows, round, &filled(&tones.window.round, 1.0), &LIES);
    }
    drawn += &path(&way, &paint);
    let (ink, plain) = &tone.line;
    if *plain > 0.0 {
        drawn += &path(&way, &outline(look, ink, *plain));
    }
    drawn
}

/// What stands for the window at its corner: Glint's folder, or what the theme has in its place.
fn mark_in(frame: &Frame, tone: &Tone, y: f64) -> String {
    let x = 18.0;
    let Some(motif) = motif_of(frame.look.chosen("emblem")) else {
        return logo(x, y - SIGN / 2.0);
    };
    let wide = SIGN.max(wide_of_motif(frame, &motif, SIGN));
    let spot = Spot {
        x: x + wide / 2.0,
        y,
        high: SIGN,
        color: &tone.accent,
    };
    motif_at(frame, tone, &motif, &spot)
}

/// Glint's own mark: a folder with a glint on its corner.
fn logo(x: f64, y: f64) -> String {
    let at = format!(r#"<g transform="translate({} {}) scale(.0195)">"#, n(x), n(y));
    let drawn = concat!(
        r#"<path d="M176 168H366C398 168 420 180 440 202L486 252H848Q928 252 928 332V776H96V248Q96 168 176 168Z" "#,
        r##"fill="#e88f14"/><rect x="96" y="344" width="832" height="512" rx="80" fill="#ffc53e"/>"##,
        r#"<path d="M764 76C790 215 839 264 976 290C839 316 790 365 764 504C738 365 689 316 552 290C689 264 738 215 "#,
        r##"764 76Z" fill="#ec4899"/></g>"##,
    );
    [at.as_str(), drawn].concat()
}

/// The ways back and forth, and up to the end the path to the folder with what searches in it: in a box, on a line, or
/// with nothing round them. All of it is written in the colors of `tone`, in a row round the line `middle`.
fn address_in(frame: &Frame, tone: &Tone, [start, end]: [f64; 2], middle: f64) -> String {
    let look = &frame.look;
    let address = look.chosen("address");
    let mut drawn = String::new();
    for (name, off, much) in [
        ("arrow-left", 0.0, 1.0),
        ("arrow-right", 32.0, 0.4),
        ("arrow-up", 64.0, 1.0),
        ("rotate-cw", 96.0, 1.0),
    ] {
        drawn += &sized_sign_at(frame, name, [start + off, middle], &tone.text, 16.0, much);
    }
    let from = start + 118.0;
    let (steps, after) = steps_in(frame, tone, from + 19.0, middle);
    let room = Room {
        x: from,
        y: middle - 17.0,
        wide: end - from,
        high: 34.0,
    };
    match address {
        "box" | "pill" => {
            let round = if address == "pill" {
                pill_of(look, "Controls")
            } else {
                round_of(look, "Controls", 8.0, ANY)
            };
            drawn += &field_in(frame, tone, room, round);
        }
        "line" => drawn += &rect(from, middle + 16.0, room.wide, 1.0, 0.0, &fill_with(&tone.field)),
        _ => {}
    }
    drawn += &steps;
    let search = (after + 40.0).max(from + (end - from) * 0.66);
    let words = Words {
        room: Some(end - search - 40.0),
        ..Words::of(&tone.quiet)
    };
    drawn += &line_at(search, middle - 9.0, 1.0, 18.0, &tone.line);
    drawn += &sign_at(frame, "search", search + 18.0, middle, &tone.quiet);
    drawn += &write_at(frame, "Search Studio", search + 32.0, middle, words);
    drawn
}

/// The path to the folder from `x` on, and where it ends.
fn steps_in(frame: &Frame, tone: &Tone, mut x: f64, middle: f64) -> (String, f64) {
    let look = &frame.look;
    let [_, medium, _] = weights_of(look);
    let mut drawn = sign_at(frame, "monitor", x, middle, &tone.quiet);
    let arrow = |x: f64| sized_sign_at(frame, "chevron-right", [x + 24.0, middle], &tone.quiet, 12.0, 0.8);
    for (text, color, weight) in [("Drive (D:)", &tone.quiet, None), ("Studio", &tone.text, Some(medium))] {
        drawn += &before_folder(look, x + 24.0, middle, &tone.quiet, arrow(x));
        x += 38.0;
        let words = Words {
            weight,
            ..Words::of(color)
        };
        let wide = wide_in(look, text, 14.0, weight);
        let room = Room {
            x,
            y: middle - 11.0,
            wide,
            high: 22.0,
        };
        drawn += &under_a_folder(look, room, &fill_with(&tone.hover));
        drawn += &write_at(frame, text, x, middle, words);
        x += wide - 6.0;
    }
    drawn += &between_folders(look, x + 24.0, middle, &tone.quiet, arrow(x));
    (drawn, x)
}

/// The box round the address.
fn field_in(frame: &Frame, tone: &Tone, room: Room, round: f64) -> String {
    let look = &frame.look;
    if !is_glass(look, Part::Field) {
        return [
            boxed(look, "Controls", room, round, &fill_with(&tone.glass)),
            edge_at(look, tone, "field", room, round, &tone.line),
        ]
        .concat();
    }
    // It is on the window itself on no title bar with a color of its own, and in no rows under one.
    let is_on_window = if look.chosen("tabs") == "title" {
        !has_rows(look)
    } else {
        frame.tones.title.id == "window"
    };
    let own = seen_in(tone, &tone.glass);
    let glass = glass_in(frame, Part::Field, room, [round.min(17.0); 4], &own, is_on_window);
    [glass, frame_at(look, tone, "field", room).unwrap_or_default()].concat()
}

/// How large a button of the window is that the theme has drawn itself.
pub const OWN_BUTTON: f64 = 14.0;

/// The buttons of the window: Windows' signs, three dots, a line with a square and a diamond, or the theme's own
/// drawings.
fn buttons_in(frame: &Frame, tone: &Tone, middle: f64) -> String {
    let [low, large, close] = [84.8, 51.2, 17.6].map(|off| frame.wide - off);
    let way = [
        format!("M{} {}h10", n(low - 5.0), n(middle)),
        format!("M{} {}h9v9h-9z", n(large - 4.5), n(middle - 4.5)),
        format!("M{} {}l10 10m0-10l-10 10", n(close - 5.0), n(middle - 5.0)),
    ];
    let windows = |way: &str| path(way, &lined(&tone.text, 1.1, 1.0));
    match frame.look.chosen("buttons") {
        "dots" => {
            let dots = [(low, "#febc2e"), (large, "#28c840"), (close, "#ff5f57")];
            let dots = dots.map(|(x, color)| disc(x, middle, 6.5, &filled(&told_on(frame, tone, color), 1.0)));
            dots.concat()
        }
        "geometric" => {
            let way = format!(
                "M{} {}h10M{} {}h8.5v8.5h-8.5zM{} {}l5 5l-5 5l-5-5z",
                n(low - 5.0),
                n(middle),
                n(large - 4.25),
                n(middle - 4.25),
                n(close),
                n(middle - 5.0)
            );
            path(&way, &lined(&tone.text, 1.5, 1.0))
        }
        "own" => {
            let half = OWN_BUTTON / 2.0;
            let all = [("min", low), ("max", large), ("close", close)].into_iter().zip(&way);
            let all = all.map(|((which, x), way)| {
                let own = button_at(frame, tone, which, x - half, middle - half, OWN_BUTTON);
                // Windows' own stands for one that the theme hasn't drawn.
                own.unwrap_or_else(|| windows(way))
            });
            all.collect()
        }
        _ => windows(&way.concat()),
    }
}
