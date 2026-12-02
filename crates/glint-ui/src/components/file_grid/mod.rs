//! The grid of tiles with thumbnails and tile sizes.
//!
//! # What it is
//!
//! [`FileGrid`] is a GPUI entity that shows `explorer.pane_tab(pane)` as tiles in rows: Windows' thumbnail of each
//! file (its kind icon until the picture is in, or when it has none), the name under it, and its size. It
//! keeps no copy of what the explorer holds: it reads the active tab's rows and selection each frame, acts
//! through the explorer's methods, and redraws when the explorer, the thumbnail service or the settings change.
//!
//! - [`FileGrid`]: a `uniform_list` of rows of tiles.
//! - `glint_model::grid`: the columns and a tile's layout, from the window's rem and the tile-size setting.
//! - A per-pane memory of the last width gives the first frame its columns.
//! - `scroll_to_item` when the focus moves; `keep_place` when the layout changes.
//! - `Explorer::saved_scroll` / `save_scroll` keep the scroll, as a place in tiles (`place_of`).
//! - Ctrl+wheel: a capture-phase wheel listener, `Explorer::zoom_grid`.
//! - [`keys`] and `glint_model::grid::grid_move`: the keys that move the cursor, and type-ahead.
//! - [`FileGrid`]'s tile handlers: select, range, toggle, open.
//! - [`thumbnail`]: the thumbnails.
//! - [`rename`]: a box in place of the name (F2), following `Tab::renaming`.
//!
//! # Placing it
//!
//! ```ignore
//! let grid = cx.new(|cx| FileGrid::new(pane, window, cx));       // one per pane
//! cx.subscribe(&grid, |this, _, event: &FileGridEvent, cx| match event { ... }).detach();
//! ```
//!
//! Give it the pane's whole body (it has its own "Sort by" header). It is a flex column of `size_full()`. Its root has
//! the `FileList` key context and handles the actions listed on [`FileGrid`].
//!
//! # Marquee, drops, drag out
//!
//! - **Marquee:** a press on the empty part draws a rectangle that selects the tiles it covers
//!   (`glint_model::grid::marquee_hits`, applied with `Explorer::set_selection`), added to the selection with Ctrl, and
//!   scrolls while the pointer is held near the top or bottom of the body.
//! - **Files dropped in** (from File Explorer, the desktop, the other pane): GPUI's own file drops, answered through
//!   [`crate::drops`]. A folder tile takes them into it (not one in an archive, one Windows keeps closed or one in the
//!   Recycle Bin); anywhere else they go into the folder shown, unless that is This PC, search results, an archive or a
//!   closed folder. A drop that would do nothing (the files are already there, or it is one of them) is refused. The
//!   drag's words are "Copy to %1" / "Move to %1" (the Recycle Bin always moves). The folder tile (or the whole grid)
//!   under the pointer is lit. The drop is `Explorer::drop_files`; a link (Alt) copies.
//! - **Dragging out:** [`FileGridEvent::DragStart`]; the dragged tiles are dimmed until the drag is over (the first
//!   pointer move with no button down, or [`FileGrid::end_drag`]).
//! - **Cut** tiles are dimmed from `Explorer::cut_paths`.
//!
//! # Right to left
//!
//! Tiles run from the right in Arabic. Left and Right move to the tile at the left or right *of the screen* (not
//! the next or previous one in reading order): this is kept on purpose, as File Explorer does it in a mirrored
//! window, and the tests pin it.
//!
//! # Not here yet
//!
//! The empty states (a search running, failed or finding nothing, the Gallery, Recent) are `empty.rs`'s. A
//! folder's tile says its size once "Folder sizes" measured it, and "…" while that runs (`Explorer::size_run`).
//! The context menu's content is the workspace's: the grid only emits [`FileGridEvent::ContextMenu`] (from the keyboard at the focused tile's bottom-start corner).

mod ahead;
mod empty;
mod keys;
mod rename;
mod scrub;
mod tile;

pub mod thumbnail;

#[cfg(test)]
mod tests;

use crate::actions::{GridLarger, GridReset, GridSmaller, OpenInNewTab, OpenItem, SelectAll, ShowItemMenu};
use crate::components::file_list::calm::Eased;
use crate::components::file_list::lego;
use crate::components::row_facts::{self, RowFacts};
use crate::explorer::{self, Explorer, ExplorerEvent, Rows, Selection, TabId};
use crate::kit::prelude::*;
use crate::platform::dragdrop::{Answer, DropEffect, Under};
use crate::{drops, i18n, state, t, theme};
use glint_model::columns::DESCENDING;
use glint_model::entries::{FileEntry, Sort, SortKey, is_archive_file, is_archived, is_recycled};
use glint_model::grid::{
    GridLayout, GridTile, Point as ContentPoint, grid_columns, grid_move, keep_place, marquee_hits, place_of,
    tile_layout, top_of, zoom_tiles,
};
use glint_model::num::{nearest_f32, saturating_usize};
use glint_model::paths::{droppable, is_gallery, is_recent, is_recycle_bin};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};
use thumbnail::Thumbnails;

/// How long the keyboard rests on a folder before it is read ahead, as the list waits.
const PREFETCH_AFTER: Duration = Duration::from_millis(80);

/// How far a press on a tile moves, in pixels, before it becomes a drag.
const DRAG_AFTER: f32 = 6.0;

/// Opening more files than this at once asks first.
const OPEN_AT_MOST: usize = 10;

/// How far a marquee's pointer moves, in pixels, before it is drawn.
const MARQUEE_AFTER: f32 = 4.0;

/// Held within this many rems of the body's top or bottom, a marquee scrolls.
const MARQUEE_EDGE: f32 = 1.5;

/// How often a marquee at the edge scrolls.
const MARQUEE_TICK: Duration = Duration::from_millis(30);

thread_local! {
    /// How wide each pane's grid was last, so the next folder's grid has its columns in its first frame.
    static LAST_WIDTH: RefCell<HashMap<usize, f32>> = RefCell::new(HashMap::new());
}

/// Things the grid tells whoever places it. The grid has done its own part (the selection) already.
#[derive(Clone, Debug, PartialEq)]
pub enum FileGridEvent {
    /// A right-click (or the menu key) on a tile: show the item menu for the selection at `position` (window
    /// coordinates). The tile is selected. `shift` was held for the right-click: Windows' own menu at once, as in
    /// File Explorer and the list.
    ContextMenu {
        path: String,
        position: Point<Pixels>,
        shift: bool,
    },
    /// A right-click on the empty part: the folder's own menu.
    BackgroundContextMenu { position: Point<Pixels> },
    /// A press on a tile moved far enough to be a drag: drag these out of the window (or into the other pane).
    /// `from_archive` says they are inside an archive and must be extracted first, and dragged as copies.
    DragStart { paths: Vec<String>, from_archive: bool },
    /// Enter on more than ten files: ask "Open N files?", then `Explorer::open_file` each.
    OpenMany { paths: Vec<String> },
    /// The zoom (Ctrl+wheel, a pinch) went out past the smallest tiles: the folder is shown as the list, with
    /// the item the pointer was over (`anchor`) where it was.
    ZoomOut { anchor: Option<crate::stage::Anchor> },
    /// The zoom has nowhere to go: the tiles are at their biggest. The pane's stage gives a little, to say so.
    Limit { inward: bool },
    /// Contextual file-on-file drop ("File Lego") was dropped onto a target file tile.
    FileLego(glint_model::file_lego::LegoRecipe),
}

impl EventEmitter<FileGridEvent> for FileGrid {}

/// A press on a tile that may turn into a drag, or (on a multi-selection) into a plain click on release.
struct Press {
    at: Point<Pixels>,
    /// Pressing an item of a multi-selection keeps the selection until release, so all of it can be dragged;
    /// released without dragging, the selection narrows to this item.
    narrow_to: Option<String>,
}

/// A marquee being dragged out over the empty part.
struct Marquee {
    /// Where it started: x from the body's left edge, y from the top of the content (scrolled part included).
    start: ContentPoint,
    /// Where the pointer is now, in the window.
    pointer: Point<Pixels>,
    /// What was selected when it began, kept with Ctrl held.
    base: Vec<String>,
    /// Whether the pointer has moved far enough to draw it.
    shown: bool,
    /// How many tiles it covered last, and the first and last of them: nothing is applied when they don't change.
    last: Option<(usize, Option<usize>, Option<usize>)>,
}

/// Where the tiles are, as last drawn: what the marquee, the drops and the keyboard menu need to turn a pointer
/// into a tile and a tile into a corner.
#[derive(Clone, Copy, Debug)]
struct Metrics {
    cols: usize,
    row_height: f32,
    /// The space before the first tile and after the last one in a row.
    pad: f32,
    col_w: f32,
    /// The width the rows are laid out in: the body less the scroll bar's gutter.
    content_w: f32,
    /// The gap around a tile in its cell (`m-0.5`).
    inset: f32,
    /// The window's rem, for the distances that follow the text size.
    rem: f32,
}

/// What the folder shown is, as far as the "Sort by" header's keys go.
#[derive(Clone, Copy)]
struct SortScope {
    place: SortPlace,
    /// The rows are a search's results.
    in_search: bool,
    /// The folder is inside an archive.
    in_archive: bool,
}

/// The special place a tab is on, if it is one.
#[derive(Clone, Copy, PartialEq, Eq)]
enum SortPlace {
    Folder,
    Gallery,
    RecycleBin,
}

impl SortScope {
    fn recycled(self) -> bool {
        self.place == SortPlace::RecycleBin
    }

    fn gallery(self) -> bool {
        self.place == SortPlace::Gallery
    }

    /// Rows come from many folders, or from the Recycle Bin.
    fn located(self) -> bool {
        self.in_search || self.recycled()
    }

    /// Rows read marks (labels, tags, comments) here: in a folder, a search or Recent; not in the Recycle Bin, the
    /// Gallery or an archive.
    fn marked(self) -> bool {
        self.place == SortPlace::Folder && !self.in_archive
    }
}

