//! The sidebar of the window on a poster: places, disks and tags, the tabs where the theme has them there, and Settings
//! at its foot.

use super::carved::{gap_of, has_rail_card, meter, rule_under};
use super::files::first_of;
use super::icons::{Place, place};
use super::look::{
    ANY, Look, RESTS, Room, card, cornered, disc, filled, ink_of, lined, look_of_tabs, n, painted, path, rect, round_of,
};
use super::parts::{bar, mark_ink, marked_tab, tab_beside, tab_in, window_round};
use super::signs::{Sign, THICK, sign};
use super::stickers::{clear_in, stickers_on};
use glint_model::num::nearest_f64;

/// The places in the sidebar, each with how long its name is.
const PLACES: [(Place, f64); 8] = [
    (("recent", "purple", Sign::Clock), 38.0),
    (("gallery", "pink", Sign::Image), 42.0),
    (("home", "orange", Sign::Home), 34.0),
    (("desktop", "blue", Sign::Screen), 46.0),
    (("documents", "blue", Sign::Text), 52.0),
    (("downloads", "green", Sign::Down), 50.0),
    (("pictures", "red", Sign::Image), 42.0),
    (("music", "orange", Sign::Note), 32.0),
];

/// One part of the sidebar: what it draws in a room on a ground, how high it is, and how much of that it needs.
struct Part {
    drawn: fn(&Look, Room, &str) -> String,
    high: f64,
    least: f64,
}

const TABS: Part = Part {
    drawn: tabs_in,
    high: 74.0,
    least: 74.0,
};
const PARTS: [Part; 3] = [
    Part {
        drawn: places_in,
        high: 152.0,
        least: 46.0,
    },
    Part {
        drawn: disks_in,
        high: 96.0,
        least: 86.0,
    },
    Part {
        drawn: tags_in,
        high: 34.0,
        least: 34.0,
    },
];

/// The sidebar in its room. What there is no room for before `foot` is left out.
#[must_use]
pub fn sidebar_of(look: &Look, room: Room, foot: f64) -> String {
    let is_apart = has_rail_card(look);
    let is_own = look.color("sidebar") != look.color("window");
    let ground = look.color(if is_apart && !is_own { "sheet" } else { "sidebar" });
    let paint = painted(look, ground, 1.0);
    let gap = gap_of(look);
    let before = if room.x == 0.0 { gap } else { 0.0 };
    let inner = if is_apart {
        Room {
            x: room.x + before,
            wide: room.wide - before - gap,
            high: room.high - gap,
            ..room
        }
    } else {
        room
    };
    let under = if is_apart {
        card(
            look,
            "Island",
            inner,
            round_of(look, "Sheet", 10.0, 20.0),
            &paint,
            &RESTS,
        )
    } else if is_own {
        // A color of its own goes up to the top of the window, or to the rows that are under tabs in the title bar.
        let from = if look.chosen("tabs") == "title" { room.y } else { 0.0 };
        let round = if from == 0.0 && before > 0.0 {
            window_round(look)
        } else {
            0.0
        };
        let up = Room {
            y: from,
            high: room.y + room.high - from,
            ..room
        };
        path(&cornered(up, [round, 0.0, 0.0, 0.0]), &paint)
    } else {
        String::new()
    };
    let clear = clear_in(look, inner);
    let end = if clear.foot == 0.0 {
        foot
    } else {
        foot.min(inner.y + inner.high - clear.foot)
    };
    let mut y = room.y + 12.0 + clear.top;
    let tabs = (look.chosen("tabs") == "sidebar").then_some(TABS);
    let drawn = tabs.into_iter().chain(PARTS).map(|Part { drawn, high, least }| {
        let left = Room {
            y,
            high: high.min(end - y),
            ..inner
        };
        y += high;
        if left.high < least {
            String::new()
        } else {
            drawn(look, left, ground)
        }
    });
    let drawn: String = drawn.collect();
    // Where something is over the foot of the window, Settings are under it.
    let is_seen = foot >= room.y + room.high - gap;
    let last = Room {
        y: end - 30.0,
        high: 30.0,
        ..inner
    };
    let settings = if is_seen && last.y >= y {
        settings_in(look, last, ground)
    } else {
        String::new()
    };
    let stuck = stickers_on(look, "sidebar", inner, ground, 1.0);
    [under, stuck, drawn, settings].concat()
}

