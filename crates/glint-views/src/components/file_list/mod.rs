//! The details view: [`FileList`] shows one pane's tab as rows under a header of columns.
//!
//! It keeps no copy of what the explorer holds. The rows, selection, focus, sort, columns and rename are read from
//! [`crate::explorer`] every frame, and every change goes through an `Explorer` method. What it keeps is view state:
//! the scroll, a column being dragged, the rename box, type-ahead and the width the list was laid out for.
//! The rows are a `uniform_list`, not the kit's `DataTable`: group headers, a rename box in the name cell and
//! columns that follow the width do not fit a table's row. What belongs to other parts is a [`FileListEvent`].

pub(crate) mod asks;
pub(crate) mod calm;
mod cells;
pub mod diff;
pub(crate) mod gone;
mod header;
mod incoming;
mod keys;
mod layout;
pub(crate) mod lego;
pub(crate) mod name_click;
pub(crate) mod name_line;
mod order;
pub(crate) mod pointer;
mod press;
mod rename;
mod rename_ideas;
pub(crate) mod settle;
mod sideways;
mod states;
#[cfg(test)]
mod tests;
mod thumbs;
mod titles;

pub(crate) use cells::{FLASH, flash_strength, header_count, link_words};
pub use cells::{ROW_HEIGHT, drop_path};
pub(crate) use press::{goes_up, open_pressed, opens_once_held};
pub use rename::{
    BOX_CONTEXT as RENAME_CONTEXT, INVALID_NAME_CHARS, RenameNext, RenamePrevious,
    ensure_bound as ensure_rename_keys_bound, next_part as next_name_part, selection_end,
};
pub(crate) use rename::{
    Finish, Step, finish_in as finish_rename_in, pasted as pasted_name, refuse_sign, refuses as refuses_in_name,
    step_in as step_rename_in, without_line_breaks,
};
pub(crate) use rename_ideas::{NameIdeas, NextIdea, PreviousIdea, Taken};
pub(crate) use states::{hidden_everywhere, no_differences_words, not_compared_note, nothing_found_hint};

use crate::actions;
use crate::components::autoscroll::{self, Autoscroll};
use crate::components::dragged_mark::{self, Onto};
use crate::components::file_grid::thumbnail::{self, Thumbnails};
use crate::components::group_titles::{Grouped, TitleMenu};
use crate::components::held_files::HeldFiles;
use crate::components::read_ahead::ReadAhead;
use crate::components::row_facts::{self, Media, RowFacts, Want};
use crate::components::seen_listing::SeenListing;
use crate::components::shortened::FactLine;
use crate::components::shown;
use crate::components::type_ahead::{self, TypeAhead};
use crate::components::whereabouts::Thumb;
use crate::components::{disk_usage, time_machine};
use crate::explorer::{
    self, Comparison, Explorer, ExplorerEvent, FindError, FindRun, LoadState, NoAccess, NotSearched, Rows, Selection,
    TabId, TakenUp, ViewMode,
};
use crate::i18n;
use crate::kit::prelude::*;
use crate::plugins::draw::is_at_its_end;
use crate::plugins::{self, Columns, PluginMarks, Signs};
use crate::theme::{self, Tokens};
use crate::{state, t};
use glint_model::columns::{ColumnId, FolderKind, GridTrack, grid_tracks};
use glint_model::entries::{FileEntry, FoldersAt, Sort, is_hidden};
use glint_model::groups::GroupBy;
use glint_model::location::Location;
use glint_model::num::{nearest_f32, saturating_usize};
use glint_model::paths::RelativeTo;
use glint_model::plugins::OfPlugin;
use glint_model::plugins::value::Kind;
use glint_model::store::Column;
use glint_model::style;
use incoming::DropAt;
use name_click::NameClick;
use pointer::{Marquee, layout_rows};
use rename::RenameBox;
use sideways::{Across, Sideways};
use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

/// Selections up to this many items have their tags read (the Tags submenu's checks need them, and the rows may be
/// off screen); a bigger one reads only what is shown.
const MOST_SELECTION_READS: usize = 200;
/// The width assumed before the list has been laid out once: wide, so no column is left out of the first frame.
const FIRST_WIDTH: f32 = 1200.;
/// How wide a row's spot is, in row heights: its picture and the start of its name (`FileList::spot_of`).
const SPOT_ROWS_WIDE: f32 = 9.;

/// What the list tells the workspace. Each is something another part of the app does.
#[derive(Clone, Debug, PartialEq)]
pub enum FileListEvent {
    /// A right-click, or the menu key (Shift+F10). `target` is the item pressed (already selected), or None on the
    /// empty part of the list (selection already cleared) and for the keyboard on a folder with nothing focused. `at`
    /// is where the menu goes, in window coordinates: the pointer's position, or for the keyboard the focused row's
    /// bottom-start corner (a little inside, 1.5 rem), else near the list's top. `at` is None only if the list has not
    /// been laid out yet. `shift` was held: Windows' own menu at once, as in File Explorer.
    ContextMenu {
        target: Option<PathBuf>,
        at: Option<Point<Pixels>>,
        shift: bool,
    },
    /// The header's menu chose these columns for the folder (the folder's own view if folders keep their own, else
    /// the settings' `list_columns`).
    SetColumns { columns: Vec<ColumnId> },
    /// The header's menu: this folder is "like other folders again".
    ResetFolderView,
    /// "Open in File Explorer" on a folder Windows keeps closed.
    OpenInFileExplorer { folder: Location },
    /// "Properties" on a folder Windows keeps closed: Windows' own window, where its permissions can be changed.
    ShowProperties { path: PathBuf },
    /// "Sign in…" on a Windows share that wants a user name and password (or another one): the connection's
    /// dialog, made for the share or the one it has.
    SignInToShare { path: String },
    /// "Wake …" on a share whose server doesn't answer: a Wake-on-LAN packet to it.
    WakeServer { path: String },
    /// The zoom (Ctrl+wheel, a pinch) went in: the folder is shown as the grid, at its smallest tiles, with the
    /// item the pointer was over (`anchor`) where it was.
    ZoomIn { anchor: Option<crate::stage::Anchor> },
    /// The zoom has nowhere to go: the list is as far out as it gets (or its tab is in columns, which have one
    /// size). The pane's stage gives a little, to say so.
    Limit { inward: bool },
    /// Contextual file-on-file drop ("File Lego") was dropped onto a target file row. Never one for an archive, which has
    /// its files already.
    FileLego(glint_model::file_lego::LegoAction),
}

impl EventEmitter<FileListEvent> for FileList {}

/// The selection was dragged out of the window, and it is in an archive: extract it first (the archive part's work),
/// then drag the copies out offering only a copy ([`Offer::CopyOnly`](crate::platform::dragdrop::Offer)). Items on
/// disk are dragged out by the list itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DragFromArchive {
    /// The items dragged, as the explorer names them (inside the archive), in the list's order.
    pub paths: Vec<String>,
}

impl EventEmitter<DragFromArchive> for FileList {}

/// A line between columns, which is dragged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Line {
    /// One of the two gives what the other gains, and the rest stay where they are. Before the first column it is the name
    /// that gives, which takes what room the others leave.
    Between { before: Option<Column>, after: Column },
    /// The one that ends there is as wide as it is dragged, and what comes after it moves along, in a list that scrolls
    /// sideways. None for the names.
    After(Option<Column>),
}

impl Line {
    /// The columns whose widths it changes: the one before it, and the one after it.
    fn columns(self) -> (Option<Column>, Option<Column>) {
        match self {
            Line::Between { before, after } => (before, Some(after)),
            Line::After(before) => (before, None),
        }
    }
}

/// The line between two columns being dragged.
struct Resize {
    line: Line,
    /// Where the pointer was when the drag began.
    from: Pixels,
    /// The widths then of the column before the line and the one after it, in pixels, where these are the line's to change.
    start: (Option<f32>, Option<f32>),
    /// Their widths now, once the pointer has moved.
    now: Option<(Option<f32>, Option<f32>)>,
}

/// A press on a row of a selection of several: they stay selected until the button is released, so all of them can be
/// dragged; released without a drag, the row alone is selected.
struct Press {
    narrow_to: Option<PathBuf>,
    /// Where the button went down, in window pixels: moving 6 px from here with it held is a drag.
    at: Point<Pixels>,
    /// The drag draws a rectangle that selects, and this stays selected with it. Otherwise it moves the items.
    sweeps: Option<Selection>,
    /// What opens the item once the button has been down on it for long ([`press::opens_once_held`]).
    _opens: Option<Task<()>>,
}

/// Where a track of the row is and how wide.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Track {
    Name,
    Where,
    Column {
        id: ColumnId,
        width: Pixels,
        /// What stands before it ends where it starts, as numbers do before words: there is twice the room between them.
        apart: bool,
    },
}

/// A plugin's column among the tracks.
pub(crate) struct Added {
    pub of: OfPlugin,
    /// What the plugin calls it in the interface's language.
    pub name: SharedString,
    /// What its values are.
    pub kind: Kind,
}