/// What files dragged over the grid would be dropped into.
#[derive(Clone, Debug, PartialEq)]
enum DropOver {
    /// The folder tile under the pointer.
    Tile(String),
    /// A file tile ready for a File Lego recipe.
    Lego {
        path: String,
        recipe: glint_model::file_lego::LegoRecipe,
    },
    /// The folder the grid shows.
    Pane,
}

struct GridLegoHover {
    path: String,
    name: String,
    recipe: glint_model::file_lego::LegoRecipe,
    started: Instant,
    ready: bool,
    /// Keys the badge's ring for this dwell.
    turn: u64,
    _timer: Task<()>,
}

impl GridLegoHover {
    /// What the pill says now.
    fn words(&self) -> SharedString {
        lego::pill_text(&self.recipe)
    }
}

/// The tiles of one pane's active tab.
///
/// **Actions it handles** (in its `FileList` key context): `OpenItem`, `OpenInNewTab`, `SelectAll`,
/// `GridLarger`, `GridSmaller`, `GridReset` and `ShowItemMenu` (as [`FileGridEvent::ContextMenu`]). Everything
/// else bound in that context (Back, Rename, Delete, Copy…) it leaves to propagate to the workspace.
/// **Keys it handles itself:** the arrows, Page Up/Down, Home and End (Shift extends, Ctrl only moves the
/// cursor), Ctrl+Space, Escape, and type-ahead.
pub struct FileGrid {
    pane: usize,
    explorer: Entity<Explorer>,
    /// Which tiles were selected just now: their fill eases in.
    eased: Eased,
    thumbs: Entity<Thumbnails>,
    focus: FocusHandle,
    scroll: UniformListScrollHandle,
    /// Where the body (below the header) was drawn last frame, shared with the paint callbacks.
    body: Rc<Cell<Bounds<Pixels>>>,
    /// Whether a press is under way (the window-level pointer listeners only do anything then).
    busy: Rc<Cell<bool>>,
    /// A fingerprint of the thumbnails last handed to the service (see `tile::show_thumbnails`).
    shown: Rc<Cell<u64>>,
    /// The layout drawn last, to keep the place when it changes under the scroll position.
    layout: Option<GridLayout>,
    /// Where the tiles were drawn last.
    metrics: Option<Metrics>,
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
    /// And the tiles on their way from their rows, while that lasts.
    morph: Option<crate::stage::Morph>,
    /// The tab and view whose scroll position was restored last.
    placed_for: Option<(TabId, String)>,
    /// The last place saved for it, so it is saved when it changes.
    saved_place: Option<f32>,
    /// The focused item the list was last scrolled to.
    scrolled_to: Option<String>,
    press: Option<Press>,
    /// The pointer rests on a tile: the wait before its item is looked at ahead (`aware::rest_on`).
    resting: Option<Task<()>>,
    /// The keyboard is on a folder: the wait before it is read ahead (Enter is likely next).
    prefetch: Option<Task<()>>,
    /// The tags of the tiles: the dots.
    facts: Entity<RowFacts>,
    /// The tiles the tags were last asked for, so a frame that draws the same ones asks nothing again.
    asked: Rc<RefCell<Option<tile::Asked>>>,
    marquee: Option<Marquee>,
    /// Scrolls the body while a marquee is held at its edge; dropped with the marquee.
    marquee_scroll: Option<Task<()>>,
    /// The items being dragged out of the window, dimmed until it is over.
    dragging: Option<Arc<HashSet<String>>>,
    /// What a drop at the pointer would go into, while files are dragged over the grid.
    drop_over: Option<DropOver>,
    /// File-on-file dwell state while dragging over a non-folder tile.
    lego_hover: Option<GridLegoHover>,
    /// The Ctrl+wheel and pinch zoom's count: a notch is one step; finer wheels add up to it.
    wheel: crate::stage::Notches,
    /// What the folders read ahead hold: their tiles say it.
    peeks: crate::components::file_list::Peeks,
    type_ahead: keys::TypeAhead,
    /// The scrub overlay of the video tile the pointer is on.
    scrub: scrub::ScrubSlot,
    /// The box that renames a tile in place (F2): it follows `Tab::renaming`.
    rename: Option<rename::RenameBox>,
    /// The thumbnails asked for one screenful ahead of the scroll.
    scroll_ahead: ahead::ScrollAhead,
    /// The thumbnail size drawn last, logical pixels.
    thumb: f32,
    /// The "Sort by" bar scrolls sideways when the pane is too narrow for every key, and is brought to the sort in
    /// force when that changes or the bar's width does (the key and the width it was last brought into view at:
    /// the first frame is laid out before the window has its size, where every key may fit).
    sort_bar: ScrollHandle,
    sort_bar_shows: Option<(SortKey, Pixels)>,
    _subscriptions: Vec<Subscription>,
}

impl FileGrid {
    /// A grid for pane `pane` (0 is the left or only pane). Its thumbnails come from the app's thumbnail service
    /// ([`thumbnail::thumbnails`], made on first use).
    pub fn new(pane: usize, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        let explorer = explorer::explorer(cx);
        let thumbs = thumbnail::thumbnails(cx);
        let facts = row_facts::shared(cx);
        let asked: Rc<RefCell<Option<tile::Asked>>> = Rc::default();
        let id = cx.entity_id();
        let forget = asked.clone();
        let mut subscriptions = vec![
            cx.observe(&explorer, |_, _, cx| cx.notify()),
            // A picture arrived, or one was let go of.
            cx.observe(&thumbs, |_, _, cx| cx.notify()),
            // Tags were read (or must be read again): the dots are drawn, and asked for.
            cx.observe(&facts, move |_, _, cx| {
                forget.take();
                cx.notify();
            }),
            // The tile size, the text size.
            cx.observe_global::<state::UiState>(|_, cx| cx.notify()),
            cx.subscribe(&explorer, |this, _, event: &ExplorerEvent, cx| {
                if matches!(event, ExplorerEvent::TabsChanged | ExplorerEvent::PaneFocused) {
                    this.stop_pointer();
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
                    this.asked.take();
                }
            }),
        ];
        let service = thumbs.clone();
        subscriptions.push(cx.on_release(move |_, cx| {
            service.update(cx, |thumbs, cx| thumbs.release(id, cx));
        }));
        Self {
            pane,
            explorer,
            eased: Eased::default(),
            thumbs,
            focus: cx.focus_handle(),
            scroll: UniformListScrollHandle::new(),
            body: Rc::new(Cell::new(Bounds::default())),
            busy: Rc::new(Cell::new(false)),
            shown: Rc::new(Cell::new(0)),
            layout: None,
            metrics: None,
            drawn: None,
            zooming: crate::stage::Stagehand::default(),
            zoom_cue: None,
            zoomed_to: None,
            zooms: 0,
            landing: None,
            morph: None,
            placed_for: None,
            saved_place: None,
            scrolled_to: None,
            scroll_ahead: ahead::ScrollAhead::default(),
            press: None,
            resting: None,
            prefetch: None,
            facts,
            asked,
            marquee: None,
            marquee_scroll: None,
            dragging: None,
            drop_over: None,
            lego_hover: None,
            wheel: crate::stage::Notches::default(),
            peeks: crate::components::file_list::Peeks::default(),
            type_ahead: keys::TypeAhead::default(),
            scrub: scrub::ScrubSlot::default(),
            rename: None,
            thumb: 0.,
            sort_bar: ScrollHandle::new(),
            sort_bar_shows: None,
            _subscriptions: subscriptions,
        }
    }

    /// Where the tile of `path` is drawn, among the tiles drawn last: where a flight into a folder begins and one
    /// out of it ends ([`crate::stage`]). None when it is not among them or is scrolled out of sight.
    pub fn spot_of(&self, path: &str) -> Option<Bounds<Pixels>> {
        let (metrics, rows) = (self.metrics?, self.drawn.as_ref()?);
        let at = rows.row_of(path)?;
        let cols = metrics.cols.max(1);
        let (row, col) = (at / cols, at % cols);
        let body = self.body.get();
        // The tile's start edge, from the body's start edge (its left, or its right in Arabic).
        let along = metrics.pad + nearest_f32(col) * metrics.col_w + metrics.inset;
        let width = (metrics.col_w - 2. * metrics.inset).max(1.);
        let left = if i18n::is_rtl() {
            f32::from(body.origin.x) + metrics.content_w - along - width
        } else {
            f32::from(body.origin.x) + along
        };
        let top = f32::from(body.origin.y) + nearest_f32(row) * metrics.row_height + metrics.inset - self.scroll_top();
        let height = (metrics.row_height - 2. * metrics.inset).max(1.);
        let spot = Bounds::new(point(px(left), px(top)), size(px(width), px(height))).intersect(&body);
        (!spot.is_empty()).then_some(spot)
    }

    /// Where the picture of `path`'s tile is drawn, among the tiles drawn last: on screen or not (a tile further
    /// down is where it would be). Where a row's picture flies from when the grid gives way to the list.
    pub fn picture_of(&self, path: &str) -> Option<Bounds<Pixels>> {
        let (metrics, rows) = (self.metrics?, self.drawn.as_ref()?);
        let at = rows.position_of(path)?;
        let cols = metrics.cols.max(1);
        let (row, col) = (at / cols, at % cols);
        let body = self.body.get();
        let side = self.thumb;
        // The picture is in the middle of its cell, across (from the body's start edge: its right in Arabic).
        let along = metrics.pad + (nearest_f32(col) + 0.5) * metrics.col_w - side / 2.;
        let left = if i18n::is_rtl() {
            f32::from(body.origin.x) + metrics.content_w - along - side
        } else {
            f32::from(body.origin.x) + along
        };
        let top = f32::from(body.origin.y) + nearest_f32(row) * metrics.row_height + tile::picture_top(metrics.rem)
            - self.scroll_top();
        Some(Bounds::new(point(px(left), px(top)), size(px(side), px(side))))
    }

