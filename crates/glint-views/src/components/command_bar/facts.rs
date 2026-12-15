//! What the bar knows about the active pane, worked out from the explorer when it changes, and how far the bar
//! folds for a width.
//!
//! [`Facts::read`] gathers what the bar needs in one value, so a draw doesn't scan the rows and the menus are plain
//! functions of it (`menus.rs`). [`Folding`] only decides what folds away, from widths the view measured.

use crate::components::menus::on_disk;
use crate::components::seen_listing::SeenListing;
use crate::explorer::{Explorer, TabId, same_item};
use glint_model::entries::FileEntry;
use glint_model::grid::TileSize;
use glint_model::location::Location;
use glint_model::paths::into_text;
use glint_model::store::{Settings, ViewMode};
use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::Arc;

/// Two files to compare: the first pane's on the left.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pair {
    /// The left file's path.
    pub left: String,
    /// The left file's name.
    pub left_name: String,
    /// The right file's path.
    pub right: String,
    /// The right file's name.
    pub right_name: String,
}

/// What a tab shows instead of its folder's plain listing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Shows {
    /// A search's results.
    pub find: bool,
    /// The flat view: every file below the folder as one list.
    pub flat: bool,
    /// The disk usage map.
    pub mapped: bool,
}

/// What a tab's folder is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FolderFacts {
    /// A folder on a drive, a share or in an archive.
    pub in_folder: bool,
    /// It can be shown flat.
    pub can_flat: bool,
    /// It holds at least one subfolder (Folder sizes has something to measure).
    pub has_folders: bool,
}

/// Whether a tab's items can be changed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Access {
    /// Nothing in it can be changed: an archive, a remote, the Recycle Bin, a folder Windows keeps closed.
    pub read_only: bool,
    /// Windows keeps the folder closed to this account.
    pub closed: bool,
    /// The Recycle Bin itself (not a search in it).
    pub bin: bool,
}

/// The panes showing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Panes {
    /// Two panes are showing.
    pub dual: bool,
    /// Differences between the panes are highlighted (only while two panes show).
    pub compare: bool,
    /// The other pane shows a folder that can take items.
    pub other: bool,
}

/// Everything the bar's buttons and menus depend on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Facts {
    /// The active tab.
    pub tab: Option<TabId>,
    /// Its folder or place.
    pub location: Location,
    /// What it shows.
    pub shows: Shows,
    /// What its folder is.
    pub folder: FolderFacts,
    /// List, grid or columns.
    pub view: ViewMode,
    /// Whether it can be changed.
    pub access: Access,
    /// At the top of an archive on disk, which can be extracted whole: the archive's file.
    pub whole_archive: Option<PathBuf>,
    /// How many items are selected.
    pub selected: usize,
    /// The two files Ctrl+M would compare.
    pub pair: Option<Pair>,
    /// The panes.
    pub panes: Panes,
    /// Show hidden items.
    pub show_hidden: bool,
    /// The preview pane is on.
    pub show_preview: bool,
    /// The grid's tile size.
    pub tile_size: TileSize,
}

impl Facts {
    /// Nothing known (no tab yet).
    #[must_use]
    pub fn none() -> Facts {
        Facts {
            tab: None,
            location: Location::default(),
            shows: Shows::default(),
            folder: FolderFacts::default(),
            view: ViewMode::List,
            access: Access::default(),
            whole_archive: None,
            selected: 0,
            pair: None,
            panes: Panes::default(),
            show_hidden: false,
            show_preview: true,
            tile_size: TileSize::Medium,
        }
    }

