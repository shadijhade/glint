//! One tab's state and its selection.
//!
//! A tab is a folder (or This PC, or search results) with its own history, listing, selection and view.
//! Views read it through [`Explorer::tab`](super::Explorer::tab) and never change it: every change goes
//! through an `Explorer` method, which keeps the rows, the watches and the events right.

use super::history::Visit;
use super::nav::match_text;
use super::rows::{RowCells, RowFileMarks, RowFileMedia, RowSpec, Rows};
use super::types::{FindRun, Listed, LoadState, NoAccess, TabId, ViewMode};
use super::view_mode::Usual;
use glint_model::columns::{ColumnId, FolderKind};
use glint_model::entries::{FileEntry, FoldersAt, Sort, SortKey, ready_query, terms};
use glint_model::grid::TileSize;
use glint_model::groups::GroupBy;
use glint_model::location::{Crumb, Location};
use glint_model::paths::Keeper;
use glint_model::since::ChangedSince;
use glint_model::store::Settings;
use gpui_kit::Task;
use std::collections::HashSet;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

/// The selected paths in the order they were selected, with fast lookup (a row asks "am I selected?" every frame).
/// Opening several files uses the order. Paths match by their exact units, as the listing spells them, so two
/// names that differ only in case or in an unpaired surrogate are two items.
#[derive(Clone, Debug, Default)]
pub(super) struct PathSet {
    order: Vec<Arc<OsStr>>,
    set: HashSet<Arc<OsStr>>,
    /// Which rows the paths are, when they are a run of rows: what Shift and Select all select.
    run: Option<Run>,
}

/// A run of rows: rows `first..=last` of the rows numbered `rows` (`Rows::id`), in that order. Rows are never changed
/// once built, so the paths of a run stay those rows' for as long as the set is not changed a path at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Run {
    rows: u64,
    first: usize,
    last: usize,
}

impl PathSet {
    pub(super) fn len(&self) -> usize {
        self.order.len()
    }

    pub(super) fn is_empty(&self) -> bool {
        self.order.is_empty()
    }

    pub(super) fn contains(&self, path: &Path) -> bool {
        self.set.contains(path.as_os_str())
    }

