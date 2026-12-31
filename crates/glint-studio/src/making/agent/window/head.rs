//! The head over the files: the folder's name and its picture, what is behind them, and how much there is of each kind.

use super::behind::{Line, Worded, far_for, scene_in, under_lines, veiled};
use super::frame::{Frame, look_in};
use super::frames::frame_at;
use super::hues::kind_on;
use super::layout::{Words, behind_head, has_banner, pill_of, sheet_round, weights_of, wide_in, write_at};
use super::pictures::{folder_at, sized_sign_at};
use super::shapes::{LIES, fill_with, line_round};
use super::stickers::{out_of_head, passes, some_stuck_in};
use super::tones::{Tone, wash_in};
use crate::making::poster::carved::{has_effect, spaced_by, spacing_of, written as written_with};
use crate::making::poster::cut::{ANYTHING, boxed};
use crate::making::poster::drawings::{Use, box_of, drawing_for, placed};
use crate::making::poster::look::{
    ANY, DOWN, Look, Room, clipped, cornered, disc, filled, laid, painted, rect, round_of, shaded,
};
use crate::making::poster::still::specks_on;
use crate::making::poster::words::{At, wide_of};
use glint_model::num::nearest_f64;

/// How large the parts of a head are: the picture, the name and its line, the facts, and the air round them.
struct Size {
    picture: f64,
    title: f64,
    line: f64,
    facts: f64,
    over: f64,
    under: f64,
    gap: f64,
}

fn size_of(head: &str) -> Size {
    let [picture, title, line, facts, over, under, gap] = match head {
        "small" => [24.0, 17.0, 24.0, 12.0, 8.0, 6.0, 6.0],
        "large" => [52.0, 30.0, 36.0, 12.0, 18.0, 10.0, 12.0],
        "huge" => [72.0, 44.0, 52.0, 14.0, 26.0, 12.0, 16.0],
        "poster" => [96.0, 72.0, 80.0, 14.0, 26.0, 14.0, 16.0],
        _ => [40.0, 22.0, 28.0, 12.0, 14.0, 8.0, 10.0],
    };
    Size {
        picture,
        title,
        line,
        facts,
        over,
        under,
        gap,
    }
}

/// How heavy the name is that a theme has so, where all text is as heavy as Glint comes.
fn heft_of(weight: &str) -> f64 {
    match weight {
        "thin" => 300.0,
        "regular" => 400.0,
        "heavy" => 900.0,
        _ => 600.0,
    }
}

/// The kinds that a head counts: what each is called, how many there are, and the kind that has its color.
const FACTS: [(&str, u32, &str); 7] = [
    ("Folders", 3, "folder"),
    ("Documents", 3, "document"),
    ("Images", 1, "image"),
    ("Videos", 1, "video"),
    ("Audio", 1, "audio"),
    ("Archives", 1, "archive"),
    ("Code and text", 1, "code"),
];

/// How far down a scene its heart is, which a head shows that has the scene behind it.
fn heart_of(scene: &str) -> f64 {
    match scene {
        "planets" | "clouds" => 0.35,
        "own" | "sunset" | "rays" => 0.5,
        _ => 0.68,
    }
}

/// What a head says of the folder.
const SAID: &str = "3 folders · 8 files · 70.2 MB";

/// The head at the top of a room.
#[derive(Debug, Clone, PartialEq)]
pub struct Head {
    /// The head.
    pub drawn: String,
    /// What goes out over its top.
    pub out: String,
    /// Where it ends.
    pub foot: f64,
    /// Its room.
    pub room: Room,
}

/// Where the parts of a head are.
struct Plan<'look> {
    size: Size,
    /// Whether all is in the middle, one under the other.
    is_stacked: bool,
    room: Room,
    foot: f64,
    /// How high it is without the air round it and the line under it.
    tall: f64,
    /// The name, how large and how heavy it is, and its font.
    name: &'static str,
    title: f64,
    heft: f64,
    font: Option<&'look str>,
    /// How wide the name is alone, and all that is written.
    name_wide: f64,
    words: f64,
    /// The room of the picture, its end, and where the words begin.
    before: f64,
    left: f64,
    at: f64,
    name_top: f64,
    middle: f64,
}

/// How high all is that is written.
fn block_of(size: &Size, is_small: bool) -> f64 {
    if is_small {
        size.line
    } else {
        size.line + size.facts + 4.0
    }
}

