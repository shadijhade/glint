//! Breadcrumbs, editing and completion.
//!
//! The row above the files: Back, Forward, Up and Refresh, the address field (the folder as clickable
//! breadcrumbs; a click on empty space or Ctrl+L turns it into a text box with completion), and the search
//! box. It follows the active tab of the [`Explorer`](crate::explorer::Explorer) and keeps none of its state:
//! the folder, history, filter and "typing a path" flag all live there.
//!
//! # Where things are
//!
//! - [`AddressBar`] (this file): the bar, its buttons, the address box and its list of suggestions.
//! - `completion.rs`: what the address box offers as you type.
//! - `flyout.rs`: the chevron menus.
//! - `search.rs` (the rules) and `find.rs` (the box and its hints): the search box.
//! - `keys.rs`: arrows, Tab and Escape in the fields.
//!
//! # Not here yet (each is a later part)
//!
//! - **Finding:** the box filters the folder as you type (`Explorer::set_filter`) and, where the index answers at
//!   once, searches below it (`Explorer::find_as_typed`); Enter, leaving and clearing are [`AddressBarEvent`]s
//!   the workspace answers.
//! - **Dragging and dropping:** dropping files on a breadcrumb, dragging a breadcrumb out.
//!
//! # Right to left
//!
//! Every row is built with the kit's start/end helpers, so the Arabic interface mirrors it: Back is on the
//! right, the breadcrumbs read right to left, the first crumbs fold away at the right.

mod completion;
mod field;
mod find;
mod flyout;
mod keys;
mod search;

use crate::components::peek_card::{self, PeekHost};
use crate::core_bridge::Core;
use crate::explorer::{
    self, CoreSource, Drive, DriveKind, Explorer, KnownFolder, NavOptions, Refresh, Source, TabId, Visit,
};
use crate::kit::prelude::*;
use crate::{i18n, state, t, theme};
use completion::{Ask, Look, Suggestion, Typed};
use glint_model::entries::FileEntry;
use glint_model::paths::{THIS_PC, crumbs, in_archive_path, is_gallery, is_recent, is_recycle_bin, same_path};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

/// How far the pointer moves with a crumb held before the folder is dragged out (6 px).
const DRAG_THRESHOLD: f32 = 6.;

pub use keys::{ListAccept, ListCancel, ListComplete, ListDown, ListFirst, ListLast, ListRemove, ListUp};

/// A listing with more entries than this is ranked on a background thread rather than while you type.
const RANK_IN_BACKGROUND: usize = 5_000;

/// How long the "copied" check stays on the copy button.
const COPIED_FOR: Duration = Duration::from_millis(1200);

/// What the bar tells the rest of the window. The workspace wires these up; the comments say what each
/// should do.
#[derive(Clone, Debug, PartialEq)]
pub enum AddressBarEvent {
    /// Give the keyboard to the file list or grid: Escape left a field, or a path was entered and opened.
    /// With `first`, move to its first item as well (Down arrow out of the search box).
    FocusFiles { first: bool },
    /// Enter in the search box: search the folder and its subfolders.
    RunFind { query: String },
    /// The search text became empty while search results were shown.
    LeaveFind,
    /// The search was cleared (Escape or the clear button; the filter is already empty).
    ClearFind,
    /// Refresh (F5) while search results are shown: run that search again.
    RerunFind { query: String, scope: String },
}

/// One breadcrumb as the bar draws it.
#[derive(Clone, Debug, PartialEq)]
struct CrumbView {
    /// What it shows: a drive by its name, a place by its own, a folder by its name.
    name: String,
    path: String,
    /// An archive on the way, opened like a folder.
    archive: bool,
    /// The Recycle Bin, Recent or the Gallery: nothing to go into below.
    place: bool,
    /// The drive this root is, for its icon in the "…" menu.
    drive: Option<DriveKind>,
}

/// Where Back or Forward goes, as its button says: a folder, or a search's results in it.
#[derive(Clone, Debug, PartialEq)]
struct Place {
    path: String,
    /// The search's words, for a search.
    query: Option<String>,
}

impl Place {
    fn of(visit: &Visit) -> Place {
        Place {
            path: visit.path.clone(),
            query: visit.search_query().map(str::to_string),
        }
    }

    /// Whether `place` says where `visit` is (worked out without making a place).
    fn same(place: Option<&Place>, visit: Option<&Visit>) -> bool {
        match (place, visit) {
            (None, None) => true,
            (Some(place), Some(visit)) => place.path == visit.path && place.query.as_deref() == visit.search_query(),
            _ => false,
        }
    }
}

/// What is going on in the tab shown.
#[derive(Clone, Copy, Debug, PartialEq)]
struct TabState {
    /// Its folder is being read.
    loading: bool,
    /// A search of the subfolders is running or has results.
    has_find: bool,
}

