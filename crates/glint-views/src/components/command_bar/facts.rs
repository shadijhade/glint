//! What the bar knows about the active pane, worked out from the explorer when it changes, and how far the bar
//! folds for a width.
//!
//! [`Facts::read`] gathers what the bar needs in one value, so a draw doesn't scan the rows and the menus are plain
//! functions of it (`menus.rs`). [`Folding`] only decides what folds away, from widths the view measured.

use crate::components::menus::on_disk;
use crate::components::seen_listing::SeenListing;
use crate::components::shown::Shown;
use crate::explorer::{Explorer, TabId, same_item};
use glint_model::entries::{FileEntry, older_first};
use glint_model::grid::TileSize;
use glint_model::location::Location;
use glint_model::paths::{Keeper, into_text};
use glint_model::store::{Settings, ViewMode};
use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::Arc;

/// Two files to compare, as they stand side by side.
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
#[expect(clippy::struct_excessive_bools, reason = "each is one thing about the place")]
pub struct Access {
    /// Nothing in it can be changed: an archive, the Recycle Bin, a folder Windows keeps closed, a server's list of
    /// shares.
    pub read_only: bool,
    /// It is an archive that files can be added to.
    pub adds_files: bool,
    /// Windows keeps the folder closed to this account.
    pub closed: bool,
    /// The Recycle Bin itself (not a search in it).
    pub bin: bool,
}

/// The panes showing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Panes {
    /// Dual-pane view is on.
    pub dual: bool,
    /// Differences between two panes are highlighted.
    pub compare: bool,
    /// There is another pane, and it shows a folder that can take items.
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
    /// List, grid or columns; none while the map or Time Machine stands in the files' place.
    pub view: Option<ViewMode>,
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
    /// The tab's tile size in the grid.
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
            view: None,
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

    /// Those of an ordinary folder with something selected in it, for which the toolbar has the most buttons that it is to
    /// have room for.
    #[must_use]
    pub fn usual() -> Facts {
        Facts {
            folder: FolderFacts {
                in_folder: true,
                can_flat: true,
                has_folders: true,
            },
            view: Some(ViewMode::List),
            selected: 1,
            ..Facts::none()
        }
    }

    /// The facts about the explorer's active tab. `cover` is what stands in the place of its files (the explorer doesn't
    /// know it: [`crate::components::shown::cover`]).
    #[must_use]
    pub fn read(explorer: &Explorer, cover: Option<Shown>, settings: &Settings) -> Facts {
        let Some(tab) = explorer.active_tab() else {
            return Facts::none();
        };
        let archive = tab.archive();
        let bin = tab.is_recycle_bin() && tab.find.is_none();
        let closed = tab.is_closed();
        let is_kept = tab.keeper().is_some() && tab.find.is_none();
        Facts {
            tab: Some(tab.id),
            location: tab.location.clone(),
            shows: Shows {
                find: tab.find.is_some(),
                flat: explorer.is_flat(tab.id),
                mapped: cover == Some(Shown::DiskUsage),
            },
            folder: FolderFacts {
                in_folder: tab.location.is_folder_path(),
                can_flat: explorer.can_flatten(tab.id),
                has_folders: has_folders(tab),
            },
            view: cover.is_none().then_some(tab.view),
            access: Access {
                read_only: archive.is_some() || closed || bin || is_kept,
                adds_files: archive.is_some() && explorer.adds_to_archive(&tab.location.to_path_buf()),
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
                compare: explorer.compared_panes().is_some(),
                // An archive in the other pane may take no files, and Windows may keep its folder closed: nothing goes
                // into either.
                other: explorer.other_pane_folder().is_some(),
            },
            show_hidden: settings.show_hidden,
            show_preview: settings.preview.show_preview_pane,
            tile_size: tab.tile_size(settings),
        }
    }

    /// Who alone changes the list of folders shown: the server that shares them, or the phone whose storages they are.
    #[must_use]
    pub fn keeper(&self) -> Option<Keeper<'_>> {
        self.location
            .keeper()
            .filter(|_| !self.shows.find && !self.access.closed)
    }

    /// What is shown is on a phone, where no tool reaches it.
    #[must_use]
    pub fn on_device(&self) -> bool {
        self.location.is_on_device() && !self.shows.find
    }

    /// A folder on a disk that you may read and change: not a read-only place, not on a phone, not a search's results.
    fn writable_folder(&self) -> bool {
        self.folder.in_folder && !self.access.read_only && !self.on_device() && !self.shows.find
    }

    /// Something can be made or pasted here (a folder, not This PC and not a search's results): New and Paste are
    /// in the island. A read-only place keeps them, greyed.
    #[must_use]
    pub fn can_make(&self) -> bool {
        self.folder.in_folder && !self.shows.find
    }

    /// Files can be put here: in a folder that can be changed, or in an archive that they can be added to.
    #[must_use]
    pub fn takes_files(&self) -> bool {
        self.can_make() && (!self.access.read_only || self.access.adds_files)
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

/// The two files Ctrl+M compares: the two selected here, with the older one on the left; or the one selected here against
/// the one selected in the other pane, or its namesake in the other pane's folder, with the pane that reads first on the
/// left.
#[must_use]
pub fn compare_pair(explorer: &Explorer) -> Option<Pair> {
    let here = explorer.active_pane();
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
        let (older, newer) = older_first(a, b);
        return Some(pair(older, newer));
    }
    let [one] = own.as_slice() else { return None };
    let beside = explorer.other_pane(here)?;
    let other = explorer.pane_tab(beside)?;
    let first = explorer.reads_before(here, beside);
    let ordered = |a: &FileEntry, b: &FileEntry| if first { pair(a, b) } else { pair(b, a) };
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

/// How far the bar is folded, the least first: what one step does holds at every later one too.
///
/// A button goes into a menu, where it has its word, before any button loses its own. So the pictures that stand alone are
/// the ones everybody knows: Cut, Copy, Paste, Rename, Delete and the four views wherever they are, New folder and the
/// menus' own at the narrowest.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Fold {
    /// Not at all: every button is there, with its word.
    #[default]
    Open,
    /// Hidden items, the flat view and Compare panes are in the View menu.
    Toggles,
    /// So are the preview pane and the dual pane, and the command palette is in the Tools menu.
    Panes,
    /// Disk usage and Folder sizes are in the Tools menu.
    Disk,
    /// The sizes of tiles are in the View menu. Before the views, or choosing the grid could take them all off the bar,
    /// from under the pointer.
    Sizes,
    /// List, grid, photos and columns are in the View menu.
    Views,
    /// The copied path, the other pane's two and Compare are in a "…" menu.
    More,
    /// The buttons that open no menu (New folder, Restore…) are pictures.
    Words,
    /// Paste, the basket and the buttons that open a menu are pictures too.
    Pictures,
    /// Cut, Copy, Paste, Rename and Delete are in the "…" menu too.
    Edits,
}

