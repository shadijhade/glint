//! The sidebar of a window: the open tabs, the places, two disks, a few tags, and Settings at its foot.

use super::frame::Frame;
use super::frames::frame_at;
use super::glass::{Part, glass_in, is_glass};
use super::layout::{FOOT_AIR, Words, row_of, sheet_round, weights_of, wide_in, write_at};
use super::pictures::{folder_at, place_at, sized_sign_at};
use super::shapes::{LIES, fill_with, line_at, line_round, marked_in};
use super::sheet::card_in;
use super::stickers::{clear_in, stuck_in};
use super::tones::{READS, Tone, read_on, seen_in};
use crate::making::poster::carved::{gap_of, has_numbers, has_rail_card, line_at_tab, meter, rule_under, tab_shape};
use crate::making::poster::cut::ANYTHING;
use crate::making::poster::look::{ANY, Room, disc, filled, laid, look_of_tabs, painted, rect, round_of};
use crate::making::poster::words::At;
use glint_model::num::nearest_f64;

const PLACES: [(&str, &str); 9] = [
    ("recent", "Recent"),
    ("gallery", "Gallery"),
    ("home", "Home"),
    ("desktop", "Desktop"),
    ("documents", "Documents"),
    ("downloads", "Downloads"),
    ("pictures", "Pictures"),
    ("music", "Music"),
    ("videos", "Videos"),
];

/// Two disks, and how full each is.
const DISKS: [(&str, f64); 2] = [("Local Disk (C:)", 0.92), ("Drive (D:)", 0.57)];

const TAGS: [(&str, &str, &str); 3] = [
    ("city", "5", "#84cc16"),
    ("launch", "4", "#6366f1"),
    ("film", "2", "#f59e0b"),
];

/// The sidebar in its room, with what it lies on. `air` is what a sheet has over its fill.
#[must_use]
pub fn rail_in(frame: &Frame, room: Room, air: impl Fn(&Tone, Room) -> String) -> String {
    let look = &frame.look;
    let (is_card, gap) = (has_rail_card(look), gap_of(look));
    let tone = &frame.tones.rail;
    let inner = if is_card {
        Room {
            x: room.x + if room.x > 0.0 { gap / 2.0 } else { gap },
            y: room.y,
            wide: room.wide - gap * 1.5,
            high: room.high - gap,
        }
    } else {
        room
    };
    let round = sheet_round(look);
    // With no color of its own an island is a sheet as the files' is. Any other sidebar has its color up to the top, or
    // to the rows that are under tabs in the title bar.
    let is_own = tone.id != "window";
    let ground = if is_card && is_glass(look, Part::Panel) {
        let own = if is_own {
            tone.round.clone()
        } else {
            seen_in(tone, &tone.sheet)
        };
        glass_in(frame, Part::Panel, inner, [round; 4], &own, true)
    } else if is_card {
        let card = if is_own {
            laid(look, "Island", inner, round, &painted(look, &tone.fill, 1.0), &LIES)
        } else {
            [
                card_in(frame, "rail", inner, [round; 4], &tone.sheet, None),
                air(tone, inner),
            ]
            .concat()
        };
        let frame = frame_at(look, tone, "card", inner);
        let edge = frame.unwrap_or_else(|| line_round(look, "Island", inner, round, &tone.line));
        [card, edge].concat()
    } else if is_own {
        let from = if look.chosen("tabs") == "title" { room.y } else { 0.0 };
        let paint = painted(look, &tone.fill, 1.0);
        rect(room.x, from, room.wide, frame.high - from, 0.0, &paint)
    } else {
        String::new()
    };
    [
        ground,
        stuck_in(frame, "sidebar", inner, tone),
        inside_of(frame, inner, tone, is_card),
    ]
    .concat()
}

/// What is in the sidebar while it is written, one thing under the other.
struct Rows<'frame> {
    frame: &'frame Frame,
    tone: &'frame Tone,
    /// Its sides, and how far down there can be something.
    x: f64,
    wide: f64,
    right: f64,
    foot: f64,
    /// How high most rows are.
    row: f64,
    /// Where the next one begins.
    y: f64,
    drawn: String,
}

