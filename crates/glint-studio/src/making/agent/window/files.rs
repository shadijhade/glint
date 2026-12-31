//! The files in a window, as a list under the names of its columns.

use super::frame::Frame;
use super::glass::card_fill;
use super::hues::kind_on;
use super::layout::{Words, row_of, weights_of, wide_in, write_at};
use super::pictures::{file_at, folder_at, sized_sign_at};
use super::shapes::{line_at, line_round, marked_at};
use super::tones::{READS, Tone, read_on};
use crate::making::modes::says;
use crate::making::poster::cut::{ANYTHING, boxed};
use crate::making::poster::look::{ANY, Room, clipped, cornered, filled, round_of};
use crate::making::poster::words::At;
use glint_model::num::nearest_f64;

/// What is in the folder.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct File {
    /// Its kind.
    pub kind: &'static str,
    /// Its name.
    pub name: &'static str,
    /// When it was changed.
    pub date: &'static str,
    /// What kind it is, in words.
    pub sort: &'static str,
    /// How large it is. A folder doesn't say.
    pub size: &'static str,
    /// How long the bar behind its size is, for a large one.
    pub bar: f64,
}

const fn file(
    kind: &'static str,
    name: &'static str,
    date: &'static str,
    sort: &'static str,
    size: &'static str,
    bar: f64,
) -> File {
    File {
        kind,
        name,
        date,
        sort,
        size,
        bar,
    }
}

/// All that is in it.
pub const FILES: [File; 13] = [
    file("folder", "Atlas", "Mar 9, 2026 5:40 PM", "File folder", "", 0.0),
    file("folder", "Harbor", "Mar 2, 2026 9:12 AM", "File folder", "", 0.0),
    file("folder", "Nimbus", "Feb 27, 2026 4:05 PM", "File folder", "", 0.0),
    file(
        "image",
        "Bay at dawn.jpg",
        "Mar 11, 2026 6:21 AM",
        "JPG image",
        "4.6 MB",
        0.12,
    ),
    file(
        "document",
        "Brief.docx",
        "Mar 10, 2026 2:30 PM",
        "Word document",
        "38 KB",
        0.0,
    ),
    file(
        "sheet",
        "Budget.xlsx",
        "Mar 6, 2026 11:48 AM",
        "Excel sheet",
        "112 KB",
        0.0,
    ),
    file("video", "Intro.mp4", "Mar 4, 2026 7:02 PM", "MP4 video", "38.4 MB", 1.0),
    file(
        "audio",
        "Mixtape.mp3",
        "Jan 18, 2026 8:15 PM",
        "MP3 audio",
        "5.1 MB",
        0.13,
    ),
    file(
        "code",
        "site.ts",
        "Mar 11, 2026 3:33 PM",
        "TypeScript file",
        "12 KB",
        0.0,
    ),
    file(
        "archive",
        "Sources.zip",
        "Feb 14, 2026 1:20 PM",
        "ZIP archive",
        "21.7 MB",
        0.57,
    ),
    file(
        "pdf",
        "Terms.pdf",
        "Jan 5, 2026 10:00 AM",
        "PDF document",
        "240 KB",
        0.0,
    ),
    file("text", "Notes.txt", "Mar 1, 2026 8:09 AM", "Text file", "3 KB", 0.0),
    file(
        "slides",
        "Pitch.pptx",
        "Feb 20, 2026 9:44 AM",
        "PowerPoint file",
        "8.2 MB",
        0.21,
    ),
];
/// The one of them that is selected.
pub const SELECTED: usize = 3;

/// Where the columns begin, and where the last one ends.
#[derive(Clone, Copy)]
struct Columns {
    dates: f64,
    types: f64,
    right: f64,
}

/// The names of the columns and a row for each file, as far as there is room.
#[must_use]
pub fn list_in(frame: &Frame, room: Room) -> String {
    let look = &frame.look;
    let Room { x, y, wide, high } = room;
    let tone = &frame.tones.files;
    let [_, medium, _] = weights_of(look);
    let right = x + wide;
    let columns = Columns {
        dates: x + wide * 0.435,
        types: x + wide * 0.68,
        right,
    };
    let weight = Some(medium);
    let quiet = Words {
        weight,
        ..Words::small(&tone.quiet)
    };
    let heading = |text: &str, at: f64, words: Words| write_at(frame, text, at, y + 16.0, words);
    let is_cards = look.chosen("rows") == "cards";
    let tall = row_of(look, 32.0) + if is_cards { 4.0 } else { 0.0 };
    let air = if is_cards { 2.0 } else { 1.0 };
    let more = if is_cards { 2.0 } else { 0.0 };
    let mut rows = String::new();
    for (nth, one) in FILES.iter().enumerate() {
        let far = nearest_f64(nth) * tall;
        if 32.0 + far >= high {
            break;
        }
        let row = Room {
            x: x + 6.0,
            y: y + 32.0 + far + more + air,
            wide: wide - 12.0,
            high: tall - air * 2.0,
        };
        rows += &row_in(frame, one, nth, row, columns);
    }
    let inside = Room {
        x,
        y: y + 32.0,
        wide,
        high: (high - 32.0).max(0.0),
    };
    let named = Words {
        color: &tone.text,
        ..quiet
    };
    let sorted = x + 24.0 + wide_in(look, "Name", 12.0, weight);
    let at = At::Right;
    [
        heading("Name", x + 12.0, named),
        sized_sign_at(frame, "chevron-up", [sorted, y + 16.0], &tone.text, 12.0, 1.0),
        heading("Date modified", columns.dates, quiet),
        heading("Type", columns.types, quiet),
        heading("Size", right - 12.0, Words { at, ..quiet }),
        line_at(x, y + 31.0, wide, 1.0, &tone.border),
        clipped(look, "rows", &cornered(inside, [0.0; 4]), &rows),
    ]
    .concat()
}

