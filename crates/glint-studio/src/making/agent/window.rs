//! A window of Glint in a theme, as a picture that is true to what Glint shows: each part where the theme puts it, in
//! the colors that it has there, with real words. An agent judges its work by it, so what it can't show it says.

pub mod air;
pub mod alone;
pub mod bars;
pub mod behind;
pub mod emblems;
pub mod files;
pub mod frame;
pub mod frames;
pub mod glass;
pub mod head;
pub mod hues;
pub mod icons;
pub mod layout;
pub mod light;
pub mod looks;
pub mod pictures;
pub mod rail;
pub mod several;
pub mod shapes;
pub mod sheet;
pub mod signs;
pub mod stickers;
#[cfg(test)]
mod tests;
pub mod tiles;
pub mod tones;
pub mod top;

use self::air::{film_in, weather_in};
use self::alone::alone_in;
use self::bars::toolbar_in;
use self::behind::{edge_in, pattern_in};
use self::files::list_in;
use self::frame::{Frame, HIGH, WIDE, frame_of};
use self::glass::behind_glass;
use self::head::head_in;
use self::icons::{SHEET, icons_in};
pub use self::layout::Written;
use self::layout::{Layout, RAIL, layout_of, part_of, sheet_round, unsaid};
use self::rail::rail_in;
use self::several::{Window, several_in};
use self::sheet::{back_in, sheet_in};
pub use self::signs::MARKS;
use self::stickers::stuck_in;
use self::tiles::tiles_in;
use self::tones::{Tone, moved_in};
use self::top::title_in;
use super::names::Named;
use crate::making::js;
use crate::making::poster::cut::way_round;
use crate::making::poster::look::{ANY, Room, clipped, cornered, n, round_of};
pub use crate::making::theme::Sides;
use crate::making::theme::{Seen, Theme};
use serde_json::Value as Json;

/// What of a window is to be seen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum View {
    /// All of it with a list.
    Window,
    /// All of it with tiles.
    Tiles,
    /// Its head.
    Head,
    /// That where there is little room for it.
    Narrow,
    /// Its small pictures alone.
    Icons,
}

/// A picture, how large it is, and what is otherwise in Glint's own window, in words for who looks at it.
#[derive(Debug, Clone, PartialEq)]
pub struct Shown {
    /// The picture.
    pub svg: String,
    /// How wide it is.
    pub wide: f64,
    /// How high it is.
    pub high: f64,
    /// What is otherwise.
    pub hinted: Vec<String>,
}

/// Words where they stand, and whether they are among those that stand back: dates, sizes, headings.
#[derive(Debug, Clone, PartialEq)]
pub struct Said {
    /// The words.
    pub written: Written,
    /// Whether they stand back.
    pub is_quiet: bool,
}

/// A window without its words, as a picture of its own size, with where each of them stands.
#[derive(Debug, Clone, PartialEq)]
pub struct Unsaid {
    /// The picture.
    pub svg: String,
    /// How wide it is.
    pub wide: f64,
    /// How high it is.
    pub high: f64,
    /// The words.
    pub words: Vec<Said>,
    /// Where the header is.
    pub head: Room,
}

/// How wide the window is whose head has little room, as one with a preview or a second pane beside the files has it.
const NARROW: f64 = RAIL + 480.0;
/// How many times as large as the window the pictures of it are, and those of its head.
const TIMES: f64 = 1.2;
const CLOSER: f64 = 1.6;
/// How strong the window's pattern and its weather still are over the files, where as much is seen through as usual.
const PATTERN: f64 = 0.55;
const WEATHER: f64 = 0.6;

/// What a theme has that no still picture of one window can show, and what is said of it.
const UNSEEN: [(&str, &str); 5] = [
    ("emitters", "what drifts through the air (here it stands still)"),
    ("postFx", "what the effects do to the picture of the whole window"),
    ("treeGuides", "the lines of the sidebar's tree"),
    ("cycle", "what it is like at other times of the day"),
    ("moods", "what it is like in some kinds of places"),
];

