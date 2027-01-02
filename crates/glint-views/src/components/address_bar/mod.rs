//! The address bar: breadcrumbs, editing and completion.
//!
//! The row above the files: Back, Forward, Up and Refresh, the address field (clickable breadcrumbs; a click on empty
//! space or Ctrl+L makes it a text box with completion) and the search box. It follows the active tab of the
//! [`Explorer`] and keeps none of its state. `completion.rs` offers what the box suggests, `flyout.rs` is the chevron
//! menus, `search.rs` and `find.rs` are the search box, `keys.rs` the keys in the fields. Enter, leaving and clearing
//! are [`AddressBarEvent`]s the workspace answers. Every row is built with the kit's start/end helpers, so the Arabic
//! interface mirrors it.

mod completion;
mod field;
mod find;
mod flyout;
mod keys;
mod look;
mod navigate;
mod panes;
mod roots;
mod search;
mod typing;

use crate::components::held_files::HeldFiles;
use crate::components::keyed::keyed;
use crate::components::peek_card::{self, PeekHost};
use crate::components::tab_strip::menu::Popup;
use crate::core_bridge::Core;
use crate::explorer::{
    self, CoreSource, Drive, DriveKind, Explorer, KnownFolder, NavOptions, Refresh, Source, TabId, Visit,
};
use crate::kit::prelude::*;
use crate::{actions, aware, clipboard, i18n, plugins, t, theme};
use completion::{Look, Suggestion, Typed};
use glint_model::entries::FileEntry;
use glint_model::i18n::Language;
use glint_model::location::Location;
use glint_model::mosaic::Mosaic;
use glint_model::plugins::Plugin;
use look::{eased, icon_of, look_icon, suggestion_name, tip};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

/// How far the pointer moves with a crumb held before the folder is dragged out (6 px).
const DRAG_THRESHOLD: f32 = 6.;
/// How wide the field is in the title bar at the most: 960 px at the usual size.
const WIDEST: Rems = rems(60.);
/// How wide a window is, in rems, that has all the bar's buttons.
const ALL_BUTTONS: f32 = 48.;

pub use keys::{ListCancel, ListComplete, ListDown, ListUp};
pub(crate) use roots::{Root, RootKind, roots};

/// A listing with more entries than this is ranked on a background thread rather than while you type.
const RANK_IN_BACKGROUND: usize = 5_000;

/// How long the "copied" check stays on the copy button.
const COPIED_FOR: Duration = Duration::from_millis(1200);

/// What the bar tells the rest of the window. The workspace wires these up; the comments say what each
/// should do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AddressBarEvent {
    /// Give the keyboard to the file list or grid: Escape gave up typing a path or a search, or a path was entered and
    /// opened. With `first`, move to its first item as well (Down arrow out of the search box).
    FocusFiles { first: bool },
    /// Enter in the search box: search the folder and its subfolders.
    RunFind { query: String },
    /// The search text became empty while search results were shown.
    LeaveFind,
    /// The search was cleared (Escape or the clear button; the filter is already empty).
    ClearFind,
    /// Refresh (F5) while search results are shown: run that search again. `scope` is the folder it covers, or This PC
    /// for every drive.
    RerunFind { query: String, scope: Location },
    /// A right click on a part of the path, or a key that asks for its menu: the menu of that folder, at `at` in the
    /// window.
    FolderMenu { folder: Location, at: Point<Pixels> },
}

/// A part of the path that has its folder's menu.
#[derive(Clone, Copy, Debug)]
enum PathPart {
    ThisPc,
    /// The folder this far down the path.
    Crumb(usize),
    /// The folder this far below the one shown.
    Below(usize),
}

/// One breadcrumb as the bar draws it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct CrumbView {
    /// What it shows: a drive by its name, a place by its own, a folder by its name.
    pub(crate) name: String,
    pub(crate) location: Location,
    /// An archive on the way, opened like a folder.
    archive: bool,
    /// The Recycle Bin, Recent or the Gallery: nothing to go into below.
    place: bool,
    /// The drive this root is, for its icon in the "…" menu.
    drive: Option<DriveKind>,
}

impl CrumbView {
    /// This PC, which no path starts with.
    pub(crate) fn this_pc() -> CrumbView {
        CrumbView {
            name: t!("This PC").to_string(),
            location: Location::default(),
            archive: false,
            place: true,
            drive: None,
        }
    }
}