    /// The item the zoom is over, and how far below the tiles' top the pointer is: the tile under `at`, or with
    /// no pointer (or none on a tile) the first tile on screen, which goes at the top. What the list is asked to
    /// show in the same place.
    pub fn anchor_at(&self, at: Option<Point<Pixels>>) -> Option<crate::stage::Anchor> {
        let (metrics, rows) = (self.metrics?, self.drawn.as_ref()?);
        let under = at.and_then(|at| Some((self.tile_at(at, rows.len())?, at)));
        let (index, under) = match under {
            Some((index, at)) => (index, Some(f32::from(at.y - self.body.get().origin.y))),
            // The scroll is not negative and a row's height is above zero: the row's number is whole.
            None => (
                saturating_usize((self.scroll_top() / metrics.row_height.max(1.)).floor()) * metrics.cols.max(1),
                None,
            ),
        };
        Some((rows.get(index)?.path.clone(), under))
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

    /// The grid's focus: give it to the grid when its pane takes the keyboard (`window.focus(&grid.focus_handle(), cx)`).
    pub fn focus_handle(&self) -> &FocusHandle {
        &self.focus
    }

    /// Call when the grid is swapped out (the tab went to the list) but the entity is kept: its thumbnails are let
    /// go of, and asked for again when it is drawn. Dropping the entity does the same.
    pub fn pause(&mut self, cx: &mut Context<Self>) {
        let id = cx.entity_id();
        self.thumbs.update(cx, |thumbs, cx| thumbs.release(id, cx));
        self.scroll_ahead.release(&self.thumbs, cx);
        self.shown.set(0);
        self.drawn = None;
        self.stop_pointer();
        self.dragging = None;
        self.drop_over = None;
        self.lego_hover = None;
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

    // ---- What the explorer holds ------------------------------------------------------------------

    /// The pane's rows and selection, shared (cheap to clone).
    fn snapshot(&self, cx: &App) -> Option<(Rows, Selection)> {
        let tab = self.explorer.read(cx).pane_tab(self.pane)?;
        Some((tab.rows.clone(), tab.selection.clone()))
    }

    /// The row the keyboard is on, or -1.
    fn focus_index(rows: &Rows, selection: &Selection) -> i64 {
        selection
            .focus()
            .and_then(|focus| rows.position_of(focus))
            .and_then(|i| i64::try_from(i).ok())
            .unwrap_or(-1)
    }

    /// The tiles per row and the row's height as last drawn (one tile and 1 px before the first frame).
    fn layout_now(&self) -> GridLayout {
        self.layout.unwrap_or(GridLayout {
            cols: 1,
            row_height: 1.0,
        })
    }

    /// Clicking in a pane makes it the one the keyboard acts on.
    fn activate_pane(&mut self, cx: &mut Context<Self>) {
        if self.explorer.read(cx).active_pane() != self.pane {
            let pane = self.pane;
            self.explorer.update(cx, |explorer, cx| explorer.focus_pane(pane, cx));
        }
    }

    // ---- Mouse ----------------------------------------------------------------------------------------

    /// A press on tile `index`, and the double-click that opens.
    fn tile_down(&mut self, index: usize, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.dragging = None;
        window.focus(&self.focus, cx);
        self.activate_pane(cx);
        let Some((rows, selection)) = self.snapshot(cx) else {
            return;
        };
        let Some(entry) = rows.get(index).cloned() else {
            return;
        };
        let additive = event.modifiers.control || event.modifiers.platform;
        match event.button {
            // Middle-click: the folder (or archive) in a new tab.
            MouseButton::Middle => {
                if (entry.dir || is_archive_file(&entry)) && !is_recycled(&entry) {
                    self.explorer
                        .update(cx, |explorer, cx| explorer.open_in_new_tab(&entry.path, cx));
                }
            }
            // Right-click keeps a selection the item is in, else selects it alone.
            MouseButton::Right => {
                if !selection.contains(&entry.path) {
                    self.explorer
                        .update(cx, |explorer, cx| explorer.select_only(Some(&entry.path), cx));
                }
            }
            MouseButton::Left => {
                let keep =
                    !event.modifiers.shift && !additive && selection.contains(&entry.path) && selection.len() > 1;
                self.explorer.update(cx, |explorer, cx| {
                    // The first click of what may be a double-click reads the folder ahead.
                    if entry.dir {
                        explorer.prefetch_folder(&entry.path, cx);
                    }
                    if event.modifiers.shift {
                        explorer.select_range(&rows, index, additive, cx);
                    } else if additive {
                        explorer.toggle_selected(&entry.path, cx);
                    } else if keep {
                        // The others stay selected until release (so all of them can be dragged); the focus and the
                        // anchor move to this one at once.
                        explorer.set_focus(Some(&entry.path), Some(&entry.path), cx);
                    } else {
                        explorer.select_only(Some(&entry.path), cx);
                    }
                });
                self.press = Some(Press {
                    at: event.position,
                    narrow_to: keep.then(|| entry.path.clone()),
                });
                self.sync_busy();
                if event.click_count == 2 {
                    self.explorer
                        .update(cx, |explorer, cx| explorer.open_entry(&entry, cx).detach());
                }
            }
            MouseButton::Navigate(_) => {}
        }
    }

    /// The button went up on tile `index`: a right-click asks for the menu.
    fn tile_context_menu(&mut self, index: usize, event: &MouseUpEvent, cx: &mut Context<Self>) {
        let Some((rows, _)) = self.snapshot(cx) else {
            return;
        };
        if let Some(entry) = rows.get(index) {
            cx.emit(FileGridEvent::ContextMenu {
                path: entry.path.clone(),
                position: event.position,
                shift: event.modifiers.shift,
            });
        }
    }

    /// Resting on any tile finds out what isn't known about its item (`aware::rest_on`). Hovering a folder tile reads
    /// it ahead; leaving it lets go. A video tile gets its scrub overlay while the pointer is on it, and only then.
    fn tile_hover(&mut self, index: usize, hovered: bool, window: &Window, cx: &mut Context<Self>) {
        let Some((rows, _)) = self.snapshot(cx) else {
            return;
        };
        let Some(entry) = rows.get(index) else {
            return;
        };
        // Resting on a tile finds out what isn't known about its item, so its menu opens knowing it;
        // leaving before the wait is over asks nothing.
        self.resting = if hovered {
            crate::aware::rest_on(entry.clone(), cx)
        } else {
            None
        };
        let path = entry.path.clone();
        if scrub::scrubbable(entry) {
            if hovered {
                let thumb = self.thumb;
                self.scrub.enter(&path, thumb, window.scale_factor(), cx);
                cx.notify();
            } else if self.scrub.leave(&path) {
                cx.notify();
            }
            return;
        }
        // The other files only rest (above): there is nothing to read ahead.
        if !entry.dir {
            return;
        }
        self.explorer.update(cx, |explorer, cx| {
            if hovered {
                explorer.hover_folder(&path, cx);
            } else {
                explorer.leave_folder();
            }
        });
    }

    /// A press on the empty part: without Ctrl or Shift it clears the selection, and dragging draws a marquee that
    /// selects what it covers, added to what was selected with Ctrl.
    fn background_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.dragging = None;
        window.focus(&self.focus, cx);
        self.activate_pane(cx);
        if event.button != MouseButton::Left {
            return;
        }
        if !event.modifiers.control && !event.modifiers.shift {
            self.explorer.update(cx, |explorer, cx| explorer.select_only(None, cx));
        }
        let base = if event.modifiers.control {
            self.snapshot(cx)
                .map(|(_, selection)| selection.iter().map(str::to_string).collect())
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        self.marquee = Some(Marquee {
            start: self.content_point(event.position),
            pointer: event.position,
            base,
            shown: false,
            last: None,
        });
        // Held near the top or bottom, the body scrolls, and what comes into view is covered too.
        self.marquee_scroll = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(MARQUEE_TICK).await;
                if this.update(cx, FileGrid::marquee_scroll_tick).is_err() {
                    break;
                }
            }
        }));
        self.sync_busy();
    }

    /// A window position as a point in the content: x from the body's left edge, y from the content's top.
    fn content_point(&self, at: Point<Pixels>) -> ContentPoint {
        let body = self.body.get();
        ContentPoint {
            x: f32::from(at.x - body.origin.x),
            y: f32::from(at.y - body.origin.y) + self.scroll_top(),
        }
    }

    /// The pointer moved with a marquee under way.
    fn marquee_moved(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        if event.pressed_button != Some(MouseButton::Left) {
            self.stop_pointer();
            cx.notify();
            return;
        }
        let here = self.content_point(event.position);
        let Some(marquee) = &mut self.marquee else {
            return;
        };
        marquee.pointer = event.position;
        // Small movements are a click on the empty part, not a marquee.
        let moved =
            (here.x - marquee.start.x).abs() >= MARQUEE_AFTER || (here.y - marquee.start.y).abs() >= MARQUEE_AFTER;
        if moved {
            marquee.shown = true;
        }
        if marquee.shown {
            self.marquee_apply(cx);
            cx.notify();
        }
    }

    /// Selects what the marquee covers now: the tiles under its rectangle, with what was selected at the start when
    /// Ctrl was held. The first tile it covers is the anchor, the last the focus.
    fn marquee_apply(&mut self, cx: &mut Context<Self>) {
        let (Some(metrics), Some((rows, _))) = (self.metrics, self.snapshot(cx)) else {
            return;
        };
        let Some(marquee) = &self.marquee else {
            return;
        };
        let (a, b) = (marquee.start, self.content_point(marquee.pointer));
        // Tiles run from the right in Arabic: the columns are counted from there.
        let rtl = i18n::is_rtl();
        let mirrored = |p: ContentPoint| ContentPoint {
            x: if rtl { metrics.content_w - p.x } else { p.x },
            y: p.y,
        };
        let hits = marquee_hits(
            mirrored(a),
            mirrored(b),
            rows.len(),
            metrics.row_height,
            metrics.cols,
            metrics.content_w,
            metrics.pad,
        );
        let (first, last) = (hits.first().copied(), hits.last().copied());
        let summary = (hits.len(), first, last);
        if marquee.last == Some(summary) {
            return;
        }
        let mut chosen = marquee.base.clone();
        chosen.extend(hits.iter().filter_map(|&i| rows.get(i)).map(|entry| entry.path.clone()));
        let path_of = |i: Option<usize>| i.and_then(|i| rows.get(i)).map(|entry| entry.path.clone());
        let (anchor, focus) = (path_of(first), path_of(last));
        if let Some(marquee) = &mut self.marquee {
            marquee.last = Some(summary);
        }
        self.explorer.update(cx, |explorer, cx| {
            explorer.set_selection(chosen, anchor.as_deref(), focus.as_deref(), cx);
        });
    }

    /// Every so often while a marquee is held near the top or bottom: scroll that way by half a row.
    fn marquee_scroll_tick(&mut self, cx: &mut Context<Self>) {
        let (Some(metrics), Some(marquee)) = (self.metrics, &self.marquee) else {
            return;
        };
        if !marquee.shown {
            return;
        }
        let body = self.body.get();
        let (top, bottom) = (f32::from(body.origin.y), f32::from(body.origin.y + body.size.height));
        let y = f32::from(marquee.pointer.y);
        let edge = metrics.rem * MARQUEE_EDGE;
        let step = if y < top + edge {
            -1.0
        } else if y > bottom - edge {
            1.0
        } else {
            return;
        };
        let rows = self.snapshot(cx).map_or(0, |(rows, _)| rows.len());
        let content = nearest_f32(rows.div_ceil(metrics.cols.max(1))) * metrics.row_height;
        let most = (content - f32::from(body.size.height)).max(0.0);
        let to = (self.scroll_top() + step * metrics.row_height / 2.0).clamp(0.0, most);
        if (to - self.scroll_top()).abs() > f32::EPSILON {
            self.set_scroll_top(to);
            self.marquee_apply(cx);
            cx.notify();
        }
    }

    /// The pointer moved with a press, a marquee or a drag out under way: far enough, and a press is a drag.
    fn pointer_moved(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        if self.marquee.is_some() {
            self.marquee_moved(event, cx);
            return;
        }
        // The drag out is over once the pointer moves with the button up (nothing moves while Windows has it).
        if self.press.is_none() && self.dragging.is_some() {
            if event.pressed_button.is_none() {
                self.end_drag(cx);
            }
            return;
        }
        let Some(press) = &self.press else {
            self.sync_busy();
            return;
        };
        if event.pressed_button != Some(MouseButton::Left) {
            self.press = None;
            self.sync_busy();
            return;
        }
        let (dx, dy) = (
            f32::from(event.position.x - press.at.x),
            f32::from(event.position.y - press.at.y),
        );
        if dx.hypot(dy) < DRAG_AFTER {
            return;
        }
        self.press = None;
        self.sync_busy();
        let Some((rows, selection)) = self.snapshot(cx) else {
            return;
        };
        let chosen: Vec<&FileEntry> = rows.iter().filter(|entry| selection.contains(&entry.path)).collect();
        // Out of the Recycle Bin, an item would land named as Windows keeps it there: Restore it instead.
        if chosen.is_empty() || chosen.iter().any(|entry| is_recycled(entry)) {
            return;
        }
        let paths: Vec<String> = chosen.iter().map(|entry| entry.path.clone()).collect();
        let from_archive = chosen.iter().any(|entry| is_archived(entry));
        // The dragged items show dim (`dragging`) until the drag is over; out of an archive they are extracted
        // first, so those wait for their copies and aren't dimmed.
        if !from_archive {
            self.dragging = Some(Arc::new(paths.iter().cloned().collect()));
            self.sync_busy();
            cx.notify();
        }
        cx.emit(FileGridEvent::DragStart { paths, from_archive });
    }

    /// A button went up anywhere: a press on a multi-selection that wasn't a drag narrows to its item, and a
    /// marquee ends.
    fn pointer_released(&mut self, event: &MouseUpEvent, cx: &mut Context<Self>) {
        if event.button != MouseButton::Left {
            return;
        }
        if self.marquee.as_ref().is_some_and(|marquee| marquee.shown) {
            self.marquee_apply(cx);
        }
        let narrow = self.press.take().and_then(|press| press.narrow_to);
        let had_marquee = self.marquee.is_some();
        self.marquee = None;
        self.marquee_scroll = None;
        self.sync_busy();
        if had_marquee {
            cx.notify();
        }
        if let Some(path) = narrow {
            self.explorer
                .update(cx, |explorer, cx| explorer.select_only(Some(&path), cx));
        }
    }

    /// Ctrl+wheel over the grid: bigger tiles (wheel up, away from you, as in Explorer) or smaller ones, and out
    /// to the list past the smallest ([`Self::zoom_by`]).
    fn ctrl_wheel(&mut self, event: &ScrollEvent, cx: &mut Context<Self>) {
        self.zoom_by(crate::stage::Notches::of_wheel(&event.delta), event.position, cx);
    }

    /// A touchpad's pinch over the grid: the fingers apart for bigger tiles, as the wheel.
    fn pinched(&mut self, event: &PinchEvent, cx: &mut Context<Self>) {
        self.zoom_by(crate::stage::Notches::of_pinch(event.delta), event.position, cx);
    }

    /// The zoom, by the wheel or a pinch: `delta` in the wheel's measure (above zero for bigger), the pointer at
    /// `at`. It changes how the folder is laid out, never which folder it is: tiles go a size bigger or smaller
    /// a notch, and a notch out past the smallest is the list ([`FileGridEvent::ZoomOut`]), with the item under
    /// the pointer where it was. At the biggest the pane's stage gives a little, once a spin
    /// ([`FileGridEvent::Limit`]).
    fn zoom_by(&mut self, delta: f32, at: Point<Pixels>, cx: &mut Context<Self>) {
        // Tiles move to other rows as they zoom, which would make the rename box anew.
        if self.is_renaming() {
            return;
        }
        let turn = self.wheel.turn(delta, Instant::now());
        if turn.steps == 0 {
            return;
        }
        let size = state::settings(cx).tile_size;
        let inward = turn.steps > 0;
        if zoom_tiles(size.as_str(), turn.steps) != size {
            self.zoom(turn.steps, cx);
        } else if !inward {
            let anchor = self.anchor_at(Some(at));
            cx.emit(FileGridEvent::ZoomOut { anchor });
        } else if !std::mem::replace(&mut self.wheel.said, true) {
            cx.emit(FileGridEvent::Limit { inward });
        }
    }

    fn zoom(&mut self, steps: i64, cx: &mut Context<Self>) {
        self.explorer.update(cx, |_, cx| Explorer::zoom_grid(steps, cx));
    }

    // ---- Keyboard ---------------------------------------------------------------------------------

    /// A key that no binding took: the keys the grid and the list share.
    fn key_down(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        // The rename box has its keys: the arrows and letters typed there move no tile.
        if self.is_renaming() {
            return;
        }
        let keystroke = &event.keystroke;
        let modifiers = keystroke.modifiers;
        let ctrl = modifiers.control || modifiers.platform;
        let Some((rows, selection)) = self.snapshot(cx) else {
            return;
        };

        // The arrows, the pages, Home and End.
        if !modifiers.alt
            && let Some(key) = keys::move_key(&keystroke.key, i18n::is_rtl())
        {
            let layout = self.layout_now();
            let at = Self::focus_index(&rows, &selection);
            let rows_on_screen = (f32::from(self.body.get().size.height) / layout.row_height.max(1.0)).floor();
            // One row of tiles less than the screen holds (at least one).
            let page = saturating_usize(rows_on_screen).saturating_sub(1).max(1);
            if let Some(to) = grid_move(key, at, rows.len(), layout.cols, page) {
                cx.stop_propagation();
                let Some(path) = rows.get(to).map(|entry| entry.path.clone()) else {
                    return;
                };
                // Arrows select; with Shift they extend from the anchor; with Ctrl they only move the cursor.
                if modifiers.shift {
                    self.explorer
                        .update(cx, |explorer, cx| explorer.select_range(&rows, to, ctrl, cx));
                } else if ctrl {
                    // Only the cursor moves; the view follows it when it is drawn.
                    self.explorer
                        .update(cx, |explorer, cx| explorer.set_focus(Some(&path), None, cx));
                } else {
                    self.explorer
                        .update(cx, |explorer, cx| explorer.select_only(Some(&path), cx));
                }
            }
            return;
        }

        match (keystroke.key.as_str(), ctrl, modifiers.alt) {
            // Ctrl+Space: the focused item in or out of the selection.
            ("space", true, false) => {
                if let Some(focus) = selection.focus().map(str::to_string) {
                    cx.stop_propagation();
                    self.explorer
                        .update(cx, |explorer, cx| explorer.toggle_selected(&focus, cx));
                }
            }
            // Escape clears the filter, else the selection.
            ("escape", false, false) => {
                let searching = self
                    .explorer
                    .read(cx)
                    .pane_tab(self.pane)
                    .filter(|tab| tab.find.is_some() || !tab.filter.is_empty())
                    .map(|tab| tab.id);
                if let Some(tab) = searching {
                    cx.stop_propagation();
                    // The filter goes, and a search's results end with it.
                    self.explorer.update(cx, |explorer, cx| explorer.clear_find_in(tab, cx));
                } else if !selection.is_empty() {
                    cx.stop_propagation();
                    self.explorer.update(cx, |explorer, cx| explorer.select_only(None, cx));
                }
            }
            // Type-ahead: jump to the next name starting with what was typed; one letter repeated cycles.
            _ if !ctrl && !modifiers.alt => {
                let typed = keystroke
                    .key_char
                    .as_deref()
                    .filter(|text| text.chars().count() == 1 && *text != " ");
                if let Some(typed) = typed {
                    let at = Self::focus_index(&rows, &selection);
                    if let Some(found) = self.type_ahead.find(typed, Instant::now(), at, &rows) {
                        cx.stop_propagation();
                        if let Some(path) = rows.get(found).map(|entry| entry.path.clone()) {
                            self.explorer
                                .update(cx, |explorer, cx| explorer.select_only(Some(&path), cx));
                        }
                    }
                }
            }
            _ => {}
        }
    }

    /// Enter: open what is selected. One item opens as a click would; several open the files among them (or the first
    /// folder, if there are none), and many ask first.
    fn open_selected(&mut self, cx: &mut Context<Self>) {
        let Some((rows, selection)) = self.snapshot(cx) else {
            return;
        };
        let chosen: Vec<FileEntry> = if selection.len() == 1 {
            selection
                .iter()
                .next()
                .and_then(|path| rows.position_of(path))
                .and_then(|i| rows.get(i).cloned())
                .into_iter()
                .collect()
        } else {
            rows.iter()
                .filter(|entry| selection.contains(&entry.path))
                .cloned()
                .collect()
        };
        if chosen.len() == 1 {
            self.open(&chosen[0], cx);
            return;
        }
        let files: Vec<&FileEntry> = chosen.iter().filter(|entry| !entry.dir).collect();
        if files.is_empty() {
            if let Some(first) = chosen.first() {
                self.open(first, cx);
            }
            return;
        }
        if files.len() > OPEN_AT_MOST {
            cx.emit(FileGridEvent::OpenMany {
                paths: files.iter().map(|entry| entry.path.clone()).collect(),
            });
            return;
        }
        for entry in files {
            self.open(entry, cx);
        }
    }

    fn open(&mut self, entry: &FileEntry, cx: &mut Context<Self>) {
        self.explorer
            .update(cx, |explorer, cx| explorer.open_entry(entry, cx).detach());
    }

    /// Ctrl+Enter: each selected folder (and archive) in a new tab.
    fn open_selected_in_tabs(&mut self, cx: &mut Context<Self>) {
        let Some((rows, selection)) = self.snapshot(cx) else {
            return;
        };
        let paths: Vec<String> = rows
            .iter()
            .filter(|entry| selection.contains(&entry.path))
            .filter(|entry| (entry.dir || is_archive_file(entry)) && !is_recycled(entry))
            .map(|entry| entry.path.clone())
            .collect();
        self.explorer.update(cx, |explorer, cx| {
            for path in paths {
                explorer.open_in_new_tab(&path, cx);
            }
        });
    }

    /// Shift+F10 or the menu key: the menu of what is selected, at the focused tile's bottom-start corner (the
    /// bottom left in English, the bottom right in Arabic), kept inside the body.
    fn keyboard_menu(&mut self, cx: &mut Context<Self>) {
        let Some((rows, selection)) = self.snapshot(cx) else {
            return;
        };
        let Some(at) = usize::try_from(Self::focus_index(&rows, &selection)).ok() else {
            return;
        };
        let (Some(entry), Some(metrics)) = (rows.get(at), self.metrics) else {
            return;
        };
        let cols = metrics.cols.max(1);
        let (row, col) = (at / cols, at % cols);
        let body = self.body.get();
        // The tile's start edge, from the body's start edge (its left, or its right in Arabic).
        let along = metrics.pad + nearest_f32(col) * metrics.col_w + metrics.inset;
        let x = if i18n::is_rtl() {
            f32::from(body.origin.x) + metrics.content_w - along
        } else {
            f32::from(body.origin.x) + along
        };
        let (top, bottom) = (f32::from(body.origin.y), f32::from(body.origin.y + body.size.height));
        let y =
            (top + nearest_f32(row + 1) * metrics.row_height - metrics.inset - self.scroll_top()).clamp(top, bottom);
        cx.emit(FileGridEvent::ContextMenu {
            path: entry.path.clone(),
            position: point(px(x), px(y)),
            shift: false,
        });
    }

    // ---- Drops ------------------------------------------------------------------------------------

    /// The tile under a window position, if the pointer is over one (not between them, not in the gutter).
    fn tile_at(&self, at: Point<Pixels>, count: usize) -> Option<usize> {
        let metrics = self.metrics?;
        let body = self.body.get();
        if !body.contains(&at) || metrics.col_w <= 0.0 || metrics.row_height <= 0.0 {
            return None;
        }
        let point = self.content_point(at);
        let x = if i18n::is_rtl() {
            metrics.content_w - point.x
        } else {
            point.x
        };
        let col = ((x - metrics.pad) / metrics.col_w).floor();
        let row = (point.y / metrics.row_height).floor();
        if !(col >= 0.0 && row >= 0.0 && col < nearest_f32(metrics.cols)) {
            return None;
        }
        // Both are whole and non-negative, and the column is below the column count: the conversions are exact (a row
        // far beyond the rows is cut off by the count below).
        let index = saturating_usize(row)
            .checked_mul(metrics.cols)?
            .checked_add(saturating_usize(col))?;
        (index < count).then_some(index)
    }

    /// What a drop of `dragged` at `at` would go into: the folder tile under the pointer, else the folder shown. `None`
    /// where nothing can be dropped, or where it would do nothing.
    fn drop_under(&self, at: Point<Pixels>, dragged: &[String], cx: &App) -> Option<(String, DropOver)> {
        let explorer = self.explorer.read(cx);
        let tab = explorer.pane_tab(self.pane)?;
        let over = self
            .tile_at(at, tab.rows.len())
            .and_then(|i| tab.rows.get(i))
            .and_then(drop_folder);
        let (dest, over) = match over {
            Some(path) => (path.to_string(), DropOver::Tile(path.to_string())),
            // Nothing can be dropped into an archive (it is read-only), into a folder Windows keeps closed, or
            // into This PC, a search's results, the Gallery or Recent, which are no folder.
            None if !tab.is_this_pc()
                && tab.find.is_none()
                && tab.archive().is_none()
                && !tab.is_closed()
                && !is_gallery(&tab.path)
                && !is_recent(&tab.path) =>
            {
                (tab.path.clone(), DropOver::Pane)
            }
            None => return None,
        };
        // Where they all are already, or into one of them: nothing to do there.
        let nothing = !dragged.is_empty() && !is_recycle_bin(&dest) && droppable(dragged, &dest).is_empty();
        (!nothing).then_some((dest, over))
    }

    /// The words on the drag's picture for a drop into `dest`, and whether it always moves.
    fn drop_words(&self, dest: &str, cx: &App) -> Under {
        // The fixed names ("This PC", "Recycle Bin"...) are translated; a folder's name is as it is.
        drops::into_folder(self.explorer.read(cx).tab_name(dest), is_recycle_bin(dest))
    }

    /// The file tile under the pointer that a File Lego recipe for `dragged` may be armed on: once the pointer has
    /// dwelt on it long enough, the recipe is ready, and this is it with the tile's path and name.
    fn lego_under(
        &mut self,
        position: Point<Pixels>,
        dragged: &[String],
        cx: &mut Context<Self>,
    ) -> Option<(String, String, glint_model::file_lego::LegoRecipe)> {
        let hovered_file = {
            let explorer = self.explorer.read(cx);
            explorer.pane_tab(self.pane).and_then(|tab| {
                self.tile_at(position, tab.rows.len())
                    .and_then(|i| tab.rows.get(i))
                    .filter(|e| !e.dir)
                    .cloned()
            })
        };
        let recipe = hovered_file
            .as_ref()
            .and_then(|entry| glint_model::file_lego::classify_drop(dragged, &entry.path, false));
        let (Some(entry), Some(recipe)) = (hovered_file, recipe) else {
            self.lego_hover = None;
            return None;
        };
        let now = cx.background_executor().now();
        let same = self
            .lego_hover
            .as_ref()
            .is_some_and(|h| h.path.eq_ignore_ascii_case(&entry.path));
        if !same {
            self.start_lego_hover(&entry, recipe, now, cx);
            return None;
        }
        let mut active_lego = None;
        let mut armed_now = false;
        if let Some(hover) = self.lego_hover.as_mut() {
            hover.recipe = recipe;
            if !hover.ready && now.saturating_duration_since(hover.started) >= lego::DWELL {
                hover.ready = true;
                armed_now = true;
            }
            if hover.ready {
                active_lego = Some((hover.path.clone(), hover.name.clone(), hover.recipe.clone()));
            }
        }
        if armed_now {
            lego::snap(cx);
        }
        active_lego
    }

    /// The pointer has come onto a file tile that takes `recipe`: the ring starts filling, and the recipe arms when
    /// the pointer has dwelt.
    fn start_lego_hover(
        &mut self,
        entry: &FileEntry,
        recipe: glint_model::file_lego::LegoRecipe,
        now: Instant,
        cx: &mut Context<Self>,
    ) {
        let timer_path = entry.path.clone();
        let timer = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(lego::DWELL).await;
            let _ = this.update(cx, |this, cx| {
                let Some(hover) = this.lego_hover.as_mut() else {
                    return;
                };
                if !hover.path.eq_ignore_ascii_case(&timer_path) || hover.ready {
                    return;
                }
                hover.ready = true;
                let words = hover.words().to_string();
                drops::answer(
                    cx,
                    Answer::Accept(Under {
                        name: hover.name.clone(),
                        copy: words.clone(),
                        moves: words,
                        always_move: false,
                    }),
                );
                this.drop_over = Some(DropOver::Lego {
                    path: hover.path.clone(),
                    recipe: hover.recipe.clone(),
                });
                // The ring is full as the recipe arms: the cue is felt now.
                lego::snap(cx);
                cx.notify();
            });
        });
        self.lego_hover = Some(GridLegoHover {
            path: entry.path.clone(),
            name: entry.name.clone(),
            recipe,
            started: now,
            ready: false,
            turn: lego::next_turn(),
            _timer: timer,
        });
        // The ring starts filling now.
        cx.notify();
    }

    /// Files dragged over the grid moved (every grid hears every move): answer what a drop at the pointer would
    /// do, and light the place it would go.
    fn files_over(&mut self, event: &DragMoveEvent<ExternalPaths>, cx: &mut Context<Self>) {
        if !event.bounds.contains(&event.event.position) {
            self.lego_hover = None;
            if self.drop_over.take().is_some() {
                cx.notify();
            }
            return;
        }
        let dragged = event
            .dragged_item()
            .downcast_ref::<ExternalPaths>()
            .map(drops::paths)
            .unwrap_or_default();

        // File Lego first: a file's tile may take what is dragged, once the pointer has dwelt on it.
        let active_lego = self.lego_under(event.event.position, &dragged, cx);

        if let Some((path, name, recipe)) = active_lego {
            let words = lego::pill_text(&recipe).to_string();
            drops::answer(
                cx,
                Answer::Accept(Under {
                    name,
                    copy: words.clone(),
                    moves: words,
                    always_move: false,
                }),
            );
            let over = Some(DropOver::Lego { path, recipe });
            if self.drop_over != over {
                self.drop_over = over;
                cx.notify();
            }
            return;
        }

        let target = self.drop_under(event.event.position, &dragged, cx);
        if let Some((dest, _)) = &target {
            drops::answer(cx, Answer::Accept(self.drop_words(dest, cx)));
        }
        let over = target.map(|(_, over)| over);
        if self.drop_over != over {
            self.drop_over = over;
            cx.notify();
        }
    }

    /// Files were dropped at `at`: executes a ready File Lego recipe if hovering a matching file
    /// tile, or copies/moves into the folder under the pointer.
    fn files_dropped(&mut self, drop: &ExternalPaths, at: Point<Pixels>, cx: &mut Context<Self>) {
        let lego = match self.drop_over.take() {
            Some(DropOver::Lego { path, .. }) => Some(path),
            _ => None,
        };
        self.lego_hover = None;
        cx.notify();
        if drops::effect(cx) == DropEffect::None {
            return;
        }
        let paths = drops::paths(drop);
        if let Some(lego_path) = lego {
            let entry = {
                let explorer = self.explorer.read(cx);
                explorer
                    .pane_tab(self.pane)
                    .and_then(|tab| self.tile_at(at, tab.rows.len()).and_then(|i| tab.rows.get(i)).cloned())
            };
            if let Some(entry) = entry
                && entry.path.eq_ignore_ascii_case(&lego_path)
                && let Some(fresh) = glint_model::file_lego::classify_drop(&paths, &entry.path, entry.dir)
            {
                cx.emit(FileGridEvent::FileLego(fresh));
                return;
            }
        }
        let Some((dest, _)) = self.drop_under(at, &paths, cx) else {
            return;
        };
        let moves = drops::effect(cx) == DropEffect::Move;
        self.explorer
            .update(cx, |_, cx| Explorer::drop_files(paths, &dest, moves, cx).detach());
    }

    // ---- Scrolling --------------------------------------------------------------------------------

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

    fn scroll_to_row(&self, row: usize) {
        self.scroll.scroll_to_item(row, ScrollStrategy::Nearest);
    }

    // ---- Drawing ----------------------------------------------------------------------------------

    /// The keys the "Sort by" header offers, in order, with their words.
    fn sort_keys(scope: SortScope) -> Vec<(SortKey, SharedString)> {
        let date = match scope.place {
            SortPlace::RecycleBin => t!("Date deleted"),
            SortPlace::Gallery => t!("Date"),
            SortPlace::Folder => t!("Date modified"),
        };
        let mut columns: Vec<(SortKey, SharedString)> = vec![(SortKey::Name, t!("Name")), (SortKey::Modified, date)];
        if !scope.gallery() {
            columns.push((SortKey::Taken, t!("Date taken")));
        }
        if !scope.located() {
            columns.push((SortKey::Type, t!("Type")));
        }
        // The marks' sorts, as the list's header words them; not where rows read no marks.
        if scope.marked() {
            columns.extend([
                (SortKey::Label, t!("Label")),
                (SortKey::Tags, t!("Tags")),
                (SortKey::Comment, t!("Comment")),
            ]);
        }
        columns.push((SortKey::Size, t!("Size")));
        columns
    }

    /// The "Sort by" header (`Header`): the sort in force, and a click sorts by that. In a pane too narrow for every
    /// key it scrolls sideways (the wheel moves it), and the sort in force is brought into view when it changes.
    fn header(&mut self, sort: Sort, scope: SortScope, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        let columns = Self::sort_keys(scope);
        let shows = (sort.key, self.sort_bar.bounds().size.width);
        if self.sort_bar_shows != Some(shows) {
            self.sort_bar_shows = Some(shows);
            // Child 0 is the "Sort by" words. Nothing moves when the key is in view already.
            if let Some(at) = columns.iter().position(|(key, _)| *key == sort.key) {
                self.sort_bar.scroll_to_item(at + 1);
            }
        }

        row_start()
            .id("file-grid-header")
            .role(Role::Toolbar)
            .aria_label(t!("Sort by"))
            .test_support()
            .flex_none()
            .h(space(8.))
            .px(space(3.))
            .gap(space(4.))
            .overflow_x_scroll()
            .track_scroll(&self.sort_bar)
            .border_b_1()
            .border_color(t.border)
            .text_size(theme::size::XS)
            .font_weight(FontWeight::MEDIUM)
            .text_color(t.muted_foreground)
            .child(div().flex_none().child(t!("Sort by")))
            .children(columns.into_iter().enumerate().map(|(n, (key, label))| {
                let active = sort.key == key;
                let arrow = if sort.desc {
                    IconName::ChevronDown
                } else {
                    IconName::ChevronUp
                };
                Button::new(("file-grid-sort", n))
                    .ghost()
                    .xsmall()
                    .selected(active)
                    .label(label.clone())
                    .tooltip(t!("Sort by {name}", name = label.to_lowercase()))
                    .when(active, |button| button.child(icon(arrow).size_3p5()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let desc = if sort.key == key {
                            !sort.desc
                        } else {
                            DESCENDING.contains(&key)
                        };
                        this.explorer
                            .update(cx, |explorer, cx| explorer.set_sort(Sort { key, desc }, cx));
                    }))
            }))
    }
}

