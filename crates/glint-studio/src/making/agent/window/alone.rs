//! One drawing of a theme by itself, on its light and on its dark side: large enough to be judged, and as large as it
//! is seen in a window.

use super::Sides;
use super::behind::{FROM_CENTER, FROM_START};
use super::frame::{Frame, HIGH, WIDE as WINDOW, frame_of, look_in};
use super::frames::{cut_part, frame_at};
use super::head;
use super::layout::{Words, layout_of, write_at};
use super::pictures::{button_at, ending_at, folder_at, open_folder_at, page_at, place_at};
use super::several::apart;
use super::shapes::fill_with;
use super::stickers::{Kind, Motif, Spot, motif_at, wide_of_motif};
use super::tones::Tone;
use super::top::OWN_BUTTON;
use crate::making::agent::names::{HALVES, Named, Use as For};
use crate::making::js;
use crate::making::poster::cut::boxed;
use crate::making::poster::drawings::{Use, box_of, drawing_for, placed};
use crate::making::poster::look::{ANY, Room, clipped, cornered, filled, lined, n, painted, path, rect, round_of};
use crate::making::poster::words::At;
use crate::making::theme::Theme;
use glint_model::num::nearest_f64;
use glint_model::style::Drawings;
use std::fmt::Write as _;

/// How wide the picture is, and how far things are from its edges and from each other.
const WIDE: f64 = 1040.0;
const AIR: f64 = 24.0;
/// How high a small drawing is where it is to be judged.
const LARGE: f64 = 176.0;

/// How high one is in a window: beside a file, a place and anything else.
const fn sizes_of(used: For) -> &'static [f64] {
    match used {
        For::Folder | For::File | For::Ending => &[96.0, 48.0, 18.0],
        For::Place => &[24.0, 16.0],
        For::Button => &[28.0, OWN_BUTTON],
        _ => &[96.0, 48.0, 24.0],
    }
}

/// What is drawn on one side, and how high that is.
struct Half {
    drawn: String,
    high: f64,
}