impl TabState {
    fn of(tab: Option<&explorer::Tab>) -> TabState {
        TabState {
            loading: tab.is_some_and(|t| t.loading),
            has_find: tab.is_some_and(|t| t.find.is_some()),
        }
    }
}

/// What the bar draws from the explorer, taken once per change so a redraw is cheap and a change that
/// doesn't concern the bar (a selection) doesn't redraw it.
#[derive(Clone, Debug, PartialEq)]
struct Seen {
    tab: TabId,
    path: String,
    /// Where Back goes, if anywhere.
    back: Option<Place>,
    /// Where Forward goes, if anywhere.
    forward: Option<Place>,
    tab_state: TabState,
    filter: String,
    editing: bool,
    dual: bool,
    pane: usize,
    drives: Arc<[Drive]>,
    known: Arc<[KnownFolder]>,
    crumbs: Vec<CrumbView>,
    /// What the search box says it searches ("Search {folder}").
    folder_name: String,
    rtl: bool,
}

/// The names of the fixed places, translated; any other name as it is.
fn place_name(name: &str) -> String {
    match name {
        "This PC" => t!("This PC").to_string(),
        "Recycle Bin" => t!("Recycle Bin").to_string(),
        "Recent" => t!("Recent").to_string(),
        "Gallery" => t!("Gallery").to_string(),
        other => other.to_string(),
    }
}

impl Seen {
    /// Whether [`Seen::of`] would give what this is, worked out without making it (no crumbs, no names): the
    /// explorer changes on every key press, and the bar is told each time.
    fn still(&self, explorer: &Explorer) -> bool {
        let tab = explorer.active_tab();
        let path = tab.map_or(THIS_PC, |t| t.path.as_str());
        self.tab == explorer.active_tab_id()
            && self.path == path
            && Place::same(self.back.as_ref(), tab.and_then(|t| t.back.last()))
            && Place::same(self.forward.as_ref(), tab.and_then(|t| t.forward.first()))
            && self.tab_state == TabState::of(tab)
            && self.filter == tab.map_or("", |t| t.filter.as_str())
            && self.editing == explorer.editing_address
            && self.dual == explorer.is_dual()
            && self.pane == explorer.active_pane()
            && Arc::ptr_eq(&self.drives, explorer.drives())
            && Arc::ptr_eq(&self.known, explorer.known_folders())
            && self.rtl == i18n::is_rtl()
    }

    fn of(explorer: &Explorer) -> Seen {
        let tab = explorer.active_tab();
        let path = tab.map_or(THIS_PC.to_string(), |t| t.path.clone());
        let archive = tab.and_then(|t| t.archive());
        let is_archive = |crumb: &str| archive.is_some_and(|a| same_path(crumb, &a.path) || same_path(crumb, &a.outer));
        let drives = explorer.drives().clone();
        let trail = crumbs(&path);
        let crumbs = trail
            .iter()
            .enumerate()
            .map(|(i, crumb)| {
                let place =
                    i == 0 && (is_recycle_bin(&crumb.path) || is_recent(&crumb.path) || is_gallery(&crumb.path));
                let drive = (i == 0)
                    .then(|| drives.iter().find(|d| same_path(&d.path, &crumb.path)))
                    .flatten();
                // A drive by its name; a place by its own.
                let name = if i != 0 {
                    // A known folder ("Desktop") by the name the sidebar gives it, in the interface's language.
                    if explorer.known_id_of(&crumb.path).is_some() {
                        explorer.tab_name(&crumb.path)
                    } else {
                        crumb.name.clone()
                    }
                } else if place {
                    place_name(&crumb.name)
                } else if let Some(drive) = drive {
                    explorer::drive_name(drive)
                } else {
                    crumb.path.clone()
                };
                CrumbView {
                    name,
                    path: crumb.path.clone(),
                    archive: is_archive(&crumb.path),
                    place,
                    drive: drive.map(|d| d.kind),
                }
            })
            .collect();
        Seen {
            tab: explorer.active_tab_id(),
            back: tab.and_then(|t| t.back.last()).map(Place::of),
            forward: tab.and_then(|t| t.forward.first()).map(Place::of),
            tab_state: TabState::of(tab),
            filter: tab.map(|t| t.filter.clone()).unwrap_or_default(),
            editing: explorer.editing_address,
            dual: explorer.is_dual(),
            pane: explorer.active_pane(),
            folder_name: explorer.tab_name(&path),
            path,
            drives,
            known: explorer.known_folders().clone(),
            crumbs,
            rtl: i18n::is_rtl(),
        }
    }
}