fn plan_of<'look>(look: &'look Look, cover: &str, from: Room) -> Plan<'look> {
    let is_small = look.chosen("head") == "small";
    let size = size_of(look.chosen("head"));
    let is_middle = look.chosen("headAlign") == "center";
    // In the middle all of it is one under the other, but for the smallest, which stays on its line.
    let is_stacked = is_middle && !is_small;
    let has_picture = look.is_on("headPicture");
    let block = block_of(&size, is_small);
    let chips = if look.is_on("headChips") { 40.0 } else { 0.0 };
    let tall = if is_stacked {
        (if has_picture { size.picture + 8.0 } else { 0.0 }) + block + chips
    } else {
        (if has_picture { size.picture + 4.0 } else { 0.0 })
            .max(block)
            .max(32.0)
    };
    // A card has some of the sheet round it.
    let [beside, above, below] = if cover == "card" { [8.0, 8.0, 4.0] } else { [0.0; 3] };
    let band = if look.is_on("headBand") { size.gap + 2.0 } else { 0.0 };
    let room = Room {
        x: from.x + beside,
        y: from.y + above,
        wide: from.wide - beside * 2.0,
        high: size.over + tall + band + size.under,
    };
    let name = match look.chosen("headCase") {
        "upper" => "STUDIO",
        "lower" => "studio",
        _ => "Studio",
    };
    let heft = heft_of(look.chosen("headWeight"));
    let heft = heft.max((heft + weights_of(look)[0] - 400.0).min(700.0));
    let font = look.word("headFont").or_else(|| look.word("font"));
    // As large as such a head has it, or as there is room for all of it.
    let portion = match (is_middle, cover) {
        (true, "scene") => 0.58,
        (true, _) => 0.8,
        (false, _) => 0.62,
    };
    let space = (from.wide - if has_picture { size.picture + 40.0 } else { 24.0 }) * portion;
    let wide = |title: f64| (wide_of(name, font, heft) + spaced_by(look, name)) * title;
    let most = size.title;
    let title = if most <= 22.0 {
        most
    } else {
        (most * (space / wide(most)).min(1.0)).max(22.0)
    };
    let name_wide = wide(title);
    let facts_wide = wide_in(look, SAID, size.facts, None);
    let words = if is_small {
        name_wide + 10.0 + facts_wide
    } else {
        name_wide.max(facts_wide)
    };
    let before = if has_picture { size.picture + 27.0 } else { 0.0 };
    let (start, end, top) = (room.x + 12.0, room.x + room.wide - 12.0, room.y + size.over);
    let middle = if is_stacked {
        f64::midpoint(start, end)
    } else {
        top + tall / 2.0
    };
    let left = if is_middle && !is_stacked {
        start.max(start + (end - start - before - words) / 2.0 - 12.0)
    } else {
        start
    };
    // Where the name is written: its line is as high for all of them, whatever there is room for.
    let at = if is_stacked {
        middle - words / 2.0
    } else {
        left + before
    };
    let name_top = if is_stacked {
        top + if has_picture { size.picture + 8.0 } else { 0.0 }
    } else {
        middle - block / 2.0
    };
    Plan {
        is_stacked,
        room,
        foot: room.y + room.high + below,
        tall,
        name,
        title,
        heft,
        font,
        name_wide,
        words,
        before,
        left,
        at,
        name_top,
        middle,
        size,
    }
}

/// Draws the head at the top of a room.
#[must_use]
pub fn head_in(frame: &Frame, from: Room) -> Head {
    let look = &frame.look;
    if look.chosen("head") == "hidden" {
        return Head {
            drawn: String::new(),
            out: String::new(),
            foot: from.y,
            room: Room { high: 0.0, ..from },
        };
    }
    let cover = behind_head(look);
    let tone = frame.tones.head.as_ref().unwrap_or(&frame.tones.files);
    let is_small = look.chosen("head") == "small";
    let plan = plan_of(look, cover, from);
    let room = plan.room;
    // A head that is one line has words all over it.
    let share = if plan.is_stacked {
        plan.words / 2.0
    } else {
        12.0 + plan.before + plan.words
    };
    let far = if is_small {
        2.0
    } else {
        far_for(plan.is_stacked, share / room.wide)
    };
    let mut drawn = behind(frame, cover, Worded { room, far }, tone);
    // One that the theme has drawn is round the head whatever is behind that.
    drawn += &frame_at(look, tone, "head", room).unwrap_or_default();
    if !is_small {
        let letters = plan.title * 0.9;
        let line = |y: f64, high: f64, color| Line {
            room: Room {
                x: plan.at,
                y,
                wide: plan.words,
                high,
            },
            color,
        };
        let lines = [
            line(
                plan.name_top + (plan.size.line - letters) / 2.0,
                letters,
                tone.text.as_str(),
            ),
            line(plan.name_top + plan.size.line, plan.size.facts + 4.0, &tone.quiet),
        ];
        drawn += &stuck_under(frame, room, tone, &lines);
    }
    drawn += &said_in(frame, &plan, tone, is_small);
    let (start, end) = (room.x + 12.0, room.x + room.wide - 12.0);
    if look.is_on("headBand") {
        let y = room.y + plan.size.over + plan.tall + plan.size.gap;
        drawn += &band_in(frame, start, end, y, tone);
    }
    let out = if is_small {
        String::new()
    } else {
        out_of_head(frame, room, tone)
    };
    Head {
        drawn,
        out,
        foot: plan.foot,
        room,
    }
}

