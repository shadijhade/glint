//! The toolbar of a window, and the words at its foot.

use super::frame::Frame;
use super::frames::frame_at;
use super::glass::{ON_GLASS, Part, glass_in, is_glass};
use super::layout::{Layout, Words, behind_head, sheet_round, wide_in, write_at};
use super::pictures::{sign_at, sized_sign_at};
use super::shapes::{FLOATS, line_at, line_round};
use super::tones::{Tone, has_bar};
use crate::making::color::mixed;
use crate::making::poster::cut::{ANYTHING, boxed, way_round};
use crate::making::poster::look::{ANY, Room, card, filled, is_bar_in_rows, laid, painted, path, round_of};
use crate::making::poster::words::At;
use glint_model::num::nearest_f64;
use serde_json::Value as Json;

// ------------------------------------------------------------------------------------------------------- Toolbar

/// A button: the part of the toolbar that a theme can leave it out with, its signs, its word, and its group.
struct Button {
    part: &'static str,
    signs: &'static [&'static str],
    word: &'static str,
    /// Whether it opens more.
    opens: bool,
    group: u32,
    /// It stays only while there is so much room.
    least: f64,
}

const fn plain(part: &'static str, signs: &'static [&'static str], group: u32) -> Button {
    Button {
        part,
        signs,
        word: "",
        opens: false,
        group,
        least: 0.0,
    }
}

const fn worded(part: &'static str, signs: &'static [&'static str], word: &'static str, group: u32) -> Button {
    Button {
        word,
        opens: true,
        ..plain(part, signs, group)
    }
}

const BUTTONS: [Button; 9] = [
    worded("new", &["folder-plus"], "New folder", 0),
    plain("edits", &["scissors"], 1),
    plain("edits", &["copy"], 1),
    plain("paste", &["clipboard-paste"], 1),
    plain("edits", &["pen-line"], 1),
    plain("edits", &["trash"], 1),
    worded("tools", &["wrench"], "Tools", 2),
    Button {
        least: 620.0,
        ..plain("views", &["list", "layout-grid", "columns-3"], 3)
    },
    worded("menu", &["sliders-horizontal"], "View", 4),
];

/// How the toolbar is laid out: the colors of what is round it and its own, its buttons, and where they are.
struct Plan<'frame> {
    around: &'frame Tone,
    tone: &'frame Tone,
    is_own: bool,
    is_worded: bool,
    shown: Vec<&'static Button>,
    left: f64,
    wide: f64,
    middle: f64,
}

/// How wide a button is.
fn wide_one(frame: &Frame, one: &Button, is_worded: bool) -> f64 {
    if one.signs.len() > 1 {
        nearest_f64(one.signs.len()) * 24.0 + 6.0
    } else if !one.word.is_empty() && is_worded {
        44.0 + wide_in(&frame.look, one.word, 14.0, None) + if one.opens { 22.0 } else { 0.0 }
    } else if one.opens {
        52.0
    } else {
        32.0
    }
}

/// How far a button is from the one before it.
fn between(shown: &[&Button], nth: usize) -> f64 {
    let before = nth.checked_sub(1).and_then(|before| shown.get(before));
    match (before, shown.get(nth)) {
        (Some(before), Some(one)) if before.group == one.group => 2.0,
        (Some(_), Some(_)) => 11.0,
        _ => 0.0,
    }
}

fn plan_of(frame: &Frame, bar: Room) -> Plan<'_> {
    let Frame { look, tones, .. } = frame;
    let is_apart = look.chosen("sheet") == "islands";
    let around = if is_apart { &tones.window } else { &tones.files };
    let is_own = has_bar(tones);
    let is_flat = look.chosen("barShape") == "flat";
    // In the rows under a title bar it is on what they are on.
    let tone = if is_own {
        &tones.bar
    } else if is_flat && !is_bar_in_rows(look) {
        around
    } else {
        &tones.files
    };
    let is_worded = look.chosen("barWords") != "icons";
    let hides = |part: &str| match look.style.get("barHides") {
        Some(Json::Array(all)) => all.iter().any(|one| one == part),
        Some(one) => one == part,
        None => false,
    };
    let shown: Vec<&Button> = BUTTONS
        .iter()
        .filter(|one| !hides(one.part) && bar.wide >= one.least)
        .collect();
    let all = shown.iter().enumerate().fold(0.0, |sum, (nth, one)| {
        sum + between(&shown, nth) + wide_one(frame, one, is_worded)
    });
    let wide = 14.0 + all;
    let left = match look.chosen("barAlign") {
        "start" => bar.x + 8.0,
        "end" => bar.x + bar.wide - 8.0 - wide,
        _ => bar.x + (bar.wide - wide) / 2.0,
    };
    Plan {
        around,
        tone,
        is_own,
        is_worded,
        shown,
        left,
        wide,
        middle: bar.y + bar.high / 2.0,
    }
}

