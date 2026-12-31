//! Columns: the folder above, the pane's list, and what is in the focused folder, side by side.
//!
//! One per pane: give it the pane's file list with `ColumnsView::set_center` and place it where the pane draws its
//! list while the tab's view is `ViewMode::Columns`. It reads the pane's tab, lists the two side folders itself
//! through glint-core (again when they change on disk, but not when "show hidden" or the place of the folders changes:
//! what was listed is put in order again), opens things through the explorer, and emits no events. Each side column is a
//! tab stop, and its rows are named with their column ("name, in the folder above") so a name in two columns can be told
//! apart. For a file, the last column is its inspector.

mod columns;
mod drag;
mod inspector;
#[cfg(test)]
mod tests;

use crate::components::autoscroll::{self, Autoscroll, Autoscrolls};
use crate::components::cursor::asks_for_menu;
use crate::components::dragged_mark::{Held, Onto, TakesMarks};
use crate::components::file_grid::faded;
use crate::components::file_grid::thumbnail::{self, Face, Thumbnails};
use crate::components::file_list::calm;
use crate::components::file_list::drop_path;
use crate::components::file_list::pointer::{DRAG_AFTER, start_drag};
use crate::components::held_files::{self, HeldFiles, HoldsFiles};
use crate::components::menus::head::{Extras, head_of};
use crate::components::menus::{self, Tone};
use crate::components::type_ahead::{self, TypeAhead};
use crate::core_bridge::{self, CoreEvent};
use crate::explorer::{
    CoreSource, Explorer, ExplorerEvent, Fut, ListError, Listed, NavOptions, RowSpec, Rows, Source, Tab, ViewMode,
    build_rows, explorer, same_item,
};
use crate::kit::prelude::*;
use crate::platform::dragdrop::{Answer, Under};
use crate::{aware, drops, i18n, state, t, theme};
use glint_model::entries::{FileEntry, FoldersAt, is_archive_file, is_archived, is_recycled};
use glint_model::format::format_count;
use glint_model::location::Location;
use glint_model::num::{nearest_f32, saturating_usize};
use glint_model::paths::{into_text, same_path};
use gpui_kit::{AsyncApp, ScrollStrategy, UniformListScrollHandle};
use std::cell::Cell;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

/// How a folder is listed: glint-core's in the app, a fake disk's in tests.
pub type Lister = Rc<dyn Fn(&Location) -> Fut<Result<Listed, ListError>>>;

/// The parent column's width (`w-56`) and the next column's (`w-64`), in rems.
const PARENT_WIDTH: f32 = 14.;
const NEXT_WIDTH: f32 = 16.;
/// What the tab's own column asks for between them, in rems. It takes all the room the pane has beyond the three
/// widths; in a pane narrower than them the three give way together, each by its share, so that none is squeezed
/// away (the two at the sides kept their widths, and the tab's own column was left with nothing).
const CENTER_WIDTH: f32 = 18.;

/// The inspector's thumbnail square, in logical pixels.
const THUMB: f32 = 96.;

/// The row the pointer rests on: the wait before its item is looked at ahead (`aware::rest_on`).
type Resting = Option<Task<()>>;

/// The last press on a row: of a click, or of a drag of its item out of the window. By the item, as another one can be
/// in its place by the time the button is let go of.
struct Press {
    entry: FileEntry,
    at: Point<Pixels>,
}

/// How long a folder that changes all the time rests before it is read once more.
const REREAD_PAUSE: Duration = Duration::from_secs(1);

/// What the changes of a folder on disk have set going.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Reread {
    #[default]
    Idle,
    /// It is read again, or rests after that.
    Reading,
    /// It has changed once more meanwhile.
    Changed,
}

/// Where a drop of files would land.
#[derive(Clone, Debug, PartialEq, Eq)]
enum DropOver {
    /// The column's own folder (the empty part, or a row that is not a folder).
    Column(Which),
    /// A folder row of a column.
    Row(Which, usize),
}

/// The folder above a tab's place, or none at This PC and at a root.
#[must_use]
pub fn parent_of(location: &Location) -> Option<Location> {
    if location.is_this_pc() || location.is_root() {
        None
    } else {
        Some(location.parent())
    }
}

