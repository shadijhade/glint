//! What there is in a picture of the window: a folder with something of every kind in it, the drives and two tags. Its
//! files are listed, counted and named by the code that does it for real ones.

use crate::components::pane_head;
use crate::components::status_bar::summary::{Category, spectrum_sized};
use crate::i18n::{self, Separator};
use crate::kit::{isolate, ltr_unit};
use crate::t;
use glint_model::entries::{FileEntry, RawEntry, with_details};
use glint_model::file_types::{Kind, kind_of, type_label};
use glint_model::format::{format_date, format_day_shared, format_duration, format_size, plural};
use glint_model::i18n::Language;
use glint_model::num::nearest_f32;
use gpui_kit::SharedString;
use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

/// Its files in the order of their names: how many bytes each is, or that it is a folder, and when it was written, in
/// minutes since the first of January 2026.
const FILES: [(&str, Option<u64>, i64); 22] = [
    ("Atlas", None, 97_540),
    ("Harbor", None, 86_952),
    ("Nimbus", None, 83_045),
    ("Bay at dawn.jpg", Some(4_823_450), 99_741),
    ("Brief.docx", Some(38_912), 98_790),
    ("Budget.xlsx", Some(114_688), 92_868),
    ("Intro.mp4", Some(40_265_318), 90_422),
    ("Mixtape.mp3", Some(5_347_737), 25_695),
    ("Peaks.png", Some(3_250_586), 74_404),
    ("site.ts", Some(12_288), 100_293),
    ("Sources.zip", Some(22_754_099), 64_160),
    ("Terms.pdf", Some(245_760), 6_360),
    ("Timeline.xlsx", Some(61_440), 95_290),
    ("Trailer.mp4", Some(18_454_937), 94_625),
    ("Travel notes.md", Some(9_216), 88_591),
    ("Typeface.ttf", Some(196_608), 59_625),
    ("Voices.wav", Some(11_534_336), 41_330),
    ("Waves.gif", Some(1_887_437), 52_004),
    ("Welcome.pptx", Some(2_411_725), 77_312),
    ("Winter light.jpg", Some(6_187_646), 33_871),
    ("Words.txt", Some(3_072), 81_020),
    ("Year in review.docx", Some(88_064), 12_455),
];
/// The one of them that is selected.
pub(super) const SELECTED: usize = 3;
/// The first of January 2026, in milliseconds since the first of 1970.
const NEW_YEAR: i64 = 1_767_225_600_000;
const MINUTE: i64 = 60_000;

/// One of the files, as the list has it.
pub(super) struct File {
    pub(super) kind: &'static Kind,
    pub(super) name: SharedString,
    /// When it was written, and the day of that alone.
    pub(super) date: SharedString,
    pub(super) day: SharedString,
    /// What kind of file it is called.
    pub(super) typed: SharedString,
    /// How large it is. Nothing for a folder.
    pub(super) size: SharedString,
    /// How large it is beside the largest, as the bar behind its size has it.
    pub(super) share: f32,
    pub(super) is_folder: bool,
    /// Whether there is something to see in it: a picture, or a video.
    pub(super) is_picture: bool,
}

/// A drive in the sidebar.
pub(super) struct Drive {
    pub(super) letter: char,
    pub(super) name: SharedString,
    /// How much of it is taken, from 0 to 1.
    pub(super) used: f32,
}

/// All that is said in the picture, but for the name of its folder.
pub(super) struct World {
    pub(super) files: Vec<File>,
    /// The kinds of file there are, for the head.
    pub(super) kinds: Vec<Category>,
    /// "3 folders · 8 files · 70 MB".
    pub(super) facts: SharedString,
    /// What the foot says is there and selected, on one line, and on two of its own.
    pub(super) counts: SharedString,
    pub(super) selected: SharedString,
    pub(super) size: SharedString,
    /// How long the folder took to be shown.
    pub(super) shown: SharedString,
    pub(super) drives: [Drive; 2],
}

/// The tags in the sidebar: what each is called, how many files have it, and its color.
pub(super) const TAGS: [(&str, usize, u32); 2] = [("city", 5, 0x0084_cc16), ("launch", 4, 0x0063_66f1)];

impl World {
    /// The one there is, in the language Glint has now.
    pub(super) fn now() -> Rc<Self> {
        thread_local! {
            /// The one that was asked for last, and its language. Every picture has the same.
            static KNOWN: RefCell<Option<(Language, Rc<World>)>> = const { RefCell::new(None) };
        }
        let language = i18n::language();
        KNOWN.with_borrow_mut(|known| match known {
            Some((of, world)) if *of == language => world.clone(),
            _ => {
                let world = Rc::new(Self::new(language));
                *known = Some((language, world.clone()));
                world
            }
        })
    }

    fn new(language: Language) -> Self {
        let entries: Vec<FileEntry> = FILES.iter().map(entry).collect();
        let largest = entries.iter().map(|entry| entry.size).max().unwrap_or_default();
        let files = entries.iter().map(|entry| File::of(entry, largest, language)).collect();
        let kinds = spectrum_sized(&entries, None);
        let selected = plural(1, "selected item");
        let size = said(entries.get(SELECTED).map_or(0, |entry| entry.size));
        let counts = [plural(FILES.len(), "item"), selected.clone(), size.to_string()];
        let drive = |letter: char, name: SharedString, used: f32| Drive {
            letter,
            name: isolate(format!("{name} ({letter}:)")),
            used,
        };
        Self {
            facts: pane_head::holds(FILES.len(), &kinds),
            files,
            kinds,
            counts: i18n::join(&counts, Separator::Dot).into(),
            selected: selected.into(),
            size,
            shown: t!("shown in {time}", time = ltr_unit(format_duration(96.))),
            drives: [drive('C', t!("Local Disk"), 0.92), drive('D', t!("Drive"), 0.57)],
        }
    }
}

/// `bytes`, as a size is said.
fn said(bytes: u64) -> SharedString {
    ltr_unit(format_size(bytes))
}

fn entry(&(name, size, written): &(&str, Option<u64>, i64)) -> FileEntry {
    let raw = RawEntry {
        name: name.into(),
        path: None,
        dir: size.is_none(),
        size: size.unwrap_or_default(),
        modified: NEW_YEAR + written * MINUTE,
        attrs: 0,
        origin: None,
    };
    with_details(raw, Path::new(r"D:\"))
}

impl File {
    fn of(entry: &FileEntry, largest: u64, language: Language) -> Self {
        // No day of theirs is today, or yesterday.
        const LATER: i64 = NEW_YEAR + 400 * 24 * 60 * MINUTE;
        Self {
            kind: kind_of(entry),
            name: entry.name.clone().into(),
            date: format_date(entry.modified, Some(LATER), language).into(),
            day: SharedString::from(format_day_shared(entry.modified, LATER, language)),
            typed: type_label(entry).into(),
            size: if entry.dir {
                SharedString::default()
            } else {
                said(entry.size)
            },
            share: nearest_f32(entry.size) / nearest_f32(largest.max(1)),
            is_folder: entry.dir,
            is_picture: matches!(entry.ext(), "jpg" | "png" | "gif" | "mp4"),
        }
    }
}
