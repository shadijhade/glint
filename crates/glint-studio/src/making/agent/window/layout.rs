//! Where the parts of a window are, in the pixels of Glint's own window, and how words are written on them.

use super::frame::Frame;
use super::tones::cover_of;
use crate::making::js;
use crate::making::letters::is_space;
use crate::making::poster::carved::gap_of;
use crate::making::poster::drawings::drawing_for;
use crate::making::poster::look::{Corners, Look, Room, has_rows, is_bar_in_rows, is_on_cards, round_of};
use crate::making::poster::words::{self, At, say, wide_of};
use std::cell::RefCell;
use std::rc::Rc;

/// How high the title bar is.
const TITLE: f64 = 48.0;
/// How wide the sidebar is.
pub const RAIL: f64 = 240.0;
/// How far what is at the foot of the sidebar is from the end of the window.
pub const FOOT_AIR: f64 = 8.0;
/// The room over tabs that are in the title bar.
const OVER_TABS: f64 = 10.0;
/// The room before them.
pub const BEFORE_TABS: f64 = 52.0;
/// How high the row under them is with the address.
pub const ADDRESS: f64 = 46.0;
/// How high the row of the toolbar is where that floats.
const DOCK: f64 = 52.0;
/// How high it is where that is flat or goes from side to side.
const FLAT: f64 = 44.0;
/// The foot of the window while the toolbar is over the files.
const FOOT: f64 = 36.0;

/// How high a row is that is so high in Glint as it comes.
#[must_use]
pub fn row_of(look: &Look, usual: f64) -> f64 {
    usual
        + match look.chosen("density") {
            "compact" => -4.0,
            "roomy" => 6.0,
            _ => 0.0,
        }
}

/// How round an end is that is half a circle as Glint comes.
#[must_use]
pub fn pill_of(look: &Look, part: &str) -> f64 {
    let own = format!("corner{part}");
    match look.chosen(if look.is_on(&own) { &own } else { "corners" }) {
        "square" => 0.0,
        "slight" => 4.0,
        _ => 999.0,
    }
}

/// How round the sheet is, and what is as large as it.
#[must_use]
pub fn sheet_round(look: &Look) -> f64 {
    round_of(look, "Sheet", 10.0, 20.0)
}

/// Whether there is a picture for the head where that has one behind it.
#[must_use]
pub fn has_banner(look: &Look) -> bool {
    drawing_for(look, "head").is_some() || (look.chosen("scene") != "none" && look.level("sceneStrength") > 0.0)
}

/// What is behind the head: one with a scene and nothing to show there has a wash.
#[must_use]
pub fn behind_head(look: &Look) -> &str {
    match cover_of(look) {
        "scene" if !has_banner(look) => "wash",
        cover => cover,
    }
}

/// What is over the sidebar and the files, from one side of the window to the other.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Top {
    /// How high the title bar is.
    pub title: f64,
    /// What is under it where it has the tabs in it.
    pub rows: Option<Room>,
    /// Where all the rest begins.
    pub end: f64,
}

fn top_of(frame: &Frame) -> Top {
    let look = &frame.look;
    if look.chosen("tabs") != "title" {
        return Top {
            title: TITLE,
            rows: None,
            end: TITLE,
        };
    }
    let title = row_of(look, 30.0) + OVER_TABS;
    let high = ADDRESS + if is_bar_in_rows(look) { FLAT } else { 0.0 };
    let gap = if has_rows(look) && is_on_cards(look) {
        gap_of(look)
    } else {
        0.0
    };
    let rows = Room {
        x: gap,
        y: title,
        wide: frame.wide - gap * 2.0,
        high,
    };
    Top {
        title,
        rows: Some(rows),
        end: title + high + gap,
    }
}

/// Where the parts of the window are.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Layout {
    /// What is over all the rest.
    pub top: Top,
    /// The sidebar.
    pub rail: Room,
    /// The sheet that the files are on.
    pub sheet: Room,
    /// How round that is.
    pub corners: Corners,
    /// Where the row of tabs begins: from the left, and from the top.
    pub tabs: (f64, f64),
    /// The toolbar.
    pub bar: Room,
    /// The files with their head.
    pub files: Room,
    /// The middle of the line of words at the foot.
    pub words: f64,
}