/// A folder that files dragged in can be dropped on: not one in an archive (read-only), nor one Windows keeps
/// closed, nor one in the Recycle Bin. The list's own.
use crate::components::file_list::drop_path as drop_folder;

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
    flashed: Arc<HashSet<String>>,
    cut: Arc<HashSet<String>>,
    /// Where the tab was scrolled to when it was last left.
    saved: f32,
    sizes: Option<Arc<HashMap<String, u64>>>,
    /// The sizes are being measured now.
    measuring: bool,
    diffs: Option<Arc<explorer::Comparison>>,
    renaming: Option<String>,
    /// Why there is nothing to show, when there is nothing.
    empty: Option<empty::Empty>,
}

impl PaneView {
    /// What the tab's scroll position and layout are kept under.
    fn grid_key(&self) -> String {
        format!("{}:grid", self.view_key)
    }
}

/// How one frame lays the tiles out: the window's measures, the tile, and the columns the width holds.
struct Measured {
    rem: f32,
    scale: f32,
    tile: GridTile,
    width: f32,
    /// The scroll bar's gutter at the end of the list.
    gutter: f32,
    cols: usize,
    col_w: f32,
    layout: GridLayout,
    line_count: usize,
    body_height: f32,
}

impl Measured {
    /// `top`, kept inside the content (when the body has been measured).
    fn wanted_top(&self, top: f32) -> f32 {
        let most = (nearest_f32(self.line_count) * self.layout.row_height - self.body_height).max(0.0);
        top.clamp(0.0, if self.body_height > 0.0 { most } else { f32::MAX })
    }
}

