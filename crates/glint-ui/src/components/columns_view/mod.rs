//! Columns: the folder above, the list, and what is in the focused folder, side by side.
//!
//! - [`Side`]'s `load` lists a side column's folder in the background, hidden items left out unless shown.
//! - The rows [`ColumnsView`] draws are virtualized, one `uniform_list` a column.
//! - The first column is the tab's parent folder; the last is what the list's focused item holds.
//! - [`ColumnsView`] itself is the two columns around a slot for the pane's list.
//!
//! # How it is wired
//!
//! - Make it once per pane: `cx.new(|cx| ColumnsView::new(pane, window, cx))`, then give it the pane's file list
//!   with `ColumnsView::set_center(file_list.clone().into())`. Place the `ColumnsView` where the pane draws its
//!   list while the tab's view is `ViewMode::Columns`; it draws the three side by side and sizes the middle one to the
//!   rest. The list keeps its own key handling, which already does Left (`go_up`) and Right (into the focused folder)
//!   in this view.
//! - It needs nothing else: it reads the pane's tab (path, rows, focus) and the show-hidden setting, lists the
//!   two folders itself through glint-core (a second [`CoreSource`], made from the `Core` global), and opens
//!   things through the explorer in the pane's tab. It emits no events.
//! - Pointer: a right-click on a row opens the item menu for it (`MenuHost::open_entries_menu`, which takes
//!   items the tab's rows don't hold), and on the empty part of a column the menu of its folder; the middle button
//!   scrolls a column and its click opens a folder or an archive in a new tab, as in the list
//!   (`crate::components::autoscroll`); a press that moves 6 px drags the item out of
//!   the window, and files dropped on a column go into its folder, or into the folder row under the pointer
//!   (copied, or moved with Shift), as in the list. Resting the pointer on a row finds out what isn't known
//!   about its item, so its menu opens knowing it.
//! - Keyboard: each side column is a tab stop. Up, Down, Home, End, `PageUp` and `PageDown` move its cursor; Enter or
//!   Space opens the row under it; Left goes to the folder above; Right opens the row under the cursor if it is a
//!   folder.
//!
//! # Details
//!
//! - The folder above is scrolled to the open folder when it arrives.
//! - The side columns' rows are named with their column ("name, in the folder above") so a name that appears in
//!   two columns, or in the list, can be told apart; the full path is the description.
//! - The listing is filtered again when "show hidden" changes rather than listed again.
//! - The last column, for a file, is its inspector: the thumbnail, the facts the menu's head says (type, size,
//!   size in pixels, length, lines, pages) as they are found out, and the badges the menu would show.

mod columns;
mod drag;
mod inspector;
#[cfg(test)]
mod tests;

use crate::components::autoscroll::{self, Autoscroll, Autoscrolls};
use crate::components::file_grid::thumbnail::{self, Thumbnails};
use crate::components::file_list::calm;
use crate::components::file_list::drop_path;
use crate::components::file_list::pointer::{DRAG_AFTER, start_drag};
use crate::components::menus::head::{Extras, head_of};
use crate::components::menus::{self, Tone};
use crate::explorer::{
    CoreSource, Explorer, Fut, ListError, Listed, NavOptions, Source, Tab, ViewMode, droppable, explorer, is_bin,
    same_item,
};
use crate::kit::prelude::*;
use crate::platform::dragdrop::{Answer, DropEffect, Under};
use crate::{aware, drops, i18n, state, t, theme};
use glint_model::entries::{FileEntry, is_archive_file, is_archived, is_hidden, is_recycled};
use glint_model::file_types::kind_of;
use glint_model::format::format_count;
use glint_model::num::saturating_usize;
use glint_model::paths::{THIS_PC, base_name, in_archive_path, into_text, is_folder_path, is_root, parent_path};
use gpui_kit::{ScrollStrategy, UniformListScrollHandle};
use std::cell::Cell;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

/// How a folder is listed: glint-core's in the app, a fake disk's in tests.
pub type Lister = Rc<dyn Fn(&str) -> Fut<Result<Listed, ListError>>>;

