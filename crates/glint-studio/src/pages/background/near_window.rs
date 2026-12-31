//! Glint's window from close by, with little on it: where its parts are, what is round, what has lines, and what lies
//! on what.

use super::near::{HIGH, PLAIN, WIDE, below, edge_of, folder_at, line_of, plate, rule, word};
use super::near_rows::rows_of;
use super::near_title::{TITLE, address_of, buttons_of, title_of};
use super::near_toolbar::{ROW, Shared, ground_of, shared, toolbar_of};
use crate::making::poster::carved::{gap_of, has_rail_card, is_ruled_rail, joins_tabs};
use crate::making::poster::cut::{Cut, cut_of, way_round};
use crate::making::poster::look::{
    ANY, Corners, Look, RESTS, Room, cornered, filled, has_rows, ink_of, is_bar_in_rows, is_on_cards, n, painted, path,
    rect, round_of,
};
use crate::making::poster::parts::{mark_ink, marked_tab};
use glint_model::num::{nearest_f64, saturating_usize};

/// How high a row of tabs is.
const TABS: f64 = 21.0;

/// How high the head of the files is.
const HEAD: f64 = 33.0;

/// How high the row with the address is that is under tabs in the title bar.
const ADDRESS: f64 = 26.0;

/// How wide the sidebar is.
const RAIL: f64 = 62.0;

/// How far things that lie on the window are apart. It is a little less than in the window itself.
fn gap_in(look: &Look) -> f64 {
    gap_of(look) * 7.0 / 8.0
}

/// Where the parts of the window are.
struct Plan {
    /// The rows under a title bar that has the tabs in it.
    rows: Option<Room>,
    rail: Room,
    /// Where the row of tabs over the files begins.
    tabs: f64,
    sheet: Room,
    files: Room,
    bar: Room,
    /// How round each corner of the sheet is.
    corners: Corners,
    /// Whether the sheet goes on to the edge of the window, on the side away from the sidebar and at the foot.
    goes_on: bool,
}

/// The title bar, the sidebar, and the sheet with a few files and the toolbar on it.
#[must_use]
pub fn window_near(look: &Look) -> String {
    let (window, title) = (look.color("window"), look.color("title"));
    let plan = plan_of(look);
    let corners = (!is_bar_in_rows(look)).then_some(plan.corners);
    [
        rect(0.0, 0.0, WIDE, HIGH, 0.0, &painted(look, window, 1.0)),
        if title == window {
            String::new()
        } else {
            rect(0.0, 0.0, WIDE, TITLE, 0.0, &painted(look, title, 1.0))
        },
        sidebar_of(look, plan.rail),
        plan.rows.map_or_else(
            || {
                let far = if plan.sheet.x < plan.rail.x { gap_in(look) } else { 0.0 };
                // Where the parts are far apart there is less room before the buttons.
                let x = plan.sheet.x + far;
                title_of(look, x, 100.0_f64.min(WIDE - 56.0 - x), WIDE)
            },
            |rows| rows_under(look, rows),
        ),
        sheet_of(look, &plan),
        tabs_of(look, &plan),
        head_of(look, plan.files),
        rows_of(look, below(plan.files, HEAD)),
        toolbar_of(look, plan.bar, corners, 1.0),
    ]
    .concat()
}

/// What is over all of the window where the tabs are in the title bar: they, and a row with the address under them.
fn rows_under(look: &Look, rows: Room) -> String {
    let title = look.color("title");
    let (x, y) = (rows.x + 5.0, TITLE - TABS + 2.0);
    let address = |ground: &str| address_of(look, ground, rows.x + 8.0, rows.y + 4.0, rows.wide - 16.0);
    if !has_rows(look) {
        let loose = Room {
            x,
            y: y - 1.0,
            wide: 56.0,
            high: TABS - 3.0,
        };
        let other = tab_of(look, Room { x: x + 60.0, ..loose }, title, false);
        return [
            tab_of(look, loose, title, true),
            other,
            address(look.color("window")),
            buttons_of(look, WIDE),
        ]
        .concat();
    }
    // The open tab is a part of the rows. They have the color of the toolbar where that is a strip of them.
    let is_card = is_on_cards(look);
    let is_strip = is_bar_in_rows(look) && look.chosen("barShape") == "strip";
    let ground = if is_strip { ground_of(look) } else { look.color("sheet") };
    // From one side of the window to the other they have no line at their ends.
    let all = Room {
        x: -9.0,
        wide: rows.wide + 18.0,
        ..rows
    };
    let edged = format!("{} {}", painted(look, ground, 1.0), line_of(look));
    let round = if is_card {
        round_of(look, "Sheet", 10.0, 20.0)
    } else {
        0.0
    };
    let open = Room {
        x: x + round,
        y,
        wide: 56.0,
        high: TABS - 2.0,
    };
    let other = Room {
        x: open.x + 60.0,
        high: TABS - 4.0,
        ..open
    };
    [
        if is_card {
            plate(look, "Island", rows, round, ground, &RESTS)
        } else {
            path(&cornered(all, [0.0; 4]), &edged)
        },
        tab_of(look, other, title, false),
        if joins_tabs(look) {
            folder_tab(look, open, rows.y + 1.5, ground)
        } else {
            tab_of(look, open, title, true)
        },
        address(ground),
        buttons_of(look, WIDE),
    ]
    .concat()
}