/// A search's run, as far as the list shows it.
pub(crate) struct FindInfo {
    pub query: String,
    /// The flat view: every file below the folder, with no words.
    pub flat: bool,
    pub scope: Location,
    /// The search box holds other words, which only narrow the results.
    pub narrowed: bool,
    /// The names or the files' contents are still being searched.
    pub running: bool,
    /// Why the search failed, worded where it is shown.
    pub error: Option<Arc<FindError>>,
    pub skipped: Vec<NotSearched>,
    pub inside: InsideInfo,
}

/// What a search found inside files, as far as the list says it (the header of that part of the results).
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct InsideInfo {
    /// Whether the lines of files were looked through too ([`Inside::looked`](crate::explorer::Inside::looked)).
    pub lines: bool,
    /// What they were not of ([`Inside::left_out`](crate::explorer::Inside::left_out)).
    pub skipped: Arc<[NotSearched]>,
    pub matches: usize,
    pub files: usize,
    pub running: bool,
    pub limited: bool,
}

/// What the list reads from its pane's tab each frame. Everything is a cheap clone (a few `Arc`s and short
/// strings), never the entries.
pub(crate) struct TabView {
    pub id: TabId,
    /// What the rows' tags and media facts are kept under: the tab's folder or search (`Tab::view_key`).
    pub facts_key: String,
    /// Where this list's scroll is kept: the folder or search, in the list.
    pub place: String,
    pub path: Location,
    pub rows: Rows,
    pub selection: Selection,
    pub columns: Vec<ColumnId>,
    pub sort: Sort,
    /// Where the folders are among the files. None where there are never any.
    pub folders_at: Option<FoldersAt>,
    pub group: GroupBy,
    pub kind: FolderKind,
    pub load: LoadState,
    pub listing: Listing,
    pub renaming: Option<PathBuf>,
    pub filter: String,
    pub find: Option<FindInfo>,
    /// Entries in the listing, before hidden ones and the filter take any out.
    pub entries: usize,
    /// Nothing is listed, for what a program's dialog asks for.
    pub left_out: Option<calm::LeftOut>,
    pub bare: calm::Bare,
    pub no_access: Option<NoAccess>,
    /// What the rows are of: a folder's, a search's, or a special place's.
    pub source: Source,
    /// The folder searched (the folder shown, for a plain listing).
    pub scope: String,
    /// Dual-pane view, and the keyboard is in the other pane.
    pub inactive: bool,
    /// Hidden items are shown, and a search looked at them too: one that ran before they were shown didn't.
    pub show_hidden: bool,
    /// The folder has a view of its own (columns, sort, grouping) that "like other folders again" gives up.
    pub own_view: bool,
    /// The folder's subfolders measured by "Folder sizes" (none for search results).
    pub sizes: Option<Sizes>,
    /// How the items differ from the other pane's, while the panes are compared (none otherwise).
    pub diffs: Option<Diffs>,
}

/// Where a list's rows come from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Source {
    /// The folder the tab is on.
    Folder,
    /// A search's results, from many folders.
    Search,
    RecycleBin,
    Gallery,
    Recent,
}

impl Source {
    /// The rows are items from many folders: each says where it is.
    pub(crate) fn located(self) -> bool {
        self != Source::Folder
    }

    pub(crate) fn recycled(self) -> bool {
        self == Source::RecycleBin
    }
}

/// How far the tab's folder is listed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Listing {
    /// A listing of the folder is on screen.
    pub shown: bool,
    /// The next listing is being read.
    pub loading: bool,
}

/// The sizes "Folder sizes" measured for a folder's subfolders.
#[derive(Clone)]
pub(crate) struct Sizes {
    /// Subfolder name to bytes. Shared, never copied.
    pub by_name: Arc<HashMap<String, u64>>,
    /// Still being measured: a folder with none yet says "…".
    pub measuring: bool,
    /// Subfolder name to what it takes up on the disk, once that is known.
    pub on_disk: Option<Arc<HashMap<String, u64>>>,
    /// That is still being read: a folder without it says "…".
    pub reads_the_disk: bool,
}

/// How the items differ from the other pane's.
#[derive(Clone)]
pub(crate) struct Diffs {
    pub comparison: Arc<Comparison>,
    /// "Diff only" is on: the identical items are left out.
    pub only: bool,
}

/// Says where an item is, in a list of items from many folders.
pub(crate) type WhereOf = RelativeTo;

/// What `uniform_list` draws a frame from, kept in an `Rc` because its callback outlives `render`.
pub(crate) struct Frame {
    pub rows: Rows,
    pub selected: Selection,
    pub focus_path: Option<PathBuf>,
    /// The row that it is on.
    pub focus_at: Option<usize>,
    pub renaming: Option<PathBuf>,
    pub tracks: Vec<Track>,
    /// How they are laid out where they don't fit and are scrolled to.
    pub across: Option<Across>,
    /// How many of the columns after the name the box lies over that the name of one row is typed in.
    pub under_box: usize,
    /// Those of them that are plugins' columns.
    pub added: Vec<Added>,
    /// How the dates in them are written.
    pub dates: layout::Dates,
    /// What the rows' tags and media facts are kept under (`TabView::facts_key`), and what plugins' columns have.
    pub facts_key: String,
    /// What the shown columns need read of the media files (none unless one of their columns is shown).
    pub media: Media,
    pub inactive: bool,
    pub source: Source,
    pub where_of: Option<WhereOf>,
    pub max_size: u64,
    /// The open folder's subfolders measured by "Folder sizes", by name; none for search results.
    pub sizes: Option<Sizes>,
    /// How the items differ from the other pane's (compare panes): a pill after the name, the same ones dimmed.
    pub diffs: Option<Arc<Comparison>>,
    /// What plugins say of the items: a pill after the name.
    pub signs: Signs,
    pub flashed: Arc<HashSet<PathBuf>>,
    /// Rows selected just now, whose fill eases in, and the turn that animation belongs to.
    pub fresh: Arc<HashSet<PathBuf>>,
    pub fresh_turn: usize,
    pub now: i64,
    /// Items cut to the clipboard: dimmed until pasted (`cut`).
    pub cut: Arc<HashSet<PathBuf>>,
    /// The names Do the rest offers the tab's items: each is drawn after the name the item has.
    pub rest: Option<Arc<explorer::Rest>>,
    /// Items being dragged out of the window: dimmer still (`dragging`).
    pub dragging: Arc<HashSet<PathBuf>>,
    /// The folder row files are dragged over: lit.
    pub drop_row: Option<PathBuf>,
    /// The rows that a label or a tag held over them would be put on: lit in its color.
    pub onto: Option<Onto>,
    /// The folder they wait for to open: a bar fills under it.
    pub opening: Option<PathBuf>,
    /// Active File Lego recipe badge `(target_path, summary)` drawn over `drop_row`.
    pub drop_pill: Option<(PathBuf, String)>,
    /// A File Lego recipe that is arming (the pointer is dwelling on a file): its target and the dwell's turn, for the
    /// ring that fills around the badge until the recipe is ready.
    pub lego_arming: Option<(PathBuf, u64)>,
    /// How many lines the list has (rows, a header per group, and the lines under rows).
    pub lines: usize,
    /// The tab shown, and what its search found inside files (the header of that part says it).
    pub tab: TabId,
    pub inside: InsideInfo,
    /// Small pictures in the icon cell (Settings' "list thumbnails"), the tab they are asked for, the square
    /// they fit in (logical pixels: one rem) and the window's device pixels per logical pixel.
    pub thumbnails: bool,
    /// The light ground of every other row, while Settings has stripes in the list.
    pub stripe: Option<Hsla>,
    /// How the rows are set apart.
    pub apart: style::Rows,
    pub lane: String,
    pub box_px: f32,
    pub scale: f32,
    /// What the folders read ahead hold (the one under the pointer, the one the keyboard is on): their rows say it.
    pub peeks: Rc<Vec<Peek>>,
    /// The folder the pointer is on: its row says what it holds (the keyboard's folder does without the pointer).
    pub hovered_folder: Option<PathBuf>,
    /// The grid has just given way to the list: each row's picture is on its way from its tile, this far along.
    pub morph: Option<(crate::stage::Morph, f32)>,
    /// A few rows have just come or gone: the lines in view are on their way to their places, this far along.
    pub settle: Option<(Rc<settle::Settle>, f32)>,
    /// The order the rows are in and how they are grouped (none before the first frame).
    pub order: Option<(Sort, GroupBy)>,
    /// Whether assistive technology (or tests inspecting descriptions) needs per-row `aria_description`.
    pub a11y_active: bool,
    /// Theme tokens snapshotted once in `FileList::render` so `render_lines` does not re-clone them.
    pub tokens: Tokens,
}

/// What a folder's row says of the folder before it is opened: it was read ahead when the pointer came to rest on
/// it, or the keyboard did.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Peek {
    /// The folder, as it was read ahead.
    pub path: Location,
    /// "6 folders · 15 files (12.6 MB)".
    pub facts: FactLine,
    /// Its make-up: each kind's color and share, commonest first (the head's band, small).
    pub band: Vec<(Hsla, f32)>,
}

