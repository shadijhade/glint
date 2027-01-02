//! The grid of tiles: [`FileGrid`] shows the pane's active tab as rows of tiles with Windows' thumbnails.
//!
//! It keeps no copy of what the explorer holds: it reads the tab's rows and selection each frame, acts through the
//! explorer's methods and redraws when the explorer, the thumbnail service or the settings change. Give it the pane's
//! whole body; it has its own "Sort by" header.
//!
//! Left and Right move to the tile on the left or right of the screen, in Arabic too, as File Explorer does in a
//! mirrored window. The tests pin it.

mod ahead;
mod body;
mod commands;
mod covers;
mod drop;
mod empty;
mod folder_picture;
mod header;
mod pane;
mod photos;
mod picture_size;
mod pointer;
mod rename;
mod scrub;
mod settle;
mod tile;

pub mod thumbnail;

pub use folder_picture::FolderPicture;
#[cfg(test)]
pub(crate) use folder_picture::labeled_in;
pub(crate) use folder_picture::{SmallFolders, folder_at, given_icon, label_read, labeled_folder, open_folder};
pub(crate) use header::media_sorts_named;
pub(crate) use tile::faded;

#[cfg(test)]
mod tests;

use crate::actions::{GridLarger, GridReset, GridSmaller, OpenInNewTab, OpenItem, QuickLook, SelectAll, ShowItemMenu};
use crate::components::autoscroll::{self, Autoscroll, Autoscrolls};
use crate::components::dragged_mark::{self, Onto};
use crate::components::file_list::calm::{self, Eased};
use crate::components::file_list::lego;
use crate::components::file_list::name_click::NameClick;
use crate::components::group_titles::{Grouped, TitleMenu};
use crate::components::held_files::HeldFiles;
use crate::components::read_ahead::ReadAhead;
use crate::components::row_facts::{self, RowFacts};
use crate::components::shown::{Shown, shown_in};
use crate::components::type_ahead::{self, TypeAhead};
use crate::components::whereabouts::Thumb;
use crate::components::{disk_usage, time_machine};
use crate::explorer::{self, Explorer, ExplorerEvent, LoadState, Rows, Selection, TabId};
use crate::frames::Frames;
use crate::kit::prelude::*;
use crate::plugins::{self, PluginMarks, Signs};
use crate::{i18n, state, t, theme};
use covers::FolderCovers;
use glint_model::columns::DESCENDING;
use glint_model::entries::{FileEntry, Sort, SortKey, is_archive_file, is_archived, is_recycled};
use glint_model::grid::{GridRoom, GridTile, Point as ContentPoint};
use glint_model::num::{nearest_f32, nearest_f64};
use glint_model::store::ViewMode;
use glint_model::tiling::{Held, Tiling};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;
use thumbnail::Thumbnails;

/// How far a press on a tile moves, in pixels, before it becomes a drag.
const DRAG_AFTER: f32 = 6.0;

/// How far a marquee's pointer moves, in pixels, before it is drawn.
const MARQUEE_AFTER: f32 = 4.0;

/// Held within this many rems of the body's top or bottom, a marquee scrolls.
const MARQUEE_EDGE: f32 = 1.5;

thread_local! {
    /// How big each pane's grid was last, so the next folder's grid has its tiles in its first frame.
    static LAST_SIZE: RefCell<HashMap<usize, Size<Pixels>>> = RefCell::new(HashMap::new());
}

/// Things the grid tells whoever places it. The grid has done its own part (the selection) already.
#[derive(Clone, Debug, PartialEq)]
pub enum FileGridEvent {
    /// A right-click (or the menu key) on a tile: show the item menu for the selection at `position` (window
    /// coordinates). The tile is selected. `shift` was held for the right-click: Windows' own menu at once, as in
    /// File Explorer and the list.
    ContextMenu {
        path: PathBuf,
        position: Point<Pixels>,
        shift: bool,
    },
    /// A right-click on the empty part, or the menu key with no tile focused: the folder's own menu. `shift` was held for
    /// the right-click: Windows' own at once.
    BackgroundContextMenu { position: Point<Pixels>, shift: bool },
    /// A press on a tile moved far enough to be a drag: drag these out of the window (or into the other pane).
    /// `from_archive` says they are inside an archive and must be extracted first, and dragged as copies.
    DragStart { paths: Vec<PathBuf>, from_archive: bool },
    /// The zoom (Ctrl+wheel, a pinch) went out past the smallest tiles: the folder is shown as the list, with
    /// the item the pointer was over (`anchor`) where it was.
    ZoomOut { anchor: Option<crate::stage::Anchor> },
    /// The zoom has nowhere to go: the tiles are at their biggest. The pane's stage gives a little, to say so.
    Limit { inward: bool },
    /// Contextual file-on-file drop ("File Lego") was dropped onto a target file tile. Never one for an archive, which has
    /// its files already.
    FileLego(glint_model::file_lego::LegoAction),
}

impl EventEmitter<FileGridEvent> for FileGrid {}