    /// The facts about the explorer's active tab. `mapped` is whether the tab shows its disk usage map (the
    /// map's state lives in `disk_usage`, not the explorer).
    #[must_use]
    pub fn read(explorer: &Explorer, mapped: bool, settings: &Settings) -> Facts {
        let Some(tab) = explorer.active_tab() else {
            return Facts::none();
        };
        let archive = tab.archive();
        let bin = tab.is_recycle_bin() && tab.find.is_none();
        let closed = tab.is_closed();
        Facts {
            tab: Some(tab.id),
            location: tab.location.clone(),
            shows: Shows {
                find: tab.find.is_some(),
                flat: explorer.is_flat(tab.id),
                mapped,
            },
            folder: FolderFacts {
                in_folder: tab.location.is_folder_path(),
                can_flat: explorer.can_flatten(tab.id),
                has_folders: has_folders(tab),
            },
            view: tab.view,
            access: Access {
                read_only: archive.is_some() || closed || bin,
                closed,
                bin,
            },
            // At the top of an archive on disk (not one inside another): it can be extracted whole.
            whole_archive: archive
                .filter(|a| tab.location.same(&a.path) && a.path.same(&Location::from_path(&a.outer)))
                .map(|a| a.outer.clone()),
            selected: tab.selection.len(),
            pair: compare_pair(explorer),
            panes: Panes {
                dual: explorer.is_dual(),
                compare: explorer.is_dual() && explorer.dual_view.compare,
                // An archive in the other pane is read-only, and Windows may keep its folder closed: nothing goes
                // into either.
                other: explorer.other_pane_folder().is_some(),
            },
            show_hidden: settings.show_hidden,
            show_preview: settings.preview.show_preview_pane,
            tile_size: settings.tile_size,
        }
    }

    /// A folder you may read and change: not a read-only place, not a search's results.
    fn writable_folder(&self) -> bool {
        self.folder.in_folder && !self.access.read_only && !self.shows.find
    }

    /// Something can be made or pasted here (a folder, not This PC and not a search's results): New and Paste are
    /// in the island. A read-only place keeps them, greyed.
    #[must_use]
    pub fn can_make(&self) -> bool {
        self.folder.in_folder && !self.shows.find
    }

    /// Disk usage's map and Folder sizes are for a folder on disk you may read.
    #[must_use]
    pub fn can_map(&self) -> bool {
        self.writable_folder() || (self.shows.mapped && self.folder.in_folder)
    }

    /// Folder sizes: a folder with folders in it (or sizes being measured, so they can be stopped).
    #[must_use]
    pub fn can_size(&self, sizing: bool) -> bool {
        self.writable_folder() && (self.folder.has_folders || sizing)
    }

    /// The views can be chosen here.
    #[must_use]
    pub fn can_view(&self) -> bool {
        self.folder.in_folder || self.shows.find || self.access.bin
    }

    /// Whether `path`, a copied one, leads out of the folder on screen. One of an item in this folder doesn't: it was
    /// most likely copied here, to be pasted in another app.
    #[must_use]
    pub fn leads_out(&self, path: &str) -> bool {
        let path = Location::parse(path);
        let item_here = self.folder.in_folder && path.parent().same(&self.location);
        !item_here && !path.same(&self.location)
    }
}

thread_local! {
    /// The listing last asked whether it holds a folder, and its answer (held weakly: `let_go` frees listings). It is
    /// a per-thread memo, not state of a bar: `Facts::read` is called from the preview and the palette too, with no
    /// owner to hold it.
    static HAS_FOLDERS: RefCell<Option<(SeenListing, bool)>> = const { RefCell::new(None) };
}

/// Whether the tab's listing holds a folder, worked out once for a listing: the facts are read at every change of
/// the explorer (an arrow key), and a folder of nothing but files was gone through whole each time (it stops at the
/// first folder, and they sort first).
fn has_folders(tab: &crate::explorer::Tab) -> bool {
    let Some(entries) = tab.listing.as_ref().map(|listing| &listing.entries) else {
        return false;
    };
    HAS_FOLDERS.with(|kept| {
        let mut kept = kept.borrow_mut();
        if let Some((seen, has)) = kept.as_ref()
            && seen.is(entries)
        {
            return *has;
        }
        let has = entries.iter().any(|e| e.dir);
        *kept = Some((SeenListing::of(entries), has));
        has
    })
}

/// A file looked for in the other pane's listing by its name in lower case, and where it was.
struct Sought {
    listing: SeenListing,
    lower: String,
    at: Option<usize>,
}