/// What the buttons are on.
fn ground_in(frame: &Frame, layout: &Layout, plan: &Plan) -> String {
    let Frame { look, tones, .. } = frame;
    let Layout {
        bar, sheet, corners, ..
    } = *layout;
    let Plan { tone, is_own, .. } = *plan;
    let fill = if is_own { &tone.fill } else { &tone.panel };
    let shape = look.chosen("barShape");
    let is_apart = look.chosen("sheet") == "islands";
    let is_in_rows = is_bar_in_rows(look);
    let glass = |room: Room, round: f64| {
        let own = if is_own { &tones.bar.round } else { &tone.panel };
        let is_on_window = is_apart || look.chosen("sheet") == "open";
        is_glass(look, Part::Bar).then(|| {
            let glass = glass_in(frame, Part::Bar, room, [round; 4], own, is_on_window);
            [glass, frame_at(look, tone, "bar", room).unwrap_or_default()].concat()
        })
    };
    let island = Room {
        x: plan.left,
        y: plan.middle - 20.0,
        wide: plan.wide,
        high: 40.0,
    };
    let round = round_of(look, "Bar", 10.0, ANY).min(20.0);
    if shape == "strip" && is_in_rows {
        return String::new();
    }
    if shape == "strip" && is_apart {
        let round = sheet_round(look);
        return glass(bar, round).unwrap_or_else(|| {
            let paint = painted(look, fill, 1.0);
            match frame_at(look, tone, "bar", bar) {
                Some(own) => [laid(look, "Bar", bar, round, &paint, &FLOATS), own].concat(),
                None => card(look, "Bar", bar, round, &paint, &FLOATS),
            }
        });
    }
    if shape == "strip" {
        let is_top = look.chosen("bar") == "top";
        let [first, second, third, fourth] = corners;
        let much = if is_glass(look, Part::Sheet) { ON_GLASS } else { 1.0 };
        let (own, y) = if is_top {
            ([first, second, 0.0, 0.0], bar.y + bar.high - 1.0)
        } else {
            ([0.0, 0.0, third, fourth], bar.y)
        };
        let strip = path(&way_round(look, "Bar", bar, own), &painted(look, fill, much));
        let line = frame_at(look, tone, "bar", bar);
        let line = line.unwrap_or_else(|| line_at(bar.x, y, sheet.wide, 1.0, &tone.line));
        return [strip, line].concat();
    }
    if shape != "flat" {
        return glass(island, round).unwrap_or_else(|| {
            let paint = painted(look, fill, 1.0);
            match frame_at(look, tone, "bar", island) {
                Some(own) => [laid(look, "Bar", island, round, &paint, &FLOATS), own].concat(),
                None => [
                    card(look, "Bar", island, round, &paint, &FLOATS),
                    line_round(look, "Bar", island, round, &tone.line),
                ]
                .concat(),
            }
        });
    }
    if is_own {
        boxed(look, "Bar", island, round, &painted(look, fill, 1.0))
    } else {
        String::new()
    }
}

/// The toolbar at its edge of the sheet, and the words at the foot of the window.
#[must_use]
pub fn toolbar_in(frame: &Frame, layout: &Layout, is_tiled: bool) -> String {
    let look = &frame.look;
    let sheet = layout.sheet;
    let plan = plan_of(frame, layout.bar);
    let mut drawn = ground_in(frame, layout, &plan);
    let Plan {
        around,
        tone,
        is_worded,
        shown,
        left,
        wide,
        middle,
        ..
    } = plan;
    let mut x = left + 7.0;
    for (nth, one) in shown.iter().enumerate() {
        let off = between(&shown, nth);
        x += off;
        if off > 2.0 {
            drawn += &line_at(x - 6.0, middle - 10.0, 1.0, 20.0, &tone.border);
        }
        let spot = [x, middle, wide_one(frame, one, is_worded)];
        drawn += &button_in(frame, tone, one, spot, is_worded, usize::from(is_tiled));
        x += wide_one(frame, one, is_worded);
    }
    let is_beside = look.chosen("bar") != "top";
    let align = look.chosen("barAlign");
    let start = if is_beside && align == "start" {
        left + wide
    } else {
        sheet.x
    };
    let end = if is_beside && align == "end" {
        left
    } else {
        sheet.x + sheet.wide
    };
    let taken = if is_beside && align == "center" { wide } else { 0.0 };
    let is_strip = look.chosen("barShape") == "strip";
    let on = if is_beside && is_strip { tone } else { around };
    drawn += &words_in(frame, on, [start, end], layout.words, taken);
    drawn
}