/// A press on a tile that may turn into a drag, or (on a multi-selection) into a plain click on release.
struct Press {
    at: Point<Pixels>,
    /// Pressing an item of a multi-selection keeps the selection until release, so all of it can be dragged;
    /// released without dragging, the selection narrows to this item.
    narrow_to: Option<PathBuf>,
    /// What opens the item once the button has been down on it for long.
    _opens: Option<Task<()>>,
}

/// A marquee being dragged out over the empty part.
struct Marquee {
    /// Where it started: x from the body's left edge, y from the top of the content (scrolled part included).
    start: ContentPoint,
    /// Where the pointer is now, in the window.
    pointer: Point<Pixels>,
    /// What was selected when it began, kept with Ctrl or Shift held.
    base: Vec<PathBuf>,
    /// Whether the pointer has moved far enough to draw it.
    shown: bool,
    /// How many tiles it covered last, and the first and last of them: nothing is applied when they don't change.
    last: Option<(usize, Option<usize>, Option<usize>)>,
}

/// Where a grid drew its tiles, kept apart from it. A grid that gives way to the list lets go of what it drew at
/// once ([`FileGrid::pause`]), and the list asks where its rows' tiles were only in the frame after.
#[derive(Clone)]
pub struct Tiles {
    metrics: Metrics,
    rows: Rows,
    body: Bounds<Pixels>,
    /// A picture's side.
    side: f32,
    scroll_top: f32,
}

impl Tiles {
    /// Where the picture of `path`'s tile was drawn: on screen or not (a tile further down is where it would
    /// be). Where a row's picture flies from when the grid gives way to the list.
    #[must_use]
    pub fn picture_of(&self, path: &Path) -> Option<Bounds<Pixels>> {
        let (metrics, at) = (&self.metrics, self.rows.position_of(path)?);
        let tile = metrics.tile_in(at, self.body, self.scroll_top)?;
        let (top, side) = match metrics.tiling.wall() {
            Some(wall) => photos::picture_in(&metrics.room, wall, at, self.rows.get(at)?)?,
            None => (tile::picture_top(metrics.room.rem), self.side),
        };
        // The picture is in the middle of its tile.
        let corner = point(tile.center().x - px(side / 2.), tile.top() + px(top - metrics.inset));
        Some(Bounds::new(corner, size(px(side), px(side))))
    }

    /// The first tile that was on screen: what the list is asked to show at its top.
    #[must_use]
    pub fn first(&self) -> Option<crate::stage::Anchor> {
        let first = self.metrics.tiling.first_at(self.scroll_top);
        Some((self.rows.get(first)?.path.clone(), None))
    }
}

/// Where the tiles are, as last drawn: what the marquee, the drops and the keyboard menu need to turn a pointer
/// into a tile and a tile into a corner.
#[derive(Clone, Debug)]
struct Metrics {
    tiling: Tiling,
    /// What they are laid out in: the body less the scroll bar's gutter.
    room: GridRoom,
    /// How wide that gutter is, behind the end of the rows.
    gutter: f32,
    /// The gap around a tile in its cell (`m-0.5`).
    inset: f32,
}

impl Metrics {
    /// Where something `wide` that begins `along` from the edge where the rows begin is, from the body's left edge. The
    /// rows begin at the right one in Arabic. With no width it turns the one into the other either way.
    fn left_of(&self, along: f32, wide: f32) -> f32 {
        if i18n::is_rtl() {
            self.room.width + self.gutter - along - wide
        } else {
            along
        }
    }

    /// `point` of the content as the tiles are laid out: how far it is from where the first of a row begins, and down.
    fn along(&self, point: ContentPoint) -> ContentPoint {
        ContentPoint {
            x: self.left_of(point.x, 0.) - self.room.pad(),
            y: point.y,
        }
    }

    /// Where the tile of item `at` is in the window, on screen or not, with the body at `body` and scrolled to `top`.
    fn tile_in(&self, at: usize, body: Bounds<Pixels>, top: f32) -> Option<Bounds<Pixels>> {
        let cell = self.tiling.cell(at)?;
        let width = (cell.width - 2. * self.inset).max(1.);
        let height = (cell.height - 2. * self.inset).max(1.);
        let left = self.left_of(self.room.pad() + cell.along + self.inset, width);
        let below = nearest_f32(cell.top - nearest_f64(top)) + self.inset;
        let corner = body.origin + point(px(left), px(below));
        Some(Bounds::new(corner, size(px(width), px(height))))
    }
}

/// What the folder shown is, as far as the "Sort by" header's keys go.
#[derive(Clone, Copy)]
struct SortScope {
    place: SortPlace,
    /// The rows are a search's results.
    in_search: bool,
    /// The folder is inside an archive.
    in_archive: bool,
    /// What is taken up on the disk is said here.
    on_disk: bool,
}

/// The special place a tab is on, if it is one.
#[derive(Clone, Copy, PartialEq, Eq)]
enum SortPlace {
    Folder,
    Gallery,
    Recent,
    RecycleBin,
}