/// The parent column's width (`w-56`) and the next column's (`w-64`), in rems.
const PARENT_WIDTH: f32 = 14.;
const NEXT_WIDTH: f32 = 16.;
/// What the tab's own column asks for between them, in rems. It takes all the room the pane has beyond the three
/// widths; in a pane narrower than them the three give way together, each by its share, so that none is squeezed
/// away (the two at the sides kept their widths, and the tab's own column was left with nothing).
const CENTER_WIDTH: f32 = 18.;

/// The inspector's thumbnail square, in CSS pixels.
const THUMB: f32 = 96.;

/// The row the pointer rests on: the wait before its item is looked at ahead (`aware::rest_on`).
type Resting = Option<Task<()>>;

/// A press on a row that may turn into dragging the item out of the window.
struct Press {
    which: Which,
    index: usize,
    at: Point<Pixels>,
}

/// Where a drop of files would land.
#[derive(Clone, Debug, PartialEq, Eq)]
enum DropOver {
    /// The column's own folder (the empty part, or a row that is not a folder).
    Column(Which),
    /// A folder row of a column.
    Row(Which, usize),
}

/// The folder above a tab's path, or none at This PC and at a root.
pub fn parent_of(path: &str) -> Option<String> {
    if path == THIS_PC || is_root(path) {
        None
    } else {
        Some(parent_path(path))
    }
}

/// Which side column.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Which {
    Parent,
    Next,
}

/// One side column's folder and what it lists.
struct Side {
    /// The folder shown (not necessarily a real one: a search or the Recycle Bin lists nothing).
    path: Option<String>,
    /// As listed, until the next listing replaces it. `None` while it is read.
    raw: Option<Arc<[FileEntry]>>,
    /// The indices into `raw` that show: hidden items only when the setting says so.
    shown: Vec<usize>,
    /// Each listing is numbered; a result that comes back with an older number is dropped.
    seq: u64,
    scroll: UniformListScrollHandle,
    /// The row the keyboard is on.
    cursor: usize,
    focus: FocusHandle,
    /// Where the list was when files were last dragged over it: what a drop is placed by.
    list_at: Bounds<Pixels>,
}

impl Side {
    fn new(cx: &mut Context<ColumnsView>) -> Self {
        Side {
            path: None,
            raw: None,
            shown: Vec::new(),
            seq: 0,
            scroll: UniformListScrollHandle::new(),
            cursor: 0,
            focus: cx.focus_handle().tab_stop(true),
            list_at: Bounds::default(),
        }
    }

    fn entry(&self, shown_index: usize) -> Option<&FileEntry> {
        self.shown.get(shown_index).and_then(|&i| self.raw.as_ref()?.get(i))
    }

    /// Which items show, for `show_hidden`.
    fn filter(&mut self, show_hidden: bool) {
        self.shown = match &self.raw {
            Some(raw) => (0..raw.len())
                .filter(|&i| show_hidden || raw.get(i).is_some_and(|e| !is_hidden(e)))
                .collect(),
            None => Vec::new(),
        };
    }
}

/// The columns view of one pane.
pub struct ColumnsView {
    pane: usize,
    lister: Lister,
    /// The pane's list (or anything) between the two columns.
    center: Option<AnyView>,
    parent: Side,
    next: Side,
    /// The tab's path, to mark the open folder in the folder above.
    tab_path: String,
    /// The list's focused item: what the last column shows.
    focused: Option<FileEntry>,
    show_hidden: bool,
    /// A press on a row that may become a drag out of the window.
    press: Option<Press>,
    /// Whether a press is under way: the window-level listeners painted each frame do nothing otherwise.
    tracking: Rc<Cell<bool>>,
    /// The middle button's scrolling of a column, while it is on.
    autoscroll: Option<Autoscroll>,
    /// Where files dragged over the columns would land (lit while they are over it).
    drop_over: Option<DropOver>,
    /// The pointer resting on a row finds out what isn't known about its item.
    resting: Resting,
    /// The thumbnail service, and the file whose thumbnail the inspector asked it for.
    thumbs: Entity<Thumbnails>,
    thumb_of: Option<(PathBuf, i64)>,
    /// Redraws when a picture or an answer about the inspector's file arrives (kept only while a file shows).
    inspector_watch: Vec<Subscription>,
    _subscriptions: Vec<Subscription>,
}