impl Peek {
    /// What `listed` holds, in the head's words and colors. As there, hidden items count only while they are shown.
    fn of(path: &Location, listed: &explorer::Listed, show_hidden: bool) -> Peek {
        use crate::components::pane_head::{line_of, shares};
        use crate::components::status_bar::summary::spectrum_sized_filtered;
        let kinds = spectrum_sized_filtered(&listed.entries, None, !show_hidden);
        let counted = listed.entries.iter().filter(|entry| show_hidden || !is_hidden(entry));
        let band = kinds
            .iter()
            .zip(shares(&kinds))
            .map(|(kind, share)| {
                let color = theme::hsl(nearest_f32(kind.group.hue), nearest_f32(kind.group.sat), 54.).opacity(0.85);
                (color, share)
            })
            .collect();
        Peek {
            path: path.clone(),
            facts: line_of(counted.count(), &kinds),
            band,
        }
    }

    /// Whether this is what the row of `path` says, the folder read ahead under that very path.
    pub(crate) fn is_for(&self, path: &Path) -> bool {
        self.path.os_text() == path.as_os_str()
    }
}

/// What the folders read ahead hold, worked out once for each listing and kept while the explorer still has it. A
/// view keeps one and reads it each frame.
#[derive(Default)]
pub(crate) struct Peeks {
    known: Vec<(SeenListing, Rc<Peek>)>,
    list: Rc<Vec<Peek>>,
    /// The explorer's [`Explorer::prefetch_generation`] when `list` was made, and whether hidden items were shown; None
    /// before the first read.
    made_of: Option<(u64, bool)>,
    /// How many times the explorer's peeks were walked and sorted (what a test says the frames cost).
    #[cfg(test)]
    walks: usize,
}

impl Peeks {
    /// The peeks as the explorer has them now, newest first: the same list as last frame's when nothing changed,
    /// and then nothing is walked, sorted or allocated: a frame asks one number.
    pub(crate) fn read(&mut self, explorer: &Explorer, show_hidden: bool) -> Rc<Vec<Peek>> {
        let made_of = Some((explorer.prefetch_generation(), show_hidden));
        if self.made_of == made_of {
            return self.list.clone();
        }
        if self.made_of.is_some_and(|(_, shown)| shown != show_hidden) {
            self.known.clear();
        }
        self.made_of = made_of;
        #[cfg(test)]
        {
            self.walks += 1;
        }
        let now: Vec<(SeenListing, Rc<Peek>)> = explorer
            .peeks()
            .into_iter()
            .map(|(path, listed)| {
                let known = self
                    .known
                    .iter()
                    .find(|(seen, peek)| seen.is(&listed.entries) && peek.path == *path);
                (
                    SeenListing::of(&listed.entries),
                    known.map_or_else(
                        || Rc::new(Peek::of(path, listed, show_hidden)),
                        |(_, peek)| peek.clone(),
                    ),
                )
            })
            .collect();
        let same = now.len() == self.known.len() && now.iter().zip(&self.known).all(|(a, b)| Rc::ptr_eq(&a.1, &b.1));
        if !same {
            self.list = Rc::new(now.iter().map(|(_, peek)| Peek::clone(peek)).collect());
            self.known = now;
        }
        self.list.clone()
    }

    /// Whether a folder read ahead has something to say, as of the last read.
    fn has(&self, path: &Path) -> bool {
        self.list.iter().any(|peek| peek.is_for(path))
    }
}

/// What was last asked of the facts, so a frame that draws the same lines asks nothing again.
struct Asked {
    key: String,
    from: usize,
    to: usize,
    rows: usize,
    want: Want,
    added: Vec<OfPlugin>,
}

/// What was worked out when the rows (or the tab) last changed.
#[derive(Default)]
struct Shown {
    tab: Option<TabId>,
    place: String,
    max_size: u64,
    /// The focused row's position, found when the focus or the rows change (not each frame).
    focus: Option<(PathBuf, Option<usize>)>,
    /// The row last scrolled into view, so the list scrolls when the focus moves and not otherwise.
    scrolled_to: Option<usize>,
}

/// The details view of one pane. Create it with [`FileList::new`].
pub struct FileList {
    pane: usize,
    explorer: Entity<Explorer>,
    focus: FocusHandle,
    scroll: UniformListScrollHandle,
    shown: Shown,
    /// The rows (or the tab) changed since the derived values were worked out.
    dirty: bool,
    frame: Rc<Frame>,
    /// The width the list was last laid out at, measured by the canvas under it.
    width: Rc<Cell<f32>>,
    /// And the width of the box the whole view was drawn in.
    box_width: f32,
    resizing: Option<Resize>,
    /// How far the columns are scrolled that don't fit.
    sideways: Sideways,
    /// Which rows were selected just now: their fill eases in.
    eased: calm::Eased,
    /// The header's right-click menu, while it is open.
    header_menu: Option<header::HeaderOpen>,
    /// When a press on the header closed that menu.
    header_dismissed: Option<Instant>,
    /// The menu of a group's title, while it is open.
    title_menu: Option<TitleMenu>,
    /// The right button being handled went down on the head of this column.
    on_head: Option<ColumnId>,
    /// Where the column being dragged by its head would land.
    lands: Option<order::Lands>,
    rename: Option<RenameBox>,
    typeahead: Entity<TypeAhead>,
    press: Option<Press>,
    /// A second click on a name, which renames the item.
    name_click: Entity<NameClick>,
    /// The press being handled is on an item's icon or its name.
    on_name: bool,
    /// Whether the press being handled is a pen's or a finger's.
    by_hand: fn() -> bool,
    /// Pixels scrolled when last saved to the explorer.
    saved_top: f32,
    /// The scroll was just restored: the focused row is not scrolled to (`restoring`).
    restoring: bool,
    /// The folder the keyboard is on, read ahead after a moment.
    read_ahead: ReadAhead,
    /// The pointer rests on a row: the wait before its item is looked at ahead (`aware::rest_on`).
    resting: Option<Task<()>>,
    /// The folder the pointer is on, while it is: only its row builds the words of what it holds, since only a
    /// row the pointer or the keyboard is on shows them.
    hovered_folder: Option<PathBuf>,
    /// When a "more matching lines" line was last pressed: the second press of its double-click lands on the line
    /// that took its place, and is not a request to open that one.
    expanded_at: Option<Instant>,
    /// This list, for the listeners the window calls back (a drag that leaves the list).
    this: WeakEntity<Self>,
    /// The thumbnail service: the pictures in the icon cell.
    thumbs: Entity<Thumbnails>,
    /// This list's id as the thumbnail service knows its viewer.
    viewer: EntityId,
    /// A fingerprint of the thumbnails last handed to the service (see `thumbs.rs`).
    thumbs_shown: Rc<Cell<u64>>,
    /// The tags and media facts of the rows (`row_facts`).
    facts: Entity<RowFacts>,
    /// What plugins' columns have for them.
    columns: Entity<Columns>,
    /// And say of the rows.
    marks: Entity<PluginMarks>,
    /// The lines the facts were last asked for; cleared when the rows or the facts change.
    asked: Option<Asked>,
    /// Where the list is on screen (the area under the header), measured by the canvas under it.
    area: Rc<Cell<Bounds<Pixels>>>,
    /// The Ctrl+wheel and pinch zoom's count (`zoom_by`).
    wheel: crate::stage::Notches,
    /// The grid gave way to the list: the item to show where the grid had it, taken by the next frame.
    landing: Option<crate::stage::Anchor>,
    /// The item that the next frame brings to the top.
    to_top: Option<PathBuf>,
    /// And the rows' pictures on their way from their tiles, while that lasts.
    morph: Option<crate::stage::Morph>,
    /// The lines on their way to their places since a few rows came or went, while that lasts (`settle.rs`).
    settle: Option<Rc<settle::Settle>>,
    /// What each line painted last, for one that goes to be painted on its way out (`gone.rs`).
    painted: gone::Painted,
    /// A press or a marquee is under way: the window-level mouse listeners act.
    tracking: Rc<Cell<bool>>,
    /// A rectangle being dragged over the empty part.
    marquee: Option<Marquee>,
    /// The middle button's scrolling, while it is on.
    autoscroll: Option<Autoscroll>,
    /// The items being dragged out of the window now.
    dragging: Arc<HashSet<PathBuf>>,
    /// What the folders read ahead hold: their rows say it.
    peeks: Peeks,
    /// Where a drop of the files being dragged over the list would land.
    drop_at: Option<DropAt>,
    /// What a label or a tag held over the list would be put on.
    onto: Option<((), Onto)>,
    /// File-on-file dwell state while dragging over a non-folder row.
    lego_hover: Option<lego::Hover>,
    /// What the files held over it do.
    held: HeldFiles,
    _subscriptions: Vec<Subscription>,
}