impl Rows<'_> {
    /// What the next things are.
    fn label(&mut self, text: &str, at: f64) {
        let [.., strong] = weights_of(&self.frame.look);
        let words = Words {
            weight: Some(strong),
            ..Words::small(&self.tone.quiet)
        };
        self.drawn += &write_at(self.frame, text, self.x + 16.0, at, words);
        let room = Room {
            x: self.x,
            y: self.y,
            wide: self.wide,
            high: 0.0,
        };
        self.drawn += &rule_under(&self.frame.look, room, at, &fill_with(&self.tone.border));
    }

    /// A place with its name, its picture so far from the side.
    fn place(&mut self, place: &str, name: &str, x: f64, middle: f64) {
        let Self { frame, tone, .. } = *self;
        self.drawn += &place_at(frame, tone, x, middle - 8.0, 16.0, place, None);
        let words = Words {
            room: Some(self.wide / 2.0 - 38.0),
            ..Words::of(&tone.text)
        };
        self.drawn += &write_at(frame, name, x + 23.0, middle, words);
    }

    /// The open tabs, where the sidebar has them.
    fn tabs(&mut self) {
        let Self {
            frame,
            tone,
            x,
            wide,
            right,
            ..
        } = *self;
        let look = &frame.look;
        self.label("Open tabs", self.y + 14.0);
        self.y += 28.0;
        let tab = row_of(look, 28.0);
        let own = look_of_tabs(look);
        let mark = &frame.tones.mark;
        let on = if own.chosen("marks") == "solid" { mark } else { tone };
        let middle = self.y + tab / 2.0;
        let room = Room {
            x: x + 8.0,
            y: self.y,
            wide: wide - 16.0,
            high: tab,
        };
        let [_, medium, _] = weights_of(look);
        let round = round_of(look, "Tabs", 6.0, ANY);
        let words = Words {
            weight: Some(medium),
            ..Words::of(&on.text)
        };
        let shape = tab_shape(look, room, round, false);
        self.drawn += &if has_numbers(look) {
            line_at_tab(room, false, &tone.accent)
        } else {
            marked_in(&own, shape, room, [tone, mark], &tone.open, false)
        };
        self.drawn += &folder_at(frame, on, x + 18.0, middle - 8.0, 16.0, "folder");
        self.drawn += &write_at(frame, "Studio", x + 42.0, middle, words);
        self.drawn += &sized_sign_at(frame, "x", [right - 21.0, middle], &on.quiet, 12.0, 1.0);
        self.y += tab + 2.0;
        let middle = self.y + tab / 2.0;
        self.drawn += &place_at(frame, tone, x + 18.0, middle - 8.0, 16.0, "downloads", None);
        self.drawn += &write_at(frame, "Downloads", x + 42.0, middle, Words::of(&tone.quiet));
        self.y += tab + 9.0;
        self.drawn += &line_at(x + 8.0, self.y, wide - 16.0, 1.0, &tone.border);
        self.y += 9.0;
    }

    /// The places, two in a row.
    fn places(&mut self) {
        self.label("Quick access", self.y + 12.0);
        self.y += 25.0;
        for (nth, (place, name)) in PLACES.iter().enumerate() {
            let start = if nth % 2 == 1 {
                self.x + self.wide / 2.0 + 8.0
            } else {
                self.x + 14.0
            };
            let middle = self.y + nearest_f64(nth / 2) * self.row + self.row / 2.0;
            self.place(place, name, start, middle);
        }
        self.y += nearest_f64(PLACES.len().div_ceil(2)) * self.row + 8.0;
    }

    /// The disks, and whether there was room for them.
    fn disks(&mut self) -> bool {
        let Self {
            frame, tone, x, wide, ..
        } = *self;
        let tall = row_of(&frame.look, 41.0);
        if self.y + 22.0 + tall > self.foot {
            return false;
        }
        self.label("This PC", self.y + 9.0);
        self.y += 22.0;
        for (name, used) in DISKS {
            if self.y + tall > self.foot {
                return false;
            }
            let middle = self.y + tall / 2.0 - 4.0;
            let (from, long) = (x + 60.0, wide - 78.0);
            let full = (used > 0.9).then(|| read_on(frame.look.color("red"), &tone.ground, READS));
            let bar = match &full {
                Some(full) => filled(full, 1.0),
                None => filled(&tone.quiet, 0.7),
            };
            let chevron = [x + 20.0, middle];
            self.drawn += &sized_sign_at(frame, "chevron-right", chevron, &tone.quiet, 12.0, 0.8);
            self.drawn += &place_at(frame, tone, x + 34.0, middle - 7.0, 16.0, "drive", full.as_deref());
            self.drawn += &write_at(frame, name, from, middle, Words::of(&tone.text));
            let room = Room {
                x: from,
                y: middle + 13.0,
                wide: long,
                high: 4.0,
            };
            self.drawn += &meter(&frame.look, room, used, [&bar, &filled(&tone.text, 0.12)]);
            self.y += tall;
        }
        true
    }

    fn bin(&mut self) {
        if self.y + self.row >= self.foot {
            return;
        }
        let Self { frame, tone, x, .. } = *self;
        let middle = self.y + self.row / 2.0;
        self.drawn += &place_at(frame, tone, x + 34.0, middle - 8.0, 16.0, "bin", None);
        self.drawn += &write_at(frame, "Recycle Bin", x + 60.0, middle, Words::of(&tone.text));
        self.y += self.row + 10.0;
    }

    /// As many tags as there is room for in a line.
    fn tags(&mut self) {
        if self.y + 46.0 >= self.foot {
            return;
        }
        self.label("Tags", self.y + 8.0);
        self.y += 20.0;
        let Self { frame, tone, y, .. } = *self;
        let mut x = self.x + 14.0;
        for (tag, count, color) in TAGS {
            let wide = 24.0 + wide_in(&frame.look, tag, 12.0, None) + 18.0;
            if x + wide > self.right - 6.0 {
                break;
            }
            let room = Room { x, y, wide, high: 24.0 };
            let count_words = Words {
                at: At::Right,
                ..Words::small(&tone.quiet)
            };
            self.drawn += &line_round(&frame.look, ANYTHING, room, 12.0, &tone.line);
            self.drawn += &disc(x + 12.0, y + 12.0, 4.0, &filled(color, 1.0));
            self.drawn += &write_at(frame, tag, x + 20.0, y + 12.0, Words::small(&tone.text));
            self.drawn += &write_at(frame, count, x + wide - 9.0, y + 12.0, count_words);
            x += wide + 6.0;
        }
        self.y += 24.0;
    }
}