/// The drawing `name` of `theme`, on each side that has it, and the room of all.
#[must_use]
pub fn alone_in(theme: &Theme, sides: &Sides, name: &str, named: &Named) -> (String, Room) {
    let all = match named.side {
        Some(side) => vec![side],
        None => vec!["light", "dark"],
    };
    let is_below = named.used == For::Head;
    let wide = if is_below { WIDE } else { WIDE / nearest_f64(all.len()) };
    let halves: Vec<Half> = all
        .iter()
        .map(|side| {
            let is_dark = *side == "dark";
            let frame = frame_of(theme, is_dark, sides.of(is_dark), wide, 0.0);
            let Half { drawn, high } = half_in(&frame, name, named);
            // The two sides have the same names for what isn't the same in them.
            let drawn = format!("<defs>{}</defs>{drawn}", frame.look.defs.all());
            let drawn = apart(&drawn, &format!("{side}-"));
            Half { drawn, high }
        })
        .collect();
    let high = halves.first().map_or(0.0, |half| half.high);
    let mut drawn = String::new();
    for (nth, half) in halves.iter().enumerate() {
        let far = nearest_f64(nth);
        let at = if is_below {
            format!("0 {}", n(far * high))
        } else {
            format!("{} 0", n(far * wide))
        };
        let _ = write!(drawn, r#"<g transform="translate({at})">{}</g>"#, half.drawn);
    }
    let room = Room {
        x: 0.0,
        y: 0.0,
        wide: WIDE,
        high: if is_below { high * nearest_f64(all.len()) } else { high },
    };
    (drawn, room)
}

fn half_in(frame: &Frame, name: &str, named: &Named) -> Half {
    match named.used {
        For::Scene => scene_in(frame),
        For::Head => head_in(frame),
        For::Pattern => tiles_in(frame),
        For::Frame => rooms_in(frame, named.kind.as_deref().unwrap_or_default()),
        For::Folder if folder_of(name).is_some() => half_of(frame, name),
        _ => small_in(frame, name, named),
    }
}

/// The window's color on a side, as wide as the side is.
fn ground_in(frame: &Frame, high: f64) -> String {
    let paint = painted(&frame.look, &frame.tones.window.fill, 1.0);
    rect(0.0, 0.0, frame.wide, high, 0.0, &paint)
}

/// A drawing in a room of its own, beyond which nothing of it is seen.
fn drawn_in(frame: &Frame, tone: &Tone, name: &str, room: Room, color: &str) -> String {
    let Some(drawing) = drawing_for(&frame.look, name).filter(|drawing| !drawing.is_empty()) else {
        return String::new();
    };
    let used = Use {
        name,
        color,
        ..Use::default()
    };
    let drawn = placed(&look_in(frame, tone), drawing, room, used);
    clipped(&frame.look, name, &cornered(room, [0.0; 4]), &drawn)
}

/// How wide and how high the theme's drawing `name` is.
fn size_of(frame: &Frame, name: &str) -> (f64, f64) {
    box_of(drawing_for(&frame.look, name).unwrap_or_default())
}

/// All of a scene.
fn scene_in(frame: &Frame) -> Half {
    let wide = frame.wide;
    let window = &frame.tones.window;
    let (across, down) = size_of(frame, "scene");
    let high = WIDE.min((wide * down) / across);
    let room = Room {
        x: 0.0,
        y: 0.0,
        wide,
        high,
    };
    Half {
        drawn: [
            ground_in(frame, high),
            drawn_in(frame, window, "scene", room, &window.accent),
        ]
        .concat(),
        high,
    }
}

/// All of a head, with marks under it: what only wide windows have room for, where the name is, which makes it paler,
/// and what is as it was drawn: its end, and in a small window also its start where the name is in the middle.
fn head_in(frame: &Frame) -> Half {
    let Frame { look, tones, .. } = frame;
    let wide = frame.wide;
    let (across, down) = size_of(frame, "head");
    let foot = 400.0_f64.min((wide * down) / across);
    let room = Room {
        x: 0.0,
        y: 0.0,
        wide,
        high: foot,
    };
    let tone = tones.head.as_ref().unwrap_or(&tones.files);
    let in_window = frame.sized(WINDOW, HIGH);
    let head = head::head_in(&in_window, layout_of(&in_window).files).room;
    // The drawing is as high as the head there, and ends where that does.
    let shown = if head.high > 0.0 {
        wide.min((foot * head.wide) / head.high)
    } else {
        0.0
    };
    let is_middle = look.chosen("headAlign") == "center";
    let strong = shown * if is_middle { 0.5 - FROM_CENTER } else { 1.0 - FROM_START };
    let under = |from: f64, to: f64, color: &str, words: &str| {
        let way = format!("M{} {}v5H{}v-5", n(from + 1.0), n(foot + 5.0), n(to - 1.0));
        let said = Words {
            size: 10.0,
            room: Some(to - from - 6.0),
            ..Words::of(color)
        };
        [
            path(&way, &lined(color, 1.5, 1.0)),
            write_at(frame, words, from + 3.0, foot + 20.0, said),
        ]
        .concat()
    };
    let (start, end) = (wide - shown, wide - strong);
    let first = if is_middle { start + strong } else { start };
    let mut drawn = rect(0.0, 0.0, wide, foot + 34.0, 0.0, &filled(&tone.ground, 1.0));
    drawn += &drawn_in(frame, tone, "head", room, &tone.accent);
    if start > 60.0 {
        drawn += &under(0.0, start, &tone.quiet, "only in wider windows");
    }
    if is_middle {
        drawn += &under(start, first, &tone.accent, "in full");
    }
    drawn += &under(first, end, &tone.quiet, "paler, behind the name");
    drawn += &under(end, wide, &tone.accent, "in full");
    Half {
        drawn,
        high: foot + 34.0,
    }
}

/// A pattern as it is laid all over the window, with all of its color.
fn tiles_in(frame: &Frame) -> Half {
    let look = &frame.look;
    let (across, down) = size_of(frame, "pattern");
    let high = 360.0;
    let room = Room {
        x: 0.0,
        y: 0.0,
        wide: across,
        high: down,
    };
    let color = look.color("patternColor");
    let tile = drawn_in(frame, &frame.tones.window, "pattern", room, color);
    let size = format!(
        r#"width="{}" height="{}" patternUnits="userSpaceOnUse""#,
        n(across),
        n(down)
    );
    look.defs
        .set("tile", format!(r#"<pattern id="tile" {size}>{tile}</pattern>"#));
    let all = rect(0.0, 0.0, frame.wide, high, 0.0, r#"fill="url(#tile)""#);
    Half {
        drawn: [ground_in(frame, high), all].concat(),
        high,
    }
}

/// How wide and how high the rooms are that a frame goes round in a window, as far as there is so much width.
fn rooms_of(part: &str, wide: f64) -> &'static [[f64; 2]] {
    match part {
        "sheet" => &[[472.0, 210.0], [260.0, 130.0]],
        "card" => &[[130.0, 150.0], [250.0, 210.0]],
        "panel" => &[[230.0, 190.0], [190.0, 90.0]],
        "head" if wide > WINDOW / 2.0 => &[[720.0, 100.0], [472.0, 74.0]],
        "head" => &[[472.0, 100.0], [472.0, 74.0]],
        "bar" => &[[472.0, 44.0], [300.0, 40.0]],
        "field" => &[[472.0, 34.0], [180.0, 28.0]],
        "button" => &[[130.0, 32.0], [80.0, 28.0], [32.0, 32.0]],
        // What is selected: a row in a list, and a tile.
        _ => &[[472.0, 30.0], [130.0, 150.0]],
    }
}

/// A frame round rooms as large as those that it goes round in a window. In each stands how large it is.
fn rooms_in(frame: &Frame, part: &str) -> Half {
    let Frame { look, tones, .. } = frame;
    let files = &tones.files;
    // What it is on, the colors of what is in it, and what it lies over there.
    let (ground, tone, under) = match part {
        "sheet" => (&tones.window.round, files, fill_with(&files.sheet)),
        "card" => (&files.ground, &tones.card, filled(&tones.card.card, 1.0)),
        "panel" => (&files.ground, files, filled(&files.panel, 1.0)),
        "head" => {
            let head = tones.head.as_ref().unwrap_or(files);
            (&files.ground, head, painted(look, &head.fill, 1.0))
        }
        "bar" => (&files.ground, &tones.bar, filled(&tones.bar.panel, 1.0)),
        "field" => (&tones.title.round, &tones.title, fill_with(&tones.title.glass)),
        "button" => (&files.ground, files, fill_with(&files.hover)),
        // An own frame marks what is selected by itself.
        _ => (&files.ground, files, filled(&files.ground, 1.0)),
    };
    let round = round_of(look, if part == "field" { "Controls" } else { "Panels" }, 6.0, ANY);
    let cut = cut_part(part);
    let (mut x, mut y, mut tall) = (AIR, AIR, 0.0_f64);
    let mut all = String::new();
    for [wide, high] in rooms_of(part, frame.wide) {
        if x > AIR && x + wide > frame.wide - AIR {
            (x, y, tall) = (AIR, y + tall + AIR, 0.0);
        }
        let room = Room {
            x,
            y,
            wide: *wide,
            high: *high,
        };
        let said = Words {
            size: 11.0,
            at: At::Middle,
            ..Words::of(&tone.quiet)
        };
        let words = format!("{} × {}", js::text(*wide), js::text(*high));
        // One that is too small for the words has none.
        let words = if *wide > 70.0 {
            write_at(frame, &words, x + wide / 2.0, y + high / 2.0, said)
        } else {
            String::new()
        };
        all += &boxed(look, cut, room, round, &under);
        all += &frame_at(look, tone, part, room).unwrap_or_default();
        all += &words;
        x += wide + AIR;
        tall = tall.max(*high);
    }
    let high = y + tall + AIR;
    Half {
        drawn: [rect(0.0, 0.0, frame.wide, high, 0.0, &filled(ground, 1.0)), all].concat(),
        high,
    }
}

/// The folder that `name` is a half of, if it is one of an open folder: "folder" for "folder-back".
fn folder_of(name: &str) -> Option<&str> {
    let base = Drawings::of_both(name);
    HALVES
        .iter()
        .find_map(|(half, _)| base.strip_suffix(half)?.strip_suffix('-'))
}

/// One half of an open folder, and the whole one where the theme has the other half too.
fn half_of(frame: &Frame, name: &str) -> Half {
    let tone = &frame.tones.files;
    let folder = folder_of(name).unwrap_or_default();
    let alone = folder_at(frame, tone, AIR, AIR, LARGE, Drawings::of_both(name));
    let open = [(LARGE, AIR * 2.0 + LARGE), (96.0, AIR * 3.0 + LARGE * 2.0)];
    let open =
        open.map(|(size, x)| open_folder_at(frame, tone, x, AIR + LARGE - size, size, folder).unwrap_or_default());
    let high = LARGE + AIR * 2.0;
    Half {
        drawn: [
            rect(0.0, 0.0, frame.wide, high, 0.0, &filled(&tone.ground, 1.0)),
            alone,
            open.concat(),
        ]
        .concat(),
        high,
    }
}

/// A small drawing in each size that it has somewhere.
#[expect(clippy::float_cmp, reason = "the first size is the large one")]
fn small_in(frame: &Frame, name: &str, named: &Named) -> Half {
    let tones = &frame.tones;
    let wide = frame.wide;
    let used = named.used;
    let kind = named.kind.as_deref().unwrap_or_default();
    let tone = match used {
        For::Place => &tones.rail,
        For::Button => &tones.title,
        _ => &tones.files,
    };
    let motif = Motif {
        kind: Kind::Own,
        name: name.to_owned(),
    };
    let put = |x: f64, y: f64, size: f64| match used {
        For::Folder => folder_at(frame, tone, x, y, size, name),
        For::File => page_at(frame, tone, x, y, size, kind),
        For::Place => place_at(frame, tone, x, y, size, kind, None),
        For::Ending => ending_at(frame, tone, x, y, size, kind).unwrap_or_default(),
        For::Button => button_at(frame, tone, kind, x, y, size).unwrap_or_default(),
        _ => {
            let spot = Spot {
                x: x + wide_of_motif(frame, &motif, size) / 2.0,
                y: y + size / 2.0,
                high: size,
                color: &tone.accent,
            };
            motif_at(frame, tone, &motif, &spot)
        }
    };
    let shape = if used == For::Sticker {
        wide_of_motif(frame, &motif, 1.0)
    } else {
        1.0
    };
    // One that is much wider than high still leaves room for the small ones.
    let large = LARGE.min((wide * 0.5) / shape);
    let high = LARGE + AIR * 2.0;
    let mut x = AIR;
    let mut all = String::new();
    for size in std::iter::once(large).chain(sizes_of(used).iter().copied()) {
        let (from, top) = (x, AIR + LARGE - size);
        x += size * shape + AIR;
        if x > wide {
            continue;
        }
        let words = Words {
            size: 10.0,
            ..Words::of(&tone.quiet)
        };
        let words = if size == large {
            String::new()
        } else {
            write_at(frame, &js::text(size), from, high - 12.0, words)
        };
        all += &put(from, top, size);
        all += &words;
    }
    // Folders and files lie on the sheet, and all others on the window.
    let ground = if matches!(used, For::Folder | For::File | For::Ending) {
        &tone.ground
    } else {
        &tone.round
    };
    Half {
        drawn: [rect(0.0, 0.0, wide, high, 0.0, &filled(ground, 1.0)), all].concat(),
        high,
    }
}