impl ColumnsView {
    /// The columns for `pane`, listing folders through glint-core.
    pub fn new(pane: usize, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let lister: Lister = match cx.try_global::<crate::core_bridge::Core>() {
            Some(core) => {
                let source = CoreSource::new(core.app.clone());
                Rc::new(move |path: &str| source.list(path))
            }
            None => Rc::new(|path: &str| {
                let failure = ListError::other(path, "Glint's engine isn't running");
                Box::pin(async move { Err(failure) })
            }),
        };
        Self::with_lister(pane, lister, window, cx)
    }

    /// The columns listing folders from `source` (tests, tools).
    #[cfg(test)]
    pub fn with_source(pane: usize, source: Rc<dyn Source>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::with_lister(pane, Rc::new(move |path: &str| source.list(path)), window, cx)
    }

    /// The columns listing folders with `lister`.
    pub fn with_lister(pane: usize, lister: Lister, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        let explorer = explorer(cx);
        let subscriptions = vec![
            cx.observe(&explorer, |this, _, cx| this.sync(cx)),
            cx.observe_global::<state::UiState>(ColumnsView::sync),
        ];
        let mut this = ColumnsView {
            pane,
            lister,
            center: None,
            parent: Side::new(cx),
            next: Side::new(cx),
            tab_path: String::new(),
            focused: None,
            show_hidden: state::settings(cx).show_hidden,
            press: None,
            tracking: Rc::new(Cell::new(false)),
            autoscroll: None,
            drop_over: None,
            resting: None,
            thumbs: thumbnail::thumbnails(cx),
            thumb_of: None,
            inspector_watch: Vec::new(),
            _subscriptions: subscriptions,
        };
        this.sync(cx);
        this
    }

    /// The view drawn between the two columns: the pane's file list.
    pub fn set_center(&mut self, view: AnyView, cx: &mut Context<Self>) {
        self.center = Some(view);
        cx.notify();
    }

    /// The folder the first column lists, if any.
    #[cfg(test)]
    pub fn parent_path(&self) -> Option<&str> {
        self.parent.path.as_deref()
    }

    /// The folder the last column lists, if any (the list's focused item, when a folder).
    #[cfg(test)]
    pub fn next_path(&self) -> Option<&str> {
        self.next.path.as_deref()
    }

    fn side(&self, which: Which) -> &Side {
        match which {
            Which::Parent => &self.parent,
            Which::Next => &self.next,
        }
    }

    fn side_mut(&mut self, which: Which) -> &mut Side {
        match which {
            Which::Parent => &mut self.parent,
            Which::Next => &mut self.next,
        }
    }

