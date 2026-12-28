//! What the preview pane shows, worked out from the active tab: what is selected, and what the folder comes to.

use crate::components::menus::kinds::{kept_by, takes_marks};
use crate::components::menus::on_disk;
use crate::components::seen_listing::SeenListing;
use crate::explorer::{self, Rows, Selection, Tab};
use crate::notices;
use glint_model::entries::{FileEntry, is_archived, is_recycled, older_first};
use glint_model::paths::into_text;
use gpui_kit::SharedString;

/// The deck shows this many items.
const DECK: usize = 3;
/// The most items the pane's Marks block is about (it reads each one's marks, and draws what they share).
pub(super) const MARKS_FOR: usize = 1000;

/// What the folder shown has to say when nothing is selected.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Summary {
    /// The folder, or where a search looks.
    pub path: String,
    pub items: usize,
    /// `items` is how many there are ([`Tab::is_counted`]).
    pub counted: bool,
    /// Everything inside, once known: the Recycle Bin's, from its listing.
    pub total: Option<u64>,
    /// Windows keeps this account out of it: there is nothing listed to count.
    pub no_access: bool,
    /// The words of the search that found the items.
    pub found_by: Option<String>,
    /// It is an archive that is open, and not a folder in one.
    pub is_archive: bool,
}

/// What a listing is scanned for: the Recycle Bin's total. It takes a pass over every entry, so
/// it is done once per listing, not once per selection.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Scan {
    total: Option<u64>,
}

impl Scan {
    pub(super) fn of(tab: &Tab) -> Scan {
        let find = tab.find.is_some();
        let bin = tab.is_recycle_bin() && !find;
        Scan {
            total: bin.then(|| tab.entries().iter().map(|e| e.size).sum()),
        }
    }
}

impl Summary {
    /// What `tab` shows, with what its listing was scanned for and the total its folder sizes came to (the bin's own
    /// total comes first).
    pub(super) fn of(tab: &Tab, scan: Scan, sized: Option<u64>) -> Summary {
        let find = tab.find.is_some();
        Summary {
            path: tab
                .find
                .as_ref()
                // The summary names the folder as text.
                .map_or_else(|| tab.location.text(), |find| find.scope.text())
                .into_owned(),
            items: tab.rows.len(),
            counted: tab.is_counted(),
            total: scan.total.or(sized),
            no_access: tab.is_closed() && !find,
            // The flat view, which lists every file of the folder, is a search without words.
            found_by: (tab.find.as_ref())
                .filter(|find| !find.query.is_empty())
                .map(|find| find.query.clone()),
            is_archive: !find && (tab.archive()).is_some_and(|archive| tab.location.same(&archive.path)),
        }
    }
}

/// Two or more items selected: their totals and the first few for the deck.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Many {
    pub count: usize,
    pub folders: usize,
    pub files: usize,
    /// The files' sizes added up.
    pub bytes: u64,
    /// The oldest and newest modified dates among those with one (ms; 0 when none has).
    pub oldest: i64,
    pub newest: i64,
    pub deck: Vec<FileEntry>,
    /// The items' paths as text, which the Marks block and the compare dialog take.
    pub paths: Vec<String>,
    /// None is in an archive, on a phone, in the Recycle Bin or closed: they can be renamed and zipped, unless somebody
    /// else keeps them ([`Many::why_kept`]).
    pub writable: bool,
    /// Why one of them is only changed by the server that shares it.
    pub why_kept: Option<SharedString>,
    /// Each one's marks can be read where it is: they are shown.
    pub takes_marks: bool,
}

impl Many {
    /// Whether they are in an archive. All a listing of one has is in it, so the first item tells.
    pub(super) fn in_archive(&self) -> bool {
        self.deck.first().is_some_and(is_archived)
    }

    /// Whether they are in the Recycle Bin, whose listing has nothing else.
    pub(super) fn in_recycle_bin(&self) -> bool {
        self.deck.first().is_some_and(is_recycled)
    }