/// What the last frame measured of the crumbs, which decides how many fold into the "…" menu.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Layout {
    /// Crumbs from the start that don't fit and are in the "…" menu.
    folded: usize,
    /// Narrower than 16 rem: "This PC" and its chevron give way to the folder you're in.
    narrow: bool,
    /// Narrower than 9 rem: the "…" goes too.
    tiny: bool,
}

/// The address bar. See the module notes; build it with [`AddressBar::new`] and place it in the toolbar.
pub struct AddressBar {
    focus: FocusHandle,
    explorer: Entity<Explorer>,
    /// Lists the folders the completion and the menus offer: the explorer's own source in the app.
    source: Rc<dyn Source>,
    seen: Rc<Seen>,

    /// The tallest a menu may be in this window (`kit::menu_max_height`), as of the last frame: the flyouts are
    /// drawn from places that have no window at hand.
    menu_cap: Pixels,

    // Typing a path
    edit: Entity<InputState>,
    editing: bool,
    typed: Typed,
    /// Listings by folder while the box is open.
    cache: HashMap<String, Arc<[FileEntry]>>,
    /// The listing of the typed folder, with its cache key, once it has arrived.
    listed: Option<(String, Arc<[FileEntry]>)>,
    listing: Option<(String, Task<()>)>,
    suggestions: Vec<Suggestion>,
    /// The highlighted suggestion, if any.
    active: Option<usize>,
    rank_seq: u64,
    ranking: Option<Task<()>>,

    // The crumbs
    measure: Rc<RefCell<Measure>>,
    copied: bool,
    copied_task: Option<Task<()>>,
    flyout: Option<flyout::Flyout>,
    flyout_seq: u64,

    // The search box
    search: Entity<InputState>,
    find_focused: bool,
    find_was_open: Option<(bool, Pixels)>,
    find_prev_width: Pixels,
    find_width_turn: usize,
    /// The hint the arrow keys have stepped to in the empty search box's popup (recent searches first, then the
    /// filters), as its place in that list. Enter takes it.
    hint_at: Option<usize>,
    plain: Option<glint_model::plain::Plain>,
    find_timer: Option<Task<()>>,
    /// A crumb pressed, and where: dragged past [`DRAG_THRESHOLD`] with the button down, it drags its folder out.
    crumb_press: Option<(String, Point<Pixels>)>,
    /// The crumb dragged files are held over, lit while they are.
    drop_over: Option<usize>,
    /// The card a parent folder's crumb or arrow shows when the pointer rests on it: what the folder holds.
    peek: Entity<PeekHost>,
    /// What the box's placeholder says now ("Search {folder}").
    placeholder: SharedString,

    _subscriptions: Vec<Subscription>,
}

/// What the paint of a frame learned: handed from the measuring callbacks to the next render.
#[derive(Default)]
struct Measure {
    layout: Layout,
    /// How far the crumbs are moved toward the start edge, to close the gap the last folded crumb leaves.
    shift: Pixels,
    /// Where each crumb's cell was painted (window coordinates), for the crumb under dragged files.
    cells: Vec<Bounds<Pixels>>,
}

impl EventEmitter<AddressBarEvent> for AddressBar {}