impl SortScope {
    /// What the tiles are called for a screen reader.
    fn name(self) -> SharedString {
        if self.in_search {
            t!("Search results")
        } else if self.recycled() {
            t!("Recycle Bin")
        } else {
            t!("Files")
        }
    }

    fn recycled(self) -> bool {
        self.place == SortPlace::RecycleBin
    }

    fn gallery(self) -> bool {
        self.place == SortPlace::Gallery
    }

    /// Rows come from many folders, and say from which.
    fn located(self) -> bool {
        self.in_search || matches!(self.place, SortPlace::Recent | SortPlace::RecycleBin)
    }

    /// Rows read marks (labels, tags, comments) here: in a folder, a search or Recent; not in the Recycle Bin, the
    /// Gallery or an archive.
    fn marked(self) -> bool {
        matches!(self.place, SortPlace::Folder | SortPlace::Recent) && !self.in_archive
    }
}

/// What files dragged over the grid would be dropped into.
#[derive(Clone, Debug, PartialEq)]
enum DropOver {
    /// The folder tile under the pointer.
    Tile(PathBuf),
    /// A file tile ready for a File Lego recipe.
    Lego {
        path: PathBuf,
        recipe: glint_model::file_lego::LegoAction,
    },
    /// The folder the grid shows.
    Pane,
}

