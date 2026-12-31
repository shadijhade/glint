//! A window of Glint in the look of a theme, drawn simply: what has the theme's colors and shapes is there, and small
//! words are bars.

use super::buttons::buttons_at;
use super::carved::{between_folders, gap_of, joins_tabs, under_a_folder};
use super::cut::{Cut, Line, boxed, cut_of, is_plain, way_round};
use super::files::{bar_fill_of, files_of, toolbar_of};
use super::folders::toned;
use super::frames::frame_round;
use super::icons::emblem;
use super::look::{
    Corners, Look, RESTS, Room, card, cornered, disc, edge_of, edge_round, filled, has_rows, ink_of, is_bar_in_rows,
    is_on_cards, lined, look_of_tabs, n, painted, path, rect, round_of,
};
use super::parts::{NAME, RAIL, TITLE, bar, mark_ink, marked_tab, named, tab_beside, tab_in, window_round};
use super::sidebar::sidebar_of;
use super::signs::{Sign, THICK, sign};
use super::stickers::stickers_on;
use super::still::{backdrop_paint, specks_on};
use super::words::wide_of;
use crate::making::color::{fill_of, mixed};
use crate::making::js;

/// How much further the window goes than what is seen of it, at its end and at its foot.
const BEYOND: f64 = 24.0;

/// How wide a tab is, how high their row, and how high those are under a title bar with the tabs in it.
const TAB: f64 = 172.0;
const TABS: f64 = 33.0;
const ADDRESS: f64 = 46.0;
const TOOLS: f64 = 42.0;

/// How large a window is, how much of its sidebar nothing lies on, and whether what is behind it is seen through it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View {
    /// How wide it is.
    pub wide: f64,
    /// How high it is.
    pub high: f64,
    /// Where something begins to lie on its sidebar, from the top.
    pub free: f64,
    /// Whether what is behind it is seen through it.
    pub is_clear: bool,
}