impl AddressBar {
    /// The bar for the active tab of the app's explorer, listing folders through glint-core. Needs
    /// `explorer::init` and `core_bridge::init` to have run.
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let source: Rc<dyn Source> = Rc::new(CoreSource::new(cx.global::<Core>().app.clone()));
        Self::with_source(source, window, cx)
    }

    /// [`AddressBar::new`] with a source of your own for the folders it lists (tests, tools).
    pub fn with_source(source: Rc<dyn Source>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        keys::ensure_bound(cx);
        let explorer = explorer::explorer(cx);
        let peek = {
            let explorer = explorer.clone();
            cx.new(|cx| PeekHost::new(explorer, cx))
        };
        let seen = Rc::new(Seen::of(explorer.read(cx)));
        let edit = cx.new(|cx| InputState::new(window, cx));
        let placeholder = t!("Search {folder}", folder = seen.folder_name);
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder.clone()));
        let mut subscriptions = vec![
            cx.observe_in(&explorer, window, |this, _, window, cx| this.sync(window, cx)),
            cx.subscribe_in(&edit, window, Self::on_edit_event),
            cx.subscribe_in(&search, window, Self::on_search_event),
            cx.observe_global::<theme::GlintTheme>(|_, cx| cx.notify()),
        ];
        subscriptions.shrink_to_fit();
        let mut bar = Self {
            focus: cx.focus_handle(),
            explorer,
            source,
            seen,
            edit,
            editing: false,
            typed: Typed::default(),
            cache: HashMap::new(),
            listed: None,
            listing: None,
            suggestions: Vec::new(),
            active: None,
            rank_seq: 0,
            ranking: None,
            measure: Rc::new(RefCell::new(Measure::default())),
            copied: false,
            copied_task: None,
            menu_cap: px(600.),
            flyout: None,
            flyout_seq: 0,
            search,
            find_focused: false,
            find_was_open: None,
            find_prev_width: px(0.),
            find_width_turn: 0,
            hint_at: None,
            plain: None,
            find_timer: None,
            crumb_press: None,
            drop_over: None,
            peek,
            placeholder,
            _subscriptions: subscriptions,
        };
        // A bar built while the explorer is already asking for a path starts typing in it.
        if bar.seen.editing {
            bar.begin_editing(window, cx);
        }
        bar
    }

    // ---- What the workspace calls -----------------------------------------------------------------------

    /// Ctrl+L, Ctrl+D and F4 (the `FocusAddress` action): types a path, the whole of it selected.
    pub fn focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.editing {
            self.edit.update(cx, |input, cx| {
                input.select_all(window, cx);
                input.focus(window, cx);
            });
            return;
        }
        self.explorer
            .update(cx, |explorer, cx| explorer.set_editing_address(true, cx));
        // The explorer's change reaches `sync` later; the box opens now.
        let mut seen = (*self.seen).clone();
        seen.editing = true;
        self.seen = Rc::new(seen);
        self.begin_editing(window, cx);
        cx.notify();
    }

    /// Ctrl+F (the `SearchHere` action): into the search box, its text selected.
    pub fn focus_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search.update(cx, |input, cx| {
            input.select_all(window, cx);
            input.focus(window, cx);
        });
    }

    /// Whether the address is being typed in.
    #[cfg(test)]
    pub fn is_editing(&self) -> bool {
        self.editing
    }

    // ---- Following the explorer -------------------------------------------------------------------------

    /// The explorer changed: take what the bar draws, notice a path being asked for, keep the search box in
    /// step with the tab's filter.
    fn sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut tab_changed = false;
        let mut changed = false;
        if !self.seen.still(self.explorer.read(cx)) {
            let seen = Seen::of(self.explorer.read(cx));
            tab_changed = seen.tab != self.seen.tab;
            changed = seen != *self.seen;
            if changed {
                self.seen = Rc::new(seen);
            }
        }
        if tab_changed {
            // Another tab has its own filter, and a menu or pending search belongs to the one before.
            self.find_timer = None;
            self.close_flyout(false, window, cx);
            self.plain = None;
        }
        if self.seen.editing && !self.editing {
            self.begin_editing(window, cx);
        } else if !self.seen.editing && self.editing {
            self.end_editing(window, cx);
        }
        self.sync_search(window, cx);
        if changed {
            cx.notify();
        }
    }

    // ---- Typing a path ----------------------------------------------------------------------------------

    /// The path as the box starts out: the places by name, a folder by its whole path.
    fn typed_path(path: &str) -> String {
        if path == THIS_PC {
            "This PC".to_string()
        } else if is_recycle_bin(path) {
            "Recycle Bin".to_string()
        } else if is_recent(path) {
            "Recent".to_string()
        } else if is_gallery(path) {
            "Gallery".to_string()
        } else {
            path.to_string()
        }
    }

    /// Shows the box with the path in it, all selected, and the keyboard in it.
    fn begin_editing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.editing = true;
        let text = Self::typed_path(&self.seen.path);
        self.edit.update(cx, |input, cx| {
            input.set_value(text, window, cx);
            input.select_all(window, cx);
            input.focus(window, cx);
        });
        self.close_flyout(false, window, cx);
        self.active = None;
        self.refresh_typed(cx);
        cx.notify();
    }

    /// The explorer says the box is done (a folder opened, another tab came up).
    fn end_editing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.editing = false;
        self.suggestions.clear();
        self.active = None;
        self.cache.clear();
        self.listed = None;
        self.listing = None;
        self.ranking = None;
        // The box going away must not take the keyboard with it: the window's keys work from the focused
        // element up, so it stays inside the bar until the window moves it on.
        if self.edit.read(cx).focus_handle(cx).is_focused(window) {
            window.focus(&self.focus, cx);
        }
        cx.notify();
    }

    /// Gives up typing (Escape, a click elsewhere, or a path that opened): the explorer shows the crumbs again.
    fn close_editing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.editing {
            return;
        }
        self.explorer
            .update(cx, |explorer, cx| explorer.set_editing_address(false, cx));
        let mut seen = (*self.seen).clone();
        seen.editing = false;
        self.seen = Rc::new(seen);
        self.end_editing(window, cx);
    }

    fn on_edit_event(
        &mut self,
        _: &Entity<InputState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::Change => {
                self.active = None;
                self.refresh_typed(cx);
                cx.notify();
            }
            InputEvent::PressEnter { .. } => {
                let text = self.edit.read(cx).value().to_string();
                let target = self
                    .active
                    .and_then(|i| self.suggestions.get(i))
                    .map_or(text, |s| s.path.clone());
                self.go(&target, window, cx);
            }
            InputEvent::Blur => {
                if self.editing {
                    self.close_editing(window, cx);
                }
            }
            InputEvent::Focus => {}
        }
    }

    /// Opens what was typed or chosen; the box closes when a folder opened.
    fn go(&mut self, target: &str, window: &mut Window, cx: &mut Context<Self>) {
        let opening = self.explorer.update(cx, |explorer, cx| explorer.go_to(target, cx));
        cx.spawn_in(window, async move |this, cx| {
            if opening.await {
                this.update_in(cx, |this, window, cx| {
                    this.close_editing(window, cx);
                    cx.emit(AddressBarEvent::FocusFiles { first: false });
                })
                .ok();
            }
        })
        .detach();
    }

    /// The typed text changed: which folder to list, and what to offer.
    fn refresh_typed(&mut self, cx: &mut Context<Self>) {
        let text = self.edit.read(cx).value();
        self.typed = completion::split_typed(&text);
        let dir = self.typed.parent_dir.clone();
        if completion::lists_folder(&dir) {
            let key = completion::cache_key(&dir);
            if self.listed.as_ref().is_some_and(|(k, _)| *k == key) {
                // Already have it.
            } else if let Some(entries) = self.cache.get(&key) {
                self.listed = Some((key, entries.clone()));
                self.listing = None;
            } else {
                self.listed = None;
                if self.listing.as_ref().is_none_or(|(k, _)| *k != key) {
                    self.list_folder(&dir, key, cx);
                }
            }
        } else {
            self.listed = None;
            self.listing = None;
        }
        self.rank(cx);
    }

    /// Reads the typed folder without waiting for it.
    fn list_folder(&mut self, dir: &str, key: String, cx: &mut Context<Self>) {
        let reading = self.source.list(dir);
        let asked = key.clone();
        let task = cx.spawn(async move |this, cx| {
            let result = reading.await;
            this.update(cx, |this, cx| {
                if this.listing.as_ref().is_some_and(|(k, _)| *k == asked) {
                    this.listing = None;
                }
                if let Ok(listed) = result {
                    this.cache.insert(asked.clone(), listed.entries.clone());
                    if completion::cache_key(&this.typed.parent_dir) == asked {
                        this.listed = Some((asked, listed.entries));
                        this.rank(cx);
                        cx.notify();
                    }
                }
            })
            .ok();
        });
        self.listing = Some((key, task));
    }

    /// Works out the suggestions for the typed text: at once for a small folder, on a background thread for a
    /// big one (ranking a hundred thousand names mustn't hold up a key press).
    fn rank(&mut self, cx: &mut Context<Self>) {
        self.rank_seq += 1;
        let seq = self.rank_seq;
        let show_hidden = state::settings(cx).show_hidden;
        let entries = self.listed.as_ref().map(|(_, e)| e.clone());
        let big = entries.as_ref().is_some_and(|e| e.len() > RANK_IN_BACKGROUND);
        if !big {
            self.ranking = None;
            self.suggestions = completion::suggest(&Ask {
                typed: &self.typed,
                entries: entries.as_deref(),
                drives: &self.seen.drives,
                known: &self.seen.known,
                show_hidden,
            });
            self.keep_active_in_range();
            return;
        }
        let (typed, drives, known) = (self.typed.clone(), self.seen.drives.clone(), self.seen.known.clone());
        self.ranking = Some(cx.spawn(async move |this, cx| {
            let found = cx
                .background_spawn(async move {
                    completion::suggest(&Ask {
                        typed: &typed,
                        entries: entries.as_deref(),
                        drives: &drives,
                        known: &known,
                        show_hidden,
                    })
                })
                .await;
            this.update(cx, |this, cx| {
                if this.rank_seq == seq {
                    this.suggestions = found;
                    this.keep_active_in_range();
                    this.ranking = None;
                    cx.notify();
                }
            })
            .ok();
        }));
    }

    fn keep_active_in_range(&mut self) {
        if self.active.is_some_and(|i| i >= self.suggestions.len()) {
            self.active = None;
        }
    }

    /// Down: the next suggestion, round to the first.
    fn suggestion_down(&mut self, cx: &mut Context<Self>) {
        let n = self.suggestions.len();
        if n == 0 {
            cx.propagate();
            return;
        }
        self.active = Some(self.active.map_or(0, |i| (i + 1) % n));
        cx.notify();
    }

    /// Up: the previous one, round to the last.
    fn suggestion_up(&mut self, cx: &mut Context<Self>) {
        let n = self.suggestions.len();
        if n == 0 {
            cx.propagate();
            return;
        }
        self.active = Some(match self.active {
            Some(i) if i > 0 => i - 1,
            _ => n - 1,
        });
        cx.notify();
    }

    /// Tab: the highlighted suggestion (or the first) goes into the box, a folder with a separator after it.
    fn complete_suggestion(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(item) = self.suggestions.get(self.active.unwrap_or(0)).cloned() else {
            cx.propagate();
            return;
        };
        let text = self.edit.read(cx).value();
        let next = completion::complete_with(&text, &item);
        self.edit.update(cx, |input, cx| {
            input.set_value(next, window, cx);
            input.focus(window, cx);
        });
        self.active = None;
        self.refresh_typed(cx);
        cx.notify();
    }

    // ---- The buttons ------------------------------------------------------------------------------------

    fn go_back(&mut self, cx: &mut Context<Self>) {
        self.explorer.update(cx, |explorer, cx| explorer.go_back(cx).detach());
    }

    fn go_forward(&mut self, cx: &mut Context<Self>) {
        self.explorer
            .update(cx, |explorer, cx| explorer.go_forward(cx).detach());
    }

    /// What Back's (or Forward's) button says: where it goes.
    fn history_tip(&self, place: Option<&Place>, back: bool, cx: &App) -> SharedString {
        let Some(place) = place else {
            return if back {
                t!("Back (Alt+Left)")
            } else {
                t!("Forward (Alt+Right)")
            };
        };
        // The folder by the name its tab would have ("Local Disk (C:)", "Documents", "This PC").
        let name = || self.explorer.read(cx).tab_name(&place.path);
        match (&place.query, back) {
            // No words: the flat view of the folder.
            (Some(query), true) if query.is_empty() => t!("Back to every file in {place} (Alt+Left)", place = name()),
            (Some(query), false) if query.is_empty() => {
                t!("Forward to every file in {place} (Alt+Right)", place = name())
            }
            (Some(query), true) => t!("Back to the results for “{query}” (Alt+Left)", query = query),
            (Some(query), false) => t!("Forward to the results for “{query}” (Alt+Right)", query = query),
            (None, true) => t!("Back to {place} (Alt+Left)", place = name()),
            (None, false) => t!("Forward to {place} (Alt+Right)", place = name()),
        }
    }

    /// Right-click on Back (or Forward): the places it can go to, nearest first; choosing one goes straight there.
    fn open_history(&mut self, back: bool, window: &mut Window, cx: &mut Context<Self>) {
        let items = self.history_items(back, cx);
        if items.is_empty() {
            return;
        }
        self.open_flyout(flyout::At::History(back), "", None, Some(items), window, cx);
    }

    /// Back's (or Forward's) button with what hangs on it: the folder it goes to read ahead while the pointer is on
    /// it, and its menu of places when that is open.
    fn history_button(&mut self, button: Button, back: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let explorer = self.explorer.clone();
        div()
            .id(if back {
                "address-back-place"
            } else {
                "address-forward-place"
            })
            .relative()
            .flex_none()
            .on_hover(move |hovered, _, cx| {
                if *hovered {
                    Self::read_ahead_history(&explorer, back, cx);
                }
            })
            .child(button)
            .children(self.flyout_menu(flyout::At::History(back), cx))
    }

    /// The pointer is on Back (or Forward): the folder it goes to is read ahead, so the click shows it at once.
    fn read_ahead_history(explorer: &Entity<Explorer>, back: bool, cx: &mut App) {
        explorer.update(cx, |explorer, cx| {
            let Some(tab) = explorer.active_tab() else {
                return;
            };
            let next = if back { tab.back.last() } else { tab.forward.first() };
            let path = next
                .map(|visit| visit.path.clone())
                .filter(|path| !same_path(path, &tab.path));
            if let Some(path) = path {
                explorer.prefetch_folder(&path, cx);
            }
        });
    }

    fn go_up(&mut self, cx: &mut Context<Self>) {
        self.explorer.update(cx, |explorer, cx| explorer.go_up(cx).detach());
    }

    /// Refresh (F5): the folder is read again; a search shown is run again by the find part.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        let refreshing = self.explorer.update(cx, Explorer::refresh);
        match refreshing {
            Refresh::Folder(task) => task.detach(),
            Refresh::Search { query, scope } => cx.emit(AddressBarEvent::RerunFind { query, scope }),
        }
    }

    /// A crumb or menu item: opens the folder here; the keyboard stays in the bar.
    fn open(&mut self, path: String, window: &mut Window, cx: &mut Context<Self>) {
        self.explorer
            .update(cx, |explorer, cx| explorer.navigate(path, NavOptions::default(), cx));
        window.focus(&self.focus, cx);
    }

    /// Middle click: the folder in a new tab, and you stay where you are.
    fn open_in_new_tab(&mut self, path: &str, cx: &mut Context<Self>) {
        self.explorer
            .update(cx, |explorer, cx| explorer.open_in_new_tab(path, cx));
    }

    /// Starts typing (a click on the empty part of the bar).
    fn start_typing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.focus(window, cx);
    }

    /// Copies the folder's path (the button at the end of the bar).
    fn copy_path(&mut self, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(self.seen.path.clone()));
        self.copied = true;
        self.copied_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(COPIED_FOR).await;
            this.update(cx, |this, cx| {
                this.copied = false;
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    /// Dual-pane view: shows the other pane's folder (F6).
    fn switch_pane(&mut self, cx: &mut Context<Self>) {
        self.explorer.update(cx, Explorer::switch_pane);
    }
}

// ---- Drawing --------------------------------------------------------------------------------------------

/// The tooltip builder for `.tooltip(..)` (the kit's tooltip).
/// A navigation button that comes to life when it becomes enabled: it fades up from the dimmed look instead of
/// snapping to it. Disabled buttons are dimmed by the button itself.
fn eased(id: &'static str, enabled: bool, button: impl IntoElement, cx: &App) -> AnyElement {
    let wrap = div().id((id, usize::from(enabled))).flex_none().child(button);
    if !enabled || cx.reduce_motion() {
        return wrap.into_any_element();
    }
    wrap.with_animation((id, 2usize), Animation::new(theme::motion::FAST), |wrap, delta| {
        wrap.opacity(0.45 + 0.55 * delta)
    })
    .into_any_element()
}

/// Nothing is shown while a menu is up: a breadcrumb's name would open over the menu it opened.
fn tip(text: SharedString) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    crate::components::tab_strip::menu::tip(text)
}