    /// The pane's tab, if there is one.
    fn tab<'a>(&self, explorer: &'a Explorer) -> Option<&'a Tab> {
        explorer.pane_tab(self.pane)
    }

    /// The pane shows another view: the columns let go of what they listed and read nothing more.
    ///
    /// A pane has its columns view from the start, whichever view it shows. Left to follow the explorer all the
    /// while, each one listed the folder above and every folder the keyboard came to (a second and a third read
    /// of what the list had read ahead), kept those listings, and freed them on the UI thread when the next
    /// folder opened: 12 ms for a folder of 100,000 items, in each pane.
    fn rest(&mut self, cx: &mut Context<Self>) {
        if self.tab_path.is_empty()
            && self.parent.path.is_none()
            && self.next.path.is_none()
            && self.focused.is_none()
            && self.press.is_none()
            && self.autoscroll.is_none()
        {
            return;
        }
        self.tab_path.clear();
        self.focused = None;
        self.leave_inspector(cx);
        self.press = None;
        self.autoscroll = None;
        self.tracking.set(false);
        self.drop_over = None;
        self.resting = None;
        for which in [Which::Parent, Which::Next] {
            let side = self.side_mut(which);
            side.path = None;
            side.seq += 1;
            side.shown.clear();
            side.cursor = 0;
            let raw = side.raw.take();
            crate::explorer::let_go(raw, cx);
        }
        cx.notify();
    }

    /// Reads the pane's tab and the setting, and lists again what changed.
    fn sync(&mut self, cx: &mut Context<Self>) {
        let (path, focused) = {
            let explorer = explorer(cx);
            let explorer = explorer.read(cx);
            let Some(tab) = self.tab(explorer).filter(|tab| tab.view == ViewMode::Columns) else {
                self.rest(cx);
                return;
            };
            (
                tab.path.clone(),
                tab.selection
                    .focus()
                    .and_then(|focus| tab.rows.position_of(focus))
                    .and_then(|at| tab.rows.get(at))
                    .cloned(),
            )
        };
        let show_hidden = state::settings(cx).show_hidden;
        let mut changed = self.tab_path != path;

        if changed {
            self.tab_path.clone_from(&path);
            // The columns are other folders now: the middle button's scrolling was for the ones before.
            self.autoscroll = None;
        }
        if self.show_hidden != show_hidden {
            self.show_hidden = show_hidden;
            for which in [Which::Parent, Which::Next] {
                let side = self.side_mut(which);
                side.filter(show_hidden);
                side.cursor = side.cursor.min(side.shown.len().saturating_sub(1));
            }
            changed = true;
        }
        let parent = parent_of(&path);
        if self.parent.path != parent {
            self.load(Which::Parent, parent, cx);
            changed = true;
        }
        // A folder is listed by its path as text, as a tab's folder is.
        let next = focused.as_ref().filter(|e| e.dir).map(|e| into_text(e.path.clone()));
        if self.next.path != next {
            self.load(Which::Next, next, cx);
            changed = true;
        }
        let same = match (&self.focused, &focused) {
            (Some(a), Some(b)) => a.path == b.path && a.size == b.size && a.dir == b.dir && a.name == b.name,
            (None, None) => true,
            _ => false,
        };
        if !same {
            self.focused = focused;
            self.watch_inspector(cx);
            changed = true;
        }
        if changed {
            cx.notify();
        }
    }

    /// The last column shows a file: what isn't known about it is found out at once (it is on screen), and a
    /// picture or an answer that arrives redraws it. A folder or nothing there lets all that go.
    fn watch_inspector(&mut self, cx: &mut Context<Self>) {
        let Some(entry) = self.focused.clone().filter(|entry| !entry.dir) else {
            self.leave_inspector(cx);
            return;
        };
        if let Some(aware) = aware::try_shared(cx) {
            aware.update(cx, |aware, cx| aware.look_now(std::slice::from_ref(&entry), cx));
            if self.inspector_watch.is_empty() {
                self.inspector_watch.push(cx.observe(&aware, |_, _, cx| cx.notify()));
            }
        }
        if self.inspector_watch.len() < 2 {
            self.inspector_watch
                .push(cx.observe(&self.thumbs, |_, _, cx| cx.notify()));
        }
    }

    /// No file in the last column: its thumbnail isn't wanted, and nothing more is heard from the sources.
    fn leave_inspector(&mut self, cx: &mut Context<Self>) {
        self.inspector_watch.clear();
        if self.thumb_of.take().is_some() {
            let viewer = cx.entity_id();
            self.thumbs.update(cx, |thumbs, cx| thumbs.release(viewer, cx));
        }
    }

    /// Asks for the inspector file's thumbnail, once per version of the file (at the window's scale).
    fn ask_for_thumbnail(&mut self, window: &Window, cx: &mut Context<Self>) {
        let Some(entry) = self.focused.clone().filter(|entry| !entry.dir) else {
            return;
        };
        let key = (entry.path.clone(), entry.modified);
        if self.thumb_of.as_ref() == Some(&key) {
            return;
        }
        let wants: Vec<_> = thumbnail::Want::for_entry(&entry, THUMB, window.scale_factor())
            .into_iter()
            .collect();
        let viewer = cx.entity_id();
        self.thumbs
            .update(cx, |thumbs, cx| thumbs.show(viewer, "columns-inspector", wants, cx));
        self.thumb_of = Some(key);
    }

    /// Lists `path` into a side column in the background: the column is empty until it arrives, a failure leaves it
    /// empty, and a path that is not a real folder lists nothing.
    fn load(&mut self, which: Which, path: Option<String>, cx: &mut Context<Self>) {
        let side = self.side_mut(which);
        side.path.clone_from(&path);
        side.seq += 1;
        let raw = side.raw.take();
        side.shown.clear();
        side.cursor = 0;
        crate::explorer::let_go(raw, cx);
        let Some(path) = path.filter(|p| is_folder_path(p)) else {
            return;
        };
        let seq = side.seq;
        let listing = (self.lister)(&path);
        cx.spawn(async move |this, cx| {
            let entries: Arc<[FileEntry]> = match listing.await {
                Ok(listed) => listed.entries,
                Err(_) => Arc::from(Vec::new()),
            };
            this.update(cx, |this, cx| this.loaded(which, seq, entries, cx)).ok();
        })
        .detach();
    }

    /// A listing arrived (unless a newer one was asked for meanwhile).
    fn loaded(&mut self, which: Which, seq: u64, entries: Arc<[FileEntry]>, cx: &mut Context<Self>) {
        let show_hidden = self.show_hidden;
        let tab_path = self.tab_path.clone();
        let side = self.side_mut(which);
        if side.seq != seq {
            return;
        }
        side.raw = Some(entries);
        side.filter(show_hidden);
        // The folder above starts on the open folder, and shows it.
        if which == Which::Parent {
            let at = (0..side.shown.len())
                .find(|&i| side.entry(i).is_some_and(|e| same_item(&e.path, Path::new(&tab_path))));
            if let Some(at) = at {
                side.cursor = at;
                side.scroll.scroll_to_item(at, ScrollStrategy::Center);
            }
        }
        cx.notify();
    }

    /// Opens a row, as a click on it does: a folder opens; a file opens its folder with the file selected.
    fn open_row(&mut self, which: Which, index: usize, cx: &mut Context<Self>) {
        let side = self.side(which);
        let Some(entry) = side.entry(index) else {
            return;
        };
        // A tab's folder is text.
        let (target, select) = if entry.dir {
            (into_text(entry.path.clone()), None)
        } else {
            match &side.path {
                Some(folder) => (folder.clone(), Some(entry.path.clone())),
                None => return,
            }
        };
        let pane = self.pane;
        explorer(cx).update(cx, |explorer, cx| {
            explorer.focus_pane(pane, cx);
            let tab = explorer.pane_tab_id(pane);
            let mut options = NavOptions::in_tab(tab);
            if let Some(select) = select {
                options = options.selecting(select);
            }
            explorer.navigate(target, options, cx);
        });
    }

    /// The pointer came to a row, or left it: resting there finds out what isn't known about its item, so its
    /// menu opens knowing it. Leaving before the wait is over asks nothing.
    fn rest_on_row(&mut self, which: Which, index: usize, hovered: bool, cx: &mut Context<Self>) {
        self.resting = None;
        if hovered && let Some(entry) = self.side(which).entry(index).cloned() {
            self.resting = aware::rest_on(entry, cx);
        }
    }

    /// The right button on a row: the item's menu, the way the disk usage map asks for the menu of an item the
    /// tab's rows don't hold.
    fn row_menu(&mut self, which: Which, index: usize, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        let side = self.side_mut(which);
        side.cursor = index;
        side.focus.focus(window, cx);
        let Some(entry) = self.side(which).entry(index).cloned() else {
            return;
        };
        let (pane, Some(host)) = (self.pane, menus::host(cx)) else {
            return;
        };
        explorer(cx).update(cx, |explorer, cx| explorer.focus_pane(pane, cx));
        host.update(cx, |menus, cx| {
            menus.open_entries_menu(pane, vec![entry], at, window, cx);
        });
    }

    /// The right button on the empty part of a column: the menu of the folder it lists.
    fn column_menu(&mut self, which: Which, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        let Some(folder) = self.side(which).path.clone().filter(|path| is_folder_path(path)) else {
            return;
        };
        let Some(host) = menus::host(cx) else {
            return;
        };
        host.update(cx, |menus, cx| menus.open_folder_menu(&folder, at, window, cx));
    }

    /// Keys on a side column.
    fn on_key(&mut self, which: Which, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.modifiers.modified() {
            return;
        }
        let side = self.side(which);
        let count = side.shown.len();
        let last = count.saturating_sub(1);
        let page_rows = 8;
        let key = event.keystroke.key.as_str();
        let moved = match key {
            "up" => Some(side.cursor.saturating_sub(1)),
            "down" => Some((side.cursor + 1).min(last)),
            "home" => Some(0),
            "end" => Some(last),
            "pageup" => Some(side.cursor.saturating_sub(page_rows)),
            "pagedown" => Some((side.cursor + page_rows).min(last)),
            _ => None,
        };
        if let Some(to) = moved {
            if count > 0 {
                let side = self.side_mut(which);
                side.cursor = to;
                side.scroll.scroll_to_item(to, ScrollStrategy::Nearest);
                cx.notify();
            }
            cx.stop_propagation();
            return;
        }
        match key {
            "enter" | "space" => {
                let at = side.cursor;
                self.open_row(which, at, cx);
            }
            // Right goes into a folder; a file has nothing to go into.
            "right" => {
                let at = side.cursor;
                if side.entry(at).is_some_and(|e| e.dir) {
                    self.open_row(which, at, cx);
                }
            }
            // Left goes to the folder above, as the list's Left does in this view.
            "left" => {
                let pane = self.pane;
                explorer(cx).update(cx, |explorer, cx| {
                    explorer.focus_pane(pane, cx);
                    explorer.go_up(cx).detach();
                });
            }
            _ => return,
        }
        let _ = window;
        cx.stop_propagation();
    }
}