thread_local! {
    /// The file last looked for in the other pane's listing: a memo, as [`HAS_FOLDERS`] is.
    static SOUGHT: RefCell<Option<Sought>> = const { RefCell::new(None) };
    /// Tests only: how often a listing was gone through for a file.
    #[cfg(test)]
    pub(super) static SEARCHES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// The file on disk with this name in a listing, in any case. The listing is gone through once for a name: the bar, the
/// preview pane and Quick Look all read the facts at each change.
fn file_named<'a>(entries: &'a Arc<[FileEntry]>, lower: &str) -> Option<&'a FileEntry> {
    let known = SOUGHT.with_borrow(|sought| {
        let sought = sought.as_ref()?;
        (sought.listing.is(entries) && sought.lower == lower).then_some(sought.at)
    });
    let at = known.unwrap_or_else(|| {
        #[cfg(test)]
        SEARCHES.with(|n| n.set(n.get() + 1));
        let at = entries.iter().position(|e| !e.dir && e.lower == lower && on_disk(e));
        SOUGHT.set(Some(Sought {
            listing: SeenListing::of(entries),
            lower: lower.to_string(),
            at,
        }));
        at
    });
    entries.get(at?)
}

/// The selected items of the active tab, in the order the rows show them.
pub(super) fn selected_entries(explorer: &Explorer) -> Vec<FileEntry> {
    let Some(tab) = explorer.active_tab() else {
        return Vec::new();
    };
    tab.rows.chosen(&tab.selection).into_iter().cloned().collect()
}

/// The most items selected for the bar to look for a pair among (the pair is two files, or one beside a few folders).
const MOST_TO_COMPARE: usize = 64;

/// The two files Ctrl+M compares: the two selected here, the one selected here against the one selected in the other
/// pane, or its namesake in the other pane's folder. The first pane's is on the left.
// The workspace's compare_pair picks the same two, as paths; this one keeps the entries and looks at no more than
// MOST_TO_COMPARE selected.
fn compare_pair(explorer: &Explorer) -> Option<Pair> {
    let here = explorer.active_pane().min(1);
    let tab = explorer.active_tab()?;
    let files_chosen = |tab: &crate::explorer::Tab| -> Vec<FileEntry> {
        // Two files, or one: a big selection is never a pair, and the bar doesn't scan a big folder for it.
        if tab.selection.is_empty() || tab.selection.len() > MOST_TO_COMPARE {
            return Vec::new();
        }
        tab.rows
            .chosen(&tab.selection)
            .into_iter()
            .filter(|e| !e.dir && on_disk(e))
            .cloned()
            .collect()
    };
    // The compare dialog opens files by their paths as text.
    let pair = |a: &FileEntry, b: &FileEntry| Pair {
        left: into_text(a.path.clone()),
        left_name: a.name.clone(),
        right: into_text(b.path.clone()),
        right_name: b.name.clone(),
    };
    let own = files_chosen(tab);
    if let [a, b] = own.as_slice()
        && tab.selection.len() == 2
    {
        return Some(pair(a, b));
    }
    let [one] = own.as_slice() else { return None };
    if !explorer.is_dual() {
        return None;
    }
    let other = explorer.pane_tab(1 - here)?;
    let ordered = |a: &FileEntry, b: &FileEntry| if here == 0 { pair(a, b) } else { pair(b, a) };
    if let [theirs] = files_chosen(other).as_slice()
        && !same_item(&one.path, &theirs.path)
    {
        return Some(ordered(one, theirs));
    }
    if other.archive().is_some() || tab.location.same(&other.location) {
        return None;
    }
    let namesake = file_named(&other.listing.as_ref()?.entries, &one.lower)?;
    Some(ordered(one, namesake))
}

/// The most the bar folds: see [`Folding`]. Fold 6 (the most) is the last resort and is never measured.
pub(super) const MOST: usize = 6;