/// The path to the folder `tab` shows, the drive or the place it starts at first; empty for This PC.
pub(crate) fn crumbs_of(explorer: &Explorer, tab: Option<&explorer::Tab>) -> Vec<CrumbView> {
    let Some(tab) = tab else {
        return Vec::new();
    };
    let archive = tab.archive();
    let is_archive =
        |crumb: &Location| archive.is_some_and(|a| crumb.same(&a.path) || crumb.same(&Location::from_path(&a.outer)));
    path_views(explorer, &tab.location, is_archive)
}

/// The folders below the one `tab` shows that it came out of, the nearest first.
fn below_of(explorer: &Explorer, tab: Option<&explorer::Tab>) -> Vec<CrumbView> {
    let Some((tab, deepest)) = tab.and_then(|tab| Some((tab, tab.came_from()?))) else {
        return Vec::new();
    };
    let path = path_views(explorer, deepest, |_| false);
    let above = path.len().saturating_sub(tab.way_down().len());
    path.into_iter().skip(above).collect()
}

/// The path to `location`, each part as the bar names it.
fn path_views(explorer: &Explorer, location: &Location, is_archive: impl Fn(&Location) -> bool) -> Vec<CrumbView> {
    location
        .crumbs()
        .into_iter()
        .enumerate()
        .map(|(i, crumb)| {
            let page = crumb.location.plugin_place().is_some();
            let place = i == 0
                && (page
                    || crumb.location.is_recycle_bin()
                    || crumb.location.is_recent()
                    || crumb.location.is_gallery());
            let drive = (i == 0)
                .then(|| explorer::drive_at(explorer.drives(), &crumb.location))
                .flatten();
            // A drive by its name; a place by its own.
            let name = if i != 0 {
                // A known folder ("Desktop") by the name the sidebar gives it, in the interface's language.
                if let Location::Disk(path) = &crumb.location
                    && explorer.known_id_of(path).is_some()
                {
                    explorer.tab_name(&crumb.location)
                } else {
                    crumb.name
                }
            } else if page {
                explorer.tab_name(&crumb.location)
            } else if place {
                place_name(&crumb.name)
            } else if let Some(drive) = drive {
                explorer::drive_name(drive)
            } else if crumb.location.is_on_device() {
                // It was unplugged.
                crumb.name
            } else {
                // A root that is no drive is shown by its path.
                crumb.location.text().into_owned()
            };
            CrumbView {
                name,
                archive: is_archive(&crumb.location),
                place,
                drive: drive.map(|d| d.kind),
                location: crumb.location,
            }
        })
        .collect()
}

/// Where Back or Forward goes, as its button says: a folder, or a search's results in it.
#[derive(Clone, Debug, PartialEq)]
struct Place {
    location: Location,
    /// The search's words, for a search.
    query: Option<String>,
}

impl Place {
    fn of(visit: &Visit) -> Place {
        Place {
            location: visit.location.clone(),
            query: visit.search_query().map(str::to_string),
        }
    }