impl Render for ColumnsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        for image in self.thumbs.update(cx, |thumbs, _| thumbs.take_evicted()) {
            window.drop_image(image).ok();
        }
        self.ask_for_thumbnail(window, cx);
        let parent = self.parent_column(cx);
        let next = self.next_column(window, cx);
        let center = div()
            .id("columns-center")
            .h_full()
            .min_w_0()
            .flex_grow_1()
            .flex_shrink(1.)
            .flex_basis(rems(CENTER_WIDTH))
            .overflow_hidden()
            .children(self.center.clone())
            .test_support();
        // Window-level listeners for a press that may become a drag out; they do nothing unless one is under way.
        let (view, tracking) = (cx.entity().downgrade(), self.tracking.clone());
        let taps = gpui_kit::canvas(
            |bounds, _, _| bounds,
            move |_, _, window, _| {
                let (moved, moving) = (view.clone(), tracking.clone());
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                    if phase == DispatchPhase::Bubble && moving.get() {
                        moved.update(cx, |this, cx| this.pointer_moved(event, window, cx)).ok();
                    }
                });
                let (released, pressing) = (view.clone(), tracking);
                window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture && pressing.get() && event.button == MouseButton::Left {
                        released.update(cx, |this, _| this.pointer_released()).ok();
                    }
                });
            },
        )
        .absolute()
        .inset_0();
        row_start()
            .id("columns-view")
            .relative()
            .size_full()
            .min_w_0()
            .items_stretch()
            .text_start()
            .child(taps)
            .children(parent)
            .child(center)
            .child(next)
            // The middle button's scrolling of a column: its mark, and the window's pointer while it lasts.
            .children(
                self.autoscroll
                    .as_ref()
                    .map(|scroll| autoscroll::layer(scroll, cx.weak_entity(), cx)),
            )
    }
}

impl Autoscrolls for ColumnsView {
    fn autoscroll(&mut self) -> &mut Option<Autoscroll> {
        &mut self.autoscroll
    }
}
