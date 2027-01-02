//! The place in the sidebar: files are dropped there, and it shows one, or several side by side.

use super::compare::{MOST, shown, table};
use super::compat::{Judged, Opened, judged, opened_page};
use super::gather::Entry;
use super::inspect::open;
use super::one::One;
use super::or_dash;
use crate::compare::{Row, compare, markdown};
use crate::compat::Target;
use crate::facts::{audio_of, bitrate_of, subtitles_of, video_of};
use crate::media::inspect::inspect;
use crate::media::types::{AUDIO_TYPES, Report, VIDEO_TYPES, Wanted, is_media};
use glint_num::nearest_f64;
use glint_plugin::fault::{Done, Fault};
use glint_plugin::files::Item;
use glint_plugin::page::{Block, Cell, Leaf, View, ui};
use glint_plugin::serve::Stay;
use glint_plugin::{does, say};
use std::cell::{self, RefCell};
use std::rc::Rc;

/// What was dropped last. It is there as long as the program runs, whether the page is open or not.
pub type Session = Rc<RefCell<Vec<Entry>>>;

/// The page, and what the person has chosen on it.
struct Bench {
    stay: Stay,
    session: Session,
    /// The number of the tab that is open.
    tab: cell::Cell<usize>,
    opened: RefCell<Opened>,
    is_short: cell::Cell<bool>,
    /// What they have chosen while there is only one file.
    one: Rc<One>,
}

/// Shows the place.
#[must_use]
pub fn show(session: Session, stay: Stay) -> Option<View> {
    let bench = Rc::new(Bench {
        stay,
        session,
        tab: cell::Cell::new(0),
        opened: RefCell::new(None),
        is_short: cell::Cell::new(false),
        one: Rc::default(),
    });
    ui::view(move || bench.page())
}

impl Bench {
    /// Looks at all files that were dropped.
    async fn take(&self, items: Vec<Item>) -> Done {
        let is_read = |item: &Item| !item.is_folder && is_media(&item.kind());
        let items: Vec<Item> = items.into_iter().filter(is_read).collect();
        if items.is_empty() {
            return Err(Fault::said(say!("Drop supported video or audio files here")));
        }
        let count = nearest_f64(items.len());
        let wanted = Wanted {
            is_quick: false,
            has_cover: items.len() == 1,
            has_sidecars: true,
        };
        let mut entries = Vec::with_capacity(items.len());
        for (number, item) in items.into_iter().enumerate() {
            let far = (nearest_f64(number), count);
            self.stay.progress(Some(far), Some(&item.name)).await?;
            let report = Rc::new(inspect(&item, wanted).await?);
            entries.push(Entry { item, report });
        }
        self.stay.progress(Some((count, count)), None).await?;
        *self.session.borrow_mut() = entries;
        *self.opened.borrow_mut() = None;
        self.tab.set(0);
        Ok(())
    }

    fn page(self: &Rc<Self>) -> Leaf {
        let this = self;
        let takes = does!([this] | items: Vec<Item> | { this.take(items).await });
        let types = [VIDEO_TYPES.as_slice(), AUDIO_TYPES.as_slice()].concat();
        let drop = ui::dropped(say!("Inspect or compare these media files"), takes).types(&types);
        let (title, mut blocks) = match (self.session.borrow().as_slice(), &*self.opened.borrow()) {
            ([], _) => (say!("Media Info"), empty()),
            ([entry], _) => {
                let blocks = self.one.blocks(&self.stay, &entry.item, &entry.report);
                (entry.item.name.clone(), with(blocks, self.clears()))
            }
            (_, Some((entry, one))) => {
                let back = {
                    let this = Rc::clone(self);
                    move || *this.opened.borrow_mut() = None
                };
                (entry.item.name.clone(), opened_page(&self.stay, entry, one, back))
            }
            (entries, None) => {
                let title = say!("Media Info ({n} files)", n = entries.len());
                (title, with(self.several(entries), self.clears()))
            }
        };
        blocks.insert(0, drop.into());
        ui::page(title, blocks)
    }