    /// Whether `place` says where `visit` is (worked out without making a place).
    fn same(place: Option<&Place>, visit: Option<&Visit>) -> bool {
        match (place, visit) {
            (None, None) => true,
            (Some(place), Some(visit)) => {
                place.location == visit.location && place.query.as_deref() == visit.search_query()
            }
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
    location: Location,
    /// Where Back goes, if anywhere.
    back: Option<Place>,
    /// Where Forward goes, if anywhere.
    forward: Option<Place>,
    tab_state: TabState,
    filter: String,
    editing: bool,
    /// How the panes are laid out, while there are several: what the button at the start shows.
    panes: Option<Mosaic<usize>>,
    pane: usize,
    drives: Arc<[Drive]>,
    known: Arc<[KnownFolder]>,
    /// What the pages of plugins are called.
    plugins: Arc<[Plugin]>,
    crumbs: Vec<CrumbView>,
    /// The folder below that the tab came out of, and the folders down to it.
    came_from: Option<Location>,
    below: Vec<CrumbView>,
    /// What the search box says it searches ("Search {folder}").
    folder_name: String,
    /// The language that the names are in.
    language: Language,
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
        self.tab == explorer.active_tab_id()
            && tab.map_or_else(|| self.location.is_this_pc(), |t| t.location == self.location)
            && self.came_from.as_ref() == tab.and_then(explorer::Tab::came_from)
            && Place::same(self.back.as_ref(), tab.and_then(|t| t.back.last()))
            && Place::same(self.forward.as_ref(), tab.and_then(|t| t.forward.first()))
            && self.tab_state == TabState::of(tab)
            && self.filter == tab.map_or("", |t| t.filter.as_str())
            && self.editing == explorer.editing_address
            && self.same_panes(explorer)
            && self.pane == explorer.active_pane()
            && Arc::ptr_eq(&self.drives, explorer.drives())
            && Arc::ptr_eq(&self.known, explorer.known_folders())
            && Arc::ptr_eq(&self.plugins, explorer.plugins())
            && self.language == i18n::language()
            && self.rtl == i18n::is_rtl()
    }

    /// Whether the panes are laid out as they were. How much room each has isn't looked at: a seam that is dragged would
    /// draw the bar anew at every step.
    fn same_panes(&self, explorer: &Explorer) -> bool {
        let now = explorer.mosaic();
        match &self.panes {
            Some(panes) => explorer.is_split() && panes.same_shape(now) && panes.zoomed() == now.zoomed(),
            None => !explorer.is_split(),
        }
    }

    fn of(explorer: &Explorer) -> Seen {
        let tab = explorer.active_tab();
        let this_pc = Location::default();
        let location = tab.map_or(&this_pc, |t| &t.location);
        // From a page, a search looks on every drive.
        let searched = if location.is_page() { &this_pc } else { location };
        Seen {
            tab: explorer.active_tab_id(),
            back: tab.and_then(|t| t.back.last()).map(Place::of),
            forward: tab.and_then(|t| t.forward.first()).map(Place::of),
            tab_state: TabState::of(tab),
            filter: tab.map(|t| t.filter.clone()).unwrap_or_default(),
            editing: explorer.editing_address,
            panes: explorer.is_split().then(|| explorer.mosaic().clone()),
            pane: explorer.active_pane(),
            folder_name: explorer.tab_name(searched),
            location: location.clone(),
            drives: explorer.drives().clone(),
            known: explorer.known_folders().clone(),
            plugins: explorer.plugins().clone(),
            crumbs: crumbs_of(explorer, tab),
            came_from: tab.and_then(|t| t.came_from().cloned()),
            below: below_of(explorer, tab),
            language: i18n::language(),
            rtl: i18n::is_rtl(),
        }
    }
}

/// What stands between two folders of a path, `across` wide: an arrow along the path, or the stroke that a theme has
/// there. In `color`, or in the color of what it is in.
///
/// Before a folder that stands on a pill or on a tag there is nothing to see: [`are_on_tags`].
pub(crate) fn between_folders(across: Rems, color: Option<Hsla>, cx: &App) -> AnyElement {
    if theme::crumb_style(cx) == glint_model::style::CrumbStyle::Slashes {
        return div()
            .flex_none()
            .w(across)
            .text_center()
            .when_some(color, Styled::text_color)
            .child("/")
            .into_any_element();
    }
    // It points along the path: right in English, left in Arabic.
    let arrow = if i18n::is_rtl() {
        IconName::ChevronLeft
    } else {
        IconName::ChevronRight
    };
    icon(arrow)
        .size(across)
        .flex_none()
        .when_some(color, Styled::text_color)
        .into_any_element()
}

/// Whether each folder of the address stands on a pill or on a tag of its own, so that they are told apart without
/// anything between them.
fn are_on_tags(cx: &App) -> bool {
    use glint_model::style::CrumbStyle;
    matches!(theme::crumb_style(cx), CrumbStyle::Pills | CrumbStyle::Ribbons)
}

/// "This PC" at the start of the crumbs, with its chevron.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Start {
    /// Left out: a bar narrower than 16 rem has the folder you're in instead.
    Gone,
    /// Its picture.
    Picture,
    /// On This PC, where it carries its name.
    Named,
}

/// What stands beside the crumbs in their bar, which its width and the place decide.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Beside {
    root: Start,
    /// The copy button.
    copy: bool,
    /// The "…" for the folders that don't fit: a bar narrower than 9 rem has none.
    dots: bool,
}