/// The tiles of one pane's active tab.
///
/// Actions it handles (in its `FileList` key context): `OpenItem`, `OpenInNewTab`, `SelectAll`,
/// `GridLarger`, `GridSmaller`, `GridReset` and `ShowItemMenu` (as [`FileGridEvent::ContextMenu`]). Everything
/// else bound in that context (Back, Rename, Delete, Copy…) it leaves to propagate to the workspace.
/// Keys it handles itself: the arrows, Page Up/Down, Home and End (Shift extends, Ctrl only moves the
/// cursor), Ctrl+Space, Escape, and type-ahead.
pub struct FileGrid {
    pane: usize,
    explorer: Entity<Explorer>,
    /// Which tiles were selected just now: their fill eases in.
    eased: Eased,
    thumbs: Entity<Thumbnails>,
    /// What is in the folders shown, for their pictures.
    covers: Entity<FolderCovers>,
    focus: FocusHandle,
    scroll: UniformListScrollHandle,
    /// Where the body (below the header) was drawn last frame, shared with the paint callbacks.
    body: Rc<Cell<Bounds<Pixels>>>,
    /// Whether a press is under way (the window-level pointer listeners only do anything then).
    busy: Rc<Cell<bool>>,
    /// A fingerprint of the thumbnails last handed to the service (see `tile::show_thumbnails`).
    shown: Rc<Cell<u64>>,
    /// Where the tiles were drawn last, also to keep the place when they are laid out anew under the scroll position.
    metrics: Option<Metrics>,
    /// The shapes of the pictures, and how they are laid out, in the Photos view.
    photos: photos::Photos,
    /// The rows they were drawn from.
    drawn: Option<Rows>,
    /// The tiles' own stage, under the header: a change of their size is flown as a zoom ([`crate::stage`]).
    zooming: crate::stage::Stagehand,
    /// The zoom to fly, the size drawn last, and how many zooms there have been.
    zoom_cue: Option<crate::stage::Cue>,
    zoomed_to: Option<glint_model::grid::TileSize>,
    zooms: u64,
    /// The list gave way to the grid: the item to show where the list had it, taken by the next frame.
    landing: Option<crate::stage::Anchor>,
    /// The item that the next frame brings to the top.
    to_top: Option<PathBuf>,
    /// And the tiles on their way from their rows, while that lasts.
    morph: Option<crate::stage::Morph>,
    /// The tiles on their way to their places since a few items came or went (`settle.rs`).
    settle: settle::Kept,
    /// The tab and view whose scroll position was restored last.
    placed_for: Option<(TabId, String)>,
    /// The last place saved for it, so it is saved when it changes.
    saved_place: Option<f32>,
    /// The focused item the list was last scrolled to.
    scrolled_to: Option<PathBuf>,
    /// It had no row then: a new file in a big folder is selected a moment before the rows are in order with it.
    awaits_row: bool,
    press: Option<Press>,
    /// A second click on a name, which renames the item.
    name_click: Entity<NameClick>,
    /// The pointer rests on a tile: the wait before its item is looked at ahead (`aware::rest_on`).
    resting: Option<Task<()>>,
    /// The folder the keyboard is on, read ahead after a moment.
    read_ahead: ReadAhead,
    /// The tags of the tiles: the dots.
    facts: Entity<RowFacts>,
    /// What plugins say of them.
    marks: Entity<PluginMarks>,
    /// The tiles the tags were last asked for, so a frame that draws the same ones asks nothing again.
    asked: Rc<RefCell<Option<tile::Asked>>>,
    marquee: Option<Marquee>,
    /// Scrolls the body while a marquee is held at its edge; dropped with the marquee.
    marquee_scroll: Option<Frames>,
    /// The middle button's scrolling, while it is on.
    autoscroll: Option<Autoscroll>,
    /// The items being dragged out of the window, dimmed until it is over.
    dragging: Option<Arc<HashSet<PathBuf>>>,
    /// What a drop at the pointer would go into, while files are dragged over the grid.
    drop_over: Option<DropOver>,
    /// What a label or a tag held over the tiles would be put on.
    onto: Option<((), Onto)>,
    /// File-on-file dwell state while dragging over a non-folder tile.
    lego_hover: Option<lego::Hover>,
    /// What the files held over it do.
    held: HeldFiles,
    /// The Ctrl+wheel and pinch zoom's count: a notch is one step; finer wheels add up to it.
    wheel: crate::stage::Notches,
    /// What the folders read ahead hold: their tiles say it.
    peeks: crate::components::file_list::Peeks,
    type_ahead: Entity<TypeAhead>,
    /// The menu of a group's title, while it is open.
    title_menu: Option<TitleMenu>,
    /// The scrub overlay of the video tile the pointer is on.
    scrub: scrub::ScrubSlot,
    /// The box that renames a tile in place (F2): it follows `Tab::renaming`.
    rename: Option<rename::RenameBox>,
    /// The thumbnails asked for one screenful ahead of the scroll.
    scroll_ahead: ahead::ScrollAhead,
    /// The thumbnail size drawn last, logical pixels.
    thumb: f32,
    /// The size thumbnails are asked for at.
    picture_size: picture_size::PictureSize,
    /// The room for the tiles, as the explorer was last told.
    room: Option<GridRoom>,
    /// The "Sort by" bar scrolls sideways when the pane is too narrow for every key, and is brought to the sort in
    /// force when that changes or the bar's width does (the key and the width it was last brought into view at:
    /// the first frame is laid out before the window has its size, where every key may fit).
    sort_bar: ScrollHandle,
    sort_bar_shows: Option<(SortKey, Pixels)>,
    /// The sorts of pictures and videos that the bar has, and the rows they are for ([`Rows::id`]).
    media_sorts: Option<(u64, &'static [SortKey])>,
    _subscriptions: Vec<Subscription>,
}

impl FileGrid {
    /// A grid for pane `pane` (0 is the left or only pane). Its thumbnails come from the app's thumbnail service
    /// ([`thumbnail::thumbnails`], made on first use).
    pub fn new(pane: usize, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let explorer = explorer::explorer(cx);
        let thumbs = thumbnail::thumbnails(cx);
        let covers = cx.new(|_| FolderCovers::new(explorer.clone()));
        let (facts, marks) = (row_facts::shared(cx), plugins::marks(cx));
        let asked: Rc<RefCell<Option<tile::Asked>>> = Rc::default();
        let id = cx.entity_id();
        let forget = asked.clone();
        let (usage, moments) = (disk_usage::shared(cx), time_machine::shared(cx));
        let mut subscriptions = vec![
            cx.observe(&explorer, |_, _, cx| cx.notify()),
            // The map or Time Machine taking the pane's place, or giving it back, puts the grid out of sight or on
            // screen again.
            cx.observe_in(&usage, window, |this, _, window, cx| this.follow(window, cx)),
            cx.observe_in(&moments, window, |this, _, window, cx| this.follow(window, cx)),
            // A picture arrived, or one was let go of.
            cx.observe(&thumbs, |_, _, cx| cx.notify()),
            // A folder was looked into: its pictures are asked for.
            cx.observe(&covers, |_, _, cx| cx.notify()),
            // Tags were read (or must be read again): the dots are drawn, and asked for.
            cx.observe(&facts, move |this, _, cx| {
                forget.take();
                this.photos.ask_again();
                cx.notify();
            }),
            cx.observe(&marks, |_, _, cx| cx.notify()),
            // The tile size, the text size.
            cx.observe_global::<state::UiState>(|_, cx| cx.notify()),
            cx.subscribe_in(&explorer, window, |this, _, event, window, cx| {
                this.explorer_changed(event, window, cx);
            }),
        ];
        let service = thumbs.clone();
        subscriptions.push(cx.on_release(move |_, cx| {
            service.update(cx, |thumbs, cx| thumbs.release(id, cx));
        }));
        let (focus, scroll) = (cx.focus_handle(), UniformListScrollHandle::new());
        let name_click = cx.new(|_| NameClick::new(explorer.clone(), pane, focus.clone(), scroll.clone()));
        let mut grid = Self {
            pane,
            explorer,
            eased: Eased::default(),
            thumbs,
            covers,
            focus,
            scroll,
            body: Rc::new(Cell::new(Bounds::default())),
            busy: Rc::new(Cell::new(false)),
            shown: Rc::new(Cell::new(0)),
            metrics: None,
            photos: photos::Photos::default(),
            drawn: None,
            zooming: crate::stage::Stagehand::default(),
            zoom_cue: None,
            zoomed_to: None,
            zooms: 0,
            landing: None,
            to_top: None,
            morph: None,
            settle: settle::Kept::default(),
            placed_for: None,
            saved_place: None,
            scrolled_to: None,
            awaits_row: false,
            scroll_ahead: ahead::ScrollAhead::default(),
            press: None,
            name_click,
            resting: None,
            read_ahead: ReadAhead::default(),
            facts,
            marks,
            asked,
            marquee: None,
            marquee_scroll: None,
            autoscroll: None,
            dragging: None,
            drop_over: None,
            onto: None,
            lego_hover: None,
            held: HeldFiles::default(),
            wheel: crate::stage::Notches::default(),
            peeks: crate::components::file_list::Peeks::default(),
            type_ahead: cx.new(|_| TypeAhead::new(glint_win::input::keyboards)),
            title_menu: None,
            scrub: scrub::ScrubSlot::default(),
            rename: None,
            thumb: 0.,
            picture_size: picture_size::PictureSize::default(),
            room: None,
            sort_bar: ScrollHandle::new(),
            sort_bar_shows: None,
            media_sorts: None,
            _subscriptions: subscriptions,
        };
        grid.follow(window, cx);
        grid
    }