impl FileList {
    /// A details view of the tab in pane `pane` (0, or 1 in dual-pane view). It follows the pane's tab as it
    /// changes. The workspace keeps the entity, keyed by pane, and shows it while the
    /// tab's view is the list (`ViewMode::List`, or `Columns` between its two side columns).
    pub fn new(pane: usize, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let explorer = explorer::explorer(cx);
        let focus = cx.focus_handle();
        let thumbs = thumbnail::thumbnails(cx);
        let viewer = cx.entity_id();
        let facts = row_facts::shared(cx);
        let columns = plugins::columns(cx);
        let subscriptions = Self::subscribe(&explorer, &thumbs, &facts, &focus, viewer, window, cx);
        let scroll = UniformListScrollHandle::new();
        let name_click = cx.new(|_| NameClick::new(explorer.clone(), pane, focus.clone(), scroll.clone()));
        let mut list = Self {
            pane,
            explorer,
            focus,
            scroll,
            shown: Shown::default(),
            dirty: true,
            frame: Rc::new(Frame::blank(cx)),
            width: Rc::new(Cell::new(0.)),
            box_width: 0.,
            resizing: None,
            sideways: Sideways::default(),
            eased: calm::Eased::default(),
            header_menu: None,
            title_menu: None,
            header_dismissed: None,
            on_head: None,
            lands: None,
            rename: None,
            typeahead: cx.new(|_| TypeAhead::new(glint_win::input::keyboards)),
            press: None,
            name_click,
            on_name: false,
            by_hand: glint_win::input::by_pen_or_finger,
            saved_top: 0.,
            restoring: false,
            read_ahead: ReadAhead::default(),
            resting: None,
            hovered_folder: None,
            expanded_at: None,
            this: cx.weak_entity(),
            thumbs,
            viewer,
            thumbs_shown: Rc::new(Cell::new(0)),
            facts,
            columns,
            marks: plugins::marks(cx),
            asked: None,
            area: Rc::new(Cell::new(Bounds::default())),
            wheel: crate::stage::Notches::default(),
            landing: None,
            to_top: None,
            morph: None,
            settle: None,
            painted: gone::Painted::default(),
            tracking: Rc::new(Cell::new(false)),
            marquee: None,
            autoscroll: None,
            dragging: Arc::new(HashSet::new()),
            peeks: Peeks::default(),
            drop_at: None,
            onto: None,
            lego_hover: None,
            held: HeldFiles::default(),
            _subscriptions: subscriptions,
        };
        list.follow(window, cx);
        list
    }

    /// What the list listens to: the explorer's changes, the thumbnails and facts that arrive, the settings, and
    /// the focus; and the thumbnails shown are let go of when the list goes.
    fn subscribe(
        explorer: &Entity<Explorer>,
        thumbs: &Entity<Thumbnails>,
        facts: &Entity<RowFacts>,
        focus: &FocusHandle,
        viewer: EntityId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Subscription> {
        let (usage, moments) = (disk_usage::shared(cx), time_machine::shared(cx));
        let (columns, marks) = (plugins::columns(cx), plugins::marks(cx));
        let mut subscriptions = vec![
            // The map or Time Machine taking the pane's place, or giving it back, puts the list out of sight or on
            // screen again.
            cx.observe_in(&usage, window, |this, _, window, cx| this.follow(window, cx)),
            cx.observe_in(&moments, window, |this, _, window, cx| this.follow(window, cx)),
            // Anything the explorer changes redraws; the kinds of change that make the rows different also say so.
            cx.observe(explorer, |_, _, cx| cx.notify()),
            cx.subscribe_in(explorer, window, |this, _, event: &ExplorerEvent, window, cx| {
                // Another tab's rows are another list's (with two panes, every folder opened in one had the other
                // go through its rows again for the biggest size). A tab this list is about to show isn't missed:
                // showing another tab makes it work everything out anyway.
                let changed = match event {
                    ExplorerEvent::RowsChanged(tab)
                    | ExplorerEvent::ViewChanged(tab)
                    | ExplorerEvent::ListingChanged { tab, .. } => this.shown.tab == Some(*tab),
                    ExplorerEvent::TabsChanged | ExplorerEvent::SizesChanged { .. } => true,
                    _ => false,
                };
                if changed {
                    this.dirty = true;
                    this.asked = None;
                }
                // The selection's tags are read for the Tags submenu, whether or not its rows are on screen.
                if let ExplorerEvent::SelectionChanged(tab) = event {
                    this.ask_selection_tags(*tab, cx);
                }
                // Items were cut to the clipboard, or pasted: they are dimmed, or not. A folder was read ahead: its row
                // can say what is in it.
                if matches!(event, ExplorerEvent::CutChanged | ExplorerEvent::PrefetchReady) {
                    cx.notify();
                }
                // What follows from the tab changing is done as it changes, not while drawing.
                this.follow(window, cx);
                // An item asked for by another program can be the one that the keyboard was on, far from what is in view.
                if matches!(event, ExplorerEvent::FlashChanged) && this.explorer.read(cx).flashes_focus(this.pane) {
                    this.restoring = false;
                    this.shown.scrolled_to = None;
                }
            }),
            // A picture arrived, or one was let go of.
            cx.observe(thumbs, |_, _, cx| cx.notify()),
            // Tags or media facts were read (or must be read again): the dots and cells are drawn, and asked for.
            cx.observe(facts, |this, _, cx| {
                this.asked = None;
                cx.notify();
            }),
            // And so with what plugins say, and which plugins there are to say something.
            cx.observe(&columns, |this, _, cx| {
                this.asked = None;
                cx.notify();
            }),
            cx.observe(&marks, |_, _, cx| cx.notify()),
            // Column widths and the text size are settings.
            cx.observe_global::<state::UiState>(|_, cx| cx.notify()),
            // A click or a key in this list makes its pane the one the toolbar and the keys act on.
            cx.on_focus_in(focus, window, |this, _, cx| {
                let pane = this.pane;
                this.explorer.update(cx, |explorer, cx| explorer.focus_pane(pane, cx));
            }),
        ];
        // The thumbnails shown are let go of when the list goes.
        let service = thumbs.clone();
        subscriptions.push(cx.on_release(move |_, cx| {
            service.update(cx, |thumbs, cx| thumbs.release(viewer, cx));
        }));
        subscriptions
    }

    /// Where the row of `path` is drawn, among the rows drawn last: its picture and the start of its name, which
    /// is where a flight into a folder begins and one out of it ends ([`crate::stage`]). None when the row is not
    /// among them or is scrolled out of sight.
    #[must_use]
    pub fn spot_of(&self, path: &Path, window: &Window) -> Option<Bounds<Pixels>> {
        let rows = &self.frame.rows;
        let at = rows.row_of(path)?;
        let area = self.area.get();
        let row = ROW_HEIGHT.to_pixels(window.rem_size());
        let top = area.origin.y + row * nearest_f32(layout_rows::line_of_row(rows, at)) - px(self.scroll_top());
        let width = area.size.width.min(row * SPOT_ROWS_WIDE);
        let left = if i18n::is_rtl() {
            area.right() - width
        } else {
            area.origin.x
        };
        let spot = Bounds::new(point(left, top), size(width, row)).intersect(&area);
        (!spot.is_empty()).then_some(spot)
    }

    /// Where the picture of `path`'s row is drawn, among the rows drawn last: on screen or not (a row further
    /// down is where it would be). Where a tile's picture flies from when the list gives way to the grid.
    #[must_use]
    pub fn picture_of(&self, path: &Path, rem: Pixels) -> Option<Bounds<Pixels>> {
        let rows = &self.frame.rows;
        let at = rows.position_of(path)?;
        let area = self.area.get();
        let row = ROW_HEIGHT.to_pixels(rem);
        let side = px(self.frame.box_px);
        let top = area.origin.y + row * nearest_f32(layout_rows::line_of_row(rows, at)) - px(self.scroll_top());
        let left = if i18n::is_rtl() {
            area.right() - cells::PICTURE_AT - side
        } else {
            area.origin.x + cells::PICTURE_AT
        };
        Some(Bounds::new(point(left, top + (row - side) / 2.), size(side, side)))
    }

    /// The item the zoom is over, and how far below the rows' top the pointer is: the row under `at`, or with
    /// no pointer (or none on a row) the first row on screen, which goes at the top. What the grid is asked to
    /// show in the same place.
    #[must_use]
    pub fn anchor_at(&self, at: Option<Point<Pixels>>, window: &Window) -> Option<crate::stage::Anchor> {
        let rows = &self.frame.rows;
        let row = f32::from(ROW_HEIGHT.to_pixels(window.rem_size())).max(1.);
        let area = self.area.get();
        let top = self.scroll_top();
        // The line is whole and not negative before it is a line's number.
        let line_at = |y: f32| (y >= 0.).then(|| saturating_usize((y / row).floor()));
        let path_on = |line: usize| Some(rows.get(layout_rows::row_of_line(rows, line)?)?.path.clone());
        let under = at.filter(|at| area.contains(at)).and_then(|at| {
            let y = f32::from(at.y - area.origin.y);
            Some((path_on(line_at(y + top)?)?, Some(y)))
        });
        // A group's header is no row: the first row at or below the top of the view.
        under.or_else(|| {
            let first = line_at(top)?;
            Some(((first..first + 3).find_map(path_on)?, None))
        })
    }

    /// The grid has given way to the list, in the same folder: `anchor` is shown where the grid had it, and
    /// each row's picture flies from its tile (`morph`; none under reduced motion).
    pub fn arrive(
        &mut self,
        anchor: Option<crate::stage::Anchor>,
        morph: Option<crate::stage::Morph>,
        cx: &mut Context<Self>,
    ) {
        self.landing = anchor;
        self.morph = morph;
        cx.notify();
    }

    /// Has the next frame bring the item at `path` to the top, also when it is in view already.
    pub fn bring_to_top(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.to_top = Some(path);
        cx.notify();
    }

    /// Gives the list the keyboard (F6 to this pane, a new folder opening): to its rename box while one is open, so
    /// a name being typed keeps it.
    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        match &self.rename {
            Some(rename) => rename.state.update(cx, |input, cx| input.focus(window, cx)),
            None => self.focus.focus(window, cx),
        }
    }