    /// In the order they were selected.
    pub(super) fn iter(&self) -> impl Iterator<Item = &Path> + '_ {
        self.order.iter().map(Path::new)
    }

    /// Adds a path (nothing if it's there already). Returns whether it was new.
    pub(super) fn insert(&mut self, path: &Path) -> bool {
        if self.contains(path) {
            return false;
        }
        let path: Arc<OsStr> = Arc::from(path.as_os_str());
        self.order.push(path.clone());
        self.set.insert(path);
        self.run = None;
        true
    }

    /// Adds a path last, with one look in the set: what a run is made of (its rows never hold a path twice).
    fn push(&mut self, path: &Path) -> bool {
        let path: Arc<OsStr> = Arc::from(path.as_os_str());
        let new = self.set.insert(path.clone());
        if new {
            self.order.push(path);
        }
        new
    }

    /// The paths of rows `first..=last` of `rows`, in that order: what Shift and Select all select.
    pub(super) fn of_rows(rows: &Rows, first: usize, last: usize) -> PathSet {
        let count = last.saturating_sub(first) + 1;
        let mut set = PathSet {
            order: Vec::with_capacity(count),
            set: HashSet::with_capacity(count),
            run: None,
        };
        let mut pushed = 0;
        for at in first..=last {
            if rows.get(at).is_some_and(|row| set.push(&row.path)) {
                pushed += 1;
            }
        }
        if pushed == count {
            set.run = Some(Run {
                rows: rows.id(),
                first,
                last,
            });
        }
        set
    }

    /// The run `first..=last` of `rows`: [`PathSet::moved`] from this one where that is less work, else made anew.
    pub(super) fn run_to(&self, rows: &Rows, first: usize, last: usize) -> PathSet {
        self.moved(rows, first, last)
            .unwrap_or_else(|| PathSet::of_rows(rows, first, last))
    }

    /// The run `first..=last` of `rows`, made from this run of the same rows by what changed at its ends: a Shift press
    /// held down moves one end by a row or a page, and only those rows are added or taken away. The rest are shared
    /// with this set, not made again. None when this is no run of those rows, or when more changes than stays.
    pub(super) fn moved(&self, rows: &Rows, first: usize, last: usize) -> Option<PathSet> {
        let run = self.run.filter(|run| run.rows == rows.id())?;
        let count = last.checked_sub(first)? + 1;
        // The rows both runs hold.
        let (from, to) = (first.max(run.first), last.min(run.last));
        if from > to {
            return None;
        }
        let changed = (from - first) + (last - to) + (from - run.first) + (run.last - to);
        if changed * 2 > count {
            return None;
        }
        let kept = self.order.get(from - run.first..=to - run.first)?;
        let mut moved = PathSet {
            order: Vec::with_capacity(count),
            set: self.set.clone(),
            run: None,
        };
        for at in (run.first..from).chain(to + 1..=run.last) {
            moved.set.remove(rows.get(at)?.path.as_os_str());
        }
        for at in first..from {
            moved.push(&rows.get(at)?.path);
        }
        moved.order.extend_from_slice(kept);
        for at in to + 1..=last {
            moved.push(&rows.get(at)?.path);
        }
        (moved.order.len() == count && moved.set.len() == count).then(|| {
            moved.run = Some(Run {
                rows: rows.id(),
                first,
                last,
            });
            moved
        })
    }

    /// The first and last row of `rows` these paths are, when they are a run of those rows.
    pub(super) fn run_in(&self, rows: &Rows) -> Option<(usize, usize)> {
        self.run
            .filter(|run| run.rows == rows.id())
            .map(|run| (run.first, run.last))
    }

    /// The row of `rows` that `path` is, when it is an end of this run of them: Shift's anchor, found without a look
    /// through the rows.
    pub(super) fn run_end(&self, rows: &Rows, path: &Path) -> Option<usize> {
        let (first, last) = self.run_in(rows)?;
        let is_path = |at: usize| rows.get(at).is_some_and(|row| row.path.as_os_str() == path.as_os_str());
        if is_path(first) {
            Some(first)
        } else {
            is_path(last).then_some(last)
        }
    }

    /// Whether two or more of these paths aren't in `now`.
    pub(super) fn loses_to(&self, now: &PathSet) -> bool {
        if std::ptr::eq(self, now) {
            return false;
        }
        // Runs of the same rows are told apart by their ends: a held Shift+Down makes another at every press.
        if let (Some(was), Some(is)) = (self.run, now.run)
            && was.rows == is.rows
        {
            let kept = (was.last.min(is.last) + 1).saturating_sub(was.first.max(is.first));
            return self.len() >= kept + 2;
        }
        self.iter().filter(|path| !now.contains(path)).take(2).count() == 2
    }

    /// Removes a path. Returns whether it was there.
    pub(super) fn remove(&mut self, path: &Path) -> bool {
        let Some(gone) = self.set.take(path.as_os_str()) else {
            return false;
        };
        self.run = None;
        // Both hold the same allocation: found by its address, from the end (what is taken off is mostly what was
        // just put on), with no path compared.
        if let Some(at) = self.order.iter().rposition(|p| Arc::ptr_eq(p, &gone)) {
            self.order.remove(at);
        }
        true
    }

    /// The last path added.
    pub(super) fn last(&self) -> Option<&Path> {
        self.order.last().map(Path::new)
    }

    /// What is left of these paths in `entries`, a folder read again or a place brought back, in the order they were
    /// selected. A path listed as it is spelled stays; one listed only in another case, or without its closing
    /// separator, takes the listing's spelling; one not listed goes. When every path is listed as spelled, the set
    /// itself comes back, shared.
    ///
    /// Many paths are looked up in the set an entry at a time, and only those not listed as spelled are matched in any
    /// case, with the entries that are none of the paths. Matching them all in any case lowercased every name and made
    /// every path anew: 69 ms for a folder of 100,000 with all of it selected, each time a change on disk read it
    /// again, against 15. A few paths are compared with each entry instead, which most entries fail on their length
    /// alone.
    pub(super) fn listed_in(this: &Arc<PathSet>, entries: &[FileEntry]) -> Arc<PathSet> {
        /// Up to this many paths, `match_text` compares each entry with every path too.
        const FEW: usize = 32;
        let mut found: Vec<Option<&Path>> = vec![None; this.len()];
        if this.len() <= FEW {
            for entry in entries {
                for (path, found) in this.order.iter().zip(found.iter_mut()) {
                    if entry.path.as_os_str() == &**path {
                        *found = Some(entry.path.as_path());
                    }
                }
            }
            match_text(entries, &this.asked(&found), &mut found);
        } else {
            // The paths listed as spelled, known by the address of their text, which the order and the set share (see
            // `remove`): a path a listing holds twice counts once. And the entries that are none of the paths.
            let mut listed: HashSet<*const u8> = HashSet::with_capacity(this.len());
            let mut others: Vec<&FileEntry> = Vec::new();
            for entry in entries {
                match this.set.get(entry.path.as_os_str()) {
                    Some(path) => {
                        listed.insert(Arc::as_ptr(path).cast::<u8>());
                    }
                    None => others.push(entry),
                }
            }
            if listed.len() == this.len() {
                return Arc::clone(this);
            }
            for (path, found) in this.order.iter().zip(found.iter_mut()) {
                if listed.contains(&Arc::as_ptr(path).cast::<u8>()) {
                    *found = Some(Path::new(&**path));
                }
            }
            match_text(others, &this.asked(&found), &mut found);
        }
        let as_spelled = this
            .order
            .iter()
            .zip(&found)
            .all(|(path, found)| found.is_some_and(|found| found.as_os_str() == &**path));
        if as_spelled {
            return Arc::clone(this);
        }
        let mut kept = PathSet {
            order: Vec::with_capacity(this.len()),
            set: HashSet::with_capacity(this.len()),
            run: None,
        };
        for (path, found) in this.order.iter().zip(&found) {
            match found {
                // Listed as spelled: the same text, shared.
                Some(spelled) if spelled.as_os_str() == &**path => {
                    if kept.set.insert(Arc::clone(path)) {
                        kept.order.push(Arc::clone(path));
                    }
                }
                Some(spelled) => {
                    kept.push(spelled);
                }
                None => {}
            }
        }
        Arc::new(kept)
    }

    /// The paths not `found` yet, each with its place and as text without a closing separator, for `match_text`.
    fn asked(&self, found: &[Option<&Path>]) -> Vec<(usize, &str)> {
        self.order
            .iter()
            .enumerate()
            .filter(|&(at, _)| found.get(at).is_some_and(Option::is_none))
            .filter_map(|(at, path)| Some((at, path.to_str()?.trim_end_matches(['\\', '/']))))
            .collect()
    }
}

impl<'a> FromIterator<&'a Path> for PathSet {
    fn from_iter<I: IntoIterator<Item = &'a Path>>(paths: I) -> Self {
        let paths = paths.into_iter();
        let mut set = PathSet::default();
        // Room for all of them at once: Select all of a big folder grew both a dozen times over.
        let (least, _) = paths.size_hint();
        set.order.reserve(least);
        set.set.reserve(least);
        for path in paths {
            set.insert(path);
        }
        set
    }
}

/// What a tab has selected: the paths, the item a Shift-selection grows from (`anchor`) and the one the
/// keyboard is on (`focus`). Clone-on-write: a view holding an earlier `Selection` never sees it change.
#[derive(Clone, Debug, Default)]
pub struct Selection {
    pub(super) paths: Arc<PathSet>,
    pub(super) anchor: Option<PathBuf>,
    pub(super) focus: Option<PathBuf>,
}

