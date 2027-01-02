//! Writes down all that is known of files.

use super::gather::{Gathered, Looks, gather};
use super::{beginning, saved};
use crate::media::types::Report;
use crate::reports;
use glint_plugin::fault::Done;
use glint_plugin::files::Item;
use glint_plugin::page::{Leaf, View, ui};
use glint_plugin::serve::Stay;
use glint_plugin::{does, say};
use std::cell::{self, RefCell};
use std::rc::Rc;

/// How reports are written down.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// As `MediaInfo` does.
    Text,
    /// As JSON.
    Json,
    /// As a table for Excel.
    Csv,
    /// As Markdown.
    Markdown,
}

impl Kind {
    /// All of them.
    pub const ALL: [Self; 4] = [Self::Text, Self::Json, Self::Csv, Self::Markdown];

    /// The type of such a file, which it is also chosen by.
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::Text => "txt",
            Self::Json => "json",
            Self::Csv => "csv",
            Self::Markdown => "md",
        }
    }

    /// The one with this type.
    #[must_use]
    pub fn of(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.id() == id)
    }

    /// The reports in it. `has_extras` is for the chapters and tags.
    #[must_use]
    pub fn write(self, reports: &[&Report], has_extras: bool) -> String {
        match self {
            Self::Text => {
                let texts: Vec<String> = reports.iter().map(|report| reports::text(report, has_extras)).collect();
                texts.join(&format!("\n{}\n\n", "=".repeat(60)))
            }
            Self::Json => reports::json(reports, has_extras),
            Self::Csv => reports::csv(reports),
            Self::Markdown => reports::markdown(reports),
        }
    }
}

/// Writes `text` into the folder that the person chose, or beside the file, and gives what it is called then.
pub async fn write(anchor: &Item, name: &str, text: &str) -> Done<String> {
    let place = if anchor.is_folder {
        anchor.inside(name)
    } else {
        anchor.beside(name)?
    };
    Ok(saved(&place.write(text.as_bytes(), false).await?.name))
}

/// The files, and what the person has chosen.
struct Export {
    stay: Stay,
    gathered: Gathered,
    kind: cell::Cell<Kind>,
    has_extras: cell::Cell<bool>,
    note: RefCell<Option<String>>,
}

/// Shows what is written of the files that the command is for.
pub async fn show(stay: Stay) -> Done<Option<View>> {
    let looks = Looks {
        for_cover: Some(false),
        for_sidecars: Some(true),
    };
    let gathered = gather(&stay, looks).await?;
    let kind = if gathered.entries.len() == 1 {
        Kind::Text
    } else {
        Kind::Csv
    };
    let export = Rc::new(Export {
        stay,
        gathered,
        kind: cell::Cell::new(kind),
        has_extras: cell::Cell::new(true),
        note: RefCell::new(None),
    });
    Ok(ui::view(move || export.page()))
}

impl Export {
    fn written(&self) -> String {
        let reports: Vec<&Report> = self.gathered.entries.iter().map(|entry| &*entry.report).collect();
        self.kind.get().write(&reports, self.has_extras.get())
    }

    fn page(self: &Rc<Self>) -> Leaf {
        let this = self;
        let (kind, text) = (self.kind.get(), self.written());
        let has_extras = matches!(kind, Kind::Text | Kind::Json).then(|| {
            let changes = does!([this] | has_extras: bool | {
                this.has_extras.set(has_extras);
                Ok(())
            });
            let label = say!("Include chapters and metadata tags");
            ui::switch(label, self.has_extras.get())
                .id("export-extras")
                .on_switch(changes)
        });
        let of = vec![
            ("txt".to_owned(), say!("MediaInfo text (.txt)")),
            ("json".to_owned(), "JSON (.json)".to_owned()),
            ("csv".to_owned(), "CSV (.csv)".to_owned()),
            ("md".to_owned(), "Markdown (.md)".to_owned()),
        ];
        let chooses = does!([this] | id: String | {
            this.kind.set(Kind::of(&id).unwrap_or(Kind::Text));
            *this.note.borrow_mut() = None;
            Ok(())
        });
        let copies = does!(
            [this] || {
                this.stay.copy(&this.written()).await?;
                this.stay.notify(&say!("Report copied"));
                Ok(())
            }
        );
        let saves = does!(
            [this] || {
                let base = match this.gathered.entries.as_slice() {
                    [entry] => format!("{}.mediainfo", entry.item.stem()),
                    _ => "mediainfo-report".to_owned(),
                };
                let name = format!("{base}.{}", this.kind.get().id());
                let note = write(&this.gathered.anchor, &name, &this.written()).await?;
                *this.note.borrow_mut() = Some(note);
                Ok(())
            }
        );
        ui::page(
            say!("Export MediaInfo ({n} files)", n = self.gathered.entries.len()),
            vec![
                ui::choice(say!("Export format"), kind.id(), of)
                    .id("export-format")
                    .on_text(chooses)
                    .into(),
                has_extras.into(),
                self.note.borrow().as_ref().map(|note| ui::note_in(note, "good")).into(),
                ui::code(&beginning(&text, 40_000), if kind == Kind::Json { "json" } else { "" }),
                ui::button(say!("Copy to clipboard"), copies).icon("copy").into(),
                ui::button(say!("Save report"), saves).main().icon("download").into(),
            ],
        )
    }
}