/// What the parts of the crumbs' bar need across, each measured by laying it out without drawing it.
struct Needs {
    /// What they were measured for: the crumbs' names, the letters and what stands beside them.
    of: u64,
    /// Each crumb's cell: its button and the chevron after it.
    crumbs: Vec<Pixels>,
    /// The cell of each folder below that the tab came out of.
    below: Vec<Pixels>,
    /// The "…" with its chevron.
    dots: Pixels,
    /// "This PC" with its chevron, when the bar has them.
    root: Pixels,
    /// The copy button, when the bar has one.
    copy: Pixels,
}

/// The row the bar is in.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AddressRow {
    /// Whether it is a low one, for whoever wants the room for the files.
    pub is_low: bool,
    /// How much of it the toolbar takes beside the bar, while it is there.
    pub beside: Option<Pixels>,
}

/// The address bar. See the module notes; build it with [`AddressBar::new`] and place it in the toolbar.
pub struct AddressBar {
    focus: FocusHandle,
    explorer: Entity<Explorer>,
    /// Lists the folders the completion and the menus offer: the explorer's own source in the app.
    source: Rc<dyn Source>,
    seen: Rc<Seen>,

    /// The tallest a menu may be in this window (`kit::menu_max_height`) and under the bar, as of the last frame: the
    /// flyouts are drawn from places that have no window at hand.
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
    /// Whether its words have the keyboard.
    find_focused: bool,
    /// All of the box: its words, and the switches and the button at its end, which Tab goes on to.
    find_area: FocusHandle,
    find_was_open: Option<(bool, Pixels)>,
    find_prev_width: Pixels,
    find_width_turn: usize,
    hints: find::Hints,
    plain: Option<glint_model::plain::Plain>,
    find_timer: Option<Task<()>>,
    /// A crumb pressed, and where: dragged past [`DRAG_THRESHOLD`] with the button down, it drags its folder out.
    crumb_press: Option<(PathBuf, Point<Pixels>)>,
    /// The crumb dragged files are held over, lit while they are, and the wait for its folder to open.
    drop_over: Option<usize>,
    held: HeldFiles,
    /// Where the button that shows how the panes are laid out was drawn, and its menu while it is open.
    panes_at: Rc<Cell<Bounds<Pixels>>>,
    panes_menu: Option<Popup>,
    /// The menu of folders that a press outside closed last, and where that press was: on its button, it is a click on that
    /// too.
    flyout_shut: Option<(flyout::At, Point<Pixels>)>,
    /// The card a parent folder's crumb or arrow shows when the pointer rests on it: what the folder holds.
    peek: Entity<PeekHost>,
    /// What the box's placeholder says now ("Search {folder}"), in the room there is.
    placeholder: SharedString,
    /// How wide its field is at the most, unless it goes from one end of a row of its own to the other.
    widest: Option<Rems>,
    row: AddressRow,

    _subscriptions: Vec<Subscription>,
}

/// What the crumbs' bar keeps from one frame for the next.
#[derive(Default)]
struct Measure {
    /// What its parts need across (`AddressBar::needs`), kept while nothing they depend on changes.
    needs: Option<Rc<Needs>>,
    /// The first crumb shown: those before it are in the "…".
    first: usize,
    /// Where each crumb shown was painted (window coordinates), for the crumb under dragged files, then each folder below.
    cells: Vec<Bounds<Pixels>>,
    /// Where "This PC" was painted.
    root: Option<Bounds<Pixels>>,
}