/// Which side column.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Which {
    Parent,
    Next,
}

/// Which items of its folder a side column shows, and in which order. They always go by name.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Order {
    /// The hidden ones too.
    show_hidden: bool,
    folders_at: FoldersAt,
}

impl Order {
    /// What shows of `listed`.
    fn rows(self, listed: &Arc<[FileEntry]>) -> Rows {
        let spec = RowSpec {
            show_hidden: self.show_hidden,
            folders_at: self.folders_at,
            ..RowSpec::default()
        };
        // Only groups by date ask for the time.
        build_rows(listed, &spec, 0)
    }
}

/// One side column's folder and what it lists.
struct Side {
    /// The folder shown (not necessarily a real one: a search or the Recycle Bin lists nothing).
    location: Option<Location>,
    /// What shows of its listing, until the next one replaces it. `None` while it is read.
    rows: Option<Rows>,
    /// The order that `rows` are in.
    order: Order,
    /// Why the last listing failed, when it did: the column says so instead of looking empty.
    failure: Option<SharedString>,
    /// Letters typed here go to the next name with them.
    typed: Entity<TypeAhead>,
    /// Each listing is numbered; a result that comes back with an older number is dropped.
    seq: u64,
    reread: Reread,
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
            location: None,
            rows: None,
            order: Order::default(),
            failure: None,
            typed: cx.new(|_| TypeAhead::new(glint_win::input::keyboards)),
            seq: 0,
            reread: Reread::Idle,
            scroll: UniformListScrollHandle::new(),
            cursor: 0,
            focus: cx.focus_handle().tab_stop(true),
            list_at: Bounds::default(),
        }
    }

    fn entry(&self, row: usize) -> Option<&FileEntry> {
        self.rows.as_ref()?.get(row)
    }

    /// How many items show.
    fn count(&self) -> usize {
        self.rows.as_ref().map_or(0, Rows::len)
    }

    /// Whether its folder is being read, and nothing of it is there yet.
    fn is_reading(&self) -> bool {
        let is_folder = self.location.as_ref().is_some_and(Location::is_folder_path);
        is_folder && self.rows.is_none() && self.failure.is_none()
    }

    /// Shows `rows`, which are in `order`, and gives back the ones before. The cursor stays on its item, or where that
    /// was.
    fn show(&mut self, rows: Rows, order: Order) -> Option<Rows> {
        let at = self.entry(self.cursor).and_then(|entry| rows.position_of(&entry.path));
        self.cursor = at.unwrap_or_else(|| self.cursor.min(rows.len().saturating_sub(1)));
        self.order = order;
        self.failure = None;
        self.rows.replace(rows)
    }
}

/// Lets go of what a column listed (see [`crate::explorer::let_go`]).
fn let_go(rows: Option<Rows>, cx: &App) {
    crate::explorer::let_go(rows.map(|rows| rows.shared().clone()), cx);
}