    /// The pane's tab as the list shows it, or None when there is no such pane.
    fn read_tab(&self, cx: &App) -> Option<TabView> {
        let explorer = self.explorer.read(cx);
        let tab = explorer.pane_tab(self.pane)?;
        let find = tab.find.as_ref().map(|run: &FindRun| FindInfo {
            query: run.query.clone(),
            flat: run.flat,
            scope: run.scope.clone(),
            narrowed: tab.narrows_results(),
            running: run.running || run.inside.running,
            error: run.error.clone(),
            skipped: run.skipped.clone(),
            inside: InsideInfo {
                lines: run.inside.looked(),
                skipped: run.inside.left_out(),
                matches: run.inside.matches,
                files: run.inside.files(),
                running: run.inside.running,
                limited: run.inside.limited,
            },
        });
        let plain = find.is_none();
        let source = if !plain {
            Source::Search
        } else if tab.is_recycle_bin() {
            Source::RecycleBin
        } else if tab.location.is_gallery() {
            Source::Gallery
        } else if tab.location.is_recent() {
            Source::Recent
        } else {
            Source::Folder
        };
        // The list names the folder searched as text.
        let scope = find
            .as_ref()
            .map_or_else(|| tab.location.text(), |run| run.scope.text())
            .into_owned();
        let renaming = tab.renaming.clone();
        let settings = state::settings(cx);
        // The sizes "Folder sizes" measured for this folder; a search's results come from many.
        let sizes = explorer.size_run(&tab.location).filter(|_| plain);
        let own_view = settings.folder.per_folder_views
            && plain
            && !tab.is_this_pc()
            && explorer.memory().folder_view(&tab.location).is_some();
        Some(TabView {
            id: tab.id,
            facts_key: tab.view_key(),
            // The grid keeps its own place in the same folder, so the key says which view it is for.
            place: format!("{}:list", tab.view_key()),
            path: tab.location.clone(),
            rows: tab.rows.clone(),
            selection: tab.selection.clone(),
            columns: tab.columns.clone(),
            sort: tab.sort,
            folders_at: tab.place_of_folders(),
            group: tab.group,
            kind: tab.kind,
            load: tab.load.clone(),
            listing: Listing {
                shown: tab.listing.is_some(),
                loading: tab.loading,
            },
            renaming,
            filter: tab.filter.clone(),
            find,
            entries: tab.entries().len(),
            left_out: calm::LeftOut::of(explorer, tab),
            bare: calm::Bare::of(tab),
            no_access: tab.no_access().copied(),
            source,
            scope,
            inactive: explorer.is_split() && explorer.active_pane() != self.pane,
            show_hidden: settings.show_hidden && !tab.find.as_ref().is_some_and(|run| run.caveats.no_hidden),
            own_view,
            sizes: sizes.map(|run| Sizes {
                by_name: run.sizes.clone(),
                measuring: run.running,
                on_disk: match &run.on_disk {
                    TakenUp::Known { sizes, .. } => Some(sizes.clone()),
                    TakenUp::Unknown | TakenUp::Reading => None,
                },
                reads_the_disk: run.reads_the_disk(),
            }),
            diffs: explorer
                .comparison_of(tab.id)
                .filter(|_| plain)
                .map(|comparison| Diffs {
                    comparison,
                    only: explorer.dual_view.diff_only,
                }),
        })
    }

    /// Another tab, folder or search is shown: it has its own place in the list, and its own typing.
    fn open_place(&mut self, tab: TabId, place: String, window: &mut Window, cx: &mut Context<Self>) {
        let top = self.explorer.read(cx).saved_scroll(tab, &place);
        self.scroll.0.borrow().base_handle.set_offset(point(px(0.), px(-top)));
        self.saved_top = top;
        self.restoring = top > 0.;
        self.typeahead.update(cx, |typed, _| typed.clear());
        self.press = None;
        self.end_rename(window, cx);
        self.shown.tab = Some(tab);
        self.shown.focus = None;
        self.shown.scrolled_to = None;
        self.read_ahead.forget();
        self.dirty = true;
        self.marquee = None;
        self.autoscroll = None;
        // The folder changed under this tab: what its thumbnails waited for is dropped, and the burst is
        // timed from here.
        self.thumbs_shown.set(0);
        if state::settings(cx).preview.list_thumbnails {
            let lane = tab.to_string();
            self.thumbs.update(cx, |thumbs, cx| {
                thumbs.forget_lane(&lane, cx);
                thumbs.time(&lane, &place, cx);
            });
        }
        self.shown.place = place;
    }

    /// The grid gave way to the list: the item the zoom was over is brought to where the grid had it.
    fn land(&mut self, view: &TabView, window: &Window) {
        // Where the list was left already shows the item the zoom was over: it stays there, so going to the grid
        // and back comes back to the same place. Otherwise that item goes under the pointer, where the grid had it
        // (the first one the grid showed, with no pointer: to the top), as near as the list's ends allow, which the
        // list sees to.
        if let Some((path, under)) = self.landing.take()
            && let Some(index) = view.rows.position_of(&path)
        {
            let row = f32::from(ROW_HEIGHT.to_pixels(window.rem_size()));
            let line = nearest_f32(layout_rows::line_of_row(&view.rows, index));
            let scrolled = -f32::from(self.scroll.0.borrow().base_handle.offset().y);
            let shown_at = line * row - scrolled;
            if shown_at < 0. || shown_at + row > f32::from(self.area.get().size.height) {
                let top = under.map_or(line * row, |y| (line + 0.5) * row - y).max(0.);
                self.scroll.0.borrow().base_handle.set_offset(point(px(0.), px(-top)));
            }
            // The zoom keeps what the pointer is on in view, not what the keyboard is on.
            self.restoring |= under.is_some();
        }
        if let Some(path) = self.to_top.take()
            && let Some(index) = view.rows.position_of(&path)
        {
            let line = layout_rows::line_of_row(&view.rows, index).saturating_sub(titles::over(&view.rows, index));
            let top = nearest_f32(line) * f32::from(ROW_HEIGHT.to_pixels(window.rem_size()));
            self.scroll.0.borrow().base_handle.set_offset(point(px(0.), px(-top)));
        }
    }