static SAMPLE_FOLDER: std::sync::LazyLock<FileEntry> = std::sync::LazyLock::new(|| sample("folder", true));
static SAMPLE_ARCHIVE: std::sync::LazyLock<FileEntry> = std::sync::LazyLock::new(|| sample("archive.zip", false));

fn sample_folder() -> &'static FileEntry {
    &SAMPLE_FOLDER
}

fn sample_archive() -> &'static FileEntry {
    &SAMPLE_ARCHIVE
}

/// The icon and art badge of a [`Look`].
fn look_icon(look: Look, across: Pixels, cx: &App) -> AnyElement {
    let t = theme::tokens(cx);
    match look {
        Look::Known(id) => crate::art::known_folder(id, across, cx).flex_none().into_any_element(),
        Look::Folder => {
            let color = theme::kind_tone(glint_model::file_types::kind_of(sample_folder()), cx).color;
            crate::art::folder(across, color, None, cx)
                .flex_none()
                .into_any_element()
        }
        Look::Archive => crate::art::kind(glint_model::file_types::kind_of(sample_archive()), across, cx)
            .flex_none()
            .into_any_element(),
        Look::Drive(kind) => crate::art::chip(across, theme::place_tone(theme::Place::Drive, cx), drive_icon(kind), cx)
            .flex_none()
            .into_any_element(),
        Look::Recent => crate::art::chip(across, theme::place_tone(theme::Place::Recent, cx), IconName::Clock, cx)
            .flex_none()
            .into_any_element(),
        Look::Gallery => crate::art::chip(
            across,
            theme::place_tone(theme::Place::Gallery, cx),
            IconName::Images,
            cx,
        )
        .flex_none()
        .into_any_element(),
        Look::RecycleBin => crate::art::chip(
            across,
            theme::place_tone(theme::Place::RecycleBin, cx),
            IconName::Trash,
            cx,
        )
        .flex_none()
        .into_any_element(),
        Look::File => icon(IconName::File)
            .size(across)
            .flex_none()
            .text_color(t.muted_foreground)
            .into_any_element(),
        Look::ThisPc => icon(IconName::Monitor)
            .size(across)
            .flex_none()
            .text_color(t.muted_foreground)
            .into_any_element(),
        Look::Search => icon(IconName::Search)
            .size(across)
            .flex_none()
            .text_color(t.primary)
            .into_any_element(),
    }
}

