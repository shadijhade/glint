//! What a pane head says: the folder's title, facts and chips, worked out from the explorer.

use crate::components::shortened::FactLine;
use crate::components::status_bar::summary::{Category, FOLDERS, SAMPLE, items, spectrum_of_shown};
use crate::components::tab_strip::{Glyph, glyph_of, name_of};
use crate::dialogs::tags;
use crate::explorer::{Explorer, Tab, TabId};
use crate::i18n::{self, Separator};
use crate::kit::prelude::*;
use crate::{t, theme};
use glint_model::format::{format_count, format_size, plural};
use glint_model::location::Location;
use glint_model::marks::{Label, Marks, shown};
use glint_model::plugins::Mark;

use std::collections::HashMap;

/// What the head says, worked out when the explorer changes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Head {
    pub tab: TabId,
    /// The folder: a different one is a different place (two folders can share a name).
    pub location: Location,
    pub(super) glyph: Glyph,
    /// The place's name.
    pub title: SharedString,
    /// "6 folders · 15 files · 12.6 MB".
    pub facts: FactLine,
    /// The kinds, commonest first.
    pub kinds: Vec<Category>,
    /// The search box's text: the chip whose filter it is, is lit.
    pub filter: String,
    /// True when the tab is backed by a real folder on disk (enables Time Machine).
    pub is_folder: bool,
    /// True when the tab is displaying the unified Photo & Video Gallery (`shell:Gallery`).
    pub is_gallery: bool,
    /// A folder on disk (not in an archive): the only kind whose marks are counted.
    pub real: bool,
    /// The labels the items are shown with, each with how many; empty until that is known.
    pub labels: Vec<LabelChip>,
    /// What plugins say of the folder, at most one of each.
    pub signs: Vec<Mark>,
}

/// A label's chip: the label the folder's items are shown with, and how many have it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LabelChip {
    pub name: String,
    /// The label's own color (it is the chip's dot, and nothing else of it).
    pub color: Hsla,
    pub count: usize,
}

/// The chips for the labels of these marks: by the name each item is shown with (a renamed label by its name now,
/// a 0.16 color tag as its label), the settings' labels first in their order, then the labels this PC lacks by name.
pub fn label_chips<'a>(labels: &[Label], items: impl IntoIterator<Item = &'a Marks>) -> Vec<LabelChip> {
    // Case-folded name -> (place in the labels, name to show, count).
    let mut found: HashMap<String, (Option<usize>, String, usize)> = HashMap::new();
    for marks in items {
        let shown = shown(labels, marks);
        if let Some(name) = shown.label {
            found.entry(name.to_lowercase()).or_insert((shown.place, name, 0)).2 += 1;
        }
    }
    let mut all: Vec<(Option<usize>, String, usize)> = found.into_values().collect();
    all.sort_by(|a, b| match (a.0, b.0) {
        (Some(x), Some(y)) => x.cmp(&y),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => a.1.to_lowercase().cmp(&b.1.to_lowercase()),
    });
    all.into_iter()
        .map(|(place, name, count)| LabelChip {
            color: match place.and_then(|i| labels.get(i)) {
                Some(label) => theme::label_tone(label.color),
                None => tags::tag_color(&name),
            },
            name,
            count,
        })
        .collect()
}

/// What pressing a label's chip puts in the search box.
pub(super) fn label_query(name: &str) -> String {
    format!("label:\"{}\"", name.replace('"', ""))
}

/// The line under the name: how many folders and files and how much they weigh; while the box narrows the list,
/// how many of them are shown; for a folder too large to count by kind, how many items.
pub(super) fn facts(tab: &Tab, kinds: &[Category]) -> FactLine {
    // What the list shows: the items "Show hidden items" leaves out aren't counted.
    let entries = tab.entries().len().saturating_sub(tab.rows.hidden);
    if tab.is_closed() && tab.listing.is_none() {
        return t!("No access").into();
    }
    if !tab.filter.trim().is_empty() {
        return t!(
            "{shown} of {count} shown",
            shown = format_count(tab.rows.len()),
            count = format_count(entries)
        )
        .into();
    }
    if entries == 0 && tab.listing.is_none() {
        return FactLine::default();
    }
    FactLine::of(facts_of(entries, kinds))
}

/// What a folder of `entries` items holds, in words: "6 folders · 15 files · 12.6 MB", "Empty", or how many items
/// when it is too large to count by kind (`kinds` is the breakdown of its first `SAMPLE` entries).
#[must_use]
pub fn holds(entries: usize, kinds: &[Category]) -> SharedString {
    i18n::join(&facts_of(entries, kinds), Separator::Dot).into()
}

/// What [`holds`] says, one fact after another.
#[must_use]
pub fn facts_of(entries: usize, kinds: &[Category]) -> Vec<String> {
    if entries == 0 {
        return vec![t!("Empty").to_string()];
    }
    if entries > SAMPLE {
        return vec![items(entries).to_string()];
    }
    let folders = kinds
        .iter()
        .find(|kind| kind.group.name == FOLDERS.name)
        .map_or(0, |kind| kind.count);
    let files = kinds.iter().map(|kind| kind.count).sum::<usize>() - folders;
    let bytes: u64 = kinds
        .iter()
        .filter(|kind| kind.group.name != FOLDERS.name)
        .map(|kind| kind.bytes)
        .sum();
    // Counts through `plural`, so a language with more forms for a count says each as it should ("13 ملفًا").
    let mut parts: Vec<String> = Vec::new();
    if folders > 0 {
        parts.push(plural(folders, "folder"));
    }
    if files > 0 {
        parts.push(plural(files, "file"));
    }
    if bytes > 0 {
        parts.push(crate::kit::ltr_unit(format_size(bytes)).to_string());
    }
    parts
}

impl Head {
    /// The head of pane `pane`; None when the pane shows This PC, a plugin's page or a search's results.
    #[must_use]
    pub fn of(explorer: &Explorer, pane: usize) -> Option<Head> {
        let tab = explorer.pane_tab(pane)?;
        if tab.find.is_some() || tab.location.is_page() {
            return None;
        }
        // The folder's make-up: the breakdown the status bar's popover shows, of the items the list shows (a
        // repository's hidden `.git` is no "1 folder" while the list has none).
        let kinds = tab
            .listing
            .as_ref()
            .map(|listing| {
                let sizes = explorer.size_run(&tab.location);
                spectrum_of_shown(&listing.entries, sizes, tab.rows.hidden > 0)
            })
            .unwrap_or_default();
        Some(Head {
            tab: tab.id,
            location: tab.location.clone(),
            glyph: glyph_of(explorer, Some(tab)),
            title: name_of(explorer, Some(tab)).into(),
            facts: facts(tab, &kinds),
            kinds,
            filter: tab.filter.clone(),
            is_folder: tab.location.is_folder_path(),
            is_gallery: tab.location.is_gallery(),
            real: tab.location.is_folder_path()
                && tab.archive().is_none()
                && !tab.location.in_archive_path()
                && !tab.location.is_on_device(),
            labels: Vec::new(),
            signs: Vec::new(),
        })
    }
}