    /// A button that takes all files away from the page.
    fn clears(self: &Rc<Self>) -> Block {
        let this = self;
        let clears = does!(
            [this] || {
                this.session.borrow_mut().clear();
                Ok(())
            }
        );
        ui::button(say!("Clear"), clears).icon("arrow-left").into()
    }

    fn several(self: &Rc<Self>, entries: &[Entry]) -> Vec<Block> {
        let this = self;
        let tab = |label: String, icon: &str| (label, Some(icon.to_owned()));
        let tabs = vec![
            tab(say!("Compare"), "scale"),
            tab(say!("Files"), "table"),
            tab(say!("Compatibility"), "tv"),
        ];
        let changes = does!([this] | number: usize | {
            this.tab.set(number);
            Ok(())
        });
        let mut blocks = vec![ui::tabs(self.tab.get(), tabs, changes)];
        let opens = {
            let this = Rc::clone(self);
            move |entry: Entry| {
                let this = Rc::clone(&this);
                async move {
                    let opened = open(&entry.item).await?;
                    *this.opened.borrow_mut() = opened;
                    Ok(())
                }
            }
        };
        match self.tab.get() {
            0 => blocks.extend(self.comparison(entries)),
            1 => {
                let table = ui::table(entries.to_vec())
                    .id("place-files")
                    .column(say!("File"), |entry| Cell::from(&entry.item))
                    .column(say!("Video"), |entry| or_dash(entry.report.video.first().map(video_of)))
                    .column(say!("Bitrate"), |entry| {
                        or_dash(bitrate_of(entry.report.container.bitrate))
                    })
                    .column(say!("Audio"), |entry| or_dash(audio_of(&entry.report.audio)))
                    .column(say!("Subtitles"), |entry| or_dash(subtitles_of(&entry.report)))
                    .on_open(opens);
                blocks.push(ui::text(say!("Double-click any file to view its full MediaInfo")));
                blocks.push(table.into());
            }
            _ => {
                let rows = judged(entries, &Target::ALL);
                blocks.push(super::compat::table("place-compat", rows, move |row: Judged| {
                    opens(row.entry)
                }));
            }
        }
        blocks
    }

    fn comparison(self: &Rc<Self>, entries: &[Entry]) -> Vec<Block> {
        let (this, is_short) = (self, self.is_short.get());
        let reports: Vec<Rc<Report>> = entries
            .iter()
            .take(MOST)
            .map(|entry| Rc::clone(&entry.report))
            .collect();
        let rows: Vec<Row> = shown(&compare(&reports), is_short);
        let shortens = does!([this] | is_short: bool | {
            this.is_short.set(is_short);
            Ok(())
        });
        let text: Rc<str> = markdown(&reports, &rows).into();
        let copies = does!(
            [this, text] || {
                this.stay.copy(&text).await?;
                this.stay.notify(&say!("Comparison copied"));
                Ok(())
            }
        );
        vec![
            ui::switch(say!("Show only differences"), is_short)
                .id("place-only-diffs")
                .on_switch(shortens)
                .into(),
            table("place-compare", &reports, rows),
            ui::button(say!("Copy Markdown"), copies).icon("copy").into(),
        ]
    }
}

fn with(mut blocks: Vec<Block>, last: Block) -> Vec<Block> {
    blocks.push(last);
    blocks
}

/// What stands on the page as long as nothing was dropped.
fn empty() -> Vec<Block> {
    vec![
        ui::text(say!(
            "Drop any video or audio files here to inspect codecs, HDR, bit depth, audio tracks, subtitles, chapters, and playback compatibility."
        )),
        ui::note_in(
            say!("Drop one file for a full MediaInfo breakdown, or drop 2 to 10 files to compare them side by side."),
            "info",
        ),
        ui::facts(vec![
            (
                say!("Video formats"),
                "MP4, MKV, WebM, MOV, M4V, AVI, WMV, FLV, 3GP, M2TS, OGV".into(),
            ),
            (
                say!("Audio formats"),
                "FLAC, MP3, M4A, Opus, Ogg, WAV, AIFF, WMA, MKA, AAC, CAF".into(),
            ),
            (
                say!("External tools required"),
                say!("None — pure built-in container and bitstream parsers").into(),
            ),
        ]),
    ]
}
