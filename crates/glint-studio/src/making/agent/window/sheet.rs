//! What the files of a window are on: the sheet with its shadow and its line, what is stuck on it, and the tabs over it.

use super::air::weather_in;
use super::bars::head_fill;
use super::behind::{ground_in, pattern_in, scene_in};
use super::frame::Frame;
use super::frames::frame_at;
use super::glass::{Part, glass_in, is_glass};
use super::layout::{Layout, Words, behind_head, row_of, sheet_round, weights_of, write_at};
use super::light::light_in;
use super::pictures::{folder_at, place_at, sized_sign_at};
use super::shapes::{LIES, fill_with, marked_in};
use super::stickers::stuck_in;
use super::tones::{Paint, Tone, seen_in, toward};
use crate::making::poster::carved::{has_numbers, line_at_tab, tab_shape};
use crate::making::poster::cut::{Line, Tab, along_way, boxed, is_plain, ruled, sheet_way, way_round};
use crate::making::poster::drawings::drawing_for;
use crate::making::poster::look::{
    ANY, Corners, Look, Room, clipped, filled, has_rows, is_on_cards, laid, look_of_tabs, n, path, rect, round_of,
};
use crate::making::poster::still::{backdrop_paint, specks_on};

/// How wide a tab is.
pub const TAB: f64 = 200.0;

/// All that is behind the parts of a window. The scene isn't, where the head has it.
#[must_use]
pub fn back_in(frame: &Frame) -> String {
    let look = &frame.look;
    let window = &frame.tones.window;
    let has_own = drawing_for(look, "head").is_some_and(|own| !own.is_empty());
    let is_in_head = behind_head(look) == "scene" && !has_own;
    let all = Room {
        x: 0.0,
        y: 0.0,
        wide: frame.wide,
        high: frame.high,
    };
    let mut drawn = ground_in(frame);
    drawn += &light_in(frame);
    if let Some(paint) = backdrop_paint(look, frame.wide, frame.high) {
        frame.hint("the picture behind the window, which moves (here it stands still)");
        drawn += &rect(0.0, 0.0, frame.wide, frame.high, 0.0, &paint);
    }
    if !is_in_head {
        drawn += &scene_in(frame, window, all, 1.0, None);
    }
    drawn += &pattern_in(frame, window, 1.0);
    drawn += &weather_in(frame, window, 1.0);
    drawn += &specks_on(look, "window", all, 1.0);
    drawn
}

/// What lies on the window as a card that one sees through: its shadow, the window once more over that, as no shadow is
/// seen through a card, and what it is filled with. The way round it is another where a tab is a part of it.
#[must_use]
pub fn card_in(frame: &Frame, id: &str, room: Room, corners: Corners, paint: &Paint, way: Option<&str>) -> String {
    let look = &frame.look;
    let own = way_round(look, "Sheet", room, corners);
    let way = way.unwrap_or(&own);
    let depth = look.chosen("depth");
    if depth == "none" {
        return path(way, &fill_with(paint));
    }
    let under = &frame.tones.window.round;
    let shadow = laid(look, "Sheet", room, corners[0], &filled(under, 1.0), &LIES);
    // A hard shadow would be seen as a thing of its own, so there a card lets nothing through.
    if depth == "hard" {
        return [shadow, path(way, &filled(&toward(under, &paint.0, paint.1), 1.0))].concat();
    }
    let ground = clipped(look, &format!("{id}-ground"), &own, &back_in(frame));
    [shadow, ground, path(way, &fill_with(paint))].concat()
}

/// The sheet, with what is seen through it of the pattern and the weather, which is its `air`.
#[must_use]
pub fn sheet_in(frame: &Frame, layout: &Layout, air: &str) -> String {
    let look = &frame.look;
    let Layout {
        sheet, corners, tabs, ..
    } = *layout;
    let tone = &frame.tones.files;
    let round = sheet_round(look);
    let from = (tabs.0 + if round > 0.0 { round + 4.0 } else { 0.0 }).max(sheet.x + corners[0]);
    let kind = look.chosen("tabs");
    let is_part = kind == "folder";
    let joins = is_part.then(|| at_head(frame));
    let row = if is_part || kind == "top" {
        let row = Row {
            x: if is_part { from } else { tabs.0 + 6.0 },
            y: tabs.1,
            on: &frame.tones.window,
            joins,
        };
        tabs_in(frame, &row)
    } else {
        String::new()
    };
    let stuck = stuck_in(frame, "files", sheet, tone);
    if look.chosen("sheet") == "open" {
        return [stuck, row].concat();
    }
    let is_card = is_on_cards(look);
    let tab = is_part.then(|| Tab {
        x: from,
        right: from + TAB,
        y: tabs.1,
        round: tab_round(frame),
    });
    // One that is a part of the window goes on past the window's edges, where it has no line.
    let more = if is_card { 0.0 } else { 4.0 };
    let room = Room {
        x: if sheet.x == 0.0 { -more } else { sheet.x },
        y: sheet.y,
        wide: sheet.wide + more,
        high: sheet.high + more,
    };
    // What is behind the window is seen through glass, so it isn't drawn on it again. It has an edge of its own too.
    if is_glass(look, Part::Sheet) {
        let own = seen_in(tone, &tone.sheet);
        let edge = frame_at(look, tone, "sheet", sheet).unwrap_or_default();
        return [
            glass_in(frame, Part::Sheet, room, corners, &own, true),
            stuck,
            edge,
            row,
        ]
        .concat();
    }
    let way = sheet_way(look, room, corners, tab);
    let ground = if is_card {
        card_in(frame, "sheet", sheet, corners, &tone.sheet, Some(&way))
    } else {
        path(&way, &fill_with(&tone.sheet))
    };
    let mut drawn = ground;
    drawn += &clipped(look, "sheet", &way_round(look, "Sheet", sheet, corners), air);
    drawn += &stuck;
    let (ink, plain) = &tone.line;
    if let Some(own) = frame_at(look, tone, "sheet", sheet) {
        drawn += &own;
    } else if *plain > 0.0 {
        // Rows over it have a line at their foot.
        let has_foot = has_rows(look) && !is_card;
        let roundest = corners.into_iter().fold(0.0, f64::max);
        let is_plain = is_plain(look, "Sheet", room.wide.min(room.high), roundest);
        drawn += &if has_foot {
            let x = if sheet.x > 0.0 { sheet.x } else { sheet.wide };
            let foot = format!("M{} {}v{}", n(x), n(sheet.y), n(sheet.high));
            path(&foot, &outline(look, ink, *plain))
        } else if tab.is_some() || is_plain {
            path(&way, &outline(look, ink, *plain))
        } else {
            let line = Line {
                color: ink,
                much: *plain,
                wide: 1.0,
            };
            ruled(look, "Sheet", room, corners, line)
        };
    }
    drawn += &row;
    drawn
}