impl Fold {
    /// All of them, in order.
    pub const ALL: [Fold; 10] = [
        Fold::Open,
        Fold::Toggles,
        Fold::Panes,
        Fold::Disk,
        Fold::Sizes,
        Fold::Views,
        Fold::More,
        Fold::Words,
        Fold::Pictures,
        Fold::Edits,
    ];
}

/// How many folds have a need: all but the last, which is for a bar nothing else fits.
const MEASURED: usize = Fold::ALL.len() - 1;

/// How many sets of buttons it remembers the needs of: with a selection and without, in a search and out of it.
const REMEMBERED: usize = 8;

/// Picks the fold that fits a width. The view measures what the bar needs at a fold, so it holds at any text size and in
/// any language.
#[derive(Clone, Debug, Default)]
pub struct Folding {
    fold: Fold,
    /// How wide the bar is at each fold but the last, in pixels, as far as it has been asked for. With it what that was
    /// measured for: the buttons and their words, the text size, the language. Those there are now come first.
    needs: Vec<(u64, [Option<f32>; MEASURED])>,
}

impl Folding {
    /// The fold now.
    #[must_use]
    pub fn fold(&self) -> Fold {
        self.fold
    }

    /// Forgets what it has measured: text is drawn in another way now.
    pub fn forget(&mut self) {
        self.needs.clear();
    }