/// How far the bar folds to fit. 0 shows every label; 1 hides the labels that go first (icons and tooltips stay); 2
/// hides them all; 3 also puts the view toggles in a menu; 4 puts Disk usage, Folder sizes and Search text in the Tools
/// menu too; 5 puts list or grid in the view menu and the palette in Tools; 6, a window half a small screen wide, puts
/// cut, copy, paste, the copied path, rename and delete in a "…" menu.
///
/// The widths are measured, so it holds at any text size: [`Folding::settle`] is told what the bar needed the
/// last time it was drawn at some fold, remembers it, and picks the first fold whose need fits the bar. A fold
/// nobody has drawn yet is taken to fit (as far as anyone knows it does), so the bar tries it and measures.
#[derive(Clone, Debug, Default)]
pub struct Folding {
    fold: usize,
    needs: [f32; MOST],
    /// What the needs were measured for; another set of buttons, text size or language measures again.
    signature: Option<u64>,
}

impl Folding {
    /// The fold now.
    #[must_use]
    pub fn fold(&self) -> usize {
        self.fold
    }

    /// What the bar needed at each fold, in pixels (0 for a fold not drawn yet).
    #[cfg(test)]
    #[must_use]
    pub fn needs(&self) -> [f32; MOST] {
        self.needs
    }

    /// Takes a drawing's measurements and decides the fold for `width`. `signature` says which buttons, text
    /// size and language the drawing had; `measured` is the fold it was drawn at (with its signature) and the
    /// width its content needed, if a drawing was measured at all. A bar not laid out yet (`width` 0) keeps its
    /// fold.
    pub fn settle(&mut self, signature: u64, width: f32, measured: Option<(u64, usize, f32)>) -> usize {
        if self.signature != Some(signature) {
            self.signature = Some(signature);
            self.needs = [0.; MOST];
        }
        if let Some((drawn_with, fold, need)) = measured
            && drawn_with == signature
            && fold < MOST
            && need > 0.
        {
            self.needs[fold] = need;
        }
        if width > 0. {
            // Half a pixel of slack, so a width that is exactly the need fits.
            self.fold = self.needs.iter().position(|&need| width + 0.5 >= need).unwrap_or(MOST);
        }
        self.fold
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bar_that_fits_keeps_every_label() {
        let mut folding = Folding::default();
        assert_eq!(folding.settle(1, 1000., Some((1, 0, 800.))), 0);
        assert_eq!(folding.needs()[0], 800.);
    }

    #[test]
    fn a_narrower_bar_tries_the_next_fold_and_measures_it() {
        let mut folding = Folding::default();
        folding.settle(1, 600., Some((1, 0, 800.)));
        // Fold 1 was never drawn: it is taken to fit until it is drawn and measured.
        assert_eq!(folding.fold(), 1);
        // Drawn at fold 1 it needed 650: still too wide, so fold 2 is tried.
        assert_eq!(folding.settle(1, 600., Some((1, 1, 650.))), 2);
        assert_eq!(folding.settle(1, 600., Some((1, 2, 590.))), 2);
        // The window grows again: the first fold whose need is known to fit comes back.
        assert_eq!(folding.settle(1, 700., None), 1);
        assert_eq!(folding.settle(1, 900., None), 0);
    }

    #[test]
    fn nothing_fits_at_the_narrowest_and_the_last_resort_is_the_most() {
        let mut folding = Folding::default();
        let mut fold = 0;
        for _ in 0..MOST {
            fold = folding.settle(1, 100., Some((1, fold, 500.)));
        }
        assert_eq!(fold, MOST);
        // The last resort is never measured, and still holds when asked again.
        assert_eq!(folding.settle(1, 100., Some((1, MOST, 500.))), MOST);
    }

    #[test]
    fn other_buttons_or_text_size_measure_again() {
        let mut folding = Folding::default();
        folding.settle(1, 600., Some((1, 0, 800.)));
        assert_eq!(folding.fold(), 1);
        // Dual pane turned on: the old needs are forgotten, and a drawing from before the change is ignored.
        assert_eq!(folding.settle(2, 1000., Some((1, 0, 800.))), 0);
        assert_eq!(folding.needs(), [0.; MOST]);
        assert_eq!(folding.settle(2, 1000., Some((2, 0, 900.))), 0);
        assert_eq!(folding.needs()[0], 900.);
    }

    #[test]
    fn a_bar_not_laid_out_yet_keeps_its_fold() {
        let mut folding = Folding::default();
        folding.settle(1, 600., Some((1, 0, 800.)));
        assert_eq!(folding.settle(1, 0., None), 1);
    }
}