/// A window of which so much can be seen.
#[must_use]
pub fn window_of(look: &Look, view: View) -> String {
    let View {
        wide,
        high,
        free,
        is_clear,
    } = view;
    let all = Room {
        x: 0.0,
        y: 0.0,
        wide,
        high,
    };
    let Rooms {
        rail,
        sheet,
        tabs,
        rows,
    } = rooms_of(look, all);
    let is_after_rail = rail.x == 0.0;
    let corners = corners_of(look, is_after_rail);
    let outline = |at: f64| {
        let room = Room {
            x: at,
            y: at,
            wide: wide + BEYOND,
            high: high + BEYOND,
        };
        cornered(room, [window_round(look), 0.0, 0.0, 0.0])
    };
    let edge = edge_of(look, 1.0);
    let window = look.color("window");
    let much = if is_clear { 0.72 } else { 1.0 };
    let drawn = [
        path(&outline(0.0), &painted(look, window, much)),
        backdrop_paint(look, wide, high).map_or_else(String::new, |paint| path(&outline(0.0), &paint)),
        specks_on(look, "window", all, 1.0),
        stickers_on(look, "window", all, window, 1.0),
        sidebar_of(look, rail, free.min(high - gap_of(look))),
        title_of(look, wide, is_after_rail),
        rows.map_or_else(String::new, |rows| rows_of(look, rows)),
        sheet_of(look, sheet, corners, is_clear),
        tabs.map_or_else(String::new, |tabs| tabs_of(look, tabs)),
        files_of(look, sheet, corners),
        stickers_on(look, "top", all, window, 1.0),
        if look.chosen("film") == "scan" {
            path(&outline(0.0), &scanned(look))
        } else {
            String::new()
        },
        if edge.is_empty() {
            String::new()
        } else {
            path(&outline(0.5), &format!(r#"fill="none" {edge}"#))
        },
    ];
    drawn.concat()
}

/// Where the parts of the window are.
struct Rooms {
    rail: Room,
    sheet: Room,
    /// The row of tabs over the files. Those in the sidebar and in the title bar have none of their own.
    tabs: Option<Room>,
    /// The rows under a title bar that has the tabs in it.
    rows: Option<Room>,
}

fn rooms_of(look: &Look, window: Room) -> Rooms {
    let Room { wide, high, .. } = window;
    let is_end = look.chosen("sidebar") == "end";
    let far = if is_on_cards(look) { gap_of(look) } else { 0.0 };
    let under = ADDRESS + if is_bar_in_rows(look) { TOOLS } else { 0.0 };
    let has_tabs = look.chosen("tabs") == "title";
    let from = if has_tabs { TITLE + under + far } else { TITLE };
    let has_row = ["top", "folder"].contains(&look.chosen("tabs"));
    let row = if has_row { TABS } else { 0.0 };
    let (x, across) = (if is_end { far } else { RAIL }, wide - RAIL - far);
    Rooms {
        rail: Room {
            x: if is_end { wide - RAIL } else { 0.0 },
            y: from,
            wide: RAIL,
            high: high - from,
        },
        sheet: Room {
            x,
            y: from + row,
            wide: across,
            high: high - from - row - far,
        },
        tabs: has_row.then_some(Room {
            x,
            y: from,
            wide: across,
            high: row,
        }),
        rows: has_tabs.then_some(Room {
            x: far,
            y: TITLE,
            wide: wide - far * 2.0,
            high: under,
        }),
    }
}

/// The lines of an old screen, to paint over all of the window.
fn scanned(look: &Look) -> String {
    let dark = mixed(&fill_of(look.color("window")).from, "#000000", 0.8);
    let paint = filled(&dark, if look.is_dark { 0.42 } else { 0.07 });
    let lines = rect(0.0, 0.0, 8.0, 1.2, 0.0, &paint);
    look.defs.set(
        "scan",
        format!(r#"<pattern id="scan" width="8" height="3" patternUnits="userSpaceOnUse">{lines}</pattern>"#),
    );
    r#"fill="url(#scan)""#.to_owned()
}

// ---------------------------------------------------------------------------------------------- Title bar

/// The title bar: the theme's mark, the window's buttons, and the address between them where the tabs aren't there.
fn title_of(look: &Look, wide: f64, is_after_rail: bool) -> String {
    let title = look.color("title");
    let (ink, y) = (ink_of(look, title), TITLE / 2.0);
    let room = Room {
        x: 0.0,
        y: 0.0,
        wide: wide + BEYOND,
        high: TITLE,
    };
    let from = if is_after_rail { RAIL + 4.0 } else { 44.0 };
    [
        if title == look.color("window") {
            String::new()
        } else {
            let way = cornered(room, [window_round(look), 0.0, 0.0, 0.0]);
            path(&way, &painted(look, title, 1.0))
        },
        emblem(look, 15.0, y - 11.0, 22.0),
        if look.chosen("tabs") == "title" {
            String::new()
        } else {
            ways_of(look, from, wide - 118.0, y, &ink)
        },
        buttons_of(look, wide, y, &ink),
    ]
    .concat()
}

/// The rows under a title bar that has the tabs in it: the open tab goes on into them, unless the window is of glass.
fn rows_of(look: &Look, rows: Room) -> String {
    let Room { x, y, wide, high } = rows;
    let is_strip = is_bar_in_rows(look) && look.chosen("barShape") == "strip";
    let fill = if is_strip {
        bar_fill_of(look)
    } else {
        look.color("sheet")
    };
    let is_card = is_on_cards(look);
    let ways = |ground: &str| {
        let ink = ink_of(look, ground);
        ways_of(look, x + 2.0, x + wide - 14.0, y + ADDRESS / 2.0, &ink)
    };
    let title = look.color("title");
    if !has_rows(look) {
        let tabs = loose_tabs(look, 46.0, (TITLE - TABS) / 2.0, title);
        return [tabs, ways(look.color("window"))].concat();
    }
    let paint = painted(look, fill, 1.0);
    let tools = Room {
        x: x + 2.0,
        y: y + ADDRESS,
        wide: wide - 4.0,
        high: TOOLS,
    };
    [
        if is_card {
            card(look, "Island", rows, sheet_round(look), &paint, &RESTS)
        } else {
            // From one side of the window to the other they have no line at their ends.
            let room = Room {
                x: -2.0,
                y,
                wide: wide + BEYOND + 4.0,
                high,
            };
            path(&cornered(room, [0.0; 4]), &format!("{paint} {}", edge_of(look, 1.0)))
        },
        if joins_tabs(look) {
            joined_tabs(look, 46.0, TITLE - TABS, fill, title)
        } else {
            loose_tabs(look, 46.0, (TITLE - TABS) / 2.0, title)
        },
        ways(fill),
        if is_bar_in_rows(look) {
            toolbar_of(look, tools, [0.0; 4])
        } else {
            String::new()
        },
    ]
    .concat()
}

/// The signs to go back and forth from `start` on, and after them the address up to `end`, round the line `y`.
fn ways_of(look: &Look, start: f64, end: f64, y: f64, ink: &str) -> String {
    let step = |name: Sign, at: f64, much: f64| sign(name, start + 14.0 + at * 29.0, y, 16.0, ink, much, THICK);
    [
        step(Sign::Back, 0.0, 1.0),
        step(Sign::Forth, 1.0, 0.4),
        step(Sign::Up, 2.0, 1.0),
        step(Sign::Again, 3.0, 1.0),
        address_of(look, start + 126.0, end, y, ink),
    ]
    .concat()
}

/// The path to the folder, from `start` to `end`: in a box, on a line, or with nothing round it.
fn address_of(look: &Look, start: f64, end: f64, y: f64, ink: &str) -> String {
    let shape = look.chosen("address");
    let ground = match shape {
        "plain" => String::new(),
        "line" => path(
            &format!("M{} {}H{}", n(start), js::text(y + 16.0), n(end)),
            &lined(ink, 1.0, 0.45),
        ),
        _ => {
            let round = if shape == "pill" {
                16.0
            } else {
                round_of(look, "Controls", 8.0, 16.0)
            };
            let room = Room {
                x: start,
                y: y - 16.0,
                wide: end - start,
                high: 32.0,
            };
            let frame = frame_round(look, "Controls", room);
            let edge = if frame.is_some() {
                String::new()
            } else {
                edge_of(look, 1.0)
            };
            let paint = format!("{} {edge}", filled(ink, 0.07));
            [boxed(look, "Controls", room, round, &paint), frame.unwrap_or_default()].concat()
        }
    };
    let more = |x: f64| between_folders(look, x, y, ink, sign(Sign::More, x, y, 12.0, ink, 0.5, THICK));
    let under = |x: f64, wide: f64| {
        let room = Room {
            x,
            y: y - 11.0,
            wide,
            high: 22.0,
        };
        under_a_folder(look, room, &filled(ink, 0.1))
    };
    let own = wide_of(NAME, look.word("font"), 600.0) * 13.5;
    [
        ground,
        sign(Sign::Screen, start + 20.0, y, 16.0, ink, 0.8, THICK),
        more(start + 42.0),
        under(start + 54.0, 44.0),
        bar(start + 54.0, y, 44.0, ink, 0.36),
        more(start + 111.0),
        under(start + 123.0, own),
        named(look, start + 123.0, y, ink),
        sign(Sign::Find, end - 20.0, y, 16.0, ink, 0.65, THICK),
    ]
    .concat()
}

/// The buttons of the window: signs, or three dots.
fn buttons_of(look: &Look, wide: f64, y: f64, ink: &str) -> String {
    if look.chosen("buttons") == "dots" {
        let dot = |key: &str, at: f64| disc(wide - 82.0 + at * 24.0, y, 6.5, &filled(&toned(look, key), 1.0));
        return [dot("yellow", 0.0), dot("green", 1.0), dot("red", 2.0)].concat();
    }
    let line = Line {
        color: ink,
        much: 0.9,
        wide: THICK,
    };
    if let Some(own) = buttons_at(look, [88.0, 60.0, 32.0].map(|off| wide - off), y, 13.0, line) {
        return own;
    }
    let button = |name: Sign, at: f64| sign(name, wide - 88.0 + at * 28.0, y, 15.0, ink, 0.9, THICK);
    [
        button(Sign::Least, 0.0),
        button(Sign::Most, 1.0),
        button(Sign::Close, 2.0),
    ]
    .concat()
}

// ---------------------------------------------------------------------------------------------- Sheet and tabs

/// How round the sheet is at each of its corners: at none where it is open, at one where it goes on under the edge.
fn corners_of(look: &Look, is_after_rail: bool) -> Corners {
    let round = sheet_round(look);
    let sheet = look.chosen("sheet");
    if sheet == "open" || (has_rows(look) && !is_on_cards(look)) {
        [0.0; 4]
    } else if sheet == "joined" {
        if is_after_rail {
            [round, 0.0, 0.0, 0.0]
        } else {
            [0.0, round, 0.0, 0.0]
        }
    } else {
        [round; 4]
    }
}

fn sheet_round(look: &Look) -> f64 {
    round_of(look, "Sheet", 10.0, 20.0)
}

/// What the files are on.
fn sheet_of(look: &Look, room: Room, corners: Corners, is_clear: bool) -> String {
    // A hard shadow is a dark sheet of its own right behind this one, and none of that is to be seen through it.
    let is_through = is_clear && look.chosen("depth") != "hard";
    let paint = painted(look, look.color("sheet"), if is_through { 0.93 } else { 1.0 });
    match look.chosen("sheet") {
        "open" => String::new(),
        "joined" => {
            // Its end is the window's, or the sidebar's where that is there.
            let beyond = Room {
                wide: room.wide + if room.x == 0.0 { 0.0 } else { BEYOND },
                high: room.high + BEYOND,
                ..room
            };
            let way = way_round(look, "Sheet", beyond, corners);
            if let Some(frame) = frame_round(look, "Sheet", room) {
                return [path(&way, &paint), frame].concat();
            }
            if is_plain(look, "Sheet", room.wide.min(room.high), sheet_round(look)) {
                return path(&way, &format!("{paint} {}", edge_of(look, 1.0)));
            }
            [path(&way, &paint), edge_round(look, "Sheet", beyond, corners)].concat()
        }
        _ => card(look, "Sheet", room, sheet_round(look), &paint, &RESTS),
    }
}

/// The row of tabs over the files.
fn tabs_of(look: &Look, room: Room) -> String {
    let Room { x, y, .. } = room;
    let window = look.color("window");
    if look.chosen("tabs") == "folder" && joins_tabs(look) {
        joined_tabs(look, x + sheet_round(look) + 6.0, y, &head_ground(look), window)
    } else {
        loose_tabs(look, x + 8.0, y, window)
    }
}

/// Tabs from (x, y) on, on this ground. What marks the open one is as in the sidebar.
fn loose_tabs(look: &Look, x: f64, y: f64, ground: &str) -> String {
    let middle = y + TABS / 2.0 - 2.0;
    let own = look_of_tabs(look);
    let tab = Room {
        x,
        y,
        wide: TAB,
        high: TABS - 4.0,
    };
    [
        marked_tab(&own, tab, ground, round_of(look, "Tabs", 8.0, 14.0), true),
        tab_in(look, x, middle, TAB, &mark_ink(&own, ground)),
        tab_beside(look, x + TAB + 8.0, middle, ground),
    ]
    .concat()
}

/// Tabs from (x, y) on of which the open one is a part of what is under it, which is filled with `fill`. The other is
/// on `ground`.
fn joined_tabs(look: &Look, x: f64, y: f64, fill: &str, ground: &str) -> String {
    let middle = y + TABS / 2.0 + 0.5;
    let tab = Room {
        x,
        y,
        wide: TAB,
        high: TABS + 1.0,
    };
    let way = folder_tab(look, tab, round_of(look, "Tabs", 8.0, 14.0));
    [
        path(&way, &painted(look, fill, 1.0)),
        tab_in(look, x, middle, TAB, &ink_of(look, fill)),
        tab_beside(look, x + TAB + 8.0, middle, ground),
    ]
    .concat()
}

/// The way round a tab that is a part of the sheet under it. Only one with round corners bends into that at its foot.
fn folder_tab(look: &Look, tab: Room, round: f64) -> String {
    let Room { x, y, wide, high } = tab;
    if cut_of(look, "Tabs", wide.min(high), round) != Cut::Round {
        return way_round(look, "Tabs", tab, [round, round, 0.0, 0.0]);
    }
    let (r, foot) = (n(round), n(y + high));
    format!(
        "M{} {foot}q{r} 0 {r} -{r}V{}q0 -{r} {r} -{r}H{}q{r} 0 {r} {r}V{}q0 {r} {r} {r}z",
        n(x - round),
        n(y + round),
        n(x + wide - round),
        n(y + high - round)
    )
}

/// The ground at the top of the sheet, which goes on in a tab that is part of it.
fn head_ground(look: &Look) -> String {
    let first = |key: &str| fill_of(look.color(key)).from;
    if look.chosen("bar") == "top" && look.chosen("barShape") == "strip" {
        first("toolbar")
    } else if ["block", "scene"].contains(&look.chosen("headCover")) {
        first("head")
    } else {
        look.color("sheet").to_owned()
    }
}
