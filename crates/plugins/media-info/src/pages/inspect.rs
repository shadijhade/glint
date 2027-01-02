//! All that a file says of itself, or what there is to say about all files of a folder together.

use super::compat::{Opened, opened_page};
use super::export::{Kind, write};
use super::gather::{Entry, Gathered, Looks, gather};
use super::one::One;
use super::preview::ALL;
use super::{beginning, or_dash};
use crate::facts::{audio_of, bitrate_of, subtitles_of, video_of};
use crate::media::inspect::inspect;
use crate::media::notes::size_of;
use crate::media::types::{Note, Report, Severity};
use crate::media::unless_zero;
use glint_plugin::fault::Done;
use glint_plugin::files::Item;
use glint_plugin::page::{Block, Cell, Leaf, View, ui};
use glint_plugin::serve::Stay;
use glint_plugin::{does, js, say};
use std::cell::{self, RefCell};
use std::cmp::Reverse;
use std::rc::Rc;

/// How many bars there is room for.
const MOST_BARS: usize = 12;

/// The files, and what the person has chosen.
struct Audit {
    stay: Stay,
    gathered: Gathered,
    /// The number of the tab that is open.
    tab: cell::Cell<usize>,
    opened: RefCell<Opened>,
    kind: cell::Cell<Kind>,
    note: RefCell<Option<String>>,
}

/// Something that is in the way in one of the files.
#[derive(Clone)]
struct Issue {
    entry: Entry,
    note: Note,
}

/// Shows the files that the command is for.
pub async fn show(stay: Stay) -> Done<Option<View>> {
    let looks = Looks {
        for_cover: None,
        for_sidecars: None,
    };
    let gathered = gather(&stay, looks).await?;
    if let [entry] = gathered.entries.as_slice()
        && gathered.failures == 0
        && !gathered.has_folder
    {
        let (entry, one) = (entry.clone(), Rc::new(One::default()));
        return Ok(ui::view(move || {
            ui::page(&entry.item.name, one.blocks(&stay, &entry.item, &entry.report))
        }));
    }
    let audit = Rc::new(Audit {
        stay,
        gathered,
        tab: cell::Cell::new(0),
        opened: RefCell::new(None),
        kind: cell::Cell::new(Kind::Csv),
        note: RefCell::new(None),
    });
    Ok(ui::view(move || audit.page()))
}

/// Looks at a file anew, with its picture and the subtitles beside it.
pub async fn open(item: &Item) -> Done<Opened> {
    let entry = Entry {
        item: item.clone(),
        report: Rc::new(inspect(item, ALL).await?),
    };
    Ok(Some((entry, Rc::default())))
}

/// How often each of these comes, the most frequent ones first.
fn counted(names: impl Iterator<Item = String>) -> Vec<(String, Cell)> {
    let mut counts: Vec<(String, usize)> = Vec::new();
    for name in names {
        match counts.iter_mut().find(|(own, _)| *own == name) {
            Some((_, count)) => *count += 1,
            None => counts.push((name, 1)),
        }
    }
    counts.sort_by_key(|(_, count)| Reverse(*count));
    counts.truncate(MOST_BARS);
    counts.into_iter().map(|(name, count)| (name, count.into())).collect()
}

impl Audit {
    fn page(self: &Rc<Self>) -> Leaf {
        let this = self;
        if let Some((entry, one)) = &*self.opened.borrow() {
            let back = {
                let this = Rc::clone(self);
                move || *this.opened.borrow_mut() = None
            };
            return ui::page(&entry.item.name, opened_page(&self.stay, entry, one, back));
        }
        let tab = |label: String, icon: &str| (label, Some(icon.to_owned()));
        let tabs = vec![
            tab(say!("Overview"), "chart-bar"),
            tab(say!("Files"), "table"),
            tab(say!("Issues"), "shield"),
            tab(say!("Export"), "download"),
        ];
        let opens = does!([this] | number: usize | {
            this.tab.set(number);
            Ok(())
        });
        let mut blocks = vec![
            ui::tabs(self.tab.get(), tabs, opens),
            self.note.borrow().as_ref().map(|note| ui::note_in(note, "good")).into(),
        ];
        blocks.extend(match self.tab.get() {
            0 => self.overview(),
            1 => self.files(),
            2 => vec![self.issues_table()],
            _ => self.export(),
        });
        blocks.push(ui::close(say!("Close")).into());
        ui::page(say!("Media Audit ({n} files)", n = self.gathered.entries.len()), blocks)
    }