impl Selection {
    /// A selection of these paths, with no anchor or focus.
    pub fn of<'a>(paths: impl IntoIterator<Item = &'a Path>) -> Self {
        Selection {
            paths: Arc::new(paths.into_iter().collect()),
            anchor: None,
            focus: None,
        }
    }

    /// A selection of just `path`, with the anchor and the focus on it.
    pub(super) fn only(path: &Path) -> Self {
        Selection {
            paths: Arc::new(std::iter::once(path).collect()),
            anchor: Some(path.to_path_buf()),
            focus: Some(path.to_path_buf()),
        }
    }

    /// How many paths are selected.
    #[must_use]
    pub fn len(&self) -> usize {
        self.paths.len()
    }

    /// Whether nothing is selected.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.paths.is_empty()
    }

    /// Whether `path` is selected.
    #[must_use]
    pub fn contains(&self, path: &Path) -> bool {
        self.paths.contains(path)
    }

    /// Whether `other` selects these very paths (the same set, shared, not compared).
    #[must_use]
    pub fn same_paths(&self, other: &Selection) -> bool {
        Arc::ptr_eq(&self.paths, &other.paths)
    }

    /// The selected paths, in the order they were selected.
    pub fn iter(&self) -> impl Iterator<Item = &Path> + '_ {
        self.paths.iter()
    }

    /// The selected paths, owned (what an operation on the selection takes).
    pub fn to_vec(&self) -> Vec<PathBuf> {
        self.iter().map(Path::to_path_buf).collect()
    }

    /// The item Shift-selection grows from.
    #[must_use]
    pub fn anchor(&self) -> Option<&Path> {
        self.anchor.as_deref()
    }

    /// The item the keyboard is on.
    #[must_use]
    pub fn focus(&self) -> Option<&Path> {
        self.focus.as_deref()
    }
}

/// The folders from `above` down to `below`, which is the last of them. None when `below` isn't below it.
pub(super) fn way_between(above: &Location, below: &Location) -> Vec<Crumb> {
    let mut path = below.crumbs();
    let here = path.iter().rposition(|crumb| crumb.location.same(above));
    let first = match here {
        Some(here) => here + 1,
        None if above.is_this_pc() => 0,
        None => path.len(),
    };
    path.split_off(first)
}

/// Whether `below` is in `above`, at any depth.
pub(super) fn is_above(above: &Location, below: &Location) -> bool {
    !way_between(above, below).is_empty()
}

/// What a tab that shows the folder `location` is scrolled by ([`Tab::folder_key`]).
pub(super) fn folder_key(location: &Location) -> String {
    format!("dir:{}", location.map_key())
}

/// Where a tab's list was scrolled, for the folder or search shown then.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct ScrollMemo {
    pub key: String,
    pub top: f32,
}

/// Whether a tab is reading its folder again for a change on disk (`Explorer::reread`).
#[derive(Default)]
pub(super) enum Rereading {
    /// No such read is under way.
    #[default]
    Idle,
    /// One is, and nothing has changed since it began.
    Reading,
    /// One is, and this folder changed once more meanwhile.
    Changed(String),
}

/// A step Back, Forward, Up or Down takes, until the folder it goes to opens. The same key pressed again before then (a
/// held Backspace or Ctrl+Backspace) takes the next step from that folder, not from the one still shown.
pub(super) enum Step {
    /// Back (or Forward, if not `backwards`) to a place in the history, by its visit's number.
    History { backwards: bool, visit: u64 },
    /// Up, out of this folder into the one that holds it.
    Up { from: Location },
    /// Down again, into this one of [`Tab::way_down`].
    Down { to: Location },
}

/// What a tab keeps of its newest navigation.
#[derive(Default)]
pub(super) struct NavState {
    /// The newest navigation's number: a result that comes back with an older one is stale and dropped.
    pub seq: u64,
    /// When the navigation that is showing began, until `mark_shown` times it.
    pub started: Option<Instant>,
    /// The folder was to be read again while a navigation was under way: it is, once that has landed, if
    /// the tab still shows it (see `Explorer::reload`).
    pub reload_waiting: bool,
    /// Where the newest navigation goes, unless it is a quiet read.
    pub goes_to: Option<Location>,
    /// The step the newest navigation takes, if it takes one, until it lands or fails.
    pub step: Option<Step>,
    /// The newest navigation is the quiet read after an operation, which selects what that did, until it lands or
    /// fails. `loading` isn't set for it, and what it selects is lost if another read takes its place.
    pub selecting: bool,
    /// The folder shown was found gone: no way leads back down to it from where the tab lands next.
    pub gone: bool,
}

impl NavState {
    /// The tab goes somewhere else: what was still opening is overtaken, and the step it took with it. Returns the
    /// number of the navigation that begins.
    pub(super) fn overtake(&mut self) -> u64 {
        self.goes_to = None;
        self.step = None;
        self.selecting = false;
        self.seq += 1;
        self.seq
    }
}