/// A name for the screen and for a person: a known folder in the interface's language.
fn suggestion_name(item: &Suggestion) -> String {
    match item.look {
        Look::Known(id) => i18n::translate(id.name()).to_string(),
        _ => item.name.clone(),
    }
}

impl Render for AddressBar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _span = crate::perf::span("address bar");
        let t = theme::tokens(cx).clone();
        let seen = self.seen.clone();
        let rem = window.rem_size();
        self.menu_cap = crate::kit::menu_max_height(window);
        let viewport = window.viewport_size().width;
        let sm = viewport >= rem * 40.;
        let md = viewport >= rem * 48.;

        let button = |id: &'static str, glyph: IconName, label: SharedString| {
            Button::new(id)
                .ghost()
                .icon(glyph)
                .accessibility_label(label.clone())
                .tooltip(label)
        };
        // Each says where it goes and reads that folder ahead while the pointer is on it; right-click lists the places
        // it can go to.
        let back = button(
            "address-back",
            back_icon(),
            self.history_tip(seen.back.as_ref(), true, cx),
        )
        .disabled(seen.back.is_none())
        .on_click(cx.listener(|this, _, _, cx| this.go_back(cx)))
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(|this, _, window, cx| this.open_history(true, window, cx)),
        );
        let back = self.history_button(back, true, cx);
        // A narrow window shows Forward only when there's somewhere to go.
        let forward = (sm || seen.forward.is_some()).then(|| {
            let forward = button(
                "address-forward",
                forward_icon(),
                self.history_tip(seen.forward.as_ref(), false, cx),
            )
            .disabled(seen.forward.is_none())
            .on_click(cx.listener(|this, _, _, cx| this.go_forward(cx)))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, _, window, cx| this.open_history(false, window, cx)),
            );
            self.history_button(forward, false, cx)
        });
        let up = button("address-up", IconName::ArrowUp, t!("Up (Alt+Up)"))
            .disabled(seen.path == THIS_PC)
            .on_click(cx.listener(|this, _, _, cx| this.go_up(cx)));
        // The spinner stands in for the arrow while the folder loads (a loading button would stop answering).
        let refresh = md.then(|| {
            Button::new("address-refresh")
                .ghost()
                .when(!seen.tab_state.loading, |b| b.icon(IconName::RotateCw))
                .when(seen.tab_state.loading, |b| b.child(Spinner::new().xsmall()))
                .accessibility_label(t!("Refresh (F5)"))
                .tooltip(t!("Refresh (F5)"))
                .on_click(cx.listener(|this, _, _, cx| this.refresh(cx)))
        });

        let omni = self.omni(&t, window, cx);

        row_start()
            .id("address-bar")
            .role(Role::Group)
            .aria_label(t!("Address bar"))
            .test_support()
            .key_context("AddressBar")
            .track_focus(&self.focus)
            .min_w_0()
            .flex_1()
            // In the title bar, whose row is as wide as its contents ask: the bar asks for nothing of its own,
            // so a long path never pushes the window's buttons out of the window.
            .flex_basis(px(0.))
            .justify_center()
            .gap(space(1.5))
            .child(
                row_start()
                    .occlude()
                    .flex_none()
                    .child(eased("address-back-fade", seen.back.is_some(), back, cx))
                    .children(forward.map(|forward| eased("address-forward-fade", seen.forward.is_some(), forward, cx)))
                    .child(eased("address-up-fade", seen.path != THIS_PC, up, cx))
                    .children(refresh),
            )
            .child(omni)
    }
}

