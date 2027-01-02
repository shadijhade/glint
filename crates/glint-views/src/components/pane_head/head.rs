//! What a pane head says: the folder's title, facts and chips, worked out from the explorer.

use crate::components::shortened::FactLine;
use crate::components::status_bar::summary::{Category, FOLDERS, SAMPLE, items, spectrum_of_shown, weight_of};
use crate::components::tab_strip::{Glyph, glyph_of, name_of};
use crate::dialogs::tags;
use crate::explorer::{Explorer, Tab, TabId};
use crate::i18n::{self, Separator};
use crate::kit::prelude::*;
use crate::{t, theme};
use glint_model::entries::is_hidden;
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
    /// "6 folders · 15 files · 3.2 GB".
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
    /// The labels the items are shown with and the tags they have, each with how many; empty until that is known.
    pub labels: Vec<LabelChip>,
    /// What plugins say of the folder, at most one of each.
    pub signs: Vec<Mark>,
}

/// A label's chip or a tag's: the label the folder's items are shown with, or the tag they have, and how many it is on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LabelChip {
    pub name: String,
    /// Its own color (it is the chip's dot, and nothing else of it).
    pub color: Hsla,
    pub count: usize,
    /// It is a tag's.
    pub is_tag: bool,
}

impl LabelChip {
    /// What pressing it puts in the search box.
    pub(super) fn query(&self) -> String {
        let (filter, name) = (if self.is_tag { "tag" } else { "label" }, self.name.replace('"', ""));
        format!("{filter}:\"{name}\"")
    }

    /// "Label Red: 3", "Tag Work: 12".
    pub(super) fn said(&self) -> SharedString {
        let (name, n) = (self.name.clone(), format_count(self.count));
        if self.is_tag {
            t!("Tag {name}: {n}", name = name, n = n)
        } else {
            t!("Label {name}: {n}", name = name, n = n)
        }
    }
}

/// The chips for the labels of these marks: by the name each item is shown with (a renamed label by its name now,
/// a 0.16 color tag as its label), the settings' labels first in their order, then the labels this PC lacks by name. After
/// them those for the tags, the commonest first.
pub fn label_chips<'a>(labels: &[Label], items: impl IntoIterator<Item = &'a Marks>) -> Vec<LabelChip> {
    // Case-folded name -> (place in the labels, name to show, count).
    let mut found: HashMap<String, (Option<usize>, String, usize)> = HashMap::new();
    let mut tagged: HashMap<String, (String, usize)> = HashMap::new();
    for marks in items {
        let shown = shown(labels, marks);
        if let Some(name) = shown.label {
            found.entry(name.to_lowercase()).or_insert((shown.place, name, 0)).2 += 1;
        }
        for tag in shown.tags {
            tagged.entry(tag.to_lowercase()).or_insert((tag, 0)).1 += 1;
        }
    }
    let mut tagged: Vec<(String, (String, usize))> = tagged.into_iter().collect();
    tagged.sort_by(|(a, (_, many)), (b, (_, more))| more.cmp(many).then_with(|| a.cmp(b)));
    let mut all: Vec<(Option<usize>, String, usize)> = found.into_values().collect();
    all.sort_by(|a, b| match (a.0, b.0) {
        (Some(x), Some(y)) => x.cmp(&y),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => a.1.to_lowercase().cmp(&b.1.to_lowercase()),
    });
    let labeled = all.into_iter().map(|(place, name, count)| LabelChip {
        color: match place.and_then(|i| labels.get(i)) {
            Some(label) => theme::label_tone(label.color),
            None => tags::tag_color(&name),
        },
        name,
        count,
        is_tag: false,
    });
    let tagged = tagged.into_iter().map(|(_, (name, count))| LabelChip {
        color: tags::tag_color(&name),
        name,
        count,
        is_tag: true,
    });
    labeled.chain(tagged).collect()
}

/// The line under the name: how many folders and files and how much they weigh, which is `whole` with all that is in the
/// folders where that is known; while the box narrows the list, how many of them are shown; for a folder too large to count
/// by kind, how many items.
pub(super) fn facts(tab: &Tab, kinds: &[Category], whole: Option<u64>) -> FactLine {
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
    if tab.is_recycle_bin() {
        return FactLine::of(facts_with_size(entries, kinds, Weight::Whole(size_of_bin(tab))));
    }
    if let Some(whole) = whole {
        return FactLine::of(facts_with_size(entries, kinds, Weight::Whole(whole)));
    }
    line_of(entries, kinds)
}