/// One tab: a folder (or This PC, or search results) with its own history, selection and search.
pub struct Tab {
    /// The tab's identity, never reused in one explorer.
    pub id: TabId,
    /// False until its first folder has opened (that one doesn't go into Back history).
    pub ready: bool,
    /// Where the tab is: a folder, This PC, the Recycle Bin, Recent or the Gallery.
    pub location: Location,
    /// The folder's contents, as the engine sent them. `None` for This PC and before the first folder opens.
    pub listing: Option<Listed>,
    /// How much of the folder is there to show.
    pub load: LoadState,
    /// A navigation is under way (a quiet re-read doesn't set this).
    pub loading: bool,
    /// From the click to the new list or map on screen, ms ([`Explorer::mark_shown`](super::Explorer::mark_shown)).
    pub shown_in: f64,
    /// The places before this one, the nearest last ([`Visit`]: a folder or a search, as it was left).
    pub back: Vec<Visit>,
    /// The places Back came from, the nearest first.
    pub forward: Vec<Visit>,
    /// The folder below this one that the tab came out of, while it stays above it ([`Tab::way_down`]).
    pub(super) below: Option<Location>,
    /// Text in the search box: filters what's shown; Enter searches subfolders by name (`find.rs`).
    pub filter: String,
    /// The name search being shown instead of the folder's listing, or `None` when there is none.
    pub find: Option<FindRun>,
    /// The selected items.
    pub selection: Selection,
    /// What was selected before two or more items of it were dropped at once, until the tab shows another folder or
    /// search ([`Explorer::reselect`](super::Explorer::reselect)).
    pub(super) lost: Option<Selection>,
    /// Items to be seen, whose groups unfold once the rows have them ([`Explorer::unfold_to`](super::Explorer::unfold_to)).
    pub(super) to_see: Vec<PathBuf>,
    /// What [`Explorer::select_newest`](super::Explorer::select_newest) selected last.
    pub(super) newest: Option<PathBuf>,
    /// The files that changed since the folder was last open, as it was opened, until they are pointed at
    /// ([`Explorer::select_changed`](super::Explorer::select_changed)).
    pub(super) changed: Option<ChangedSince>,
    /// When the person last chose what is selected or where the keyboard is, if they have. What an operation made that
    /// began before that isn't selected instead ([`Tab::went_on`]).
    pub(super) chosen: Option<Instant>,
    /// The item being renamed (`rename.rs` sets it; navigating to another folder clears it).
    pub renaming: Option<PathBuf>,
    /// A rename started with Enter or Tab is being done (the box stays open until it is known whether it worked).
    pub rename_busy: bool,
    /// How its items are shown now: a list, a grid of thumbnails, or columns of folders.
    pub view: ViewMode,
    /// How it shows the folders that have no list or grid of their own (`view_mode.rs`).
    pub(super) usual: Usual,
    /// The size its grid's tiles were zoomed to. `None` follows Settings ([`Tab::tile_size`]).
    pub tiles: Option<TileSize>,
    /// The sort in force here: the folder's own, else its kind's, else Settings' (resolved, not stored).
    pub sort: Sort,
    /// Where the folders are among the files here: the folder's own place for them, else Settings' (resolved like
    /// [`Tab::sort`]).
    pub folders_at: FoldersAt,
    /// Group by in force (the list only): the folder's own, else Settings' (resolved like [`Tab::sort`]).
    pub group: GroupBy,
    /// The grouping chosen for its search's results, if one was: else they are grouped as the folder is. The next search
    /// begins without it.
    pub(super) results_group: Option<GroupBy>,
    /// The columns the list shows, in order (resolved like [`Tab::sort`]).
    pub columns: Vec<ColumnId>,
    /// What kind of folder this looks like (pictures, music, Downloads…), which decides its default columns.
    pub kind: FolderKind,
    /// The listing sorted, narrowed and grouped: what the file list draws.
    pub rows: Rows,

    /// The marks of the entries, handed in while the filter, sort or grouping reads them.
    pub(super) marked: Option<RowFileMarks>,
    /// What the entries say of themselves, handed in while the sort reads it.
    pub(super) media: Option<RowFileMedia>,
    /// What the plugin's column has for the entries that the sort is by, handed in while it is.
    pub(super) cells: Option<RowCells>,
    pub(super) rows_spec: Option<RowSpec>,
    /// The entries `rows` were built from, or are being built from on a background thread, to tell a new listing from a
    /// new sort.
    rows_for: Option<Arc<[FileEntry]>>,
    /// The folder or search `rows` are of ([`Tab::view_key`]).
    rows_place: String,
    /// The rows being built on a background thread: closed once they are the tab's.
    pub(super) rows_coming: Option<async_channel::Receiver<()>>,
    /// Counts the builds of `rows`: the newest wins, and a build on a background thread reads it to stop when it
    /// is no longer the newest.
    pub(super) rows_seq: Arc<std::sync::atomic::AtomicU64>,
    /// The newest pass over a long list for what an operation took or brought back (`gone.rs`). The next waits for it.
    pub(super) changing: Option<Task<()>>,
    pub(super) scroll: Option<ScrollMemo>,
    /// Where the newest navigation stands.
    pub(super) nav: NavState,
    /// Re-reading for a change on disk.
    pub(super) rereading: Rereading,
}

impl Tab {
    /// The files of the folder it shows that changed since that was last open.
    #[must_use]
    pub fn changed_since(&self) -> Option<&ChangedSince> {
        self.changed.as_ref().filter(|_| self.find.is_none())
    }

    /// Whether it shows a real folder: not This PC, the Recycle Bin, Recent, a server's list of shares, a phone's of its
    /// storages, or a search's results.
    pub fn shows_a_folder(&self) -> bool {
        self.find.is_none() && self.location.is_folder_path() && self.keeper().is_none()
    }

    /// Whether it can be told what the files and folders in it take up on the disk: not of what is in an archive or on a phone.
    pub fn knows_on_disk(&self) -> bool {
        self.shows_a_folder() && self.archive().is_none() && !self.location.is_on_device()
    }

    /// Whether it says what they take up: that can be told, and Settings has it on.
    #[must_use]
    pub fn says_on_disk(&self, settings: &Settings) -> bool {
        settings.list.on_disk && self.knows_on_disk()
    }

    /// Whether it shows `folder` with all that is in it, or will once it has read it: not a search's results, nor what the
    /// words in the search box leave, and it isn't on its way to another folder.
    pub(super) fn shows_all_of(&self, folder: &Location) -> bool {
        // One that has shown nothing yet may still be on its way to its first folder.
        let is_first = !self.ready && self.nav.goes_to.as_ref().is_none_or(|to| to.same(folder));
        let leaves = self.loading && !is_first;
        self.location.same(folder) && self.find.is_none() && self.filter.trim().is_empty() && !leaves
    }