/// The tabs, one under the other, and a line under them.
fn tabs_in(look: &Look, room: Room, ground: &str) -> String {
    let Room { x, y, wide, .. } = room;
    let tab = Room {
        x: x + 8.0,
        y,
        wide: wide - 16.0,
        high: 30.0,
    };
    let own = look_of_tabs(look);
    [
        marked_tab(&own, tab, ground, round_of(look, "Tabs", 6.0, ANY), false),
        tab_in(look, tab.x, y + 15.0, tab.wide, &mark_ink(&own, ground)),
        tab_beside(look, tab.x, y + 47.0, ground),
        path(
            &format!("M{} {}H{}", n(x + 10.0), n(y + 67.0), n(x + wide - 10.0)),
            &lined(&ink_of(look, ground), 1.0, 0.14),
        ),
    ]
    .concat()
}

/// As many of the places as there is room for, in two columns under a word.
fn places_in(look: &Look, room: Room, ground: &str) -> String {
    let Room { x, y, wide, high } = room;
    let ink = ink_of(look, ground);
    let count = ((high - 17.0) / 29.0).floor() * 2.0;
    let all = first_of(&PLACES, count).iter().enumerate().map(|(nth, (one, long))| {
        let start = x + 16.0 + nearest_f64(nth % 2) * ((wide - 14.0) / 2.0);
        let middle = y + 37.0 + nearest_f64(nth / 2) * 29.0;
        [
            place(look, start, middle - 8.5, 17.0, *one, ground),
            bar(start + 24.0, middle, *long, &ink, 0.6),
        ]
        .concat()
    });
    let all: String = all.collect();
    let rule = rule_under(look, room, y + 10.0, &filled(&ink, 0.16));
    [bar(x + 16.0, y + 10.0, 56.0, &ink, 0.4), rule, all].concat()
}

/// Two disks under a word, and how full each is.
fn disks_in(look: &Look, room: Room, ground: &str) -> String {
    let Room { x, y, wide, .. } = room;
    let ink = ink_of(look, ground);
    let disk = |top: f64, full: f64, paint: &str| {
        let room = Room {
            x: x + 40.0,
            y: top + 16.0,
            wide: wide - 56.0,
            high: 4.0,
        };
        [
            sign(Sign::Screen, x + 24.0, top + 7.0, 15.0, &ink, 0.7, THICK),
            bar(x + 40.0, top + 6.0, 70.0, &ink, 0.6),
            meter(look, room, full, [paint, &filled(&ink, 0.15)]),
        ]
        .concat()
    };
    [
        bar(x + 16.0, y + 10.0, 42.0, &ink, 0.4),
        rule_under(look, room, y + 10.0, &filled(&ink, 0.16)),
        disk(y + 26.0, 0.86, &filled(look.color("red"), 1.0)),
        disk(y + 26.0 + 35.0, 0.48, &filled(&ink, 0.5)),
    ]
    .concat()
}

/// Settings, in the color of the window's buttons.
fn settings_in(look: &Look, room: Room, ground: &str) -> String {
    let Room { x, y, .. } = room;
    let gear = ("settings", "accent", Sign::Gear);
    [
        place(look, x + 16.0, y + 6.5, 17.0, gear, ground),
        bar(x + 40.0, y + 15.0, 38.0, &ink_of(look, ground), 0.45),
    ]
    .concat()
}

/// Two tags.
fn tags_in(look: &Look, room: Room, ground: &str) -> String {
    let Room { x, y, .. } = room;
    let ink = ink_of(look, ground);
    let tag = |start: f64, key: &str| {
        [
            rect(start, y + 10.0, 55.0, 23.0, 11.5, &lined(&ink, 1.0, 0.28)),
            disc(start + 13.0, y + 21.5, 4.0, &filled(look.color(key), 1.0)),
            bar(start + 23.0, y + 21.5, 21.0, &ink, 0.5),
        ]
        .concat()
    };
    [tag(x + 16.0, "green"), tag(x + 16.0 + 62.0, "purple")].concat()
}