    /// The explorer says what changed in it.
    fn explorer_changed(&mut self, event: &ExplorerEvent, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(event, ExplorerEvent::TabsChanged | ExplorerEvent::PaneFocused) {
            self.stop_pointer();
            cx.notify();
        }
        // A folder read ahead: its tile can say what is in it.
        if matches!(event, ExplorerEvent::PrefetchReady) {
            cx.notify();
        }
        // Other rows (or other tiles in them) need their tags asked for.
        if matches!(
            event,
            ExplorerEvent::RowsChanged(_)
                | ExplorerEvent::ListingChanged { .. }
                | ExplorerEvent::TabsChanged
                | ExplorerEvent::ViewChanged(_)
        ) {
            self.asked.take();
            // The focused item may have its row now.
            if std::mem::take(&mut self.awaits_row) {
                self.scrolled_to = None;
            }
        }
        // An item asked for by another program can be the one that the keyboard was on, far from what is in view.
        if matches!(event, ExplorerEvent::FlashChanged) && self.explorer.read(cx).flashes_focus(self.pane) {
            self.scrolled_to = None;
        }
        if matches!(event, ExplorerEvent::ListingChanged { tab, .. } if self.shows_tab(*tab, cx)) {
            self.covers.update(cx, |covers, _| covers.listed());
        }
        // What follows from the tab changing is done as it changes, not while drawing.
        self.follow(window, cx);
    }

    /// The explorer changed: what follows from the pane's tab is done here, not while drawing. The rename box
    /// follows the tab, and the folder the keyboard landed on is read ahead. Only while the grid is on screen: out
    /// of sight (the list or the map shows), a rename box of its own would take the keyboard from the view drawn. It
    /// catches up once it is shown again.
    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if shown_in(self.pane, cx) != Some(Shown::Grid) {
            // Not `end_rename`, which gives the keyboard back to this grid: the window gives it to the view drawn.
            self.rename = None;
            return;
        }
        self.follow_rename(window, cx);
        self.read_ahead.follow(&self.explorer, self.pane, cx);
    }

    /// Whether `tab` is the one in this grid's pane.
    fn shows_tab(&self, tab: TabId, cx: &App) -> bool {
        let shown = self.explorer.read(cx).pane_tab(self.pane);
        shown.is_some_and(|shown| shown.id == tab)
    }

    /// Where the tile of `path` is drawn, among the tiles drawn last: where a flight into a folder begins and one
    /// out of it ends ([`crate::stage`]). None when it is not among them or is scrolled out of sight.
    pub fn spot_of(&self, path: &Path) -> Option<Bounds<Pixels>> {
        let (metrics, rows, body) = (self.metrics.as_ref()?, self.drawn.as_ref()?, self.body.get());
        let tile = metrics.tile_in(rows.row_of(path)?, body, self.scroll_top())?;
        let spot = tile.intersect(&body);
        (!spot.is_empty()).then_some(spot)
    }

    /// Where the tiles are drawn, as of the last frame: to answer for them after the grid has let go of them.
    #[must_use]
    pub fn tiles(&self) -> Option<Tiles> {
        Some(Tiles {
            metrics: self.metrics.clone()?,
            rows: self.drawn.clone()?,
            body: self.body.get(),
            side: self.thumb,
            scroll_top: self.scroll_top(),
        })
    }

    /// The item the zoom is over, and how far below the tiles' top the pointer is: the tile under `at`, or with
    /// no pointer (or none on a tile) the first tile on screen, which goes at the top. What the list is asked to
    /// show in the same place.
    pub fn anchor_at(&self, at: Option<Point<Pixels>>) -> Option<crate::stage::Anchor> {
        let tiles = self.tiles()?;
        let Some((index, at)) = at.and_then(|at| Some((self.tile_at(at, tiles.rows.len())?, at))) else {
            return tiles.first();
        };
        let under = f32::from(at.y - tiles.body.origin.y);
        Some((tiles.rows.get(index)?.path.clone(), Some(under)))
    }