    /// Decides the fold for a bar `width` wide: the first whose need fits. `need` measures a fold, and is asked once for
    /// each until one fits, for each of the last few `signature`s. A bar not laid out yet (`width` 0) keeps its fold.
    pub fn settle(&mut self, signature: u64, width: f32, mut need: impl FnMut(Fold) -> f32) -> Fold {
        let known = self.needs.iter().position(|(of, _)| *of == signature);
        let mut needs = known.map_or([None; MEASURED], |at| self.needs.remove(at).1);
        if width > 0. {
            let fits = Fold::ALL.iter().zip(&mut needs).find_map(|(&fold, known)| {
                // Half a pixel of slack, so a width that is exactly the need fits.
                (width + 0.5 >= *known.get_or_insert_with(|| need(fold))).then_some(fold)
            });
            self.fold = fits.unwrap_or(Fold::Edits);
        }
        self.needs.insert(0, (signature, needs));
        self.needs.truncate(REMEMBERED);
        self.fold
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A bar that needs 800 px with every button, and 100 px less at each fold down to 200. It has nothing for "…" until
    /// the edits go there, so that fold takes nothing off it.
    fn need(fold: Fold) -> f32 {
        match fold {
            Fold::Open => 800.,
            Fold::Toggles => 700.,
            Fold::Panes => 600.,
            Fold::Disk | Fold::Sizes => 500.,
            Fold::Views | Fold::More => 400.,
            Fold::Words => 300.,
            Fold::Pictures => 200.,
            Fold::Edits => panic!("the last fold is never measured"),
        }
    }

    #[test]
    fn the_folds_are_in_order() {
        assert!(Fold::ALL.is_sorted());
        assert_eq!(Fold::ALL[0], Fold::default());
    }

    #[test]
    fn the_first_fold_that_fits_is_the_one() {
        let mut folding = Folding::default();
        assert_eq!(folding.settle(1, 1000., need), Fold::Open);
        // To the pixel, and one less.
        assert_eq!(folding.settle(1, 800., need), Fold::Open);
        assert_eq!(folding.settle(1, 799., need), Fold::Toggles);
        assert_eq!(folding.settle(1, 450., need), Fold::Views);
        // A fold that takes nothing off is passed over.
        assert_eq!(folding.settle(1, 399., need), Fold::Words);
        assert_eq!(folding.settle(1, 200., need), Fold::Pictures);
        // Nothing fits: the last, whatever it needs.
        assert_eq!(folding.settle(1, 199., need), Fold::Edits);
        // The window grows again.
        assert_eq!(folding.settle(1, 900., need), Fold::Open);
        assert_eq!(folding.fold(), Fold::Open);
    }

    #[test]
    fn a_fold_is_measured_once_and_only_when_the_ones_before_it_do_not_fit() {
        let mut folding = Folding::default();
        let mut asked = Vec::new();
        folding.settle(1, 650., |fold| {
            asked.push(fold);
            need(fold)
        });
        assert_eq!(asked, [Fold::Open, Fold::Toggles, Fold::Panes]);
        asked.clear();
        for width in [900., 700., 450., 650.] {
            folding.settle(1, width, |fold| {
                asked.push(fold);
                need(fold)
            });
        }
        assert_eq!(asked, [Fold::Disk, Fold::Sizes, Fold::Views], "the others are known");
    }

    #[test]
    fn other_buttons_or_text_size_are_measured_again() {
        let mut folding = Folding::default();
        assert_eq!(folding.settle(1, 500., need), Fold::Disk);
        assert_eq!(folding.settle(2, 500., |fold| need(fold) / 2.), Fold::Open);
        assert_eq!(folding.settle(1, 500., need), Fold::Disk);
    }

    /// Selecting a file and letting it go again changes the buttons there and back.
    #[test]
    fn the_last_sets_of_buttons_are_not_measured_again() {
        let mut folding = Folding::default();
        let mut measured = |signature, forget| {
            if forget {
                folding.forget();
            }
            let mut asked = 0;
            folding.settle(signature, 500., |fold| {
                asked += 1;
                need(fold)
            });
            asked
        };
        for signature in 0..8 {
            assert_eq!(measured(signature, false), 4);
        }
        assert_eq!([0, 7, 1].map(|signature| measured(signature, false)), [0; 3]);
        // The one that was there the longest ago goes for another.
        assert_eq!([8, 0, 2].map(|signature| measured(signature, false)), [4, 0, 4]);
        assert_eq!(measured(0, true), 4, "in another font each is as wide as it is there");
    }

    #[test]
    fn a_bar_not_laid_out_yet_keeps_its_fold_and_measures_nothing() {
        let unasked = |_| panic!("there is no width to fit");
        let mut folding = Folding::default();
        assert_eq!(folding.settle(1, 0., unasked), Fold::Open);
        folding.settle(1, 600., need);
        assert_eq!(folding.settle(2, 0., unasked), Fold::Panes);
    }
}