/// How much a folder weighs, as far as that is known.
#[derive(Clone, Copy, Debug)]
enum Weight {
    /// With all that is below it.
    Whole(u64),
    /// The files alone that lie in it.
    Files(u64),
}

/// How much is in the list of the Recycle Bin. Windows keeps the size of a deleted folder as well, so it is that of all.
fn size_of_bin(tab: &Tab) -> u64 {
    let leaves_out = tab.rows.hidden > 0;
    let shown = tab.entries().iter().filter(|entry| !leaves_out || !is_hidden(entry));
    shown.fold(0, |sum, entry| sum.saturating_add(entry.size))
}

/// What a folder of `entries` items holds, in words: "6 folders · 15 files (12.6 MB)", "15 files · 12.6 MB", "Empty", or how
/// many items when it is too large to count by kind (`kinds` is the breakdown of its first `SAMPLE` entries).
#[must_use]
pub fn holds(entries: usize, kinds: &[Category]) -> SharedString {
    i18n::join(&facts_of(entries, kinds), Separator::Dot).into()
}

/// What [`holds`] says, on a line that may have no room for all of it. The size that stands with the files is left out before
/// their number is.
#[must_use]
pub fn line_of(entries: usize, kinds: &[Category]) -> FactLine {
    let said = facts_of(entries, kinds);
    let brief = facts_with_size(entries, kinds, Weight::Files(0));
    if said.len() == brief.len() && said != brief {
        FactLine::of(said).or_briefly(&brief)
    } else {
        FactLine::of(said)
    }
}

/// What [`holds`] says, one fact after another.
fn facts_of(entries: usize, kinds: &[Category]) -> Vec<String> {
    let files = kinds.iter().filter(|kind| kind.group.name != FOLDERS.name);
    let bytes = files.map(|kind| kind.bytes).sum();
    facts_with_size(entries, kinds, Weight::Files(if entries > SAMPLE { 0 } else { bytes }))
}

/// [`facts_of`], with how much of it weighs what. 0 isn't said. Beside folders whose size isn't known, the size of the files
/// stands with them, as it would look like that of the whole folder at the end.
fn facts_with_size(entries: usize, kinds: &[Category], weight: Weight) -> Vec<String> {
    if entries == 0 {
        return vec![t!("Empty").to_string()];
    }
    let mut parts: Vec<String> = Vec::new();
    let mut unsaid = Some(weight);
    let size = |bytes: u64| crate::kit::ltr_unit(format_size(bytes)).to_string();
    if entries > SAMPLE {
        parts.push(items(entries).to_string());
    } else {
        let folders = kinds
            .iter()
            .find(|kind| kind.group.name == FOLDERS.name)
            .map_or(0, |kind| kind.count);
        let files = kinds.iter().map(|kind| kind.count).sum::<usize>() - folders;
        // Counts through `plural`, so a language with more forms for a count says each as it should ("13 ملفًا").
        if folders > 0 {
            parts.push(plural(folders, "folder"));
        }
        if files > 0 {
            let counted = plural(files, "file");
            parts.push(match weight {
                Weight::Files(bytes) if folders > 0 && bytes > 0 => {
                    unsaid = None;
                    // For translators: how many files lie in a folder, and how large they are together: "15 files (12.6 MB)".
                    t!("{files} ({size})", files = counted, size = size(bytes)).to_string()
                }
                _ => counted,
            });
        }
    }
    if let Some(Weight::Whole(bytes) | Weight::Files(bytes)) = unsaid
        && bytes > 0
    {
        parts.push(size(bytes));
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
        let sizes = explorer.size_run(&tab.location);
        let kinds = tab
            .listing
            .as_ref()
            .map(|listing| spectrum_of_shown(&listing.entries, sizes, tab.rows.hidden > 0))
            .unwrap_or_default();
        Some(Head {
            tab: tab.id,
            location: tab.location.clone(),
            glyph: glyph_of(explorer, Some(tab)),
            title: name_of(explorer, Some(tab)).into(),
            facts: facts(tab, &kinds, weight_of(tab, sizes)),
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