/// The picture of the folder, its name, what is said of it, and the chips.
fn said_in(frame: &Frame, plan: &Plan, tone: &Tone, is_small: bool) -> String {
    let look = &frame.look;
    let Plan {
        size,
        room,
        middle,
        name_top,
        at,
        ..
    } = plan;
    let (start, end) = (room.x + 12.0, room.x + room.wide - 12.0);
    let written = Words {
        size: plan.title,
        weight: Some(plan.heft),
        font: plan.font,
        spaced: spacing_of(look),
        ..Words::of(&tone.text)
    };
    // Where only what is written is asked for, once is enough.
    let name_at = |x: f64, y: f64, words: Words| {
        if !has_effect(look) || frame.noted.is_some() {
            return write_at(frame, plan.name, x, y, words);
        }
        written_with(
            look,
            [&tone.text, &tone.accent, &tone.ground],
            |[aside, down], paint| {
                let words = Words {
                    paint: Some(paint),
                    ..words
                };
                write_at(frame, plan.name, x + aside, y + down, words)
            },
        )
    };
    let quiet = Words {
        size: size.facts,
        ..Words::of(&tone.quiet)
    };
    let pictured = |left: f64, center: f64| {
        if !look.is_on("headPicture") {
            return String::new();
        }
        let picture = size.picture;
        [
            folder_at(frame, tone, left, center - picture / 2.0, picture, "folder"),
            sized_sign_at(
                frame,
                "chevron-down",
                [left + picture + 9.0, center],
                &tone.quiet,
                12.0,
                0.7,
            ),
        ]
        .concat()
    };
    let chips = |from: f64, middle: f64, is_middle: bool| {
        if look.is_on("headChips") {
            chips_in(frame, [from, end], middle, tone, is_middle)
        } else {
            String::new()
        }
    };
    let second = name_top + size.line + size.facts / 2.0 + 2.0;
    let on_name = name_top + size.line / 2.0;
    if plan.is_stacked {
        let top = room.y + size.over;
        let block = block_of(size, is_small);
        let at = At::Middle;
        return [
            pictured(middle - size.picture / 2.0, top + size.picture / 2.0 + 2.0),
            name_at(*middle, on_name, Words { at, ..written }),
            write_at(frame, SAID, *middle, second, Words { at, ..quiet }),
            chips(start, name_top + block + 24.0, true),
        ]
        .concat();
    }
    [
        pictured(plan.left, *middle),
        name_at(*at, on_name, written),
        if is_small {
            write_at(frame, SAID, at + plan.name_wide + 10.0, middle + 1.5, quiet)
        } else {
            write_at(frame, SAID, *at, second, quiet)
        },
        chips(at + plan.words + 24.0, *middle, false),
    ]
    .concat()
}

/// What is stuck on the head, which gives way to the `lines` that are written there. What goes by stays as it is.
fn stuck_under(frame: &Frame, room: Room, tone: &Tone, lines: &[Line]) -> String {
    let specks = specks_on(&frame.look, "head", room, 1.0);
    let stays = [specks, some_stuck_in(frame, "head", room, tone, |one| !passes(one))].concat();
    let by = some_stuck_in(frame, "head", room, tone, passes);
    if stays.is_empty() {
        by
    } else {
        [under_lines(frame, stays, tone, room, lines), by].concat()
    }
}