    /// A tab that opens `location` when it's first shown, with `select` selected.
    #[must_use]
    pub fn blank(id: TabId, location: Location, select: Option<&Path>) -> Tab {
        Tab {
            id,
            ready: false,
            location,
            listing: None,
            load: LoadState::Idle,
            loading: false,
            shown_in: 0.0,
            back: Vec::new(),
            forward: Vec::new(),
            below: None,
            filter: String::new(),
            find: None,
            selection: Selection {
                paths: Arc::new(select.into_iter().collect()),
                anchor: None,
                focus: None,
            },
            lost: None,
            to_see: Vec::new(),
            newest: None,
            changed: None,
            chosen: None,
            renaming: None,
            rename_busy: false,
            view: ViewMode::default(),
            usual: Usual::default(),
            tiles: None,
            sort: Sort {
                key: SortKey::Name,
                desc: false,
            },
            folders_at: FoldersAt::default(),
            group: GroupBy::None,
            results_group: None,
            columns: Vec::new(),
            kind: FolderKind::General,
            rows: Rows::empty(),
            marked: None,
            media: None,
            cells: None,
            rows_spec: None,
            rows_for: None,
            rows_place: String::new(),
            rows_coming: None,
            rows_seq: Arc::default(),
            changing: None,
            scroll: None,
            nav: NavState::default(),
            rereading: Rereading::Idle,
        }
    }

    /// The same tab, showing the folders without a view of their own as `usual`, its grid's tiles at `tiles` (none to
    /// follow Settings).
    #[must_use]
    pub(super) fn shown_as(self, usual: Usual, tiles: Option<TileSize>) -> Tab {
        Tab {
            view: usual.view(),
            usual,
            tiles,
            ..self
        }
    }

    /// How big its grid's tiles are: the size it was zoomed to, or Settings'.
    #[must_use]
    pub fn tile_size(&self, settings: &Settings) -> TileSize {
        self.tiles.unwrap_or(settings.tile_size)
    }

    /// Whether `rows` were built from exactly these entries.
    pub(super) fn rows_source_is(&self, entries: &Arc<[FileEntry]>) -> bool {
        self.rows_for.as_ref().is_some_and(|r| Arc::ptr_eq(r, entries))
    }

    pub(super) fn set_rows_source(&mut self, entries: &Arc<[FileEntry]>) {
        self.rows_for = Some(entries.clone());
    }

    /// The rows being built on a background thread, if any are. Nothing is sent: they are there once it is closed.
    pub(super) fn rows_on_their_way(&self) -> Option<async_channel::Receiver<()>> {
        self.rows_coming.clone().filter(|coming| !coming.is_closed())
    }

    /// The tab's rows are the ones of the folder or search it shows from now on. Whether they were already.
    pub(super) fn take_rows_to_place(&mut self) -> bool {
        let place = self.view_key();
        let before = std::mem::replace(&mut self.rows_place, place);
        before == self.rows_place
    }

    /// The entries of the folder shown (empty for This PC and before the first folder opens).
    pub fn entries(&self) -> &[FileEntry] {
        self.listing.as_ref().map_or(&[], |l| &l.entries[..])
    }

    /// [`Tab::listed`], shared: to be read on another thread.
    pub(super) fn listed_shared(&self) -> Option<Arc<[FileEntry]>> {
        let found = self.find.as_ref().map(|find| &find.entries);
        found
            .or_else(|| self.listing.as_ref().map(|listing| &listing.entries))
            .cloned()
    }

    /// The entries that the rows are chosen from: a search's results, or else the folder's.
    pub(super) fn listed(&self) -> &[FileEntry] {
        self.find.as_ref().map_or_else(|| self.entries(), |find| &find.entries)
    }

    /// Whether the person has turned to an item here since `began`.
    pub(super) fn went_on(&self, began: Instant) -> bool {
        let is_on_one = !self.selection.is_empty() || self.selection.focus.is_some();
        is_on_one && self.chosen.is_some_and(|at| at > began)
    }

    /// Keeps what is selected for [`Explorer::reselect`](super::Explorer::reselect) if `now`, which takes its place,
    /// drops two or more items of it.
    pub(super) fn keep_if_lost(&mut self, now: &Selection) {
        if self.selection.paths.loses_to(&now.paths) {
            self.lost = Some(self.selection.clone());
        }
    }

    /// Whether the search box holds other words than the search shown was asked with: they narrow its results, and nobody
    /// has searched for them. A filter whose value isn't typed yet asks for nothing.
    #[must_use]
    pub fn narrows_results(&self) -> bool {
        let words = |text: &str| terms(&ready_query(text));
        let other = |find: &FindRun| words(&self.filter) != words(&find.query);
        !self.filter.trim().is_empty() && self.find.as_ref().is_some_and(other)
    }

    /// How many items [`Explorer::reselect`](super::Explorer::reselect) selects again, when it is worth offering: two or
    /// more, and not all of them selected now.
    #[must_use]
    pub fn can_reselect(&self) -> Option<usize> {
        let again = self.rows.chosen(self.lost.as_ref()?);
        let gone = again.iter().any(|entry| !self.selection.contains(&entry.path));
        (gone && again.len() > 1).then_some(again.len())
    }

    /// The selected rows' paths, in row order: what Copy paths copies, Batch rename renames, Zip packs.
    pub fn selected_paths(&self) -> Vec<PathBuf> {
        self.rows
            .chosen(&self.selection)
            .into_iter()
            .map(|e| e.path.clone())
            .collect()
    }

    /// The listing's entries, shared.
    pub fn shared_entries(&self) -> Option<Arc<[FileEntry]>> {
        self.listing.as_ref().map(|l| l.entries.clone())
    }

    /// The marks handed in for the rows ([`Explorer::set_row_marks`](super::Explorer::set_row_marks)).
    pub fn row_marks(&self) -> Option<&RowFileMarks> {
        self.marked.as_ref()
    }

    /// What the files say of themselves, handed in for the rows
    /// ([`Explorer::set_row_media`](super::Explorer::set_row_media)).
    pub fn row_media(&self) -> Option<&RowFileMedia> {
        self.media.as_ref()
    }

    /// What a plugin's column has for the entries, handed in for the rows
    /// ([`Explorer::set_row_cells`](super::Explorer::set_row_cells)).
    pub fn row_cells(&self) -> Option<&RowCells> {
        self.cells.as_ref()
    }