/// A button: its start, its middle and how wide it is. Of the ways to show the files the one numbered `view` is on.
fn button_in(frame: &Frame, tone: &Tone, one: &Button, [x, y, wide]: [f64; 3], is_worded: bool, view: usize) -> String {
    let look = &frame.look;
    let Button {
        part,
        signs,
        word,
        opens,
        ..
    } = *one;
    if signs.len() > 1 {
        let round = |usual: f64| round_of(look, "Bar", usual, ANY);
        let ground = filled(&tone.text, 0.06);
        let chosen = x + 2.0 + nearest_f64(view) * 24.0;
        let room = |x: f64, wide: f64, high: f64| Room {
            x,
            y: y - high / 2.0,
            wide,
            high,
        };
        let mut drawn = boxed(look, ANYTHING, room(x, wide, 28.0), round(6.0), &ground);
        let paint = filled(&tone.accent, 0.16);
        drawn += &boxed(look, ANYTHING, room(chosen, 26.0, 24.0), round(5.0), &paint);
        for (nth, name) in signs.iter().enumerate() {
            let color = if nth == view { &tone.accent } else { &tone.quiet };
            let at = [x + 15.0 + nearest_f64(nth) * 24.0, y];
            drawn += &sized_sign_at(frame, name, at, color, 14.0, 1.0);
        }
        return drawn;
    }
    let is_quiet = part == "edits" || part == "paste";
    let has_more = !word.is_empty() || opens;
    let color = if is_quiet { &tone.quiet } else { &tone.text };
    let at = x + if has_more { 18.0 } else { 16.0 };
    let mut drawn = String::new();
    for name in signs {
        drawn += &sign_at(frame, name, at, y, color);
    }
    if !word.is_empty() && is_worded {
        drawn += &write_at(frame, word, x + 34.0, y, Words::of(&tone.text));
    }
    if opens {
        drawn += &sized_sign_at(frame, "chevron-down", [x + wide - 14.0, y], &tone.text, 12.0, 0.7);
    }
    drawn
}

/// What the foot of the window says: what is there at its start, and how fast it was there at its end.
fn words_in(frame: &Frame, tone: &Tone, [start, end]: [f64; 2], y: f64, taken: f64) -> String {
    let side = (end - start - taken) / 2.0 - 24.0;
    if side < 56.0 {
        return String::new();
    }
    let quiet = Words {
        room: Some(side),
        ..Words::small(&tone.quiet)
    };
    let time = "shown in 96 ms";
    let is_timed = side >= 128.0;
    let said = if side >= 240.0 {
        "11 items · 1 selected item · 4.6 MB"
    } else {
        "11 items"
    };
    let long = if is_timed {
        wide_in(&frame.look, time, 12.0, None) + 4.0
    } else {
        0.0
    };
    let mut drawn = write_at(frame, said, start + 16.0, y, quiet);
    drawn += &sized_sign_at(frame, "zap", [end - 22.0 - long, y], &tone.quiet, 12.0, 1.0);
    if is_timed {
        let at = At::Right;
        drawn += &write_at(frame, time, end - 16.0, y, Words { at, ..quiet });
    }
    drawn
}

/// What color a folder's tab goes on with at the head of the sheet.
#[must_use]
pub fn head_fill(frame: &Frame) -> String {
    let Frame { look, tones, .. } = frame;
    let is_strip = look.chosen("bar") == "top" && look.chosen("barShape") == "strip";
    if is_strip && look.chosen("sheet") != "islands" {
        return tones.bar.round.clone();
    }
    let cover = if look.chosen("head") == "hidden" {
        "none"
    } else {
        behind_head(look)
    };
    match (&tones.head, cover) {
        (Some(head), "block" | "scene") => head.round.clone(),
        (_, "wash") => mixed(&tones.files.ground, &tones.files.accent, 0.2),
        _ => tones.files.ground.clone(),
    }
}