    /// The explorer changed: what follows from the pane's tab is done here, not while drawing. Another tab, folder or
    /// search has its own place opened, the rename box follows the tab, and the folder the keyboard landed on is
    /// read ahead. Only while the list is on screen: out of sight (the grid or the map shows), a rename box of its
    /// own would take the keyboard from the view drawn. It catches up once it is shown again.
    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !shown::shown_in(self.pane, cx).is_some_and(shown::Shown::draws_list) {
            // Not `end_rename`, which gives the keyboard back to this list: the window gives it to the view drawn.
            self.rename = None;
            return;
        }
        let place = {
            let explorer = self.explorer.read(cx);
            explorer
                .pane_tab(self.pane)
                .map(|tab| (tab.id, format!("{}:list", tab.view_key())))
        };
        let Some((tab, place)) = place else { return };
        if self.shown.tab != Some(tab) || self.shown.place != place {
            self.open_place(tab, place, window, cx);
        }
        self.follow_rename(window, cx);
        self.read_ahead.follow(&self.explorer, self.pane, cx);
    }

    /// The rename box follows `Tab::renaming`: opened on the item it names once the list has its row, closed when
    /// the tab stops renaming.
    fn follow_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let explorer = self.explorer.read(cx);
        let Some(tab) = explorer.pane_tab(self.pane) else {
            return;
        };
        let renaming = tab.renaming.as_deref();
        let current = self.rename.as_ref().map(|rename| rename.path.as_path());
        match renaming {
            Some(path) if current != Some(path) => {
                let Some(entry) = tab.rows.iter().find(|entry| entry.path == path) else {
                    return;
                };
                let (path, name, dir) = (entry.path.clone(), entry.name.clone(), entry.dir);
                self.start_rename(&path, &name, dir, window, cx);
            }
            None if current.is_some() => self.end_rename(window, cx),
            _ => {}
        }
    }

    /// What changed since the last frame, worked out once: the biggest size, the focused row's position and the
    /// scroll that keeps it in view, and the scroll place kept for the tab. The place is saved from here because the
    /// list's scroll moves as it is laid out (a row scrolled into view lands then), with no notice of its own.
    fn sync(&mut self, view: &TabView, window: &mut Window, cx: &mut Context<Self>) {
        if self.dirty {
            self.dirty = false;
            self.shown.max_size = cells::biggest(
                &view.rows,
                view.source.located(),
                view.sizes.as_ref().map(|sizes| &*sizes.by_name),
            );
            self.shown.focus = None;
            if view.listing.shown {
                // Timed from the click to the list on screen, and the first folder of the run for the bench: as soon as
                // this frame is drawn.
                let (id, explorer) = (view.id, self.explorer.clone());
                cx.defer(move |cx| {
                    explorer.update(cx, |explorer, cx| {
                        explorer.mark_shown(id, cx);
                        explorer.first_folder_painted();
                    });
                });
            }
        }
        // The focused row's position, found again only when the focus (or the rows) changed.
        let focus_path = view.selection.focus();
        let cached = self.shown.focus.as_ref().map(|(path, _)| path.as_path());
        if cached != focus_path || (focus_path.is_none() && self.shown.focus.is_some()) {
            let index = focus_path.and_then(|path| view.rows.position_of(path));
            self.shown.focus = focus_path.map(|path| (path.to_path_buf(), index));
        }
        let focus_index = self.shown.focus.as_ref().and_then(|(_, index)| *index);

        self.land(view, window);

        // Scrolls the focused row into view when it moves; on the frame the scroll was restored, it stays where it was
        // left.
        let restoring = std::mem::take(&mut self.restoring);
        if self.shown.scrolled_to != focus_index {
            if !restoring && let Some(index) = focus_index {
                let line = layout_rows::line_of_row(&view.rows, index);
                self.scroll
                    .scroll_to_item_with_offset(line, ScrollStrategy::Nearest, titles::over(&view.rows, index));
            }
            self.shown.scrolled_to = focus_index;
        }

        // Where the list is scrolled is kept per tab and place.
        let top = -f32::from(self.scroll.0.borrow().base_handle.offset().y);
        if (top - self.saved_top).abs() > 0.5 {
            self.saved_top = top;
            let (id, place) = (view.id, view.place.clone());
            self.explorer
                .update(cx, |explorer, _| explorer.save_scroll(id, &place, top));
        }
    }

    /// The tracks of a row for the width the list has now, with their widths in pixels, and how the dates in them are
    /// written. A column whose plugin isn't there is left out, and comes back with the plugin.
    fn tracks(&self, view: &TabView, window: &Window, cx: &App) -> (Vec<Track>, layout::Dates) {
        let rem = f32::from(window.rem_size());
        let width = self.width.get();
        let rems_wide = if width > 0. { width / rem } else { FIRST_WIDTH / rem };
        let width_of = |id: ColumnId| f32::from(self.column_width(id.def().width, window, cx));
        let known = self.columns.read(cx).known(cx);
        let is_there = |id: &ColumnId| match id {
            ColumnId::Plugin(of) => known.may_have(*of),
            _ => true,
        };
        let columns: Vec<ColumnId> = view.columns.iter().copied().filter(is_there).collect();
        let (tracks, dates) = if self.keeps_columns(cx) {
            (grid_tracks(&columns, view.source.located()).full, layout::Dates::Whole)
        } else {
            layout::fit(&columns, view.source.located(), rems_wide, |id| width_of(id) / rem)
        };
        let is_at_the_end = |id: ColumnId| match id {
            ColumnId::Plugin(of) => is_at_its_end(known.about(of).1),
            _ => id.def().end,
        };
        let mut before_is = false;
        let tracks = tracks.into_iter().map(|track| match track {
            GridTrack::Name => Track::Name,
            GridTrack::Where => Track::Where,
            GridTrack::Column(id) => {
                let is = is_at_the_end(id);
                Track::Column {
                    id,
                    width: px(layout::drawn_width(id, dates, width_of(id), rem)),
                    apart: std::mem::replace(&mut before_is, is) && !is,
                }
            }
        });
        (tracks.collect(), dates)
    }

    /// Whether the list keeps the columns that don't fit. The middle of the Columns view never does.
    fn keeps_columns(&self, cx: &App) -> bool {
        let tab = self.explorer.read(cx).pane_tab(self.pane);
        state::settings(cx).list.keep_columns && tab.is_some_and(|tab| tab.view != ViewMode::Columns)
    }

    /// The plugins' columns among `tracks`.
    fn added(&self, tracks: &[Track], cx: &App) -> Vec<Added> {
        let known = self.columns.read(cx).known(cx);
        let added = tracks.iter().filter_map(|track| match track {
            Track::Column {
                id: ColumnId::Plugin(of),
                ..
            } => Some(*of),
            _ => None,
        });
        added
            .map(|of| {
                let (name, kind) = known.about(of);
                Added { of, name, kind }
            })
            .collect()
    }

    /// The lines of the list that are on screen.
    fn render_lines(&mut self, range: Range<usize>, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let _span = crate::perf::span("list lines");
        let frame = self.frame.clone();
        self.show_thumbnails(&frame, &range, window, cx);
        self.ask_facts(&frame, &range, cx);
        let row = ROW_HEIGHT.to_pixels(window.rem_size());
        range
            .map(|line| {
                let drawn = self.line_element(&frame, &frame.tokens, line, cx);
                let drawn = self
                    .painted
                    .noted(line, drawn)
                    .w_full()
                    .h(ROW_HEIGHT)
                    .into_any_element();
                // A few rows have just come or gone: the line is on its way to its place.
                let way = frame
                    .settle
                    .as_ref()
                    .and_then(|(settle, along)| settle.way(line, *along));
                match way {
                    Some(way) => settle::drawn(drawn, way, row),
                    None => drawn,
                }
            })
            .collect()
    }

    /// Asks for the tags (and, while a column of them is shown, the media facts and what plugins say) of the lines about
    /// to be drawn and a half screen either side, not of the whole folder. Asking for what is read costs lookups, so a
    /// frame that draws the same lines as the last asks nothing.
    fn ask_facts(&mut self, frame: &Frame, range: &Range<usize>, cx: &mut Context<Self>) {
        // UniformList measures row 0 (`0..1`) before asking for the visible range; skip that measurement pass
        // when scrolled so `self.asked` doesn't thrash `RowFacts` twice every frame (matching `show_thumbnails`).
        if frame.rows.is_empty() || (*range == (0..1) && frame.lines > 1) {
            return;
        }
        let want = Want {
            tags: true,
            media: frame.media,
        };
        let margin = range.len() / 2;
        let (from, to) = (
            range.start.saturating_sub(margin),
            range.end.saturating_add(margin).min(frame.lines),
        );
        let same = self.asked.as_ref().is_some_and(|asked| {
            asked.key == frame.facts_key
                && (asked.from, asked.to, asked.rows, asked.want) == (from, to, frame.rows.len(), want)
                && asked.added.iter().eq(frame.added.iter().map(|added| &added.of))
        });
        if same || from >= to {
            return;
        }
        self.asked = Some(Asked {
            key: frame.facts_key.clone(),
            from,
            to,
            rows: frame.rows.len(),
            want,
            added: frame.added.iter().map(|added| added.of).collect(),
        });
        let entries = || cells::entries_on(&frame.rows, from..to);
        self.facts
            .update(cx, |facts, cx| facts.ask(&frame.facts_key, entries(), want, cx));
        for added in &frame.added {
            self.columns
                .update(cx, |columns, cx| columns.ask(&frame.facts_key, added.of, entries(), cx));
        }
    }

    /// The tags of what tab `tab` has selected are read, if it is this pane's and the selection is of a size worth
    /// reading (the Tags submenu checks them for the whole selection).
    fn ask_selection_tags(&mut self, tab: TabId, cx: &mut Context<Self>) {
        let read = self
            .explorer
            .read(cx)
            .pane_tab(self.pane)
            .filter(|t| t.id == tab)
            .and_then(|tab| {
                let size = tab.selection.len();
                let on_disk = tab.archive().is_none() && !tab.is_recycle_bin() && !tab.location.is_on_device();
                (on_disk && (1..=MOST_SELECTION_READS).contains(&size))
                    .then(|| (tab.view_key(), tab.selection.to_vec()))
            });
        if let Some((key, paths)) = read {
            self.facts.update(cx, |facts, cx| {
                // Tags are read by the path as text, so an item whose path isn't Unicode has none.
                facts.ask_tags_of(&key, paths.iter().filter_map(|path| path.to_str()), cx);
            });
        }
    }

    /// What the list is called for a screen reader (`aria-label`).
    fn list_label(view: &TabView) -> SharedString {
        if view.find.is_some() {
            t!("Search results")
        } else if view.source.recycled() {
            t!("Recycle Bin")
        } else {
            t!("Files")
        }
    }
}

/// How large the picture of a row is, in pixels: a quarter larger than its text.
fn picture_of_a_row(window: &Window) -> f32 {
    (f32::from(window.rem_size()) * 1.25).round()
}