/// What is behind the head, over all of its room.
fn behind(frame: &Frame, cover: &str, head: Worded, tone: &Tone) -> String {
    let look = &frame.look;
    let room = head.room;
    let Room { x, y, wide, high } = room;
    match cover {
        "block" => return rect(x, y, wide, high, 0.0, &painted(look, &tone.fill, 1.0)),
        "card" => {
            let paint = painted(look, &tone.fill, 1.0);
            return laid(look, "Sheet", room, sheet_round(look), &paint, &LIES);
        }
        "wash" => {
            let stops = [(0.0, tone.accent.as_str(), wash_in(tone)), (1.0, &tone.accent, 0.0)];
            return rect(x, y, wide, high, 0.0, &shaded(look, &stops, DOWN));
        }
        "scene" => {}
        _ => return String::new(),
    }
    let way = cornered(room, [0.0; 4]);
    let Some(own) = drawing_for(look, "head").filter(|own| !own.is_empty()) else {
        let tone = Tone {
            id: "head",
            ..tone.clone()
        };
        let scene = scene_in(frame, &tone, room, heart_of(look.chosen("scene")), Some(head));
        return clipped(look, "banner", &way, &scene);
    };
    // As high as the head and kept at its end: what there is no room for is gone at its start.
    let (across, down) = box_of(own);
    let long = (across * high) / down;
    let place = Room {
        x: x + wide - long,
        y,
        wide: long,
        high,
    };
    let used = Use {
        name: "head-drawing",
        color: &tone.accent,
        ..Use::default()
    };
    let drawn = placed(&look_in(frame, tone), own, place, used);
    let drawn = veiled(frame, &drawn, "banner", &tone.ground, tone, Some(head));
    clipped(look, "banner", &way, &drawn)
}

/// As many chips as there is room for between two places, and one for the others: at the end, or in the middle.
fn chips_in(frame: &Frame, [from, to]: [f64; 2], middle: f64, tone: &Tone, is_middle: bool) -> String {
    let look = &frame.look;
    let long = |text: &str| wide_in(look, text, 12.0, None);
    let wide = |name: &str, count: u32| 26.0 + long(name) + 6.0 + long(&count.to_string()) + 12.0;
    let (rest, high) = (40.0, 32.0);
    let all = |many: usize| {
        let shown = FACTS.iter().take(many);
        shown.fold(rest, |sum, (name, count, _)| sum + wide(name, *count) + 6.0)
    };
    let Some(shown) = [6, 5, 4, 3, 2, 1].into_iter().find(|many| all(*many) <= to - from) else {
        return String::new();
    };
    let round = pill_of(look, "Controls");
    // Over a picture they have the ground of the files under them.
    let is_on_picture = behind_head(look) == "scene" && has_banner(look);
    let chip = |x: f64, across: f64| {
        let room = Room {
            x,
            y: middle - high / 2.0,
            wide: across,
            high,
        };
        let under = if is_on_picture {
            boxed(look, ANYTHING, room, round, &filled(&tone.ground, 1.0))
        } else {
            String::new()
        };
        let paint = fill_with(&(tone.hover.0.clone(), tone.hover.1 * 0.6));
        [
            under,
            boxed(look, ANYTHING, room, round, &paint),
            line_round(look, ANYTHING, room, round, &tone.line),
        ]
        .concat()
    };
    let small = Words::small(&tone.quiet);
    let mut x = if is_middle {
        (from + to - all(shown)) / 2.0
    } else {
        to - all(shown)
    };
    let mut drawn = String::new();
    for (name, count, kind) in FACTS.iter().take(shown) {
        let across = wide(name, *count);
        let color = kind_on(frame, tone, kind);
        let at = At::Right;
        drawn += &chip(x, across);
        drawn += &disc(x + 16.0, middle, 4.0, &filled(&color, 1.0));
        drawn += &write_at(frame, name, x + 26.0, middle, small);
        let count = count.to_string();
        drawn += &write_at(frame, &count, x + across - 12.0, middle, Words { at, ..small });
        x += across + 6.0;
    }
    let more = format!("+{}", FACTS.len() - shown);
    let at = At::Middle;
    drawn += &chip(x, rest);
    drawn += &write_at(frame, &more, x + rest / 2.0, middle, Words { at, ..small });
    drawn
}

/// The line under the head: how much there is of each kind.
fn band_in(frame: &Frame, from: f64, to: f64, y: f64, tone: &Tone) -> String {
    let all: u32 = FACTS.iter().map(|(_, count, _)| count).sum();
    let room = to - from - nearest_f64(FACTS.len() - 1) * 2.0;
    let round = round_of(&frame.look, "Controls", 1.0, ANY);
    let mut x = from;
    let mut drawn = String::new();
    for (_, count, kind) in FACTS {
        let wide = (room * f64::from(count)) / f64::from(all);
        let paint = filled(&kind_on(frame, tone, kind), 0.6);
        drawn += &rect(x, y, wide, 2.0, round, &paint);
        x += wide + 2.0;
    }
    drawn
}