    /// What `rows` were last built from.
    #[cfg(any(test, feature = "test-support"))]
    pub fn rows_spec(&self) -> Option<&RowSpec> {
        self.rows_spec.as_ref()
    }

    /// The archive the folder is in, from its listing; `None` for a folder on disk.
    pub fn archive(&self) -> Option<&glint_model::entries::InArchive> {
        self.listing.as_ref().and_then(|l| l.archive.as_ref())
    }

    /// Whether there is a count of its items to tell. There is none of a folder that hasn't been listed, nor while a
    /// search that has found nothing is still looking: there are no rows then, and "0 items" would be said of a folder
    /// that has some.
    pub fn is_counted(&self) -> bool {
        let known = match &self.find {
            Some(find) => !find.running,
            None => !matches!(self.load, LoadState::Idle | LoadState::Loading | LoadState::Failed(_)),
        };
        known || !self.rows.is_empty()
    }

    /// Whether Windows keeps the folder closed to this account.
    pub fn is_closed(&self) -> bool {
        matches!(self.load, LoadState::NoAccess(_))
    }

    /// Why the folder is closed, if it is.
    pub fn no_access(&self) -> Option<&NoAccess> {
        match &self.load {
            LoadState::NoAccess(no_access) => Some(no_access),
            _ => None,
        }
    }