impl Frame {
    /// What the list draws before its first frame: no rows, no columns.
    fn blank(cx: &App) -> Self {
        Self {
            rows: Rows::empty(),
            selected: Selection::default(),
            focus_path: None,
            focus_at: None,
            renaming: None,
            tracks: Vec::new(),
            across: None,
            under_box: 0,
            added: Vec::new(),
            dates: layout::Dates::default(),
            facts_key: String::new(),
            media: Media::None,
            inactive: false,
            source: Source::Folder,
            where_of: None,
            max_size: 0,
            sizes: None,
            diffs: None,
            signs: Signs::default(),
            flashed: Arc::new(HashSet::new()),
            fresh: Arc::new(HashSet::new()),
            fresh_turn: 0,
            now: 0,
            cut: Arc::new(HashSet::new()),
            rest: None,
            dragging: Arc::new(HashSet::new()),
            drop_row: None,
            onto: None,
            opening: None,
            drop_pill: None,
            lego_arming: None,
            lines: 0,
            tab: TabId(0),
            inside: InsideInfo::default(),
            thumbnails: false,
            stripe: None,
            apart: style::Rows::Plain,
            lane: String::new(),
            box_px: 16.,
            scale: 1.,
            peeks: Rc::new(Vec::new()),
            hovered_folder: None,
            morph: None,
            settle: None,
            order: None,
            a11y_active: cfg!(any(test, feature = "test-support")),
            tokens: theme::tokens(cx).clone(),
        }
    }

    /// The item is the same as its namesake in the other pane (compare panes).
    pub(crate) fn same_as_other(&self, entry: &FileEntry) -> bool {
        self.diffs
            .as_ref()
            .is_some_and(|diffs| diffs.status(entry) == Some(glint_model::entries::DiffStatus::Same))
    }
}

impl Grouped for FileList {
    fn pane(&self) -> usize {
        self.pane
    }

    fn explorer(&self) -> Entity<Explorer> {
        self.explorer.clone()
    }

    fn take_keyboard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.take_focus(window, cx);
    }

    fn title_menu(&mut self) -> &mut Option<TitleMenu> {
        &mut self.title_menu
    }
}

impl Focusable for FileList {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl FileList {
    /// The rows are not the ones drawn last. Where they are the same list with a few rows more or fewer, the
    /// lines in view go to their places from where they were (`settle.rs`); anything else is simply shown.
    fn settle_rows(&mut self, view: &TabView, window: &Window, cx: &App) {
        let old = self.frame.clone();
        if old.rows.same_lists(&view.rows) {
            // Folded or unfolded, all under a title moves by as much as it may have: it is shown where it is.
            if old.rows.layout() != view.rows.layout() {
                self.settle = None;
            }
            return;
        }
        let same_list =
            old.tab == view.id && old.facts_key == view.facts_key && old.order == Some((view.sort, view.group));
        let coming = view.listing.loading || view.find.as_ref().is_some_and(|find| find.running);
        self.settle = (same_list && !coming && !cx.reduce_motion())
            .then(|| {
                let row = f32::from(ROW_HEIGHT.to_pixels(window.rem_size())).max(1.);
                // What the list was last laid out with: how high its view is, and how high all of it was, the
                // room it keeps under its last row included (its end is on a row's edge).
                let last = self.scroll.0.borrow().last_item_size?;
                let (tall, was) = (f32::from(last.item.height), f32::from(last.contents.height));
                let room = (was - nearest_f32(layout_rows::line_count(&old.rows)) * row).max(0.);
                let all = nearest_f32(layout_rows::line_count(&view.rows)) * row;
                // A list scrolled to its end is scrolled back when it has fewer lines.
                let end = if all > tall { all + room - tall } else { 0. };
                let (top, back) = (self.scroll_top().min(end), (self.scroll_top() - end).max(0.));
                // The lines in view, and the ones a turn of the wheel brings in before they are in their places.
                let first = saturating_usize((top / row).floor());
                let seen = settle::View {
                    seen: first.saturating_sub(settle::MOST)
                        ..first + saturating_usize((tall / row).ceil()) + 1 + settle::MOST,
                    drawn: self.painted.lines(),
                    back: back / row,
                };
                let (before, now) = (self.settle.as_deref(), cx.background_executor().now());
                settle::Settle::between(&old.rows, &view.rows, &seen, before, now)
            })
            .flatten()
            .map(|settle| Rc::new(settle.with_images(&self.painted, window)));
    }

    /// What this frame's lines are drawn from.
    fn frame_for(
        &mut self,
        view: &TabView,
        drop_at: Option<&DropAt>,
        t: &Tokens,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Rc<Frame> {
        let (tracks, dates) = self.tracks(view, window, cx);
        let across = self.across(&tracks, window, cx);
        let under_box = self.follow_box(&tracks, across, window, cx);
        let added = self.added(&tracks, cx);
        let (fresh, fresh_turn) = self.eased.read(view.id, &view.selection, cx);
        let explorer = self.explorer.read(cx);
        let (cut, flashed) = (explorer.cut_paths().clone(), explorer.flashed().clone());
        let rest = explorer.rest_of(view.id).cloned();
        let lines = layout_rows::line_count(&view.rows);
        let settings = state::settings(cx);
        let thumbnails = settings.preview.list_thumbnails;
        let stripe = settings.list.stripes.then(|| theme::stripe(t));
        let peeks = self.peeks.read(explorer, settings.show_hidden);
        // The rows' pictures on their way from the grid's tiles: drawn again each frame until they are in.
        let morph = self.morph.take().and_then(|morph| {
            let along = morph.progress(cx.background_executor().now())?;
            Some((morph, along))
        });
        if let Some((flying, _)) = &morph {
            self.morph = Some(flying.clone());
            window.request_animation_frame();
        }
        // And the lines on their way to their places.
        let settle = self.settle.take().and_then(|settle| {
            let along = settle.progress(cx.background_executor().now())?;
            Some((settle, along))
        });
        if let Some((settling, _)) = &settle {
            self.settle = Some(settling.clone());
            window.request_animation_frame();
        }
        Rc::new(Frame {
            morph,
            settle,
            order: Some((view.sort, view.group)),
            rows: view.rows.clone(),
            selected: view.selection.clone(),
            focus_path: view.selection.focus().map(Path::to_path_buf),
            focus_at: self.shown.focus.as_ref().and_then(|(_, at)| *at),
            renaming: view.renaming.clone(),
            media: if tracks
                .iter()
                .any(|track| matches!(track, Track::Column { id, .. } if id.def().facts))
            {
                Media::All
            } else {
                Media::None
            },
            tracks,
            across,
            under_box,
            added,
            dates,
            facts_key: view.facts_key.clone(),
            inactive: view.inactive,
            source: view.source,
            where_of: view.source.located().then(|| RelativeTo::new(&view.scope)),
            max_size: self.shown.max_size,
            sizes: view.sizes.clone(),
            diffs: view.diffs.as_ref().map(|diffs| diffs.comparison.clone()),
            signs: if view.source == Source::Folder {
                self.marks.read(cx).signs(&view.path)
            } else {
                Signs::default()
            },
            flashed,
            fresh,
            fresh_turn,
            now: glint_model::format::now_ms(),
            cut,
            rest,
            dragging: self.dragging.clone(),
            drop_row: match drop_at {
                Some(DropAt::Row(path) | DropAt::Lego { path, .. }) => Some(path.clone()),
                _ => None,
            },
            onto: dragged_mark::held_onto(self.onto.as_ref(), cx),
            opening: self.held.waits_for().map(Path::to_path_buf),
            drop_pill: match drop_at {
                Some(DropAt::Lego { path, recipe }) => Some((path.clone(), lego::pill_text(recipe).to_string())),
                _ => None,
            },
            lego_arming: self
                .lego_hover
                .as_ref()
                .filter(|hover| !hover.ready && cx.has_active_drag())
                .map(|hover| (hover.path.clone(), hover.turn)),
            lines,
            tab: view.id,
            inside: view.find.as_ref().map(|find| find.inside.clone()).unwrap_or_default(),
            thumbnails,
            stripe,
            apart: theme::rows(cx),
            lane: view.id.to_string(),
            box_px: picture_of_a_row(window),
            scale: window.scale_factor(),
            peeks,
            hovered_folder: self.hovered_folder.clone(),
            a11y_active: window.is_a11y_active() || cfg!(any(test, feature = "test-support")),
            tokens: t.clone(),
        })
    }

    /// The rows' area: the list, the bar that says the next folder is being read, what the folder has to say instead
    /// of rows, and the marquee.
    fn area(
        &self,
        view: &TabView,
        frame: &Frame,
        state: Option<AnyElement>,
        t: &Tokens,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let measure = self.width_probe(cx);
        let thumb = Thumb::of(&self.scroll, window, cx);
        // What is stuck on the window can go a little of the way the files go: those of the pane the keyboard is in.
        if !frame.inactive {
            let by = self.scroll.0.borrow().base_handle.offset();
            crate::art::files_scrolled(by, window, cx);
        }
        let (first, page) = self.in_view(&frame.rows, window);
        let whereabouts = thumb.label(&frame.rows, first, page, view.sort.key, cx);
        let (gone, along) = frame
            .settle
            .as_ref()
            .map_or((Vec::new(), 1.), |(settle, along)| (settle.gone().to_vec(), *along));
        let gone = gone::layer(&self.painted, &self.scroll, gone, move |gone, place| {
            settle::going(gone, along, place)
        });
        let list = uniform_list("file-list-lines", frame.lines, cx.processor(Self::render_lines))
            // Every line is a row high (`cells.rs`): said, so that no row is built and laid out each frame to
            // measure it.
            .track_scroll(&self.scroll)
            .size_full();
        let list = self.titled(list, cx);
        // How a folder's rows arrive is the pane's stage's to say (`crate::stage`): into a folder, out of one.
        div()
            .id("file-list-area")
            .relative()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .child(measure)
            .child(gone)
            .child(
                div()
                    .id("file-list-box")
                    .role(Role::ListBox)
                    .aria_label(Self::list_label(view))
                    .aria_size_of_set(frame.rows.len())
                    .size_full()
                    .child(list)
                    .test_support(),
            )
            .vertical_scrollbar(&thumb)
            .children(whereabouts)
            .child(self.typeahead.clone())
            // The bar says the next folder is being read while this one stays on screen; with nothing to show
            // yet the state says it.
            .when(view.listing.loading && view.listing.shown, |this| {
                this.child(Self::loading_bar(cx))
            })
            .when_some(state, |this, state| this.child(div().absolute().inset_0().child(state)))
            // The rectangle dragged over the empty part.
            .when_some(self.marquee_bounds(), |this, rect| {
                this.child(Self::marquee_box(rect, t))
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, window, cx| this.background_down(event, window, cx)),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, event: &MouseDownEvent, window, cx| this.background_down(event, window, cx)),
            )
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(|this, event: &MouseDownEvent, window, cx| this.background_down(event, window, cx)),
            )
            // The middle button's scrolling: its mark, and the window's pointer while it lasts.
            .children(
                self.autoscroll
                    .as_ref()
                    .map(|scroll| autoscroll::layer(scroll, cx.weak_entity(), cx)),
            )
            .test_support()
    }

