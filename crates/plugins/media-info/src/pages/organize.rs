//! Renames files by what they say of themselves, or sorts them into folders by it. Glint shows each step before it does any.

use super::gather::{Entry, Looks, gather};
use crate::organize::{Change, SortBy, rename, sort};
use glint_plugin::fault::Done;
use glint_plugin::page::{Block, Cell, Leaf, View, ui};
use glint_plugin::plan::plan;
use glint_plugin::serve::Stay;
use glint_plugin::{does, say};
use std::cell::{self, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

/// The patterns that there is to choose from.
const PRESETS: [&str; 4] = [
    "{name} [{res} {codec} {hdr}]",
    "{name} [{res} {codec} {bits} {audio}]",
    "{name} ({year}) [{res} {codec}]",
    "{name} [{codec} {bitrate}]",
];

/// What files are sorted by, as it is chosen.
const SORTS: [(&str, SortBy); 5] = [
    ("resolution", SortBy::Resolution),
    ("codec", SortBy::Codec),
    ("hdr", SortBy::Hdr),
    ("container", SortBy::Container),
    ("audio", SortBy::Audio),
];

/// The files, and what the person has chosen.
struct Plan {
    /// Those that are still called as they were, and where they were.
    entries: RefCell<Vec<Entry>>,
    /// Whether they are sorted into folders, and not renamed.
    is_sorting: cell::Cell<bool>,
    pattern: RefCell<String>,
    by: cell::Cell<SortBy>,
    has_sidecars: cell::Cell<bool>,
    note: RefCell<Option<String>>,
}

/// Shows how the files that the command is for can be organized.
pub async fn show(stay: Stay) -> Done<Option<View>> {
    let looks = Looks {
        for_cover: Some(false),
        for_sidecars: Some(true),
    };
    let plan = Rc::new(Plan {
        entries: RefCell::new(gather(&stay, looks).await?.entries),
        is_sorting: cell::Cell::new(false),
        pattern: RefCell::new(PRESETS[0].to_owned()),
        by: cell::Cell::new(SortBy::Resolution),
        has_sidecars: cell::Cell::new(true),
        note: RefCell::new(None),
    });
    Ok(ui::view(move || plan.page()))
}

impl Plan {
    fn changes(&self) -> Done<Vec<Change>> {
        let entries = self.entries.borrow();
        let files = entries.iter().map(|entry| (&entry.item, &*entry.report));
        if self.is_sorting.get() {
            sort(files, self.by.get(), self.has_sidecars.get())
        } else {
            Ok(rename(files, &self.pattern.borrow(), self.has_sidecars.get()))
        }
    }

    /// Has Glint ask the person for all steps, and do them. The files that are called otherwise then leave the list.
    async fn apply(&self) -> Done {
        let changes = self.changes()?;
        // Which step is for each of the files itself, by their numbers.
        let (mut steps, mut own) = (Vec::new(), HashMap::new());
        for (number, change) in changes.iter().enumerate() {
            if let Some(step) = &change.step {
                own.insert(steps.len(), number);
                steps.push(step.clone());
                steps.extend_from_slice(&change.sidecars);
            }
        }
        if steps.is_empty() {
            return Ok(());
        }
        let title = if self.is_sorting.get() {
            say!("Sort {n} files into folders", n = own.len())
        } else {
            say!("Rename {n} files by specs", n = own.len())
        };
        let done = plan(&title, &steps).await?;
        if !done.is_empty() {
            let gone: HashSet<usize> = done.iter().filter_map(|step| own.get(step).copied()).collect();
            let mut numbers = 0..;
            self.entries
                .borrow_mut()
                .retain(|_| numbers.next().is_some_and(|number| !gone.contains(&number)));
            let note = say!("{n} steps applied (press Ctrl+Z in Glint to undo)", n = done.len());
            *self.note.borrow_mut() = Some(note);
        }
        Ok(())
    }

    fn page(self: &Rc<Self>) -> Leaf {
        let this = self;
        // Where one can't go anywhere there is nothing to be done.
        let changes = self.changes().unwrap_or_default();
        let is_sorting = self.is_sorting.get();
        let count = changes.iter().filter(|change| change.step.is_some()).count();
        let sidecars: usize = changes.iter().map(|change| change.sidecars.len()).sum();
        let of = vec![
            ("rename".to_owned(), say!("Rename files with spec tags")),
            ("sort".to_owned(), say!("Sort into subfolders")),
        ];
        let chooses = does!([this] | id: String | {
            this.is_sorting.set(id == "sort");
            *this.note.borrow_mut() = None;
            Ok(())
        });
        let keeps = does!([this] | has_sidecars: bool | {
            this.has_sidecars.set(has_sidecars);
            Ok(())
        });
        let with_sidecars = (sidecars > 0).then(|| {
            let note = say!(
                "{n} sidecar subtitle files will move or rename alongside their videos",
                n = sidecars
            );
            ui::note_in(note, "info")
        });
        let table = ui::table(changes)
            .id("org-preview")
            .column(say!("Current"), |change| change.from.clone())
            .column(say!("New"), |change| change.to.clone())
            .column(say!("Status"), |change| {
                if change.step.is_some() {
                    Cell::chip(say!("Planned")).tone("info")
                } else {
                    Cell::chip(say!("Unchanged")).tone("good")
                }
            });
        let label = if is_sorting {
            say!("Sort {n} files", n = count)
        } else {
            say!("Rename {n} files", n = count)
        };
        let applies = does!([this] || { this.apply().await });
        let mode = if is_sorting { "sort" } else { "rename" };
        ui::page(
            say!("Organize by specs"),
            vec![
                ui::choice(say!("Action"), mode, of)
                    .id("org-mode")
                    .on_text(chooses)
                    .into(),
                if is_sorting { self.sorts() } else { self.patterns() },
                ui::switch(say!("Keep matching sidecar subtitles paired"), self.has_sidecars.get())
                    .id("org-sidecars")
                    .on_switch(keeps)
                    .into(),
                self.note.borrow().as_ref().map(|note| ui::note_in(note, "good")).into(),
                with_sidecars.into(),
                table.into(),
                ui::button(label, applies)
                    .main()
                    .icon("folder-tree")
                    .off(count == 0)
                    .into(),
            ],
        )
    }

    /// What the new names are made by.
    fn patterns(self: &Rc<Self>) -> Block {
        let this = self;
        let changes = does!([this] | pattern: String | {
            *this.pattern.borrow_mut() = pattern;
            Ok(())
        });
        let pattern = self.pattern.borrow();
        let preset = PRESETS
            .into_iter()
            .find(|preset| *preset == *pattern)
            .unwrap_or(PRESETS[0]);
        let of = PRESETS
            .iter()
            .map(|preset| ((*preset).to_owned(), (*preset).to_owned()));
        let hint = say!(
            "Tokens: {name}, {res}, {dims}, {codec}, {bits}, {hdr}, {fps}, {audio}, {bitrate}, {container}, {year}"
        );
        Block::Many(vec![
            ui::choice(say!("Preset"), preset, of.collect())
                .id("org-preset")
                .on_text(changes.clone())
                .into(),
            ui::input(say!("Pattern"), pattern.as_str())
                .id("org-pattern")
                .more("code", true)
                .more("hint", hint)
                .on_text(changes)
                .into(),
        ])
    }

    /// What they are sorted by.
    fn sorts(self: &Rc<Self>) -> Block {
        let this = self;
        let chooses = does!([this] | id: String | {
            let by = SORTS.iter().find(|(own, _)| *own == id);
            this.by.set(by.map_or(SortBy::Resolution, |(_, by)| *by));
            Ok(())
        });
        let labels = [
            say!("Resolution (4K, 1080p, 720p…)"),
            say!("Codec (HEVC, H264, AV1, FLAC…)"),
            say!("Dynamic range (Dolby Vision, HDR10, SDR)"),
            say!("Container (Matroska, MP4, FLAC…)"),
            say!("Audio quality tier"),
        ];
        let of = SORTS
            .iter()
            .zip(labels)
            .map(|((id, _), label)| ((*id).to_owned(), label));
        let chosen = SORTS
            .iter()
            .find(|(_, by)| *by == self.by.get())
            .map_or("resolution", |(id, _)| *id);
        ui::choice(say!("Group folders by"), chosen, of.collect())
            .id("org-sort-by")
            .on_text(chooses)
            .into()
    }
}