    /// The one that alone changes the folders the tab lists: the server that shares them (`\\nas`), or the phone whose
    /// storages they are.
    pub fn keeper(&self) -> Option<Keeper<'_>> {
        self.location.keeper()
    }

    /// Whether the tab shows the Recycle Bin.
    pub fn is_recycle_bin(&self) -> bool {
        self.location.is_recycle_bin()
    }

    /// Whether the tab lists the Gallery, where an item's date is when it was taken and not when it was modified. A
    /// search's results have their files' own dates.
    pub fn is_gallery(&self) -> bool {
        self.location.is_gallery() && self.find.is_none()
    }

    /// Where its list has its folders among its files. None in the Gallery, which has no folders.
    #[must_use]
    pub fn place_of_folders(&self) -> Option<FoldersAt> {
        (!self.is_gallery()).then_some(self.folders_at)
    }

    /// Whether the tab is on This PC.
    pub fn is_this_pc(&self) -> bool {
        self.location.is_this_pc()
    }

    /// The folder below that the tab came out of by going up, or to any folder above it. None once it has gone anywhere else.
    #[must_use]
    pub fn came_from(&self) -> Option<&Location> {
        self.below.as_ref()
    }

    /// The folders from the one shown back down to [`Tab::came_from`], the nearest first.
    #[must_use]
    pub fn way_down(&self) -> Vec<Crumb> {
        let below = self.below.as_ref();
        below
            .map(|below| way_between(&self.location, below))
            .unwrap_or_default()
    }

    /// The folder that Up or Down is opening, or the one shown when neither is.
    pub(super) fn heading_for(&self) -> Location {
        match &self.nav.step {
            Some(Step::Up { from }) => from.parent(),
            Some(Step::Down { to }) => to.clone(),
            _ => self.location.clone(),
        }
    }

    /// The tab goes to `to`: the deepest folder it was in stays known while `to` is above that one.
    pub(super) fn keep_way_down(&mut self, to: &Location) {
        let deepest = self.below.take().unwrap_or_else(|| self.location.clone());
        self.below = (deepest.is_folder_path() && is_above(to, &deepest)).then_some(deepest);
    }

    /// Forgets the way down when the folder shown was read and has no such folder in it any more.
    pub(super) fn end_way_if_gone(&mut self) {
        let Some(listing) = self.listing.as_ref().filter(|_| self.no_access().is_none()) else {
            return;
        };
        if let Some(next) = self.way_down().first().map(|next| next.location.to_path_buf()) {
            let entries = &listing.entries;
            // Nearly always it is there, as it is spelled.
            let is_there = entries.iter().any(|entry| entry.path == next)
                || entries.iter().any(|entry| super::nav::same_item(&entry.path, &next));
            if !is_there {
                self.below = None;
            }
        }
    }

    /// Whether the tab shows the This PC page (its folders and drives): on This PC, with no search. A search of
    /// every drive (a tag's, a label's, one typed at This PC) keeps This PC as the tab's path and shows its results.
    pub fn shows_this_pc(&self) -> bool {
        self.is_this_pc() && self.find.is_none()
    }

    /// What a tab shows: a folder, or a search's results. Scroll positions and thumbnail timings are kept by it
    /// for each view.
    pub fn view_key(&self) -> String {
        match &self.find {
            Some(find) => format!("find:{}", find.id),
            None => self.folder_key(),
        }
    }

    /// [`Tab::view_key`] of the folder, whether a search is shown or not. It holds the location as a map key, which
    /// keeps every unit of its path.
    pub(super) fn folder_key(&self) -> String {
        folder_key(&self.location)
    }

    /// The folder on disk to watch for this tab: its own, or the one its archive is in. `None` for a place, and for a
    /// server's list of shares and what is on a phone, whose changes Windows doesn't tell.
    pub fn watched_folder(&self) -> Option<&Path> {
        // The listing names the archive file even when the location doesn't, as for a renamed zip.
        if let Some(archive) = self.archive() {
            return archive.outer.parent();
        }
        match &self.location {
            Location::Disk(path) => self.keeper().is_none().then_some(path),
            Location::Archive { file, .. } => file.parent(),
            Location::Device(_) | Location::Place(_) => None,
        }
    }

    /// The folder above, to watch as well while the Columns view shows it.
    pub(super) fn watched_above(&self) -> Option<&Path> {
        let above = match &self.location {
            Location::Disk(path) if self.view == ViewMode::Columns => path.parent(),
            _ => None,
        };
        above.filter(|_| self.watched_folder().is_some())
    }

    /// Where the list was scrolled the last time this folder or search was shown here; 0 for any other. `key` is
    /// [`Tab::view_key`].
    pub fn saved_scroll(&self, key: &str) -> f32 {
        match &self.scroll {
            Some(memo) if memo.key == key => memo.top,
            _ => 0.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_set_keeps_the_order_selected_and_looks_up_fast() {
        let (a, b) = (Path::new("C:\\a"), Path::new("C:\\b"));
        let mut set = PathSet::default();
        assert!(set.insert(b));
        assert!(set.insert(a));
        assert!(!set.insert(b), "already there");
        assert_eq!(set.iter().collect::<Vec<_>>(), [b, a]);
        assert!(set.contains(a));
        assert!(set.remove(b));
        assert!(!set.remove(b));
        assert_eq!(set.last(), Some(a));
        assert_eq!(set.len(), 1);
    }

    /// Rows of the files `C:\x\f0` to `f{count - 1}`, in that order.
    fn numbered(count: usize) -> Rows {
        let entries: Vec<FileEntry> = (0..count)
            .map(|i| crate::explorer::fake::file("C:\\x", &format!("f{i}"), 0, 0))
            .collect();
        Rows::identity(Arc::from(entries))
    }

    #[test]
    fn a_selection_is_lost_when_two_of_its_paths_go() {
        let rows = numbered(6);
        let runs: Vec<(usize, usize)> = (0..6)
            .flat_map(|first| (first..6).map(move |last| (first, last)))
            .collect();
        for &(from, to) in &runs {
            let was = PathSet::of_rows(&rows, from, to);
            assert!(!was.loses_to(&was));
            for &(first, last) in &runs {
                let now = PathSet::of_rows(&rows, first, last);
                let gone = was.iter().filter(|path| !now.contains(path)).count();
                assert_eq!(was.loses_to(&now), gone >= 2, "{from}..={to} to {first}..={last}");
                // The same paths, picked one by one.
                let picked: PathSet = was.iter().collect();
                assert_eq!(
                    picked.loses_to(&now),
                    gone >= 2,
                    "{from}..={to} to {first}..={last}, picked"
                );
            }
        }
    }

    fn in_order(set: &PathSet) -> Vec<PathBuf> {
        set.iter().map(Path::to_path_buf).collect()
    }

    #[test]
    fn a_run_moved_at_its_ends_is_the_run_made_anew() {
        let rows = numbered(40);
        let anchor = 20;
        let mut run = PathSet::of_rows(&rows, anchor, anchor);
        // A held Shift+Down and Shift+Up from row 20: past the anchor and back, up past it and back, and a page at a
        // time.
        for to in [21, 22, 30, 29, 25, 20, 19, 10, 11, 18, 20, 39, 38, 0, 1, 12] {
            let (first, last) = (anchor.min(to), anchor.max(to));
            let anew = PathSet::of_rows(&rows, first, last);
            let moved = run
                .moved(&rows, first, last)
                .unwrap_or_else(|| PathSet::of_rows(&rows, first, last));
            assert_eq!(in_order(&moved), in_order(&anew), "to row {to}");
            assert!(anew.iter().all(|path| moved.contains(path)) && moved.len() == anew.len());
            assert_eq!(moved.run_in(&rows), Some((first, last)));
            run = moved;
        }
        // A row or a page at an end is all that changes; most of a run gone, it is made anew.
        let run = PathSet::of_rows(&rows, 10, 30);
        assert!(run.moved(&rows, 10, 31).is_some() && run.moved(&rows, 12, 30).is_some());
        assert!(run.moved(&rows, 10, 12).is_none() && run.moved(&rows, 31, 39).is_none());
    }

    #[test]
    fn a_run_is_of_its_own_rows_and_ends_with_a_change_made_a_path_at_a_time() {
        let rows = numbered(10);
        let run = PathSet::of_rows(&rows, 2, 5);
        assert_eq!(run.run_in(&rows), Some((2, 5)));
        // The same entries listed again are other rows.
        let again = Rows::identity(rows.shared().clone());
        assert_eq!(run.run_in(&again), None);
        assert!(run.moved(&again, 2, 6).is_none());
        // Shift's anchor is found at either end, and only there.
        assert_eq!(run.run_end(&rows, Path::new("C:\\x\\f2")), Some(2));
        assert_eq!(run.run_end(&rows, Path::new("C:\\x\\f5")), Some(5));
        assert_eq!(run.run_end(&rows, Path::new("C:\\x\\f3")), None);
        assert_eq!(run.run_end(&again, Path::new("C:\\x\\f2")), None);
        // Ctrl-click in it, or Ctrl+Shift beyond it: no longer a run.
        let mut less = run.clone();
        assert!(less.remove(Path::new("C:\\x\\f3")));
        assert_eq!(less.run_in(&rows), None);
        let mut more = run.clone();
        assert!(more.insert(Path::new("C:\\x\\f9")));
        assert_eq!(more.run_in(&rows), None);
        // A path already there changes nothing.
        let mut same = run.clone();
        assert!(!same.insert(Path::new("C:\\x\\f3")));
        assert_eq!(same.run_in(&rows), Some((2, 5)));
    }

    #[test]
    fn names_that_look_the_same_are_two_items() {
        use std::os::windows::ffi::OsStringExt;
        let lone: Vec<u16> = "C:\\x\\a"
            .encode_utf16()
            .chain([0xD800])
            .chain("b.txt".encode_utf16())
            .collect();
        let lone = PathBuf::from(std::ffi::OsString::from_wide(&lone));
        let shown = PathBuf::from(glint_model::paths::into_text(lone.clone()));
        let other_case = Path::new("C:\\x\\A\u{FFFD}b.txt");
        let set: PathSet = [lone.as_path(), shown.as_path(), other_case].into_iter().collect();
        assert_eq!(set.len(), 3);
        assert!(set.contains(&lone) && set.contains(&shown) && set.contains(other_case));
        let mut set = set;
        assert!(set.remove(&shown));
        assert!(
            set.contains(&lone),
            "{lone:?} stays when the one shown the same way goes"
        );
    }

    #[test]
    fn a_blank_tab_opens_with_the_asked_for_item_selected_and_no_history() {
        let tab = Tab::blank(TabId(3), Location::parse("C:\\x"), Some(Path::new("C:\\x\\a.txt")));
        assert_eq!(tab.id.to_string(), "tab3");
        assert!(!tab.ready);
        assert!(tab.selection.contains(Path::new("C:\\x\\a.txt")));
        assert!(tab.back.is_empty() && tab.forward.is_empty());
        assert_eq!(tab.view_key(), "dir:C:\\x");
        assert_eq!(tab.saved_scroll("dir:C:\\x"), 0.0);
    }

    /// A listing of the files `C:\x\{name}` for each of `names`.
    fn listing<S: AsRef<str>>(names: &[S]) -> Vec<FileEntry> {
        names
            .iter()
            .map(|name| crate::explorer::fake::file("C:\\x", name.as_ref(), 0, 0))
            .collect()
    }

    /// The paths `C:\x\{name}`, selected in the order of `names`.
    fn chosen<S: AsRef<str>>(names: &[S]) -> Arc<PathSet> {
        let paths: Vec<PathBuf> = names
            .iter()
            .map(|name| Path::new("C:\\x").join(name.as_ref()))
            .collect();
        Arc::new(paths.iter().map(PathBuf::as_path).collect())
    }

    /// A few paths and many: each is matched its own way.
    const SIZES: [usize; 2] = [5, 100];

    #[test]
    fn a_selection_listed_as_it_is_spelled_comes_back_as_it_is() {
        for count in SIZES {
            let names: Vec<String> = (0..count).map(|i| format!("f{i}")).collect();
            let was = chosen(&names);
            // Listed in another order, with an item more.
            let mut listed: Vec<String> = names.iter().rev().cloned().collect();
            listed.push("new".to_owned());
            assert!(
                Arc::ptr_eq(&PathSet::listed_in(&was, &listing(&listed)), &was),
                "{count} paths"
            );
        }
    }

    #[test]
    fn what_is_left_of_a_selection_keeps_its_order_and_takes_the_listings_spelling() {
        for count in SIZES {
            // Selected from the last to the first, f4 with a closing separator.
            let mut names: Vec<String> = (0..count).rev().map(|i| format!("f{i}")).collect();
            if let Some(f4) = names.iter_mut().find(|name| *name == "f4") {
                f4.push('\\');
            }
            let was = chosen(&names);
            // f1 is gone and f2 is spelled F2 now.
            let spelled = |i: usize| if i == 2 { "F2".to_owned() } else { format!("f{i}") };
            let listed: Vec<String> = (0..count).filter(|&i| i != 1).map(spelled).collect();
            let kept = PathSet::listed_in(&was, &listing(&listed));
            let left: Vec<PathBuf> = (0..count)
                .rev()
                .filter(|&i| i != 1)
                .map(|i| Path::new("C:\\x").join(spelled(i)))
                .collect();
            assert_eq!(in_order(&kept), left, "{count} paths");
            assert!(kept.contains(Path::new("C:\\x\\f4")), "{count} paths");
        }
    }

    #[test]
    fn a_path_listed_twice_does_not_stand_for_one_that_is_gone() {
        for count in SIZES {
            let names: Vec<String> = (0..count).map(|i| format!("f{i}")).collect();
            let was = chosen(&names);
            let mut listed: Vec<&str> = names.iter().map(String::as_str).filter(|&name| name != "f1").collect();
            listed.push("f3");
            let kept = PathSet::listed_in(&was, &listing(&listed));
            assert_eq!(kept.len(), count - 1, "{count} paths");
            assert!(!kept.contains(Path::new("C:\\x\\f1")), "{count} paths");
        }
    }

    #[test]
    fn names_that_differ_only_in_case_stay_two_items() {
        for count in SIZES {
            // A folder that tells case apart can hold both.
            let mut names: Vec<String> = vec!["Notes".to_owned(), "notes".to_owned()];
            names.extend((2..count).map(|i| format!("f{i}")));
            let was = chosen(&names);
            assert!(
                Arc::ptr_eq(&PathSet::listed_in(&was, &listing(&names)), &was),
                "{count} paths"
            );
            // Notes is gone: notes stays as it is, once.
            let kept = PathSet::listed_in(&was, &listing(&names[1..]));
            assert_eq!(kept.len(), count - 1, "{count} paths");
            assert!(kept.contains(Path::new("C:\\x\\notes")) && !kept.contains(Path::new("C:\\x\\Notes")));
        }
    }

    #[test]
    fn a_name_that_is_not_unicode_is_kept_only_as_it_is_spelled() {
        use crate::explorer::fake::{file_at, path_with_unit};
        for count in SIZES {
            // A name with an unpaired surrogate in it, and others.
            let odd = path_with_unit("C:\\x\\a", 0xD800, ".txt");
            let others: Vec<PathBuf> = (1..count).map(|i| Path::new("C:\\x").join(format!("f{i}"))).collect();
            let was: Arc<PathSet> = Arc::new(
                std::iter::once(odd.as_path())
                    .chain(others.iter().map(PathBuf::as_path))
                    .collect(),
            );
            let listed = |odd: &Path| -> Vec<FileEntry> {
                std::iter::once(odd)
                    .chain(others.iter().map(PathBuf::as_path))
                    .map(|path| file_at(path, 0, 0))
                    .collect()
            };
            assert!(
                Arc::ptr_eq(&PathSet::listed_in(&was, &listed(&odd)), &was),
                "{count} paths"
            );
            // In capitals it is another name: case is ignored in text only.
            let upper = path_with_unit("C:\\x\\A", 0xD800, ".txt");
            let kept = PathSet::listed_in(&was, &listed(&upper));
            assert_eq!(kept.len(), count - 1, "{count} paths");
            assert!(!kept.contains(&odd) && !kept.contains(&upper), "{count} paths");
        }
    }
}