    /// The list has given way to the grid, in the same folder: `anchor` is shown where the list had it, and
    /// each tile flies from its row (`morph`; none under reduced motion).
    pub fn arrive(
        &mut self,
        anchor: Option<crate::stage::Anchor>,
        morph: Option<crate::stage::Morph>,
        cx: &mut Context<Self>,
    ) {
        self.landing = anchor;
        self.morph = morph;
        // The tiles arrive at the size they have: only a size that changes while they are shown is zoomed to.
        self.zoomed_to = None;
        cx.notify();
    }

    /// Has the next frame bring the item at `path` to the top, also when it is in view already.
    pub fn bring_to_top(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.to_top = Some(path);
        cx.notify();
    }

    /// The grid's focus: whether the keyboard is in the grid. [`FileGrid::focus`] gives it the keyboard.
    pub fn focus_handle(&self) -> &FocusHandle {
        &self.focus
    }

    /// Gives the grid the keyboard (its pane takes it): to its rename box while one is open, so a name being typed
    /// keeps it.
    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        match &self.rename {
            Some(rename) => rename.state.update(cx, |input, cx| input.focus(window, cx)),
            None => window.focus(&self.focus, cx),
        }
    }

    /// Call when the grid is swapped out (the tab went to the list) but the entity is kept: its thumbnails are let
    /// go of, and asked for again when it is drawn. Dropping the entity does the same.
    pub fn pause(&mut self, cx: &mut Context<Self>) {
        let id = cx.entity_id();
        self.thumbs.update(cx, |thumbs, cx| thumbs.release(id, cx));
        self.covers.update(cx, |covers, _| covers.pause());
        self.scroll_ahead.release(&self.thumbs, cx);
        self.shown.set(0);
        self.drawn = None;
        self.photos.pause();
        self.settle.tiles = None;
        self.stop_pointer();
        self.autoscroll = None;
        self.dragging = None;
        self.drop_over = None;
        self.lego_hover = None;
        self.held = HeldFiles::default();
    }

    /// Lets go of a press or a marquee in progress.
    fn stop_pointer(&mut self) {
        self.press = None;
        self.marquee = None;
        self.marquee_scroll = None;
        self.scrub.clear();
        self.sync_busy();
    }

    /// The window-level pointer listeners only do anything while something needs them.
    fn sync_busy(&self) {
        self.busy
            .set(self.press.is_some() || self.marquee.is_some() || self.dragging.is_some());
    }

    /// The drag out of the window is over: the dragged tiles are drawn as they were. Called by itself on the first
    /// pointer move with no button down; call it when the drag's future finishes to be sure.
    pub fn end_drag(&mut self, cx: &mut Context<Self>) {
        if self.dragging.take().is_some() {
            self.sync_busy();
            cx.notify();
        }
    }

    /// The pane's rows and selection, shared (cheap to clone).
    fn snapshot(&self, cx: &App) -> Option<(Rows, Selection)> {
        let tab = self.explorer.read(cx).pane_tab(self.pane)?;
        Some((tab.rows.clone(), tab.selection.clone()))
    }

    /// The row the keyboard is on, if any.
    fn focus_index(rows: &Rows, selection: &Selection) -> Option<usize> {
        selection.focus().and_then(|focus| rows.position_of(focus))
    }

    /// Clicking in a pane makes it the one the keyboard acts on.
    fn activate_pane(&mut self, cx: &mut Context<Self>) {
        if self.explorer.read(cx).active_pane() != self.pane {
            let pane = self.pane;
            self.explorer.update(cx, |explorer, cx| explorer.focus_pane(pane, cx));
        }
    }

    /// How far the grid is scrolled, pixels from the top.
    fn scroll_top(&self) -> f32 {
        let state = self.scroll.0.borrow();
        (-f32::from(state.base_handle.offset().y)).max(0.0)
    }

    fn set_scroll_top(&self, top: f32) {
        self.scroll
            .0
            .borrow()
            .base_handle
            .set_offset(point(px(0.), px(-top.max(0.0))));
    }

    /// Brings the row of item `at` into view, by no more than it takes.
    fn scroll_to(&self, at: usize, m: &Measured) {
        match &m.tiling {
            Tiling::Even { fit, .. } => self
                .scroll
                .scroll_to_item(at / fit.cols.max(1), ScrollStrategy::Nearest),
            Tiling::Wall(_) | Tiling::Parts(_) => {
                self.set_scroll_top(m.tiling.top_to_show(at, self.scroll_top(), m.body_height));
            }
        }
    }

    /// The sweep along the top of the tiles while the next folder is read: the bar the list shows.
    fn loading_bar(cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("file-grid-progress")
            .role(Role::ProgressIndicator)
            .aria_label(t!("Loading…"))
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .child(loading_sweep("file-grid-progress-sweep", cx))
            .test_support()
    }

    /// What a folder not listed yet says: that it is being read, after a beat so a folder that opens at once
    /// doesn't flash it (as the list's state does).
    fn loading_state(cx: &mut Context<Self>) -> AnyElement {
        let tokens = theme::tokens(cx);
        let message = calm::centered(tokens, "file-grid-loading")
            .role(Role::Status)
            .aria_label(t!("Loading…"))
            .child(
                row_start()
                    .gap(space(2.))
                    .child(Spinner::new().color(tokens.primary))
                    .child(t!("Loading…")),
            )
            .test_support();
        div()
            .absolute()
            .inset_0()
            .child(calm::after_a_beat("file-grid-loading", message, cx.reduce_motion()))
            .into_any_element()
    }
}