/// `theme` as it is on one of its sides, whose colors Glint has `seen`.
#[must_use]
pub fn shown_in(theme: &Theme, is_dark: bool, seen: &Seen, view: View) -> Shown {
    let wide = if view == View::Narrow { NARROW } else { WIDE };
    let frame = frame_of(theme, is_dark, seen, wide, HIGH);
    for (key, what) in UNSEEN {
        let says = frame.look.style.get(key).filter(|said| !said.is_null());
        if says.is_some() && frame.look.chosen(key) != "none" {
            frame.hint(what);
        }
    }
    if view == View::Icons {
        let drawn = icons_in(&frame);
        return pictured(&frame, &drawn, SHEET, TIMES);
    }
    let Drawn { svg: drawn, head, .. } = window_in(&frame, view == View::Tiles, true);
    if !matches!(view, View::Head | View::Narrow) || head.high <= 0.0 {
        return pictured(&frame, &drawn, all_of(&frame), TIMES);
    }
    // The head with a little of what is round it.
    let room = Room {
        x: head.x - 12.0,
        y: head.y - 10.0,
        wide: head.wide + 12.0,
        high: head.high + 44.0,
    };
    pictured(&frame, &drawn, room, CLOSER)
}

/// The same window without its words, all of it, or as small as one with a preview beside the files has its header.
#[must_use]
pub fn unsaid_in(theme: &Theme, is_dark: bool, seen: &Seen, is_narrow: bool) -> Unsaid {
    let wide = if is_narrow { NARROW } else { WIDE };
    let mut frame = frame_of(theme, is_dark, seen, wide, HIGH);
    let noted = unsaid(&mut frame);
    // The film lies over the words as well, so it isn't among what is behind them.
    let Drawn {
        svg: drawn,
        head,
        layout,
    } = window_in(&frame, false, false);
    let svg = pictured(&frame, &drawn, all_of(&frame), 1.0).svg;
    // Of a file at the foot of the list only a part may be there.
    let foot = layout.files.y + layout.files.high;
    let is_quiet = |color: &str| frame.tones.all().any(|tone| tone.quiet == color);
    let noted = noted.borrow();
    let written = noted
        .words()
        .iter()
        .filter(|one| one.part != "the files" || one.room.y + one.room.high <= foot);
    let words = written.map(|one| Said {
        is_quiet: is_quiet(&one.color),
        written: one.clone(),
    });
    Unsaid {
        svg,
        wide,
        high: HIGH,
        words: words.collect(),
        head,
    }
}

/// A look: a theme on one of its sides, whose colors Glint has seen.
#[derive(Debug, Clone, Copy)]
pub struct OnSide<'look> {
    /// The theme.
    pub theme: &'look Theme,
    /// Whether it is its dark side.
    pub is_dark: bool,
    /// Its colors.
    pub seen: &'look Seen,
}

/// A few looks as small windows on one sheet, each with its number and its name.
#[must_use]
pub fn sheet_of(looks: &[OnSide]) -> Shown {
    let mut hinted = Vec::new();
    let mut windows = Vec::new();
    for OnSide { theme, is_dark, seen } in looks {
        let shown = shown_in(theme, *is_dark, seen, View::Window);
        hinted.extend(shown.hinted);
        windows.push(Window {
            svg: shown.svg,
            wide: shown.wide,
            high: shown.high,
            name: theme.get("name").and_then(Json::as_str).unwrap_or_default().to_owned(),
        });
    }
    let (svg, wide, high) = several_in(&windows);
    Shown {
        svg,
        wide,
        high,
        hinted,
    }
}

/// The drawing `name` of `theme` by itself on both of its sides, which is for what `named` says.
#[must_use]
pub fn drawing_in(theme: &Theme, sides: &Sides, name: &str, named: &Named) -> Shown {
    let (drawn, room) = alone_in(theme, sides, name, named);
    pictured(&frame_of(theme, false, &sides.light, WIDE, HIGH), &drawn, room, TIMES)
}