/// Where the parts of this window are.
#[must_use]
pub fn layout_of(frame: &Frame) -> Layout {
    let Frame { look, wide, high, .. } = frame;
    let (wide, high) = (*wide, *high);
    let (sheet, tabs) = (look.chosen("sheet"), look.chosen("tabs"));
    let over = top_of(frame);
    let is_in_rows = is_bar_in_rows(look);
    let is_apart = sheet == "islands";
    let is_top = look.chosen("bar") == "top";
    let is_left = look.chosen("sidebar") != "end";
    let gap = gap_of(look);
    let (near, far) = match sheet {
        "islands" => (gap / 2.0, gap),
        "card" => (0.0, gap),
        _ => (0.0, 0.0),
    };
    let (x, right) = if is_left {
        (RAIL + near, wide - far)
    } else {
        (far, wide - RAIL - near)
    };
    let is_strip = look.chosen("barShape") == "strip";
    let air = if is_apart && is_strip { gap } else { 0.0 };
    let bar = if is_strip || (is_top && look.chosen("barShape") == "flat") {
        FLAT
    } else {
        DOCK
    };
    let before = if is_top && !is_in_rows { bar + air } else { 0.0 };
    let under = if is_top { FOOT } else { bar + air * 2.0 };
    let row = match tabs {
        "sidebar" | "title" => 0.0,
        "folder" => row_of(look, 30.0),
        _ => row_of(look, 30.0) + 4.0,
    };
    // A tab that is a part of the files' island is right over it.
    let is_bar_first = is_apart && tabs == "folder";
    let foot = high - if is_apart { 0.0 } else { far };
    let top = over.end + row + if is_apart { before } else { 0.0 };
    let bottom = foot - if is_apart { under } else { 0.0 };
    let inner = if is_apart { 0.0 } else { 1.0 };
    let bar_top = if is_top {
        over.end + if is_bar_first { 0.0 } else { row }
    } else {
        foot - under + air
    };
    Layout {
        top: over,
        rail: Room {
            x: if is_left { 0.0 } else { wide - RAIL },
            y: over.end,
            wide: RAIL,
            high: high - over.end,
        },
        sheet: Room {
            x,
            y: top,
            wide: right - x,
            high: bottom - top,
        },
        corners: corners_of(look, is_left),
        tabs: (
            if is_left { RAIL + near } else { 0.0 },
            over.end + if is_bar_first { before } else { 0.0 },
        ),
        bar: match over.rows.filter(|_| is_in_rows) {
            Some(rows) => Room {
                y: rows.y + ADDRESS,
                high: bar,
                ..rows
            },
            None => Room {
                x,
                y: bar_top,
                wide: right - x,
                high: bar,
            },
        },
        files: Room {
            x,
            y: top + before * inner,
            wide: right - x,
            high: bottom - top - (before + under) * inner,
        },
        words: if is_top {
            foot - FOOT / 2.0
        } else {
            foot - under + air + bar / 2.0
        },
    }
}

/// How round the corners of the sheet are.
fn corners_of(look: &Look, is_left: bool) -> Corners {
    let round = sheet_round(look);
    if is_on_cards(look) {
        [round; 4]
    } else if look.chosen("sheet") == "open" || has_rows(look) {
        // It goes on from rows that are over it.
        [0.0; 4]
    } else if is_left {
        [round, 0.0, 0.0, 0.0]
    } else {
        [0.0, round, 0.0, 0.0]
    }
}

// ----------------------------------------------------------------------------------------------------------- Words

/// How heavy text is, what stands out in it a little, and what stands out.
#[must_use]
pub fn weights_of(look: &Look) -> [f64; 3] {
    match look.word("textWeight") {
        Some("semibold") => [600.0, 700.0, 700.0],
        Some("bold") => [700.0, 700.0, 700.0],
        _ => [400.0, 500.0, 600.0],
    }
}

/// Words of a window: what they are and in which part, the room of their letters, and their color.
#[derive(Debug, Clone, PartialEq)]
pub struct Written {
    /// The words.
    pub text: String,
    /// The part of the window that they are in, in English.
    pub part: &'static str,
    /// The room of their letters.
    pub room: Room,
    /// Their color.
    pub color: String,
    /// How large they are.
    pub size: f64,
    /// How heavy they are.
    pub weight: f64,
}