fn plan_of(look: &Look) -> Plan {
    let (tabs, is_top) = (look.chosen("tabs"), look.chosen("bar") == "top");
    let is_islands = look.chosen("sheet") == "islands";
    let is_apart = is_on_cards(look);
    let gap = gap_in(look);
    let far = if is_apart { gap } else { 0.0 };
    let (edge, between) = if has_rail_card(look) { (gap, gap) } else { (0.0, 4.0) };
    let is_first = look.chosen("sidebar") != "end";
    // The toolbar can be in the rows that are over all of the window.
    let is_in_rows = is_bar_in_rows(look);
    let under = Room {
        x: far,
        y: TITLE,
        wide: WIDE - 2.0 * far,
        high: ADDRESS + if is_in_rows { ROW } else { 0.0 },
    };
    let rows = (tabs == "title").then_some(under);
    let from = rows.map_or(TITLE, |rows| TITLE + rows.high + far);
    let rail = Room {
        x: if is_first { edge } else { WIDE - edge - RAIL },
        y: from,
        wide: RAIL,
        high: HIGH - from - far,
    };
    let (x, end) = if is_first {
        (rail.x + RAIL + between, WIDE - far)
    } else {
        (far, rail.x - between)
    };
    // Cards lie on the window, and so does the toolbar, down to its foot. Tabs that are a part of a card are right over
    // it.
    let foot = if is_islands && !is_top { HIGH } else { HIGH - far };
    let beside = Room {
        x,
        y: from,
        wide: end - x,
        high: foot - from,
    };
    let row = if ["top", "folder"].contains(&tabs) { TABS } else { 0.0 };
    let is_bar_first = is_islands && tabs == "folder" && is_top;
    let room = below(beside, if is_bar_first { 0.0 } else { row });
    let Shared { bar, files: rest } = if is_in_rows {
        let bar = Room {
            y: TITLE + ADDRESS,
            high: ROW,
            ..under
        };
        Shared { bar, files: room }
    } else {
        shared(look, room, 1.0)
    };
    let files = below(rest, if is_bar_first { row } else { 0.0 });
    let round = round_of(look, "Sheet", 10.0, 20.0);
    let joined = if has_rows(look) {
        [0.0; 4]
    } else if is_first {
        [round, 0.0, 0.0, 0.0]
    } else {
        [0.0, round, 0.0, 0.0]
    };
    Plan {
        rows,
        rail,
        tabs: if is_bar_first { rest.y } else { from },
        sheet: if is_islands { files } else { room },
        files,
        bar,
        corners: if is_apart { [round; 4] } else { joined },
        goes_on: !is_apart,
    }
}

/// The places in the sidebar: the color of each, and how long its name is.
const PLACES: [(&str, f64); 6] = [
    ("purple", 27.0),
    ("blue", 20.0),
    ("green", 29.0),
    ("orange", 18.0),
    ("pink", 25.0),
    ("teal", 22.0),
];

/// The sidebar, on the window or on a part of its own, with the open tab where the tabs are in it.
fn sidebar_of(look: &Look, room: Room) -> String {
    let is_apart = has_rail_card(look);
    let ground = look.color(if is_apart { "sheet" } else { "sidebar" });
    let ink = ink_of(look, ground);
    let step = match look.chosen("density") {
        "compact" => 13.0,
        "roomy" => 19.0,
        _ => 15.5,
    };
    let has_tab = look.chosen("tabs") == "sidebar";
    let first = room.y + if has_tab { 39.0 } else { 14.0 };
    let paint = painted(look, ground, 1.0);
    let mut drawn = String::new();
    if is_apart {
        let round = round_of(look, "Sheet", 10.0, 20.0);
        drawn += &plate(look, "Island", room, round, ground, &RESTS);
    } else if ground != look.color("window") {
        drawn += &rect(room.x - 4.0, room.y, room.wide + 8.0, room.high, 0.0, &paint);
    }
    if has_tab {
        let tab = Room {
            x: room.x + 5.0,
            y: room.y + 6.0,
            wide: room.wide - 10.0,
            high: 20.0,
        };
        drawn += &tab_in(look, tab, ground, true, false);
    }
    if is_ruled_rail(look) {
        drawn += &rule(look, room.x + 9.0, first - 9.0, room.wide - 18.0);
    }
    let count = saturating_usize((HIGH - first + 6.0) / step);
    for (nth, (key, wide)) in PLACES.into_iter().take(count).enumerate() {
        let y = first + nearest_f64(nth) * step;
        drawn += &rect(room.x + 11.0, y - 4.5, 9.0, 9.0, 3.0, &filled(look.color(key), 1.0));
        drawn += &word(room.x + 26.0, y, wide, &ink, 0.45);
    }
    drawn
}