fn inside_of(frame: &Frame, room: Room, tone: &Tone, is_card: bool) -> String {
    let clear = clear_in(frame, room);
    let end = room.y + room.high;
    let is_kept = clear.foot != 0.0;
    let air = match (is_kept, is_card) {
        (true, _) => clear.foot,
        (false, true) => 0.0,
        (false, false) => FOOT_AIR,
    };
    let foot = room.y + room.high - air;
    let row = row_of(&frame.look, 34.0);
    let mut rows = Rows {
        frame,
        tone,
        x: room.x,
        wide: room.wide,
        right: room.x + room.wide,
        foot,
        row,
        y: room.y + clear.top + if is_card { 6.0 } else { 0.0 },
        drawn: String::new(),
    };
    if frame.look.chosen("tabs") == "sidebar" {
        rows.tabs();
    } else if !is_card {
        rows.y += 6.0;
    }
    rows.places();
    if !rows.disks() {
        return rows.drawn;
    }
    rows.bin();
    rows.tags();
    // Settings are at its foot, where the rest leaves room for them.
    let last = (if is_kept { foot } else { end }) - FOOT_AIR - row;
    if rows.y > last {
        return rows.drawn;
    }
    let (x, middle) = (room.x, last + row / 2.0);
    let accent = Some(tone.accent.as_str());
    [
        rows.drawn,
        place_at(frame, tone, x + 18.0, middle - 8.0, 16.0, "settings", accent),
        write_at(frame, "Settings", x + 42.0, middle, Words::of(&tone.quiet)),
    ]
    .concat()
}