impl AddressBar {
    /// The card a crumb (or its arrow, with the `hint` that says what pressing it does) asks for: a folder on disk,
    /// whose listing may be known already. Crumbs of places that are no folder and archives have none.
    fn crumb_peek(crumb: &CrumbView, hint: Option<SharedString>) -> Option<peek_card::Target> {
        crumb_takes_files(crumb).then(|| peek_card::Target {
            key: SharedString::from(format!("crumb-{}", crumb.path)),
            element: SharedString::from(format!(
                "{}-{}",
                if hint.is_some() { "arrow" } else { "crumb" },
                crumb.path
            )),
            path: crumb.path.clone(),
            name: SharedString::from(crumb.name.clone()),
            hint,
            read_ahead: true,
        })
    }
}

/// Whether a folder crumb takes files dropped on it and can be dragged out: a folder on disk, not an archive, This
/// PC, the Recycle Bin, Recent or the Gallery.
fn crumb_takes_files(crumb: &CrumbView) -> bool {
    !crumb.archive
        && !in_archive_path(&crumb.path)
        && !is_recycle_bin(&crumb.path)
        && !is_recent(&crumb.path)
        && !is_gallery(&crumb.path)
        && crumb.path != THIS_PC
}

/// A folder or an archive as a sample entry, which the kinds' colors are taken from.
fn sample(name: &str, dir: bool) -> FileEntry {
    use glint_model::entries::{RawEntry, attr, with_details};
    with_details(
        RawEntry {
            name: name.to_string(),
            dir,
            attrs: if dir { attr::DIRECTORY } else { 0 },
            ..Default::default()
        },
        "",
    )
}

#[cfg(test)]
mod tests;