/// The colors of a file, which are others where a whole color marks it.
#[must_use]
pub fn tone_for(frame: &Frame, is_card: bool, is_selected: bool) -> &Tone {
    let tones = &frame.tones;
    if is_selected && frame.look.chosen("marks") == "solid" {
        &tones.mark
    } else if is_card {
        &tones.card
    } else {
        &tones.files
    }
}

/// What color the name of a file is written in.
#[must_use]
pub fn ink_for(frame: &Frame, kind: &str, tone: &Tone) -> String {
    let names = frame.look.chosen("names");
    if names == "kinds" || (names == "folders" && kind == "folder") {
        read_on(&kind_on(frame, tone, kind), &tone.ground, READS)
    } else {
        tone.text.clone()
    }
}

fn row_in(frame: &Frame, one: &File, nth: usize, room: Room, columns: Columns) -> String {
    let look = &frame.look;
    let tones = &frame.tones;
    let Room { x, y, wide, high } = room;
    let Columns { dates, types, right } = columns;
    let is_selected = nth == SELECTED;
    let is_card = look.chosen("rows") == "cards";
    let on = if is_card { &tones.card } else { &tones.files };
    let tone = tone_for(frame, is_card, is_selected);
    let round = round_of(look, "Rows", 6.0, ANY);
    let has_stripes = look.theme.get("stripes").is_some_and(says);
    let is_striped = has_stripes && nth % 2 == 1 && !is_card && !is_selected;
    let middle = y + high / 2.0;
    // In a wide font the days are said without the time.
    let is_long = wide_in(look, "Mar 11, 2026 6:21 AM", 12.5, None) > types - dates - 10.0;
    let date = one.date.split_once(" 2026").filter(|_| is_long);
    let date = date.map_or_else(|| one.date.to_owned(), |(day, _)| format!("{day} 2026"));
    let quiet = Words {
        size: 12.5,
        ..Words::of(&tone.quiet)
    };
    let counted = Words {
        font: look.word("numberFont"),
        ..quiet
    };
    let name = Words {
        color: &ink_for(frame, one.kind, tone),
        room: Some(dates - x - 42.0),
        ..Words::of("")
    };
    let mut drawn = String::new();
    if is_card {
        drawn += &boxed(look, "Rows", room, round, &card_fill(look, &on.card));
        if !is_selected {
            drawn += &line_round(look, "Rows", room, round, &on.line);
        }
    }
    if is_striped {
        drawn += &boxed(look, "Rows", room, round, &filled(&tone.hover.0, tone.hover.1 / 2.0));
    }
    if is_selected {
        drawn += &marked_at(look, "Rows", room, [on, &tones.mark], &on.selected, round, false);
    }
    // There also in a window without lines, as whoever asks for ruled rows means these.
    if look.chosen("rows") == "ruled" {
        let files = &tones.files;
        let line = if files.line.1 > 0.0 {
            files.line.clone()
        } else {
            (files.text.clone(), 0.09)
        };
        drawn += &line_at(x, y + high, wide, 1.0, &line);
    }
    drawn += &if one.kind == "folder" {
        folder_at(frame, tone, x + 6.0, middle - 9.0, 18.0, "folder")
    } else {
        file_at(frame, tone, x + 6.0, middle - 9.0, 18.0, one.kind, one.name)
    };
    drawn += &write_at(frame, one.name, x + 33.0, middle, name);
    drawn += &write_at(frame, &date, dates, middle, counted);
    let sort = Words {
        room: Some(right - types - 78.0),
        ..quiet
    };
    drawn += &write_at(frame, one.sort, types, middle, sort);
    if one.bar > 0.0 {
        let long = 84.0 * one.bar;
        let round = round_of(look, "Controls", 4.0, ANY);
        let room = Room {
            x: right - 11.0 - long,
            y: middle - 9.0,
            wide: long,
            high: 18.0,
        };
        drawn += &boxed(look, ANYTHING, room, round, &filled(&tone.text, 0.07));
    }
    if !one.size.is_empty() {
        let at = At::Right;
        drawn += &write_at(frame, one.size, right - 16.0, middle, Words { at, ..counted });
    }
    drawn
}