    /// Opens one of the files.
    fn opens(self: &Rc<Self>) -> impl Fn(Entry) -> glint_plugin::talk::Going<Done> + Clone + 'static {
        let this = Rc::clone(self);
        move |entry: Entry| {
            let this = Rc::clone(&this);
            Box::pin(async move {
                let opened = open(&entry.item).await?;
                *this.opened.borrow_mut() = opened;
                Ok(())
            })
        }
    }

    fn issues(&self) -> Vec<Issue> {
        let each = self.gathered.entries.iter().flat_map(|entry| {
            let notes = entry.report.notes.iter();
            let notes = notes.filter(|note| matches!(note.severity, Severity::Bad | Severity::Warn));
            notes.map(|note| Issue {
                entry: entry.clone(),
                note: note.clone(),
            })
        });
        each.collect()
    }

    fn overview(&self) -> Vec<Block> {
        let entries = &self.gathered.entries;
        let size: f64 = entries.iter().map(|entry| entry.report.size).sum();
        let duration: f64 = entries.iter().filter_map(|entry| entry.report.container.duration).sum();
        let duration = (duration > 0.0).then_some(duration);
        let is_bright = |report: &Report| report.video.first().is_some_and(|video| video.hdr.is_some());
        let bright = entries.iter().filter(|entry| is_bright(&entry.report)).count();
        let issues = self.issues().len();
        let facts = vec![
            (say!("Media files"), entries.len().into()),
            (say!("Total size"), Cell::size(size)),
            (say!("Total duration"), duration.map(Cell::duration).into()),
            (
                say!("Average bitrate"),
                duration
                    .and_then(|duration| bitrate_of(Some(size * 8.0 / duration)))
                    .into(),
            ),
            (say!("HDR / Dolby Vision"), (bright > 0).then_some(bright).into()),
            (
                say!("Warnings found"),
                match issues {
                    0 => Cell::chip(say!("None")).tone("good"),
                    count => Cell::chip(count.to_string()).tone("warn"),
                },
            ),
        ];
        let codecs = counted(entries.iter().map(|entry| {
            let report = &entry.report;
            let codec = report.video.first().map(|video| &video.codec);
            let codec = codec.or_else(|| report.audio.first().map(|audio| &audio.codec));
            codec
                .cloned()
                .unwrap_or_else(|| report.container.format.name().to_owned())
        }));
        let sizes = counted(entries.iter().filter_map(|entry| entry.report.resolution.clone()));
        let mut bars = Vec::new();
        for (title, own) in [(say!("Codecs"), codecs), (say!("Resolutions"), sizes)] {
            if !own.is_empty() {
                bars.extend([ui::text(format!("#### {title}")), ui::bars(own, None)]);
            }
        }
        let failures = (self.gathered.failures > 0)
            .then(|| ui::note_in(say!("{n} files could not be read", n = self.gathered.failures), "warn"));
        vec![ui::columns(vec![vec![ui::facts(facts)], bars]), failures.into()]
    }

    fn files(self: &Rc<Self>) -> Vec<Block> {
        let (this, opens) = (self, self.opens());
        let reveals = does!([this] | entry: Entry | { this.stay.reveal(&entry.item.path).await });
        let table = ui::table(self.gathered.entries.clone())
            .id("audit-files")
            .column(say!("File"), |entry| Cell::from(&entry.item))
            .column(say!("Container"), |entry| entry.report.container.format.name())
            .column(say!("Video"), |entry| or_dash(entry.report.video.first().map(video_of)))
            .column(say!("Resolution"), |entry| {
                let video = entry.report.video.first().filter(|video| video.width > 0.0);
                or_dash(video.map(|video| {
                    let (width, height) = video.shown();
                    size_of(width, height)
                }))
            })
            .column_of("number", say!("Bitrate"), |entry| {
                let bitrate = entry.report.container.bitrate.and_then(unless_zero);
                bitrate.map(|bitrate| js::round(bitrate / 1_000.0))
            })
            .column(say!("Audio"), |entry| or_dash(audio_of(&entry.report.audio)))
            .column(say!("Subtitles"), |entry| or_dash(subtitles_of(&entry.report)))
            .column_of("duration", say!("Duration"), |entry| entry.report.container.duration)
            .on_open(opens.clone())
            .entry(say!("Inspect details"), Some("microscope"), |_| true, opens)
            .entry(say!("Reveal file"), Some("folder-input"), |_| true, reveals);
        vec![
            ui::text(say!("Double-click any file to view its full MediaInfo")),
            table.into(),
        ]
    }

    fn issues_table(self: &Rc<Self>) -> Block {
        let issues = self.issues();
        if issues.is_empty() {
            return ui::note_in(say!("No warnings or container mismatches were found"), "good");
        }
        let opens = self.opens();
        ui::table(issues)
            .id("audit-issues")
            .column(say!("File"), |issue| Cell::from(&issue.entry.item))
            .column(say!("Issue"), |issue| {
                Cell::chip(&issue.note.label).tone(issue.note.severity.name())
            })
            .column(say!("Details"), |issue| issue.note.detail.clone())
            .on_open(move |issue| opens(issue.entry))
            .into()
    }

    fn written(&self) -> String {
        let reports: Vec<&Report> = self.gathered.entries.iter().map(|entry| &*entry.report).collect();
        self.kind.get().write(&reports, true)
    }

    fn export(self: &Rc<Self>) -> Vec<Block> {
        let this = self;
        let of = [("csv", "CSV"), ("json", "JSON"), ("md", "Markdown")];
        let of = of.map(|(id, label)| (id.to_owned(), label.to_owned())).to_vec();
        let chooses = does!([this] | id: String | {
            this.kind.set(Kind::of(&id).unwrap_or(Kind::Csv));
            Ok(())
        });
        let copies = does!(
            [this] || {
                this.stay.copy(&this.written()).await?;
                this.stay.notify(&say!("Catalog copied"));
                Ok(())
            }
        );
        let saves = does!(
            [this] || {
                let name = format!("media-audit.{}", this.kind.get().id());
                let note = write(&this.gathered.anchor, &name, &this.written()).await?;
                *this.note.borrow_mut() = Some(note);
                Ok(())
            }
        );
        vec![
            ui::choice(say!("Export format"), self.kind.get().id(), of)
                .id("audit-export-format")
                .on_text(chooses)
                .into(),
            ui::code(&beginning(&self.written(), 30_000), ""),
            ui::button(say!("Copy catalog"), copies).icon("copy").into(),
            ui::button(say!("Save catalog"), saves).main().icon("download").into(),
        ]
    }
}