    /// A canvas under the list that measures the width the list is laid out at, which decides the columns that fit,
    /// and asks for another frame when it changes.
    fn width_probe(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let measured = self.width.clone();
        let area_bounds = self.area.clone();
        let this = cx.weak_entity();
        let canvas_this = self.tracker();
        let scrolled = this.clone();
        canvas(
            move |bounds, window, _| {
                area_bounds.set(bounds);
                let width = f32::from(bounds.size.width);
                if (measured.get() - width).abs() > 0.5 {
                    measured.set(width);
                    window.on_next_frame(move |_, cx| {
                        this.update(cx, |_, cx| cx.notify()).ok();
                    });
                }
                // Where the zoom is the list's: not under what is drawn in front of it (Quick Look, a menu).
                window.insert_hitbox(bounds, HitboxBehavior::Normal)
            },
            // A press or a marquee follows the pointer wherever it goes in the window; the zoom is the list's own.
            move |_, hitbox, window, _| {
                Self::hears_sideways(scrolled, hitbox.id, window);
                canvas_this.track(hitbox.id, window);
            },
        )
        .absolute()
        .size_full()
    }

    /// The sweep along the top of the area while the next folder is read.
    fn loading_bar(cx: &mut Context<Self>) -> impl IntoElement + use<> {
        div()
            .id("file-list-progress")
            .role(Role::ProgressIndicator)
            .aria_label(t!("Loading…"))
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .child(loading_sweep("file-list-progress-sweep", cx))
            .test_support()
    }

    /// The marquee's rectangle, `rect` in the area's own coordinates.
    fn marquee_box(rect: Bounds<Pixels>, t: &Tokens) -> impl IntoElement + use<> {
        div()
            .id("file-list-marquee")
            .absolute()
            .left(rect.origin.x)
            .top(rect.origin.y)
            .w(rect.size.width)
            .h(rect.size.height)
            .rounded(theme::size::RADIUS_SM)
            .border_1()
            .border_color(t.primary.opacity(0.8))
            .bg(t.primary.opacity(0.15))
            .test_support()
    }
}

impl Render for FileList {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Built once its box is laid out, for the width it has in this frame.
        let list = cx.entity();
        fitted(move |bounds, window, cx| list.update(cx, |list, cx| list.drawn(bounds.size.width, window, cx)))
            .size_full()
            .min_h_0()
    }
}

impl FileList {
    /// The view's box is `wide` in this frame. The width the list was measured at in the last one changes by as
    /// much as the box did: when the room changes at once (a pane opens beside this one), this frame already has
    /// the columns that fit it, not the last frame's with the names squeezed out.
    fn fit(&mut self, wide: f32) {
        let was = std::mem::replace(&mut self.box_width, wide);
        let list = self.width.get();
        if list <= 0. {
            self.width.set(wide);
        } else if was > 0. && (wide - was).abs() > 0.5 {
            self.width.set((list + wide - was).max(1.));
        }
    }

    /// The view, in a box `wide`.
    fn drawn(&mut self, wide: Pixels, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let _span = crate::perf::span("file list");
        self.fit(f32::from(wide));
        let t: Tokens = theme::tokens(cx).clone();
        // It has the keyboard. Without a role a screen reader would hear of nothing in it, whatever row the arrows are on.
        let root = col()
            .id(("file-list", self.pane))
            .role(Role::Group)
            .size_full()
            .min_h_0()
            .relative()
            // The menus of the header and of a group are in it, and have the keys while they are open: Enter chooses there,
            // and opens no file.
            .when(self.header_menu.is_none() && self.title_menu.is_none(), |root| {
                root.key_context("FileList")
            });
        let reading = crate::perf::span("list read tab");
        let Some(view) = self.read_tab(cx) else {
            let root = root.aria_label(t!("Files")).track_focus(&self.focus);
            return root.into_any_element();
        };
        drop(reading);
        let syncing = crate::perf::span("list sync");
        self.stay_as_folded(&view, window);
        self.sync(&view, window, cx);
        self.settle_rows(&view, window, cx);
        drop(syncing);

        // Files being dragged over the list light the folder under them; nothing once the drag has left.
        let drop_at = self.drop_at.clone().filter(|_| cx.has_active_drag());
        let folder_drop = drop_at == Some(DropAt::Folder);
        let frame = self.frame_for(&view, drop_at.as_ref(), &t, window, cx);
        self.frame = frame.clone();

        let heading = crate::perf::span("list header and state");
        let is_headed = !state::settings(cx).hides.column_heads;
        let header = is_headed.then(|| self.header_row(&frame, &view, &t, cx));
        let state = Self::state_view(&view, &t, cx);
        drop(heading);

        let area = self.area(&view, &frame, state, &t, window, cx);

        dragged_mark::takes(root, (), cx)
            .aria_label(Self::list_label(&view))
            .track_focus(&self.focus)
            // Files dragged over the list: the folder under them takes them (see `incoming.rs`).
            .on_drag_move::<ExternalPaths>(cx.listener(|this, event: &DragMoveEvent<ExternalPaths>, window, cx| {
                this.answer_drag(event, window, cx);
            }))
            .on_drop::<ExternalPaths>(
                cx.listener(|this, dropped: &ExternalPaths, window, cx| this.take_drop(dropped, window, cx)),
            )
            .on_action(cx.listener(|this, _: &actions::OpenItem, _, cx| this.open_selected(cx)))
            .on_action(cx.listener(|this, _: &actions::QuickLook, _, cx| {
                if type_ahead::space_looks() {
                    this.space(cx);
                } else {
                    cx.propagate();
                }
            }))
            .on_action(cx.listener(|this, _: &actions::OpenInNewTab, _, cx| this.open_in_tabs(cx)))
            .on_action(cx.listener(|this, _: &actions::SelectAll, _, cx| this.select_all(cx)))
            .on_action(cx.listener(|this, _: &actions::ShowItemMenu, window, cx| this.keyboard_menu(window, cx)))
            .on_key_down(cx.listener(Self::on_key_down))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _: &MouseUpEvent, window, cx| this.release(window, cx)),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _: &MouseUpEvent, window, cx| this.release(window, cx)),
            )
            // With nothing over them, the rows begin clear of the sheet's round corner.
            .when(!is_headed, |this| this.pt(space(1.)))
            .children(header)
            .child(self.with_bar(area, &frame))
            .children(self.over_rows(&frame, &t))
            // The folder shown takes the files: a dashed outline round the list.
            .when(folder_drop, |this| {
                this.child(
                    div()
                        .absolute()
                        .inset_0()
                        .bg(t.primary.opacity(0.05))
                        .border_2()
                        .border_dashed()
                        .border_color(t.primary.opacity(0.6)),
                )
            })
            // While an edge is held, a layer over the whole list takes the pointer: the drag follows it
            // wherever it goes in the list and ends when the button is let go.
            .when_some(self.resizing.as_ref(), |this, resize| {
                this.child(
                    div()
                        .id("file-list-resizing")
                        .absolute()
                        .inset_0()
                        // Nothing under the layer answers the pointer of a drag. With none yet this may be a
                        // double-click, whose second press is for the edge.
                        .when(resize.now.is_some(), InteractiveElement::occlude)
                        .cursor_col_resize()
                        .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                            this.drag_resize(event.position.x, cx);
                        }))
                        .on_mouse_up(
                            MouseButton::Left,
                            cx.listener(|this, _: &MouseUpEvent, _, cx| this.end_resize(cx)),
                        )
                        .on_mouse_up_out(
                            MouseButton::Left,
                            cx.listener(|this, _: &MouseUpEvent, _, cx| this.end_resize(cx)),
                        ),
                )
            })
            .into_any_element()
    }
}