/// A listener that tiles call with their index and the event.
fn handler<E: 'static>(
    cx: &mut Context<FileGrid>,
    run: impl Fn(&mut FileGrid, &E, &mut Window, &mut Context<FileGrid>) + 'static,
) -> tile::Handler<E> {
    Rc::new(cx.listener(run))
}

/// What the pane's active tab holds, copied out for one frame. All of it is shared or small to copy.
struct PaneView {
    tab_id: TabId,
    rows: Rows,
    selection: Selection,
    sort: Sort,
    view_key: String,
    lane: String,
    scope: SortScope,
    /// The folder that was searched, when a search is on.
    searched: String,
    /// In the pane the keyboard isn't acting on.
    inactive: bool,
    /// How big the tab's tiles are.
    tile_size: glint_model::grid::TileSize,
    /// As a grid, or as photos.
    view: ViewMode,
    /// A name under every picture.
    names: bool,
    flashed: Arc<HashSet<PathBuf>>,
    cut: Arc<HashSet<PathBuf>>,
    /// The names Do the rest offers the tab's items.
    rest: Option<Arc<explorer::Rest>>,
    /// Where the tab was scrolled to when it was last left.
    saved: f32,
    sizes: Option<Arc<HashMap<String, u64>>>,
    /// The sizes are being measured now.
    measuring: bool,
    diffs: Option<Arc<explorer::Comparison>>,
    /// What plugins say of the items.
    signs: Signs,
    /// Why there is nothing to show, when there is nothing.
    empty: Option<empty::Empty>,
}

impl PaneView {
    /// What the tab's scroll position and layout are kept under.
    fn grid_key(&self) -> String {
        format!("{}:grid", self.view_key)
    }

    /// The pictures are side by side in their own shapes.
    fn is_photos(&self) -> bool {
        self.view == ViewMode::Photos
    }
}

/// How one frame lays the tiles out: the room there is for them, and the tiles as they fill it.
struct Measured {
    /// The body's width.
    width: f32,
    /// The scroll bar's gutter at the end of the list.
    gutter: f32,
    body_height: f32,
    room: GridRoom,
    /// The room is a guess: the pane hasn't been drawn yet.
    guessed: bool,
    tiling: Tiling,
    /// What stays where it is in the view, where the tiles are laid out anew: None where each is where it was.
    held: Option<Held>,
    /// A tile of the tab's size. Among photos each has a size of its own.
    tile: GridTile,
    /// The square that thumbnails are asked for at: among photos, the one most have.
    square: f32,
}

impl Measured {
    /// `top`, kept inside the content (when the body has been measured).
    fn wanted_top(&self, top: f32) -> f32 {
        let most = (self.tiling.height() - self.body_height).max(0.0);
        top.clamp(0.0, if self.body_height > 0.0 { most } else { f32::MAX })
    }

    /// Where the tiles are.
    fn metrics(&self) -> Metrics {
        Metrics {
            tiling: self.tiling.clone(),
            room: self.room,
            gutter: self.gutter,
            inset: self
                .tiling
                .wall()
                .map_or(self.room.rem * 0.125, |wall| wall.room().inset()),
        }
    }
}

impl Render for FileGrid {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Built once its box is laid out, for the width it has in this frame.
        let grid = cx.entity();
        fitted(move |bounds, window, cx| grid.update(cx, |grid, cx| grid.drawn(bounds.size.width, window, cx)))
            .size_full()
            .min_h_0()
    }
}