/// A line along a way, so plain, in the style of the look.
#[must_use]
pub fn outline(look: &Look, ink: &str, plain: f64) -> String {
    let more = along_way(look);
    format!(r#"fill="none" stroke="{ink}" stroke-opacity="{}"{more}"#, n(plain))
}

/// What a tab goes on into that is a part of the sheet: the colors at the head of that, and what it is filled with there.
fn at_head(frame: &Frame) -> Joined<'_> {
    let fill = head_fill(frame);
    let head = frame.tones.head.as_ref().filter(|head| fill == head.round);
    Joined {
        tone: head.unwrap_or(&frame.tones.files),
        fill: Some(fill),
    }
}

/// How round a tab is that is a part of what is under it.
#[must_use]
pub fn tab_round(frame: &Frame) -> f64 {
    round_of(&frame.look, "Tabs", 8.0, ANY).min(row_of(&frame.look, 30.0) / 2.0)
}

/// What the open tab is a part of: its colors, and what it is filled with if that isn't what the way round it is.
#[derive(Debug, Clone)]
pub struct Joined<'frame> {
    /// The colors.
    pub tone: &'frame Tone,
    /// What it is filled with.
    pub fill: Option<String>,
}

/// A row of tabs: where it begins, what it is on, and what the open one is a part of, if it is of something.
#[derive(Debug, Clone)]
pub struct Row<'frame> {
    /// Its start.
    pub x: f64,
    /// Its head.
    pub y: f64,
    /// What it is on.
    pub on: &'frame Tone,
    /// What the open one is a part of.
    pub joins: Option<Joined<'frame>>,
}

/// The tabs in a row over the files, or in the title bar.
#[must_use]
pub fn tabs_in(frame: &Frame, row: &Row) -> String {
    let look = &frame.look;
    let Row { x, y, on, ref joins } = *row;
    let own = look_of_tabs(look);
    let marks = own.chosen("marks");
    let mark = &frame.tones.mark;
    let ground = &frame.tones.files.ground;
    let tall = row_of(look, 30.0);
    let inside = match joins {
        Some(joins) => joins.tone,
        None if marks == "solid" => mark,
        None => on,
    };
    let room = Room {
        x: x + 1.0,
        y,
        wide: TAB - 2.0,
        high: tall,
    };
    let round = round_of(look, "Tabs", 6.0, ANY);
    let open = match joins {
        Some(joins) => match joins.fill.as_ref().filter(|fill| *fill != ground) {
            Some(fill) => {
                let room = Room {
                    x: x + 0.5,
                    y: y + 0.5,
                    wide: TAB - 1.0,
                    high: tall + 2.0,
                };
                boxed(look, "Tabs", room, tab_round(frame), &filled(fill, 1.0))
            }
            None => String::new(),
        },
        None if marks == "fill" && is_glass(look, Part::Field) => {
            let own = seen_in(on, &on.glass);
            glass_in(frame, Part::Field, room, [round; 4], &own, on.id == "window")
        }
        None if has_numbers(look) => line_at_tab(room, true, &on.accent),
        None => {
            let shape = tab_shape(look, room, round, true);
            marked_in(&own, shape, room, [on, mark], &on.open, true)
        }
    };
    let [_, medium, _] = weights_of(look);
    let (middle, next) = (y + tall / 2.0, x + TAB);
    let named = Words {
        weight: Some(medium),
        ..Words::of(&inside.text)
    };
    let number = |text: &str, x: f64| {
        let words = Words {
            font: look.word("codeFont").or(Some("Cascadia Mono")),
            ..Words::small(&on.quiet)
        };
        write_at(frame, text, x, middle, words)
    };
    let (numbers, after) = if has_numbers(look) {
        ([number("01", x + 35.0), number("02", next + 35.0)].concat(), 22.0)
    } else {
        (String::new(), 0.0)
    };
    [
        open,
        numbers,
        folder_at(frame, inside, x + 11.0, middle - 9.0, 18.0, "folder"),
        write_at(frame, "Studio", x + 35.0 + after, middle, named),
        sized_sign_at(frame, "x", [next - 16.0, middle], &inside.quiet, 12.0, 1.0),
        place_at(frame, on, next + 11.0, middle - 9.0, 18.0, "downloads", None),
        write_at(frame, "Downloads", next + 35.0 + after, middle, Words::of(&on.quiet)),
        sized_sign_at(frame, "plus", [next + TAB + 14.0, middle], &on.quiet, 14.0, 1.0),
    ]
    .concat()
}