    /// The two files they are, the older one first, when they are that.
    pub(super) fn two_files(&self) -> Option<(&FileEntry, &FileEntry)> {
        match self.deck.as_slice() {
            [one, other] if self.files == 2 => Some(older_first(one, other)),
            _ => None,
        }
    }
}

/// What the selection comes to.
#[derive(Clone, Debug, PartialEq)]
pub enum Shown {
    /// Nothing selected: the folder's card.
    Nothing,
    /// One item.
    One(FileEntry),
    /// Several.
    Many(Many),
}

/// What `selection` is among `rows`: nothing (or nothing found), one item, or several with their totals.
pub fn resolve(rows: &Rows, selection: &Selection) -> Shown {
    match selection.len() {
        0 => Shown::Nothing,
        1 => selection
            .iter()
            .next()
            .and_then(|path| rows.position_of(path))
            .and_then(|i| rows.get(i))
            .map_or(Shown::Nothing, |entry| Shown::One(entry.clone())),
        _ => {
            let mut many = Many {
                count: 0,
                folders: 0,
                files: 0,
                bytes: 0,
                oldest: 0,
                newest: 0,
                deck: Vec::new(),
                paths: Vec::new(),
                writable: true,
                why_kept: None,
                takes_marks: true,
            };
            // Rows::chosen: asked on every selection change, and it stops at the last selected row.
            for entry in rows.chosen(selection) {
                many.count += 1;
                if entry.dir {
                    many.folders += 1;
                } else {
                    many.files += 1;
                    many.bytes = many.bytes.saturating_add(entry.size);
                }
                if entry.modified > 0 {
                    many.oldest = if many.oldest == 0 {
                        entry.modified
                    } else {
                        many.oldest.min(entry.modified)
                    };
                    many.newest = many.newest.max(entry.modified);
                }
                if many.deck.len() < DECK {
                    many.deck.push(entry.clone());
                }
                many.writable &= on_disk(entry);
                many.takes_marks &= takes_marks(entry);
                if many.why_kept.is_none() {
                    many.why_kept = kept_by(entry).map(notices::kept_by);
                }
                // Paths are only kept for the Marks block (capped at MARKS_FOR) and two-file compare;
                // large selections (e.g. Ctrl+A on 100k files) read paths from Explorer on click instead.
                if many.count <= MARKS_FOR {
                    many.paths.push(into_text(entry.path.clone()));
                } else if !many.paths.is_empty() {
                    many.paths = Vec::new();
                }
            }
            // The selection named things the rows no longer have (a filter hides them): what is left decides.
            match many.count {
                0 => Shown::Nothing,
                1 => Shown::One(many.deck.remove(0)),
                _ => Shown::Many(many),
            }
        }
    }
}

/// What the pane was last worked out from, so a notification that changed none of it costs nothing. The rows and the
/// selection are held, so no list made later can take the address of theirs and pass for it.
pub(super) struct Fingerprint {
    tab: explorer::TabId,
    pub(super) entries: Option<SeenListing>,
    pub(super) rows: Rows,
    pub(super) selection: Selection,
    pub(super) summary_path: String,
    closed: bool,
    counted: bool,
    /// The folder sizes measured for the folder, once done.
    sized: Option<u64>,
}

impl PartialEq for Fingerprint {
    fn eq(&self, other: &Self) -> bool {
        self.tab == other.tab
            && self.entries == other.entries
            && self.rows.same_lists(&other.rows)
            && self.selection.same_paths(&other.selection)
            && self.summary_path == other.summary_path
            && self.closed == other.closed
            && self.counted == other.counted
            && self.sized == other.sized
    }
}

impl Fingerprint {
    pub(super) fn of(tab: &Tab, sized: Option<u64>) -> Fingerprint {
        Fingerprint {
            tab: tab.id,
            entries: tab.listing.as_ref().map(|listing| SeenListing::of(&listing.entries)),
            rows: tab.rows.clone(),
            selection: tab.selection.clone(),
            // The summary names the folder as text.
            summary_path: tab
                .find
                .as_ref()
                .map_or_else(|| tab.location.text(), |f| f.scope.text())
                .into_owned(),
            closed: tab.is_closed(),
            counted: tab.is_counted(),
            sized,
        }
    }
}