/// The columns view of one pane.
pub struct ColumnsView {
    pane: usize,
    lister: Lister,
    /// The pane's list (or anything) between the two columns.
    center: Option<AnyView>,
    parent: Side,
    next: Side,
    /// The tab's place, to mark the open folder in the folder above. `None` while the pane shows another view.
    tab_location: Option<Location>,
    /// The list's focused item: what the last column shows.
    focused: Option<FileEntry>,
    press: Option<Press>,
    /// Whether a press is under way: the window-level listeners painted each frame do nothing otherwise.
    tracking: Rc<Cell<bool>>,
    /// The middle button's scrolling of a column, while it is on.
    autoscroll: Option<Autoscroll>,
    /// Where files dragged over the columns would land (lit while they are over it).
    drop_over: Option<DropOver>,
    /// What a label or a tag held over a column would be put on.
    onto: Option<(Which, Onto)>,
    /// What the files held over a column do.
    held: HeldFiles,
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
        let lister: Lister = match cx.try_global::<core_bridge::Core>() {
            Some(core) => {
                let source = CoreSource::new(core.app.clone());
                Rc::new(move |folder: &Location| source.list(folder))
            }
            None => Rc::new(|folder: &Location| {
                // Core's failure names the folder as text.
                let failure = ListError::other(&folder.text(), t!("Glint's engine isn't running"));
                Box::pin(async move { Err(failure) })
            }),
        };
        Self::with_lister(pane, lister, window, cx)
    }

    /// The columns listing folders from `source` (tests, tools).
    #[cfg(test)]
    pub fn with_source(pane: usize, source: Rc<dyn Source>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::with_lister(pane, Rc::new(move |folder: &Location| source.list(folder)), window, cx)
    }

    /// The columns listing folders with `lister`.
    pub fn with_lister(pane: usize, lister: Lister, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        let explorer = explorer(cx);
        let mut subscriptions = vec![
            cx.observe(&explorer, |this, _, cx| this.sync(cx)),
            cx.observe_global::<state::UiState>(ColumnsView::sync),
            cx.subscribe(&explorer, |this, _, event, cx| match event {
                ExplorerEvent::ListAgain => {
                    this.read_again(Which::Parent, cx);
                    this.read_again(Which::Next, cx);
                }
                // What was cut is drawn faint.
                ExplorerEvent::CutChanged if this.tab_location.is_some() => cx.notify(),
                _ => {}
            }),
        ];
        subscriptions.extend(core_bridge::subscribe(cx, Self::on_core));
        let mut this = ColumnsView {
            pane,
            lister,
            center: None,
            parent: Side::new(cx),
            next: Side::new(cx),
            tab_location: None,
            focused: None,
            press: None,
            tracking: Rc::new(Cell::new(false)),
            autoscroll: None,
            drop_over: None,
            onto: None,
            held: HeldFiles::default(),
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
    #[must_use]
    pub fn parent_location(&self) -> Option<&Location> {
        self.parent.location.as_ref()
    }

    /// The folder the last column lists, if any (the list's focused item, when a folder).
    #[cfg(test)]
    #[must_use]
    pub fn next_location(&self) -> Option<&Location> {
        self.next.location.as_ref()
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
        if self.tab_location.is_none()
            && self.parent.location.is_none()
            && self.next.location.is_none()
            && self.focused.is_none()
            && self.press.is_none()
            && self.autoscroll.is_none()
        {
            return;
        }
        self.tab_location = None;
        self.focused = None;
        self.leave_inspector(cx);
        self.press = None;
        self.autoscroll = None;
        self.tracking.set(false);
        self.drop_over = None;
        held_files::gone(self, cx);
        self.resting = None;
        for which in [Which::Parent, Which::Next] {
            self.empty_side(which, None, cx);
        }
        cx.notify();
    }

    /// A side column is `folder`'s now, and nothing of that is there yet.
    fn empty_side(&mut self, which: Which, folder: Option<Location>, cx: &mut Context<Self>) {
        let side = self.side_mut(which);
        side.location = folder;
        side.failure = None;
        side.seq += 1;
        side.reread = Reread::Idle;
        side.cursor = 0;
        let before = side.rows.take();
        side.typed.clone().update(cx, |typed, _| typed.clear());
        let_go(before, cx);
    }

    /// The order that a side column's folder is to be shown in.
    fn order_of(&self, which: Which, cx: &App) -> Order {
        let folder = self.side(which).location.as_ref();
        let folders_at = folder.map(|folder| explorer(cx).read(cx).folders_at(folder, cx));
        Order {
            show_hidden: state::settings(cx).show_hidden,
            folders_at: folders_at.unwrap_or_default(),
        }
    }

    /// Puts what a side column shows in another order, if its folder is to be shown in another one by now. Returns
    /// whether it did.
    fn order_again(&mut self, which: Which, cx: &App) -> bool {
        let order = self.order_of(which, cx);
        let side = self.side_mut(which);
        let Some(rows) = side.rows.as_ref().filter(|_| side.order != order) else {
            return false;
        };
        let rows = order.rows(rows.shared());
        let moved = side.order.folders_at != order.folders_at;
        side.show(rows, order);
        if moved {
            // It begins where it would have begun in this order.
            side.cursor = 0;
            side.scroll.scroll_to_item(0, ScrollStrategy::Top);
            if which == Which::Parent {
                self.follow_open();
            }
        }
        true
    }

    /// Reads the pane's tab and the settings, and lists again what changed.
    fn sync(&mut self, cx: &mut Context<Self>) {
        let (location, focused) = {
            let explorer = explorer(cx);
            let explorer = explorer.read(cx);
            let Some(tab) = self.tab(explorer).filter(|tab| tab.view == ViewMode::Columns) else {
                self.rest(cx);
                return;
            };
            (
                tab.location.clone(),
                tab.selection
                    .focus()
                    .and_then(|focus| tab.rows.position_of(focus))
                    .and_then(|at| tab.rows.get(at))
                    .cloned(),
            )
        };
        let moved = self.tab_location.as_ref() != Some(&location);
        let mut changed = moved;

        if changed {
            self.tab_location = Some(location.clone());
            // The columns are other folders now: the middle button's scrolling was for the ones before.
            self.autoscroll = None;
        }
        let parent = parent_of(&location);
        if self.parent.location != parent {
            self.load(Which::Parent, parent, cx);
            changed = true;
        } else if moved {
            // Another folder of the same parent opened: the cursor goes with it.
            self.follow_open();
        }
        let next = focused
            .as_ref()
            .filter(|e| e.dir)
            .map(|e| Location::from_path(e.path.clone()));
        let date = |entry: &Option<FileEntry>| entry.as_ref().map(|entry| entry.modified);
        if self.next.location != next {
            self.load(Which::Next, next, cx);
            changed = true;
        } else if next.is_some() && date(&self.focused) != date(&focused) {
            // A folder's own date is that of the last change in it.
            self.read_again(Which::Next, cx);
        }
        for which in [Which::Parent, Which::Next] {
            changed |= self.order_again(which, cx);
        }
        let same = match (&self.focused, &focused) {
            (Some(a), Some(b)) => {
                a.path == b.path && a.size == b.size && a.dir == b.dir && a.name == b.name && a.modified == b.modified
            }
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

    /// Lists `folder` into a side column in the background: the column says that it is read until it arrives, a failure
    /// says why, and a place that is not a real folder lists nothing.
    fn load(&mut self, which: Which, folder: Option<Location>, cx: &mut Context<Self>) {
        self.empty_side(which, folder.clone(), cx);
        let Some(folder) = folder.filter(Location::is_folder_path) else {
            return;
        };
        let seq = self.side(which).seq;
        let listing = (self.lister)(&folder);
        cx.spawn(async move |this, cx| Self::arrives(&this, which, seq, listing, cx).await)
            .detach();
    }

    /// Waits for what a side column's folder lists, and shows it, or says why it can't be read. It is put in order on a
    /// background thread: in a big folder that takes longer than a frame.
    async fn arrives(
        this: &WeakEntity<Self>,
        which: Which,
        seq: u64,
        listing: Fut<Result<Listed, ListError>>,
        cx: &mut AsyncApp,
    ) {
        let entries = match listing.await {
            Ok(listed) => listed.entries,
            Err(error) => {
                this.update(cx, |this, cx| this.failed(which, seq, error.message, cx))
                    .ok();
                return;
            }
        };
        let order = this.update(cx, |this, cx| {
            let is_wanted = this.side(which).seq == seq;
            is_wanted.then(|| this.order_of(which, cx))
        });
        let Ok(Some(order)) = order else { return };
        let rows = cx.background_spawn(async move { order.rows(&entries) }).await;
        this.update(cx, |this, cx| this.loaded(which, seq, rows, order, cx))
            .ok();
    }

    /// Core says that a folder changed on disk: the column that lists it reads it again. Only the folder above is
    /// watched. The date of the focused one comes with the list it is in (see [`Self::sync`]).
    fn on_core(&mut self, event: &CoreEvent, cx: &mut Context<Self>) {
        let (CoreEvent::DirChanged(folder) | CoreEvent::DirStale(folder)) = event else {
            return;
        };
        // Told again once somebody sees the window.
        if !explorer(cx).read(cx).is_seen() {
            return;
        }
        let above = self.parent.location.as_ref();
        if above.is_some_and(|above| same_path(folder, &above.text())) {
            self.read_again(Which::Parent, cx);
        }
    }

    /// Lists a side column's folder again. Its rows stay until the new ones are there. One read at a time, and then
    /// one more for what changed meanwhile.
    fn read_again(&mut self, which: Which, cx: &mut Context<Self>) {
        let side = self.side_mut(which);
        let Some(folder) = side.location.clone().filter(Location::is_folder_path) else {
            return;
        };
        if side.reread != Reread::Idle {
            side.reread = Reread::Changed;
            return;
        }
        side.reread = Reread::Reading;
        side.seq += 1;
        let seq = side.seq;
        let listing = (self.lister)(&folder);
        cx.spawn(async move |this, cx| {
            Self::arrives(&this, which, seq, listing, cx).await;
            cx.background_executor().timer(REREAD_PAUSE).await;
            this.update(cx, |this, cx| {
                let side = this.side_mut(which);
                if side.seq == seq && std::mem::take(&mut side.reread) == Reread::Changed {
                    this.read_again(which, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// A listing arrived, and is in `order` (unless a newer one was asked for meanwhile).
    fn loaded(&mut self, which: Which, seq: u64, rows: Rows, order: Order, cx: &mut Context<Self>) {
        let side = self.side_mut(which);
        if side.seq != seq {
            return;
        }
        let was_empty = side.entry(side.cursor).is_none();
        let before = side.show(rows, order);
        if was_empty && which == Which::Parent {
            // The folder above starts on the open folder, and shows it.
            self.follow_open();
        }
        // Another order can have been chosen since this one was asked for.
        self.order_again(which, cx);
        let_go(before, cx);
        cx.notify();
    }

    /// A listing failed (unless a newer one was asked for meanwhile): the column keeps the reason and says it.
    fn failed(&mut self, which: Which, seq: u64, why: String, cx: &mut Context<Self>) {
        let side = self.side_mut(which);
        if side.seq != seq {
            return;
        }
        let before = side.rows.take();
        side.failure = Some(why.into());
        side.cursor = 0;
        let_go(before, cx);
        cx.notify();
    }

    /// Puts the folder above's cursor on the open folder, and shows it, when it lists it.
    fn follow_open(&mut self) {
        let Some(open) = self.tab_location.as_ref().map(Location::to_path_buf) else {
            return;
        };
        let side = &mut self.parent;
        let at = (0..side.count()).find(|&i| side.entry(i).is_some_and(|e| same_item(&e.path, &open)));
        if let Some(at) = at {
            side.cursor = at;
            side.scroll.scroll_to_item(at, ScrollStrategy::Center);
        }
    }

    /// A row was clicked: it opens, if it still has the item that was pressed. The column can have been listed again since
    /// the button went down.
    fn row_clicked(
        &mut self,
        which: Which,
        index: usize,
        event: &ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let pressed = self.press.take().map(|press| press.entry.path);
        let side = self.side_mut(which);
        let here = side.entry(index).map(|entry| &entry.path);
        if matches!(event, ClickEvent::Mouse(_)) && pressed.as_ref() != here {
            return;
        }
        side.cursor = index;
        side.focus.focus(window, cx);
        self.open_row(which, index, cx);
    }

    /// Opens a row, as a click on it does: a folder opens; a file opens its folder with the file selected.
    fn open_row(&mut self, which: Which, index: usize, cx: &mut Context<Self>) {
        let side = self.side(which);
        let Some(entry) = side.entry(index) else {
            return;
        };
        let (target, select) = if entry.dir {
            (Location::from_path(entry.path.clone()), None)
        } else {
            match &side.location {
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

    /// The right button on a row, with Shift held or not: the item's menu, the way the disk usage map asks for the menu of
    /// an item the tab's rows don't hold.
    fn row_menu(
        &mut self,
        which: Which,
        index: usize,
        at: Point<Pixels>,
        shift: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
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
            menus.open_entries_menu(pane, vec![entry], at, shift, window, cx);
        });
    }

    /// The right button on the empty part of a column, with Shift held or not: the menu of the folder it lists.
    fn column_menu(
        &mut self,
        which: Which,
        at: Point<Pixels>,
        shift: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.stop_propagation();
        let Some(folder) = self.side(which).location.clone().filter(Location::is_folder_path) else {
            return;
        };
        let Some(host) = menus::host(cx) else {
            return;
        };
        host.update(cx, |menus, cx| menus.open_place_menu(&folder, at, shift, window, cx));
    }

    /// The menu key: the menu of the row the keyboard is on, under it, or of the folder that a column without rows lists.
    fn keyboard_menu(&mut self, which: Which, window: &mut Window, cx: &mut Context<Self>) {
        let side = self.side(which);
        let (at, handle) = (side.cursor, side.scroll.0.borrow().base_handle.clone());
        let (list, rem) = (handle.bounds(), window.rem_size());
        let start = rem * 1.5;
        let x = if i18n::is_rtl() {
            list.right() - start
        } else {
            list.left() + start
        };
        if side.entry(at).is_some() {
            let below = space(7.).to_pixels(rem) * nearest_f32(at + 1);
            let y = (list.top() + handle.offset().y + below).clamp(list.top(), list.bottom());
            self.row_menu(which, at, point(x, y), false, window, cx);
        } else {
            self.column_menu(which, point(x, list.top() + rem * 0.5), false, window, cx);
        }
    }

    /// Keys on a side column.
    fn on_key(&mut self, which: Which, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if asks_for_menu(&event.keystroke) {
            self.keyboard_menu(which, window, cx);
            return;
        }
        let modifiers = event.keystroke.modifiers;
        if modifiers.modified() {
            // A capital letter is typed too.
            if modifiers.shift && modifiers.number_of_modifiers() == 1 {
                self.type_to(which, event, cx);
            }
            return;
        }
        if event.keystroke.key == "space" {
            let side = self.side(which);
            let rows = side.rows.clone().unwrap_or_default();
            if side.typed.read(cx).takes_space(&rows, cx) {
                self.type_on(which, " ", cx);
                cx.stop_propagation();
                return;
            }
        }
        let side = self.side(which);
        let count = side.count();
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
                self.cursor_to(which, to, cx);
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
            _ => {
                self.type_to(which, event, cx);
                return;
            }
        }
        cx.stop_propagation();
    }

    /// A letter goes to the next name with what was typed, as in the list. The key goes on to Windows, which puts an
    /// accent and its letter together.
    fn type_to(&mut self, which: Which, event: &KeyDownEvent, cx: &mut Context<Self>) {
        if let Some(letter) = type_ahead::letter(event) {
            self.type_on(which, &letter, cx);
        }
    }

    /// `typed` goes on with the name being typed.
    fn type_on(&mut self, which: Which, typed: &str, cx: &mut Context<Self>) {
        let side = self.side(which);
        let (ahead, at) = (side.typed.clone(), side.cursor);
        let rows = side.rows.clone().unwrap_or_default();
        if let Some(to) = ahead.update(cx, |ahead, cx| ahead.typed(typed, Some(at), &rows, cx)) {
            self.cursor_to(which, to, cx);
        }
    }

    /// The keyboard goes to a row of a side column.
    fn cursor_to(&mut self, which: Which, row: usize, cx: &mut Context<Self>) {
        let side = self.side_mut(which);
        side.cursor = row;
        side.scroll.scroll_to_item(row, ScrollStrategy::Nearest);
        cx.notify();
    }
}

impl Render for ColumnsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Files that left the window, or were let go of elsewhere, light nothing.
        if !cx.has_active_drag() {
            self.drop_over = None;
            self.onto = None;
        }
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
        let taps = canvas(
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

impl TakesMarks for ColumnsView {
    type List = Which;

    fn onto(&mut self) -> &mut Option<(Which, Onto)> {
        &mut self.onto
    }

    fn item_at<'a>(&'a self, which: Which, at: Point<Pixels>, window: &Window, _: &'a App) -> Option<Held<'a>> {
        let (area, handle) = self.scrolled_by(which);
        let row = (at.y - area.origin.y - handle.offset().y) / space(7.).to_pixels(window.rem_size());
        let entry = (row >= 0.).then(|| self.side(which).entry(saturating_usize(row)))??;
        Some(Held { entry, tab: None })
    }

    fn scrolled_by(&self, which: Which) -> (Bounds<Pixels>, ScrollHandle) {
        let handle = self.side(which).scroll.0.borrow().base_handle.clone();
        (handle.bounds(), handle)
    }
}

impl HoldsFiles for ColumnsView {
    fn held(&mut self) -> &mut HeldFiles {
        &mut self.held
    }
}