impl Render for FileGrid {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _span = crate::perf::span("file grid");
        let tokens = theme::tokens(cx).clone();
        let Some(mut pane) = self.pane_view(cx) else {
            return div().size_full().into_any_element();
        };
        if let Some(empty::Empty::Recent { off }) = &mut pane.empty {
            *off = crate::components::file_list::asks::recent_is_off(cx);
        }
        // The rename box follows the tab's `renaming`: the item it names, as the grid has it.
        let find_renamed = |path: &str| {
            let entry = pane.rows.iter().find(|entry| entry.path == path)?;
            Some((entry.path.clone(), entry.name.clone(), entry.dir))
        };
        self.sync_rename(pane.renaming.as_deref(), find_renamed, window, cx);

        let measured = self.measure(&pane, window, cx);
        self.keep_scroll(&pane, &measured, cx);
        self.follow_focus(&pane, &measured, cx);
        self.track_scroll(&pane, &measured, cx);

        // Files dragged over the grid light the folder tile they would go into, or the whole grid; a drag that has
        // ended (or left the window) lights nothing, whatever was last seen.
        let drop_over = self.drop_over.clone().filter(|_| cx.has_active_drag());
        let (sort, scope, empty) = (pane.sort, pane.scope, pane.empty.take());
        let frame = self.frame(pane, &measured, drop_over.as_ref(), &tokens, window, cx);
        let body = self.body(&frame, scope, empty, &measured, &tokens, cx);