/// A tab in a row. The one that is open is marked.
fn tab_of(look: &Look, room: Room, ground: &str, is_open: bool) -> String {
    tab_in(look, room, ground, is_open, true)
}

/// The same beside another, as `is_across` says, or under one.
fn tab_in(look: &Look, room: Room, ground: &str, is_open: bool, is_across: bool) -> String {
    let ink = if is_open && look.chosen("marks") == "solid" {
        mark_ink(look, ground)
    } else {
        ink_of(look, ground)
    };
    let y = room.y + room.high / 2.0;
    [
        if is_open {
            marked_tab(look, room, ground, round_of(look, "Tabs", 6.0, ANY), is_across)
        } else {
            String::new()
        },
        folder_at(look, room.x + 5.0, y - 6.0, 12.0),
        word(room.x + 21.0, y, 23.0, &ink, if is_open { 0.85 } else { 0.4 }),
    ]
    .concat()
}

/// The tabs over the sheet, where they are there. As folders the open one is a part of the sheet.
fn tabs_of(look: &Look, plan: &Plan) -> String {
    let (tabs, sheet, window) = (look.chosen("tabs"), plan.sheet, look.color("window"));
    if !["top", "folder"].contains(&tabs) {
        return String::new();
    }
    let open = Room {
        x: sheet.x + 4.0,
        y: plan.tabs + 1.0,
        wide: 56.0,
        high: TABS - 3.0,
    };
    let other = tab_of(
        look,
        Room {
            x: open.x + 60.0,
            ..open
        },
        window,
        false,
    );
    if tabs == "folder" && joins_tabs(look) {
        let open = folder_tab(look, open, sheet.y + 1.5, look.color("sheet"));
        [other, open].concat()
    } else {
        [tab_of(look, open, window, true), other].concat()
    }
}

/// A tab that goes on down to `foot`, into what is filled with `ground` there.
fn folder_tab(look: &Look, open: Room, foot: f64, ground: &str) -> String {
    let Room { x, y, wide, high } = open;
    let round = round_of(look, "Tabs", 8.0, ANY).min(10.0);
    let tall = Room { high: foot - y, ..open };
    let way = if cut_of(look, "Tabs", wide.min(high), round) == Cut::Round {
        format!(
            "M{} {}V{}q0 {} {} {}h{}q{} 0 {} {}V{}",
            n(x),
            n(foot),
            n(y + round),
            n(-round),
            n(round),
            n(-round),
            n(wide - 2.0 * round),
            n(round),
            n(round),
            n(round),
            n(foot)
        )
    } else {
        way_round(look, "Tabs", tall, [round, round, 0.0, 0.0])
    };
    [
        path(&way, &format!("{} {}", painted(look, ground, 1.0), line_of(look))),
        folder_at(look, x + 6.0, y + high / 2.0 - 5.0, 12.0),
        word(x + 22.0, y + high / 2.0 + 1.0, 23.0, &ink_of(look, ground), PLAIN),
    ]
    .concat()
}

/// What the files are on: a part of the window, a card, or nothing.
fn sheet_of(look: &Look, plan: &Plan) -> String {
    let (sheet, ground) = (plan.sheet, look.color("sheet"));
    if look.chosen("sheet") == "open" {
        return String::new();
    }
    if !plan.goes_on {
        return plate(look, "Sheet", sheet, plan.corners[0], ground, &RESTS);
    }
    let all = Room {
        x: if sheet.x < plan.rail.x { sheet.x - 9.0 } else { sheet.x },
        y: sheet.y,
        wide: sheet.wide + 9.0,
        high: sheet.high + 9.0,
    };
    let (edge, line) = edge_of(look, "Sheet", all, plan.corners);
    let paint = format!("{} {line}", painted(look, ground, 1.0));
    [path(&way_round(look, "Sheet", all, plan.corners), &paint), edge].concat()
}

/// The folder that is open, over the files.
fn head_of(look: &Look, room: Room) -> String {
    let Room { x, y, wide, .. } = room;
    let ink = ink_of(look, look.color("sheet"));
    [
        folder_at(look, x + 10.0, y + 6.0, 23.0),
        rect(x + 40.0, y + 8.0, 44.0, 8.5, 4.25, &filled(&ink, 1.0)),
        word(x + 40.0, y + 23.0, 62.0, look.color("quiet"), 0.6),
        if look.chosen("sheet") == "open" {
            rule(look, x + 8.0, y + HEAD - 1.0, wide - 16.0)
        } else {
            String::new()
        },
    ]
    .concat()
}