/// Which colors of a theme Glint shows as others than it names, and as which: "window as #a9b0ba".
#[must_use]
pub fn moved_on(theme: &Theme, is_dark: bool, seen: &Seen) -> Vec<String> {
    moved_in(&frame_of(theme, is_dark, seen, WIDE, HIGH).look)
}

/// A window that is drawn, and where its head and its parts are.
struct Drawn {
    svg: String,
    head: Room,
    layout: Layout,
}

/// The room of all of a window.
const fn all_of(frame: &Frame) -> Room {
    Room {
        x: 0.0,
        y: 0.0,
        wide: frame.wide,
        high: frame.high,
    }
}

/// What is `drawn` within a room, so many times as large.
fn pictured(frame: &Frame, drawn: &str, room: Room, times: f64) -> Shown {
    let [wide, high] = [room.wide, room.high].map(|size| js::round(size * times));
    let at = [room.x, room.y, room.wide, room.high].map(n).join(" ");
    let svg = [
        format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{}" height="{}" viewBox="{at}">"#,
            js::text(wide),
            js::text(high)
        ),
        format!("<defs>{}</defs>{drawn}</svg>", frame.look.defs.all()),
    ];
    Shown {
        svg: svg.concat(),
        wide,
        high,
        hinted: frame.hinted(),
    }
}

/// All of a window, under its film if it `has_film`, and where its parts and its head are.
fn window_in(frame: &Frame, is_tiled: bool, has_film: bool) -> Drawn {
    let film = if has_film { film_in(frame) } else { String::new() };
    let Frame { look, tones, .. } = frame;
    let all = all_of(frame);
    let layout = layout_of(frame);
    let Layout {
        sheet, corners, files, ..
    } = layout;
    // The more is seen through a sheet, the more there is on it of the window's pattern and weather.
    let air = |tone: &Tone| {
        let share = |usual: f64| ((usual * look.level("seeThrough")) / 50.0).min(1.0);
        [
            pattern_in(frame, tone, share(PATTERN)),
            weather_in(frame, tone, share(WEATHER)),
        ]
        .concat()
    };
    let on_island = |tone: &Tone, room: Room| {
        let own = Tone {
            id: "island",
            ..tone.clone()
        };
        let way = way_round(look, "Island", room, [sheet_round(look); 4]);
        clipped(look, "island", &way, &air(&own))
    };
    let head = part_of(frame, "the header", || head_in(frame, files));
    let below = Room {
        y: head.foot,
        high: files.y + files.high - head.foot,
        ..files
    };
    let round = round_of(look, "Sheet", 8.0, ANY).min(8.0);
    let parts = [
        part_of(frame, "the sidebar", || rail_in(frame, layout.rail, on_island)),
        part_of(frame, "the title bar", || title_in(frame, &layout)),
        part_of(frame, "the tabs", || sheet_in(frame, &layout, &air(&tones.files))),
        clipped(look, "head", &way_round(look, "Sheet", sheet, corners), &head.drawn),
        part_of(frame, "the files", || {
            if is_tiled {
                tiles_in(frame, below)
            } else {
                list_in(frame, below)
            }
        }),
        head.out,
        part_of(frame, "the toolbar", || toolbar_in(frame, &layout, is_tiled)),
        stuck_in(frame, "top", all, &tones.files),
        film,
    ];
    let behind = [back_in(frame), stuck_in(frame, "window", all, &tones.window)].concat();
    let behind = behind_glass(frame, behind);
    let inside = [behind, parts.concat()].concat();
    let inside = clipped(look, "all", &cornered(all, [round; 4]), &inside);
    Drawn {
        svg: [inside, edge_in(frame, round)].concat(),
        head: head.room,
        layout,
    }
}