impl Measure {
    /// Where `part` of a path of `crumbs` folders was painted, when it is on show.
    fn place_of(&self, part: PathPart, crumbs: usize) -> Option<Bounds<Pixels>> {
        let at = match part {
            PathPart::ThisPc => return self.root,
            PathPart::Crumb(i) => i.checked_sub(self.first)?,
            PathPart::Below(i) => crumbs.checked_sub(self.first)? + i,
        };
        self.cells.get(at).copied()
    }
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
        if let Some(aware) = aware::try_shared(cx) {
            subscriptions.push(cx.observe(&aware, |this, _, cx| this.copied_changed(cx)));
        }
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
            find_area: cx.focus_handle(),
            find_was_open: None,
            find_prev_width: px(0.),
            find_width_turn: 0,
            hints: find::Hints::Open(None),
            plain: None,
            find_timer: None,
            crumb_press: None,
            drop_over: None,
            held: HeldFiles::default(),
            panes_at: Rc::default(),
            panes_menu: None,
            flyout_shut: None,
            peek,
            placeholder,
            widest: Some(WIDEST),
            row: AddressRow::default(),
            _subscriptions: subscriptions,
        };
        // A bar built while the explorer is already asking for a path starts typing in it.
        if bar.seen.editing {
            bar.begin_editing(window, cx);
        }
        bar
    }

    /// Whether it has a row of its own and `fills` that: in the title bar it stands in the middle of a wide window.
    pub fn fill(&mut self, fills: bool, cx: &mut Context<Self>) {
        let widest = (!fills).then_some(WIDEST);
        if self.widest != widest {
            self.widest = widest;
            cx.notify();
        }
    }

    /// Says what `row` it is in.
    pub fn stand_in(&mut self, row: AddressRow, cx: &mut Context<Self>) {
        if self.row != row {
            self.row = row;
            cx.notify();
        }
    }

    /// How wide the window is as the bar has it: without the toolbar beside it, which leaves it room for all its buttons.
    fn wide(&self, window: &Window) -> Pixels {
        let wide = window.viewport_size().width;
        self.row
            .beside
            .map_or(wide, |taken| (wide - taken).max(window.rem_size() * ALL_BUTTONS))
    }

    /// How much of the window is under the bar, for what hangs there and has no other place to go.
    fn room_under(&self, window: &Window) -> Pixels {
        // Where it ends with some air under it: in the title bar, or in a row of its own under that.
        let over = if self.widest.is_some() { 3.5 } else { 6. };
        (window.viewport_size().height - window.rem_size() * over).max(px(0.))
    }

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
        self.reopen_hints(cx);
        self.search.update(cx, |input, cx| {
            input.select_all(window, cx);
            input.focus(window, cx);
        });
    }

    /// Whether the address is being typed in.
    #[cfg(any(test, feature = "test-support"))]
    #[must_use]
    pub fn is_editing(&self) -> bool {
        self.editing
    }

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

    /// Refresh (F5): the folder is read again, and what plugins say of it; a search shown is run again by the find part.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        plugins::refresh(cx);
        let refreshing = self.explorer.update(cx, Explorer::refresh);
        match refreshing {
            Refresh::Folder(task) => task.detach(),
            Refresh::Search { query, scope } => cx.emit(AddressBarEvent::RerunFind { query, scope }),
        }
    }

    /// A crumb or menu item: opens the folder here. The keyboard is in the bar until it has opened.
    fn open(&mut self, target: Location, window: &mut Window, cx: &mut Context<Self>) {
        let opening = self.explorer.update(cx, |explorer, cx| {
            explorer.navigate_task(target, NavOptions::default(), cx)
        });
        window.focus(&self.focus, cx);
        Self::close_once_open(opening, window, cx);
    }

    /// Middle click: the folder in a new tab, and you stay where you are.
    fn open_in_new_tab(&mut self, target: Location, cx: &mut Context<Self>) {
        self.explorer
            .update(cx, |explorer, cx| explorer.open_in_new_tab(target, cx));
    }

    /// Asks for the menu of `folder`, a part of the path, at `at`.
    fn ask_for_menu(&mut self, folder: Location, at: Point<Pixels>, cx: &mut Context<Self>) {
        self.peek.update(cx, PeekHost::hide);
        cx.emit(AddressBarEvent::FolderMenu { folder, at });
    }

    /// Starts typing (a click on the empty part of the bar).
    fn start_typing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.focus(window, cx);
    }

    /// Copies the folder's path (the button at the end of the bar), with a check mark for a moment, or says in
    /// `window` that it wasn't copied.
    fn copy_path(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // The clipboard takes the path as text.
        self.copied = clipboard::copy_text(cx, self.seen.location.text().into_owned()).is_ok();
        if !self.copied {
            // No mark from an earlier copy stays to say otherwise.
            cx.notify();
            window.push_notification(clipboard::not_copied(t!("Couldn't copy the path")), cx);
            return;
        }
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
}