/// The words that are left out of a picture and only noted, by what is drawn once for it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Noted {
    part: &'static str,
    words: Vec<Written>,
}

impl Noted {
    /// All words that were noted.
    #[must_use]
    pub fn words(&self) -> &[Written] {
        &self.words
    }
}

/// Has the words of a picture left out, and gives the list in which each is noted instead.
pub fn unsaid(frame: &mut Frame) -> Rc<RefCell<Noted>> {
    let noted = Rc::<RefCell<Noted>>::default();
    frame.noted = Some(Rc::clone(&noted));
    noted
}

/// Draws a part of the window. What words of it are noted belong to that.
pub fn part_of<Drawn>(frame: &Frame, part: &'static str, draw: impl FnOnce() -> Drawn) -> Drawn {
    if let Some(noted) = &frame.noted {
        noted.borrow_mut().part = part;
    }
    draw()
}

/// How words are written: in this size and color, and in no more than this room.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Words<'words> {
    /// How large they are.
    pub size: f64,
    /// Their color.
    pub color: &'words str,
    /// How heavy they are, where that isn't as all text is.
    pub weight: Option<f64>,
    /// Their font, where that isn't the theme's.
    pub font: Option<&'words str>,
    /// What of the words is at the place where they are written.
    pub at: At,
    /// How wide they can be.
    pub room: Option<f64>,
    /// What to paint them with, where that isn't their color.
    pub paint: Option<&'words str>,
    /// How much further apart their letters stand than in the font, as a share of how large they are.
    pub spaced: f64,
}

impl<'words> Words<'words> {
    /// Words in this color, and all else as most have it.
    #[must_use]
    pub const fn of(color: &'words str) -> Self {
        Self {
            size: 14.0,
            color,
            weight: None,
            font: None,
            at: At::Left,
            room: None,
            paint: None,
            spaced: 0.0,
        }
    }

    /// Small words in this color.
    #[must_use]
    pub const fn small(color: &'words str) -> Self {
        Self {
            size: 12.0,
            ..Self::of(color)
        }
    }
}

/// How wide `text` is in the theme's font, in this size and so heavy, or as heavy as all text is.
#[must_use]
pub fn wide_in(look: &Look, text: &str, size: f64, weight: Option<f64>) -> f64 {
    let weight = weight.unwrap_or_else(|| weights_of(look)[0]);
    wide_of(text, look.word("font"), weight) * size
}

/// `text` with the middle of its line at `y`. What there is no room for is left out.
#[must_use]
pub fn write_at(frame: &Frame, text: &str, x: f64, y: f64, words: Words) -> String {
    let look = &frame.look;
    let Words {
        size, color, at, room, ..
    } = words;
    let weight = words.weight.unwrap_or_else(|| weights_of(look)[0]);
    let font = words.font.or_else(|| look.word("font"));
    let wide = |shown: &str| wide_of(shown, font, weight) * size;
    let mut shown = text.to_owned();
    while room.is_some_and(|room| js::length(&shown) > 1 && wide(&shown) > room) {
        let mut rest = shown.strip_suffix('…').unwrap_or(&shown).chars();
        rest.next_back();
        shown = format!("{}…", rest.as_str().trim_end_matches(is_space));
        if js::length(&shown) <= 2 {
            break;
        }
    }
    let Some(noted) = &frame.noted else {
        let how = words::Words {
            size,
            color,
            paint: words.paint,
            font,
            weight,
            at,
            spaced: words.spaced,
        };
        return say(&shown, x, y + size * 0.36, how);
    };
    let wide = wide(&shown);
    let left = match at {
        At::Left => x,
        At::Middle => x - wide / 2.0,
        At::Right => x - wide,
    };
    let mut noted = noted.borrow_mut();
    let written = Written {
        text: shown,
        part: noted.part,
        room: Room {
            x: left,
            y: y - size * 0.36,
            wide,
            high: size * 0.72,
        },
        color: color.to_owned(),
        size,
        weight,
    };
    noted.words.push(written);
    String::new()
}