        col()
            .id(("file-grid-pane", self.pane))
            .relative()
            .key_context("FileList")
            .track_focus(&self.focus)
            .size_full()
            .min_h_0()
            .items_stretch()
            // No fill of its own: it lies on the sheet, as the list does (a fill here would be a patch on it, with
            // the window's light cut off at its edge).
            .on_key_down(cx.listener(FileGrid::key_down))
            .on_action(cx.listener(|this, _: &OpenItem, _, cx| this.open_selected(cx)))
            .on_action(cx.listener(|this, _: &OpenInNewTab, _, cx| this.open_selected_in_tabs(cx)))
            .on_action(cx.listener(|this, _: &SelectAll, _, cx| {
                if let Some((rows, _)) = this.snapshot(cx) {
                    this.explorer.update(cx, |explorer, cx| explorer.select_all(&rows, cx));
                }
            }))
            .on_action(cx.listener(|this, _: &GridLarger, _, cx| this.zoom(1, cx)))
            .on_action(cx.listener(|this, _: &GridSmaller, _, cx| this.zoom(-1, cx)))
            .on_action(cx.listener(|this, _: &GridReset, _, cx| this.zoom(0, cx)))
            .on_action(cx.listener(|this, _: &ShowItemMenu, _, cx| this.keyboard_menu(cx)))
            // Files dropped in (from File Explorer, the desktop, the other pane): every grid hears every move and
            // answers when the pointer is over it.
            .on_drag_move(cx.listener(|this, event: &DragMoveEvent<ExternalPaths>, _, cx| this.files_over(event, cx)))
            .on_drop(cx.listener(|this, drop: &ExternalPaths, window, cx| {
                this.files_dropped(drop, window.mouse_position(), cx);
            }))
            .child(self.header(sort, scope, cx))
            .child(body)
            .children((drop_over == Some(DropOver::Pane) && !scope.in_search).then(|| {
                // `bg-primary/5 outline-2 outline-dashed outline-primary/60`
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

impl FileGrid {
    /// What the pane's active tab holds, or `None` when the pane has no tab.
    fn pane_view(&self, cx: &App) -> Option<PaneView> {
        let explorer = self.explorer.read(cx);
        let tab = explorer.pane_tab(self.pane)?;
        let view_key = tab.view_key();
        let recycled = tab.is_recycle_bin();
        let gallery = is_gallery(&tab.path);
        let search = tab.find.is_some();
        let scope = SortScope {
            place: if recycled {
                SortPlace::RecycleBin
            } else if gallery {
                SortPlace::Gallery
            } else {
                SortPlace::Folder
            },
            in_search: search,
            in_archive: tab.archive().is_some(),
        };
        // The sizes "Folder sizes" measured for this folder (a search's results come from many folders).
        let run = explorer.size_run(&tab.path).filter(|_| !search);
        // How the items differ from the other pane's (search results have none).
        let diffs = explorer.comparison_of(tab.id).filter(|_| !search);
        let diff_same = diffs
            .as_ref()
            .filter(|_| explorer.dual_view.diff_only)
            .map_or(0, |diffs| diffs.same);
        // A search speaks for itself; a plain folder, the Gallery and Recent by what the listing holds.
        let place = if gallery {
            empty::Place::Gallery
        } else if is_recent(&tab.path) {
            empty::Place::Recent
        } else {
            empty::Place::Plain
        };
        let empty = match &tab.find {
            Some(find) => {
                let run = empty::Search {
                    query: find.query.clone(),
                    scope: find.scope.clone(),
                    running: find.running,
                    error: find.error.clone(),
                    skipped: find.skipped.clone(),
                };
                empty::Empty::of_search(&run, tab.rows.is_empty(), state::settings(cx).show_hidden)
            }
            None => (tab.rows.is_empty() && tab.listing.is_some()).then(|| {
                let listed = tab.entries().len();
                empty::Empty::of(&tab.filter, recycled, listed, scope.in_archive, diff_same, place)
            }),
        };
        Some(PaneView {
            tab_id: tab.id,
            rows: tab.rows.clone(),
            selection: tab.selection.clone(),
            sort: tab.sort,
            lane: tab.id.to_string(),
            scope,
            searched: tab.find.as_ref().map(|find| find.scope.clone()).unwrap_or_default(),
            inactive: explorer.is_dual() && explorer.active_pane() != self.pane,
            flashed: explorer.flashed().clone(),
            cut: explorer.cut_paths().clone(),
            saved: explorer.saved_scroll(tab.id, &format!("{view_key}:grid")),
            sizes: run.map(|run| run.sizes.clone()),
            measuring: run.is_some_and(|run| run.running),
            diffs,
            renaming: tab.renaming.clone(),
            empty,
            view_key,
        })
    }

    /// The layout of this frame: tiles from the tile-size setting and the text size, as many to a row as the width
    /// holds.
    fn measure(&mut self, pane: &PaneView, window: &Window, cx: &App) -> Measured {
        let scale = window.scale_factor();
        let rem = f32::from(window.rem_size());
        let tile_size = state::settings(cx).tile_size;
        let tile = tile_layout(rem, tile_size.as_str());
        // Another size than the one drawn last, in the same folder: the tiles zoom to it about the pointer (the old
        // size grows, or shrinks, into the new one) instead of jumping.
        let same_place = self.placed_for.as_ref() == Some(&(pane.tab_id, pane.grid_key()));
        if let Some(was) = self
            .zoomed_to
            .replace(tile_size)
            .filter(|was| *was != tile_size && same_place)
        {
            self.zooms += 1;
            self.zoom_cue = Some(crate::stage::Cue {
                serial: self.zooms,
                plan: crate::stage::Plan::Resize {
                    ratio: tile.width / tile_layout(rem, was.as_str()).width.max(1.),
                    pivot: Some(window.mouse_position()),
                },
            });
        }
        self.thumb = tile.thumb;
        let body = self.body.get();
        let measured_width = f32::from(body.size.width);
        let width = if measured_width > 0.0 {
            LAST_WIDTH.with(|last| last.borrow_mut().insert(self.pane, measured_width));
            measured_width
        } else {
            LAST_WIDTH
                .with(|last| last.borrow().get(&self.pane).copied())
                .unwrap_or_else(|| f32::from(window.viewport_size().width))
        };
        // The scroll bar sits over a gutter at the end of the list, so the tiles never run under it.
        let gutter = rem * 0.75;
        let inner = (width - gutter - 2.0 * tile.pad).max(0.0);
        let cols = grid_columns(inner, tile.width);
        Measured {
            rem,
            scale,
            tile,
            width,
            gutter,
            cols,
            col_w: inner / nearest_f32(cols),
            layout: GridLayout {
                cols,
                row_height: tile.height,
            },
            line_count: pane.rows.len().div_ceil(cols),
            body_height: f32::from(body.size.height),
        }
    }

    /// Scroll position: restored for a folder just opened; kept (around the focused tile) when the layout changes
    /// under it (a zoom, a resize).
    fn keep_scroll(&mut self, pane: &PaneView, m: &Measured, cx: &mut Context<Self>) {
        let place_key = (pane.tab_id, pane.grid_key());
        if self.placed_for.as_ref() != Some(&place_key) {
            self.placed_for = Some(place_key);
            self.type_ahead.reset();
            self.scrolled_to = None;
            self.shown.set(0);
            self.set_scroll_top(if pane.saved > 0.0 {
                m.wanted_top(top_of(pane.saved, m.layout))
            } else {
                0.0
            });
            self.saved_place = Some(pane.saved);
            let (thumbs, scope_key) = (self.thumbs.clone(), pane.grid_key());
            // The tab's folder changed: what it waited for is dropped, and the burst is timed from here.
            thumbs.update(cx, |thumbs, cx| {
                thumbs.forget_lane(&pane.lane, cx);
                thumbs.time(&pane.lane, &scope_key, cx);
            });
        } else if let Some(was) = self.layout.filter(|was| *was != m.layout) {
            // Looking the focused item up is a scan of the rows, so it is done only when it is needed.
            let focus_row = Self::focus_index(&pane.rows, &pane.selection);
            let next = keep_place(was, m.layout, self.scroll_top(), m.body_height, m.line_count, focus_row);
            self.set_scroll_top(next);
        }
        self.layout = Some(m.layout);
        self.drawn = Some(pane.rows.clone());
        self.metrics = Some(Metrics {
            cols: m.cols,
            row_height: m.layout.row_height,
            pad: m.tile.pad,
            col_w: m.col_w,
            content_w: (m.width - m.gutter).max(0.0),
            inset: m.rem * 0.125,
            rem: m.rem,
        });
    }

    /// The focused item stays in view as the keyboard moves it.
    fn follow_focus(&mut self, pane: &PaneView, m: &Measured, cx: &mut Context<Self>) {
        let focus = pane.selection.focus().map(str::to_string);
        // The list gave way to the grid. Where the grid was left already shows the item the zoom was over: it
        // stays there, so going to the list and back comes back to the same place. Otherwise that item's row
        // goes under the pointer, where the list had it (the first one the list showed, with no pointer: to the
        // top), as near as the grid's ends allow.
        if let Some((path, under)) = self.landing.take()
            && let Some(at) = pane.rows.position_of(&path)
        {
            let row_top = nearest_f32(at / m.cols) * m.layout.row_height;
            let shown_at = row_top - self.scroll_top();
            if shown_at < 0.0 || shown_at + m.layout.row_height > m.body_height {
                let top = under.map_or(row_top, |y| row_top + m.layout.row_height / 2.0 - y);
                self.set_scroll_top(m.wanted_top(top));
            }
            // The zoom keeps what the pointer is on in view, not what the keyboard is on.
            if under.is_some() {
                self.scrolled_to.clone_from(&focus);
            }
        }
        if focus != self.scrolled_to {
            if let Ok(row) = usize::try_from(Self::focus_index(&pane.rows, &pane.selection)) {
                self.scroll_to_row(row / m.cols);
            }
            self.scrolled_to.clone_from(&focus);
            // The arrow keys landing on a folder read it ahead: Enter is likely next.
            self.prefetch = focus
                .as_deref()
                .and_then(|path| pane.rows.position_of(path))
                .and_then(|at| pane.rows.get(at))
                .filter(|entry| entry.dir)
                .map(|entry| entry.path.clone())
                .map(|path| {
                    cx.spawn(async move |this, cx| {
                        cx.background_executor().timer(PREFETCH_AFTER).await;
                        this.update(cx, |this, cx| {
                            this.explorer
                                .update(cx, |explorer, cx| explorer.prefetch_folder(&path, cx));
                        })
                        .ok();
                    })
                });
        }
    }

    /// Where the scroll is heading, one screenful of thumbnails is asked for ahead of it; and the place is
    /// remembered for the next visit.
    fn track_scroll(&mut self, pane: &PaneView, m: &Measured, cx: &mut Context<Self>) {
        let scroll_top = self.scroll_top();
        self.scroll_ahead.follow(
            &self.thumbs,
            ahead::Scrolled {
                lane: &pane.lane,
                context: ahead::context_of(
                    &pane.lane,
                    &pane.view_key,
                    pane.rows.len(),
                    m.cols,
                    m.tile.thumb,
                    m.scale,
                ),
                rows: &pane.rows,
                layout: m.layout,
                top: scroll_top,
                body_height: m.body_height,
                css_box: m.tile.thumb,
                scale: m.scale,
            },
            cx,
        );

        let place = place_of(self.scroll_top(), m.layout);
        if self.saved_place != Some(place) {
            self.saved_place = Some(place);
            self.explorer.update(cx, |explorer, _| {
                explorer.save_scroll(pane.tab_id, &pane.grid_key(), place);
            });
        }
    }

    /// Everything the visible tiles need, gathered for this frame.
    fn frame(
        &mut self,
        pane: PaneView,
        m: &Measured,
        drop_over: Option<&DropOver>,
        tokens: &theme::Tokens,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Rc<tile::Frame> {
        let (fresh, fresh_turn) = self.eased.read(pane.tab_id, &pane.selection, cx);
        let peeks = self.peeks.read(self.explorer.read(cx));
        // The tiles on their way from the list's rows: drawn again each frame until they are in.
        let morph = self.morph.take().and_then(|morph| {
            let along = morph.progress(cx.background_executor().now())?;
            Some((morph, along))
        });
        if let Some((flying, _)) = &morph {
            self.morph = Some(flying.clone());
            window.request_animation_frame();
        }
        Rc::new(tile::Frame {
            morph,
            rem: m.rem,
            peeks,
            focus: pane.selection.focus().map(str::to_string),
            rows: pane.rows,
            selection: pane.selection,
            fresh,
            fresh_turn,
            inactive: pane.inactive,
            flashed: pane.flashed,
            cut: pane.cut,
            dragging: self.dragging.clone(),
            drop_tile: match drop_over {
                Some(DropOver::Tile(path) | DropOver::Lego { path, .. }) => Some(path.clone()),
                _ => None,
            },
            drop_pill: match drop_over {
                Some(DropOver::Lego { path, recipe }) => Some((path.clone(), lego::pill_text(recipe).to_string())),
                _ => None,
            },
            lego_arming: self
                .lego_hover
                .as_ref()
                .filter(|hover| !hover.ready && cx.has_active_drag())
                .map(|hover| (hover.path.clone(), hover.turn)),
            tile: m.tile,
            cols: m.cols,
            lines: m.line_count,
            col_w: m.col_w,
            place: pane.scope,
            sizes: pane.sizes,
            measuring: pane.measuring,
            diffs: pane.diffs,
            scope: pane.searched,
            lane: pane.lane,
            scale: m.scale,
            tokens: tokens.clone(),
            thumbs: self.thumbs.clone(),
            facts: self.facts.clone(),
            facts_key: pane.view_key,
            asked: self.asked.clone(),
            viewer: cx.entity_id(),
            shown: self.shown.clone(),
            arriving: Cell::new(false),
            scrub: self.scrub.current(),
            on_down: handler(cx, |this, (i, event): &(usize, MouseDownEvent), window, cx| {
                this.tile_down(*i, event, window, cx);
            }),
            on_right_up: handler(cx, |this, (i, event): &(usize, MouseUpEvent), _, cx| {
                this.tile_context_menu(*i, event, cx);
            }),
            on_hover: handler(cx, |this, (i, hovered): &(usize, bool), window, cx| {
                this.tile_hover(*i, *hovered, window, cx);
            }),
            rename: self.rename_view(cx),
        })
    }

    /// The tiles, and over them what a folder with none says, the marquee and the pointer taps.
    fn body(
        &self,
        frame: &Rc<tile::Frame>,
        scope: SortScope,
        empty: Option<empty::Empty>,
        m: &Measured,
        tokens: &theme::Tokens,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let list = uniform_list("file-grid-rows", m.line_count, {
            let frame = frame.clone();
            move |range, window, cx| tile::rows_in(&frame, range, window, cx)
        })
        .track_scroll(&self.scroll)
        .size_full()
        .pr(px(m.gutter));
        // How a folder's tiles arrive is the pane's stage's to say (`crate::stage`): into a folder, out of one. A
        // change of their size is the grid's own: only the tiles zoom, under a header that stays.
        let list = crate::stage::stage(&self.zooming, self.zoom_cue.clone(), div().size_full().child(list));

        let name = if scope.in_search {
            t!("Search results")
        } else if scope.recycled() {
            t!("Recycle Bin")
        } else {
            t!("Files")
        };
        div()
            .id("file-grid-body")
            .test_support()
            .relative()
            .flex_1()
            .min_h_0()
            .child(
                div()
                    .id("file-grid")
                    .role(Role::ListBox)
                    .aria_label(name)
                    .test_support()
                    .size_full()
                    .on_mouse_down(MouseButton::Left, cx.listener(FileGrid::background_down))
                    .on_mouse_down(MouseButton::Right, cx.listener(FileGrid::background_down))
                    .on_mouse_up(
                        MouseButton::Right,
                        cx.listener(|_, event: &MouseUpEvent, _, cx| {
                            cx.emit(FileGridEvent::BackgroundContextMenu {
                                position: event.position,
                            });
                        }),
                    )
                    .child(list),
            )
            .vertical_scrollbar(&self.scroll)
            .children(empty.map(|empty| {
                let tab = self.explorer.read(cx).pane_tab_id(self.pane);
                div().absolute().inset_0().child(empty::view(&empty, tab, cx))
            }))
            .children(self.marquee_rect(tokens))
            .child(self.taps(m.width, m.body_height, cx))
    }
}

impl FileGrid {
    /// The marquee being dragged, as a rectangle over the body (clipped to it): from where it started in the
    /// content, so it stays with the tiles as the body scrolls, to the pointer.
    fn marquee_rect(&self, tokens: &theme::Tokens) -> Option<impl IntoElement> {
        let marquee = self.marquee.as_ref().filter(|marquee| marquee.shown)?;
        let body = self.body.get();
        let (width, height) = (f32::from(body.size.width), f32::from(body.size.height));
        let end = self.content_point(marquee.pointer);
        let (left, right) = (marquee.start.x.min(end.x), marquee.start.x.max(end.x));
        let top = marquee.start.y.min(end.y) - self.scroll_top();
        let bottom = marquee.start.y.max(end.y) - self.scroll_top();
        // Kept to the body, so it neither draws over the header nor grows past the window.
        let (left, right) = (left.clamp(0.0, width), right.clamp(0.0, width));
        let (top, bottom) = (top.clamp(0.0, height), bottom.clamp(0.0, height));
        // `border border-primary/80 bg-primary/15 rounded-[4px]`, a faint ring around.
        let mark = div()
            .id("file-grid-marquee")
            .test_support()
            .absolute()
            .left(px(left))
            .top(px(top))
            .w(px(right - left))
            .h(px(bottom - top))
            .rounded(theme::size::RADIUS_SM)
            .border_1()
            .border_color(tokens.primary.opacity(0.8))
            .bg(tokens.primary.opacity(0.15));
        Some(div().absolute().inset_0().overflow_hidden().child(mark))
    }

    /// An invisible element over the body that measures it and listens to the window's pointer: the width and
    /// height for the layout, the Ctrl+wheel (which must be taken before the list scrolls with it), and the
    /// button going up anywhere after a press.
    fn taps(&self, drawn_width: f32, drawn_height: f32, cx: &mut Context<Self>) -> impl IntoElement {
        let view = cx.entity().downgrade();
        let body = self.body.clone();
        let busy = self.busy.clone();
        canvas(
            |bounds, _, _| bounds,
            move |bounds, _, window, cx| {
                let was = body.replace(bounds);
                let size_changed = (f32::from(bounds.size.width) - drawn_width).abs() > 0.5
                    || (f32::from(bounds.size.height) - drawn_height).abs() > 0.5;
                if size_changed || was.origin != bounds.origin {
                    // The grid was laid out for another size: draw it again for this one.
                    let view = view.clone();
                    window.defer(cx, move |_, cx| {
                        view.update(cx, |_, cx| cx.notify()).ok();
                    });
                }
                let moved = view.clone();
                let moving = busy.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                    if phase == DispatchPhase::Bubble && moving.get() {
                        moved.update(cx, |this, cx| this.pointer_moved(event, cx)).ok();
                    }
                });
                let released = view.clone();
                let pressing = busy.clone();
                window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture && pressing.get() {
                        released.update(cx, |this, cx| this.pointer_released(event, cx)).ok();
                    }
                });
                let wheeled = view.clone();
                window.on_mouse_event(move |event: &ScrollEvent, phase, _, cx| {
                    // Only an active listener can stop the list scrolling too: the capture phase comes first.
                    if phase == DispatchPhase::Capture && event.modifiers.control && bounds.contains(&event.position) {
                        wheeled.update(cx, |this, cx| this.ctrl_wheel(event, cx)).ok();
                        cx.stop_propagation();
                    }
                });
                let pinched = view.clone();
                window.on_mouse_event(move |event: &PinchEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture && bounds.contains(&event.position) {
                        pinched.update(cx, |this, cx| this.pinched(event, cx)).ok();
                        cx.stop_propagation();
                    }
                });
            },
        )
        .absolute()
        .inset_0()
    }
}