impl Render for AddressBar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _span = crate::perf::span("address bar");
        let t = theme::tokens(cx).clone();
        let seen = self.seen.clone();
        let rem = window.rem_size();
        // The list of paths has a line over it.
        self.menu_cap = menu_max_height(window).min((self.room_under(window) - rem * 2.25).max(px(0.)));
        let wide = self.wide(window);
        let sm = wide >= rem * 40.;
        let md = wide >= rem * ALL_BUTTONS;

        // While its menu is open a button has no tooltip, which would lie over it.
        let at = self.flyout.as_ref().map(|flyout| flyout.at);
        let button = |id: &'static str, glyph: IconName, label: SharedString, menu: Option<flyout::At>| {
            let is_open = menu.is_some() && menu == at;
            Button::new(id)
                .ghost()
                .icon(glyph)
                .accessibility_label(label.clone())
                .when(!is_open, |button| button.tooltip(label))
        };
        // Each says where it goes and reads that folder ahead while the pointer is on it; right-click lists the places
        // it can go to.
        let back = button(
            "address-back",
            back_icon(),
            self.history_tip(seen.back.as_ref(), true, cx),
            Some(flyout::At::History(true)),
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
                Some(flyout::At::History(false)),
            )
            .disabled(seen.forward.is_none())
            .on_click(cx.listener(|this, _, _, cx| this.go_forward(cx)))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, _, window, cx| this.open_history(false, window, cx)),
            );
            self.history_button(forward, false, cx)
        });
        let up = button(
            "address-up",
            IconName::ArrowUp,
            keyed("Up ({0})", &[&actions::Up]),
            None,
        )
        .disabled(seen.location.is_this_pc())
        .on_click(cx.listener(|this, _, _, cx| this.go_up(cx)));
        // The spinner stands in for the arrow while the folder loads (a loading button would stop answering).
        let refresh = md.then(|| {
            let words = keyed("Refresh ({0})", &[&actions::Refresh]);
            Button::new("address-refresh")
                .ghost()
                .when(!seen.tab_state.loading, |b| b.icon(IconName::RotateCw))
                .when(seen.tab_state.loading, |b| b.child(Spinner::new().xsmall()))
                .accessibility_label(words.clone())
                .tooltip(words)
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
                    .child(eased("address-up-fade", !seen.location.is_this_pc(), up, cx))
                    .children(refresh),
            )
            .child(omni)
            .children(self.panes_menu.as_ref().map(Popup::element))
    }
}

impl AddressBar {
    /// The card a crumb (or its arrow, with the `hint` that says what pressing it does) asks for: a folder on disk,
    /// whose listing may be known already. Crumbs of places that are no folder and archives have none.
    fn crumb_peek(crumb: &CrumbView, hint: Option<SharedString>) -> Option<peek_card::Target> {
        // The card and its elements are told apart by the folder's key.
        let key = crumb.location.map_key();
        crumb_folder(crumb).is_some().then(|| peek_card::Target {
            key: SharedString::from(format!("crumb-{key}")),
            element: SharedString::from(format!("{}-{key}", if hint.is_some() { "arrow" } else { "crumb" })),
            location: crumb.location.clone(),
            name: SharedString::from(crumb.name.clone()),
            hint,
            read_ahead: true,
        })
    }
}

/// The folder on disk or on a phone that a crumb is, when it can be dragged out: not an archive, the phone itself, This PC,
/// the Recycle Bin, Recent or the Gallery.
fn crumb_folder(crumb: &CrumbView) -> Option<&Path> {
    match &crumb.location {
        Location::Disk(folder) if !crumb.archive => Some(folder),
        Location::Device(folder) if crumb.location.keeper().is_none() => Some(folder),
        _ => None,
    }
}

/// Where `files` that are dropped on a crumb go: into its folder ([`crumb_folder`]), or into the archive or the folder in
/// one that it is, if that takes them.
fn crumb_dest(crumb: &CrumbView, files: &[PathBuf], cx: &App) -> Option<PathBuf> {
    if let Some(folder) = crumb_folder(crumb) {
        return Some(folder.to_path_buf());
    }
    let dest = crumb.location.in_archive_path().then(|| crumb.location.to_path_buf())?;
    crate::drops::are_taken(files, &dest, cx).then_some(dest)
}

#[cfg(test)]
mod tests;