impl FileGrid {
    /// The view, in a box `wide`.
    fn drawn(&mut self, wide: Pixels, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let _span = crate::perf::span("file grid");
        let tokens = theme::tokens(cx).clone();
        let Some(mut pane) = self.pane_view(cx) else {
            return div().size_full().into_any_element();
        };
        if let Some(empty::Empty::Recent { from }) = &mut pane.empty {
            *from = crate::components::file_list::asks::recent_from(cx);
        }
        let mut measured = self.measure(&pane, wide, window, cx);
        self.settle_tiles(&pane, &measured, window, cx);
        self.keep_scroll(&pane, &measured, cx);
        self.follow_focus(&pane, &measured);
        self.look_again(&pane, &mut measured, cx);
        self.track_scroll(&pane, &measured, cx);
        // What is stuck on the window can go a little of the way the files go: those of the pane the keyboard is in.
        if !pane.inactive {
            let by = self.scroll.0.borrow().base_handle.offset();
            crate::art::files_scrolled(by, window, cx);
        }

        // Files dragged over the grid light the folder tile they would go into, or the whole grid; a drag that has
        // ended (or left the window) lights nothing, whatever was last seen.
        let drop_over = self.drop_over.clone().filter(|_| cx.has_active_drag());
        let (sort, scope, empty) = (pane.sort, pane.scope, pane.empty.take());
        // As the list has it: a bar along the top of the tiles while the next folder is read over the one on
        // screen, and the state alone when no folder is listed yet (a search has its own).
        let (loading, listed, unlisted, finding) =
            self.explorer
                .read(cx)
                .pane_tab(self.pane)
                .map_or((false, false, false, false), |tab| {
                    (
                        tab.loading,
                        tab.listing.is_some(),
                        matches!(tab.load, LoadState::Loading),
                        tab.find.is_some(),
                    )
                });
        let is_headed = !state::settings(cx).hides.column_heads;
        let header = is_headed.then(|| self.header(sort, scope, &pane.rows, cx).into_any_element());
        let frame = self.frame(pane, &measured, drop_over.as_ref(), window, cx);
        let body = self.body(&frame, empty, &measured, sort.key, window, cx);
        let body = col()
            .relative()
            .flex_1()
            .min_h_0()
            .child(body)
            .when(loading && listed, |this| this.child(Self::loading_bar(cx)))
            .when((loading || unlisted) && !listed && !finding, |this| {
                this.child(Self::loading_state(cx))
            });

        // It has the keyboard: with a role, a screen reader hears of the tile that the arrows are on.
        dragged_mark::takes(col().id(("file-grid-pane", self.pane)), (), cx)
            .role(Role::Group)
            .aria_label(scope.name())
            .relative()
            // A group's menu is in it, and has the keys while it is open.
            .when(self.title_menu.is_none(), |grid| grid.key_context("FileList"))
            .track_focus(&self.focus)
            .size_full()
            .min_h_0()
            .items_stretch()
            // No fill of its own: it lies on the sheet, as the list does (a fill here would be a patch on it, with
            // the window's light cut off at its edge).
            .on_key_down(cx.listener(FileGrid::key_down))
            .on_action(cx.listener(|this, _: &OpenItem, _, cx| this.open_selected(cx)))
            .on_action(cx.listener(|this, _: &QuickLook, _, cx| {
                if type_ahead::space_looks() {
                    this.space(cx);
                } else {
                    cx.propagate();
                }
            }))
            .on_action(cx.listener(|this, _: &OpenInNewTab, _, cx| this.open_selected_in_tabs(cx)))
            .on_action(cx.listener(|this, _: &SelectAll, _, cx| {
                if let Some((rows, _)) = this.snapshot(cx) {
                    this.explorer.update(cx, |explorer, cx| explorer.select_all(&rows, cx));
                }
            }))
            .on_action(cx.listener(|this, _: &GridLarger, _, cx| this.zoom_tiles(1, cx)))
            .on_action(cx.listener(|this, _: &GridSmaller, _, cx| this.zoom_tiles(-1, cx)))
            .on_action(cx.listener(|this, _: &GridReset, _, cx| this.zoom_tiles(0, cx)))
            .on_action(cx.listener(|this, _: &ShowItemMenu, window, cx| this.keyboard_menu(window, cx)))
            // Files dropped in (from File Explorer, the desktop, the other pane): every grid hears every move and
            // answers when the pointer is over it.
            .on_drag_move(cx.listener(|this, event: &DragMoveEvent<ExternalPaths>, window, cx| {
                this.files_over(event, window, cx);
            }))
            .on_drop(cx.listener(|this, drop: &ExternalPaths, window, cx| {
                this.files_dropped(drop, window.mouse_position(), cx);
            }))
            .children(header)
            .child(body)
            .children((drop_over == Some(DropOver::Pane) && !scope.in_search).then(|| {
                // A dashed accent outline over a faint accent fill.
                div()
                    .id("file-grid-drop")
                    .test_support()
                    .absolute()
                    .inset_0()
                    .border_2()
                    .border_dashed()
                    .border_color(tokens.primary.opacity(0.6))
                    .bg(tokens.primary.opacity(0.05))
            }))
            .into_any_element()
    }
}

impl Grouped for FileGrid {
    fn pane(&self) -> usize {
        self.pane
    }

    fn explorer(&self) -> Entity<Explorer> {
        self.explorer.clone()
    }

    fn take_keyboard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        self.activate_pane(cx);
    }

    fn title_menu(&mut self) -> &mut Option<TitleMenu> {
        &mut self.title_menu
    }
}

impl Autoscrolls for FileGrid {
    fn autoscroll(&mut self) -> &mut Option<Autoscroll> {
        &mut self.autoscroll
    }
}
