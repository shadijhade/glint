//! The command bar: New, Cut, Copy, Paste, Rename, Delete, the view buttons, Tools... It is an island in the middle of
//! the dock under the files (it was a strip over them): the actions sit by the hand, and the files start right under
//! the address.
//!
//! # What the bar is
//!
//! A 2.5 rem tall island for **the active tab**: it keeps no copy of what the explorer holds. [`Facts`] (`facts.rs`) is
//! worked out from the explorer, the settings and the disk usage map when one of them changes, so a draw scans
//! nothing. Buttons act through the workspace's actions (New folder, Cut, Copy, Paste, Rename, Delete, Disk usage,
//! the palette, the view toggles...), through explorer methods (Restore, Extract all, the other pane,
//! the views) or, for what the window owns, through a [`CommandBarEvent`].
//!
//! | Button | Does |
//! |---|---|
//! | New folder, Cut, Copy, Paste, Rename, Delete | the action of that name (the workspace's handler, with Undo) |
//! | New's arrow | the New menu (`menus::new_menu`); a kind chosen is a [`CommandBarEvent::Menu`] |
//! | Copy / Move to the other pane | `Explorer::copy_to_other_pane` |
//! | Compare | [`MenuEvent::Compare`] with the two files shown in its tooltip |
//! | Restore, Delete for good (Recycle Bin) | `Explorer::restore_recycled`; the Delete action (the workspace purges) |
//! | Empty the Recycle Bin | [`MenuEvent::EmptyRecycleBin`] (the window asks first) |
//! | Extract all (archive) | `Explorer::extract_here` |
//! | Tools | the Tools menu: dialogs by [`CommandBarEvent::Menu`] |
//! | List, Grid, Columns, tile sizes | `Explorer::set_view` after taking the disk usage map off; the sizes set `tile_size` |
//! | Disk usage, the palette | the `DiskUsage` and `CommandPalette` actions |
//! | Folder sizes | [`CommandBarEvent::FolderSizes`] |
//! | Hidden items, Preview pane, Dual pane | the `ToggleHidden`, `TogglePreview` and `DualPane` actions |
//! | Compare panes | flips `Explorer::compare_panes` (no handler for its action exists yet) |
//!
//! **Not in this bar.** Sort, Group by and Columns have no menus here: those are the list header's menu and Settings →
//! Files.
//!
//! **Why actions are dispatched through [`CommandBar::dispatch`].** A button doesn't take the keyboard when it is
//! pressed, so with nothing focused an action would start at the window's root and never reach the workspace's
//! handlers; the bar takes the keyboard first in that case.
//!
//! # Folding
//!
//! As its place narrows its labels go, then buttons move into menus (see [`Folding`]). Cut, Copy, Rename and
//! Delete are in it only while something is selected. The widths are measured as docs/architecture/ui.md says: three canvases
//! record the place's (the dock's), the left group's and the right group's widths while painting
//! and ask for another frame with `window.on_next_frame` (never `cx.notify` during a draw); the next render hands
//! them to [`Folding::settle`]. A bar that has just been laid out may show one frame at its old fold.
//!
//! # Wiring
//!
//! 1. Make it once per window, beside the panes: `let bar = cx.new(|cx| CommandBar::new(window, cx));` and
//!    subscribe: `cx.subscribe_in(&bar, window, Workspace::on_command_bar_event)`.
//! 2. **Place it over the middle of the dock** (the status bar's row at the foot of the sheet): a layer the size of the
//!    dock holding the bar's view, which centers its island there and measures the dock's width. Tell it how much room
//!    each side keeps for the status bar's words with [`CommandBar::set_side_room`]; the window reads
//!    [`CommandBar::widths`] to tell the status bar how much is left beside the island. Its menus open upward. It is
//!    drawn for every place, This PC included (its folder buttons are greyed there).
//! 3. Its Disk usage button has the accessible name "Disk usage", which a window must not have twice.
//! 4. Handle [`CommandBarEvent`]: see its variants.
//! 5. Call [`CommandBar::set_folder_sizes_running`] from the folder sizes part when it starts and ends.

mod facts;
mod groups;
mod menus;
/// What Paste would paste, in words.
pub mod paste;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_paste;

pub use facts::{Facts, Folding, MOST, Pair};
pub use menus::{Pick, keyed, keyed_with, keys_of};

use crate::actions;
use crate::components::basket_drawer::{BasketDrawer, BasketDrawerEvent};
use crate::components::disk_usage;
use crate::components::menus::{MenuEvent, MenuView, MenuViewEvent, Node, Run, Task as MenuTask, visible_items};
use crate::components::preview;
use crate::components::viz;
use crate::core_bridge;
use crate::explorer::{self, Explorer};
use crate::kit::prelude::*;
use crate::platform::dragdrop::{Answer, Under};
use crate::theme::{self, Tokens};
use crate::{aware, i18n, state, t};
use glint_model::aware::Clip;
use glint_model::format::plural;
use glint_model::grid::{TileSize, zoom_tiles};
use glint_model::num::saturating_u32;
use glint_model::store::ViewMode;
use gpui_kit::{Anchor, Stateful, anchored, deferred};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::future::Future;
use std::hash::{Hash, Hasher};
use std::pin::Pin;
use std::rc::Rc;
use std::time::{Duration, Instant};

/// The island's height: `h-10`.
const HEIGHT: f32 = 10.;
/// The island's own padding and its divider, in rems: what it is wider than its two groups by.
const ISLAND_PAD: f32 = 1.75;
/// What the island keeps for itself, in rems, before it leaves any room at its sides
/// ([`CommandBar::set_side_room`]): between this and the width at which both sides have their room, the island's
/// room stays as it is while the sides grow, so a narrower place never has more room for it than a wider one.
const ISLAND_FIRST: f32 = 30.;
/// What the island adds to its two groups besides its border, in rems: its padding and its divider with its margins.
const ISLAND_OWN: f32 = 1.25;
/// The island's border, in pixels (one at each side, one px wide, and the divider's own line).
const ISLAND_BORDER: f32 = 3.;
/// A press that closed a menu is the press of the button that opened it if it comes this soon after.
const SAME_PRESS: Duration = Duration::from_millis(300);

/// What the window should do for the bar.
#[derive(Clone, Debug, PartialEq)]
pub enum CommandBarEvent {
    /// A menu row chose something a dialog or another part does: hand it to the window's `MenuEvent` handler
    /// (`Workspace::menu_command`), which already knows every one the bar sends: the Tools menu's dialogs
    /// (`XRay`, `Timeline`, `History`, `Cleanup`, `Share`,
    /// `Defender`), the New menu's kinds (`NewTextDocument`,
    /// `NewOfKind`), `Compare`, `EmptyRecycleBin` and `InstallTool` (a project needs a tool Glint can fetch).
    Menu(MenuEvent),
    /// Folder sizes: measure every folder here (`stop` false), or stop measuring (`stop` true, when the bar said
    /// it was running). The window tells the bar when it starts and ends with
    /// [`CommandBar::set_folder_sizes_running`].
    FolderSizes {
        /// Stop what is running.
        stop: bool,
    },
}

type Fut<T> = Pin<Box<dyn Future<Output = Result<T, String>> + Send>>;

/// What the bar reads and starts that isn't the explorer: glint-core in the app, fakes in tests.
#[derive(Clone)]
pub struct Sources {
    /// Opens a terminal window in a folder.
    pub terminal: Rc<dyn Fn(String) -> Fut<()>>,
}

impl Sources {
    /// glint-core.
    pub fn core() -> Sources {
        Sources {
            terminal: Rc::new(|folder| {
                Box::pin(async move {
                    glint_core::shell::open_terminal(folder.into())
                        .await
                        .map_err(|e| e.to_string())
                })
            }),
        }
    }

    /// No terminal opens (tests).
    #[cfg(test)]
    pub fn empty() -> Sources {
        Sources {
            terminal: Rc::new(|_| Box::pin(async { Ok(()) })),
        }
    }
}

/// What the bar's three canvases saw the last time it was painted.
#[derive(Default)]
struct Measured {
    bar: Cell<f32>,
    left: Cell<f32>,
    right: Cell<f32>,
    /// The island's own box, inside its border.
    island: Cell<f32>,
    /// The fold and the signature the painted frame was drawn with.
    fold: Cell<usize>,
    signature: Cell<u64>,
}

/// A menu on screen.
struct OpenMenu {
    view: Entity<MenuView>,
    at: Point<Pixels>,
    /// Which button opened it.
    by: &'static str,
    /// What had the keyboard before it.
    focus: Option<FocusHandle>,
    _subscription: Subscription,
}

/// The command bar for the active tab.
pub struct CommandBar {
    explorer: Entity<Explorer>,
    sources: Sources,
    focus: FocusHandle,
    facts: Facts,
    /// The explorer, the settings or the map changed since `facts` was made.
    dirty: bool,
    folding: Folding,
    /// The room kept free at each side of the island's place, in rems (see `set_side_room`).
    side_room: f32,
    measured: Rc<Measured>,
    /// The island's width easing from one size to the next.
    ease: Ease,
    /// What the island is wider than its two groups by (padding, border, divider), in rems, as last measured
    /// while it was free to size itself.
    overhead: f32,
    /// The island was held to a width in the last frame.
    was_pinned: bool,
    /// Where the buttons that open menus were painted, by name.
    anchors: Rc<RefCell<HashMap<&'static str, Bounds<Pixels>>>>,
    /// Folder sizes are being measured (the window says so).
    sizing: bool,
    menu: Option<OpenMenu>,
    /// What is on the clipboard, as the Aware entity last said.
    clip: Clip,
    /// Counts the times files arrived on the clipboard, so Paste's ring turns once for each.
    clip_turn: u64,
    /// How many items the basket holds: its pill is in the island only while this is more than none.
    basket: usize,
    /// The basket's drawer, opened over its pill.
    drawer: Entity<BasketDrawer>,
    /// What had the keyboard before the drawer took it.
    drawer_focus: Option<FocusHandle>,
    /// The button whose menu a press closed last, and when.
    dismissed: Option<(&'static str, Instant)>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<CommandBarEvent> for CommandBar {}

impl CommandBar {
    /// The bar for the explorer's active tab, opening terminals through glint-core.
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::with_sources(window, cx, Sources::core())
    }

    /// The same, reading from `sources` (tests give fakes).
    pub fn with_sources(window: &mut Window, cx: &mut Context<Self>, sources: Sources) -> Self {
        let explorer = explorer::explorer(cx);
        let mut subscriptions = vec![
            // Anything the explorer changes may change a button: the facts are made again on the next draw.
            cx.observe(&explorer, |this: &mut Self, _, cx| {
                this.dirty = true;
                cx.notify();
            }),
            // Show hidden items, the preview pane and the tile size are settings.
            cx.observe_global::<state::UiState>(|this: &mut Self, cx| {
                this.dirty = true;
                cx.notify();
            }),
        ];
        // The map's state (a tab shows it or not) lives in disk_usage.
        let usage = disk_usage::shared(cx);
        subscriptions.push(cx.observe(&usage, |this: &mut Self, _, cx| {
            this.dirty = true;
            cx.notify();
        }));
        // The clipboard changing.
        if let Some(aware) = aware::try_shared(cx) {
            subscriptions.push(cx.observe(&aware, |this: &mut Self, _, cx| {
                this.dirty = true;
                cx.notify();
            }));
        }
        let drawer = cx.new(BasketDrawer::new);
        subscriptions.push(cx.observe(&drawer, |_, _, cx| cx.notify()));
        subscriptions.push(cx.subscribe_in(&drawer, window, Self::on_drawer_event));
        CommandBar {
            explorer,
            sources,
            focus: cx.focus_handle(),
            facts: Facts::none(),
            dirty: true,
            folding: Folding::default(),
            side_room: 0.,
            measured: Rc::new(Measured::default()),
            ease: Ease::default(),
            overhead: ISLAND_OWN + ISLAND_BORDER / 16.,
            was_pinned: false,
            anchors: Rc::new(RefCell::new(HashMap::new())),
            sizing: false,
            menu: None,
            clip: Clip::Empty,
            clip_turn: 0,
            basket: 0,
            drawer,
            drawer_focus: None,
            dismissed: None,
            _subscriptions: subscriptions,
        }
    }

    /// What the bar's buttons depend on, as of the last draw (tests).
    #[cfg(test)]
    pub fn facts(&self) -> &Facts {
        &self.facts
    }

    /// How far the bar is folded now: 0 shows every label, 6 is the narrowest.
    #[cfg(test)]
    pub fn fold(&self) -> usize {
        self.folding.fold()
    }

    /// Whether a menu of the bar is open.
    #[cfg(test)]
    pub fn menu_open(&self) -> bool {
        self.menu.is_some()
    }

    /// The menu on screen, for tests and screen-reader checks.
    #[cfg(test)]
    pub fn menu_view(&self) -> Option<&Entity<MenuView>> {
        self.menu.as_ref().map(|open| &open.view)
    }

    /// The room, in rems, the island leaves free at each side of its place once that is wide enough: the window
    /// puts the status bar's words there (none by default: alone, the island may take the whole width).
    pub fn set_side_room(&mut self, rems: f32, cx: &mut Context<Self>) {
        // The room is a value the window assigns: the same bits skip a repaint.
        if self.side_room.to_bits() != rems.to_bits() {
            self.side_room = rems;
            cx.notify();
        }
    }

    /// What the last paint measured, in pixels: the width of the island's place (the dock) and of the island
    /// itself. Zeros until it has been drawn once.
    pub fn widths(&self, rem: f32) -> (f32, f32) {
        let m = &self.measured;
        let island = if m.left.get() > 0. && m.right.get() > 0. {
            m.left.get() + m.right.get() + rem * ISLAND_PAD
        } else {
            0.
        };
        (m.bar.get(), island)
    }

    /// Folder sizes are being measured (or stopped): the button says Stop while they are.
    pub fn set_folder_sizes_running(&mut self, running: bool, cx: &mut Context<Self>) {
        if self.sizing != running {
            self.sizing = running;
            cx.notify();
        }
    }

    // ---- Reading ---------------------------------------------------------------------------------------------

    /// Makes the facts again.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        self.dirty = false;
        let facts = {
            let explorer = self.explorer.read(cx);
            let mapped = explorer
                .active_tab()
                .is_some_and(|tab| tab.find.is_none() && disk_usage::shows(cx, tab.id));
            Facts::read(explorer, mapped, state::settings(cx))
        };
        let clip = aware::try_shared(cx)
            .map(|aware| aware.read(cx).clip().clone())
            .unwrap_or_default();
        if clip != self.clip && matches!(clip, Clip::Files { .. }) {
            self.clip_turn += 1;
        }
        self.clip = clip;
        self.basket = self.explorer.read(cx).basket().len();
        let here = facts.folder.in_folder && !facts.shows.find && !facts.access.read_only;
        self.drawer.update(cx, |drawer, cx| drawer.set_here(here, cx));
        self.facts = facts;
    }

    /// What the measurements depend on: the buttons there are, the text size and the language. When it changes
    /// the bar measures again.
    fn signature(&self, rem: f32) -> u64 {
        let f = &self.facts;
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        (
            f.panes.dual,
            f.pair.is_some(),
            // Cut, Copy, Rename and Delete are there only while something is selected.
            f.selected > 0,
            f.access.read_only,
            f.access.closed,
            f.access.bin,
            f.whole_archive.is_some(),
            self.sizing,
            i18n::is_rtl(),
            saturating_u32(rem * 10.),
        )
            .hash(&mut hasher);
        // What else comes and goes with the place.
        (
            f.folder.in_folder,
            f.shows.find,
            f.folder.has_folders,
            f.folder.can_flat || f.shows.flat,
            f.view == ViewMode::Grid && !f.shows.mapped,
            f.shows.mapped,
            f.panes.dual && f.panes.other,
            f.can_view(),
        )
            .hash(&mut hasher);
        // Paste's words change how much room the island needs.
        (paste::paste_words(&self.clip), self.basket).hash(&mut hasher);
        hasher.finish()
    }

    // ---- Doing -------------------------------------------------------------------------------------------------

    /// Runs a workspace action as its key would. A button doesn't take the keyboard when pressed, so with
    /// nothing focused the action would start at the window's root and miss the workspace's handlers: the bar
    /// takes the keyboard first then.
    pub fn dispatch(&self, action: Box<dyn Action>, window: &mut Window, cx: &mut App) {
        if window.focused(cx).is_none() {
            self.focus.focus(window, cx);
        }
        window.dispatch_action(action, cx);
    }

    /// List, grid or columns for the active tab: a map it showed goes first.
    fn choose_view(&self, view: ViewMode, cx: &mut App) {
        let explorer = self.explorer.clone();
        let tab = explorer.read(cx).active_tab_id();
        disk_usage::set(cx, tab, false);
        explorer.update(cx, |e, cx| e.set_view(view, None, cx));
    }

    /// A tile size for the grid, shown as a grid.
    fn choose_tiles(&self, size: TileSize, cx: &mut App) {
        state::update(cx, |settings| settings.tile_size = size);
        self.choose_view(ViewMode::Grid, cx);
    }

    /// Highlight the differences between the two panes, or stop (the explorer computes the comparison).
    fn toggle_compare_panes(&self, cx: &mut App) {
        self.explorer.update(cx, Explorer::toggle_compare_panes);
    }

    /// Restore from the Recycle Bin: the selection goes back where each item was deleted from.
    fn restore(&self, cx: &mut App) {
        let entries = facts::selected_entries(self.explorer.read(cx));
        self.explorer
            .update(cx, |_, cx| Explorer::restore_recycled(&entries, cx).detach());
    }

    /// Does what a row of the bar's own menus asked.
    fn pick(&mut self, pick: &Pick, window: &mut Window, cx: &mut Context<Self>) {
        let action = |action: Box<dyn Action>, this: &Self, window: &mut Window, cx: &mut Context<Self>| {
            this.dispatch(action, window, cx);
        };
        match *pick {
            Pick::Hidden => action(Box::new(actions::ToggleHidden), self, window, cx),
            Pick::Preview => action(Box::new(actions::TogglePreview), self, window, cx),
            Pick::Flat => action(Box::new(actions::FlatView), self, window, cx),
            Pick::Dual => action(Box::new(actions::DualPane), self, window, cx),
            Pick::ComparePanes => self.toggle_compare_panes(cx),
            Pick::View(view) => self.choose_view(view, cx),
            Pick::Tiles(size) => self.choose_tiles(size, cx),
            Pick::Larger => {
                let size = zoom_tiles(self.facts.tile_size.as_str(), 1);
                self.choose_tiles(size, cx);
            }
            Pick::Smaller => {
                let size = zoom_tiles(self.facts.tile_size.as_str(), -1);
                self.choose_tiles(size, cx);
            }
            Pick::Palette => action(Box::new(actions::CommandPalette), self, window, cx),
            Pick::DiskUsage => action(Box::new(actions::DiskUsage), self, window, cx),
            Pick::FolderSizes => {
                let stop = self.sizing;
                cx.emit(CommandBarEvent::FolderSizes { stop });
            }
            Pick::CopyToOther => self
                .explorer
                .update(cx, |e, cx| e.copy_to_other_pane(false, None, cx).detach()),
            Pick::MoveToOther => self
                .explorer
                .update(cx, |e, cx| e.copy_to_other_pane(true, None, cx).detach()),
        }
    }

    /// A terminal window in the folder shown ("Open in Terminal"), telling the person if it can't.
    fn open_terminal(&self, folder: String, window: &mut Window, cx: &mut Context<Self>) {
        let opening = (self.sources.terminal)(folder);
        cx.spawn_in(window, async move |_, cx| {
            if let Err(reason) = core_bridge::run(opening).await.and_then(|opened| opened) {
                let _ = cx.update(|window, cx| {
                    window.push_notification(Notification::error(reason).title(t!("Couldn't open a terminal")), cx);
                });
            }
        })
        .detach();
    }

    // ---- Menus -------------------------------------------------------------------------------------------------

    /// Shows `nodes` under the button `by`, taking the keyboard.
    fn open_menu(
        &mut self,
        by: &'static str,
        nodes: Vec<Node>,
        label: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The press that closed this button's menu is this click's own: it closes the menu, not opens it again.
        if self
            .dismissed
            .take()
            .is_some_and(|(button, at)| button == by && at.elapsed() < SAME_PRESS)
        {
            return;
        }
        let nodes = visible_items(nodes);
        if nodes.is_empty() {
            return;
        }
        self.close_menu(false, window, cx);
        let anchor = self.anchors.borrow().get(by).copied();
        let rtl = i18n::is_rtl();
        // Over the button, at its start edge (the island is at the foot of the window): the menu opens upward
        // and toward the end (toward the start in Arabic).
        let at = match anchor {
            Some(bounds) => point(if rtl { bounds.right() } else { bounds.left() }, bounds.top() - px(6.)),
            None => point(px(8.), window.viewport_size().height - px(56.)),
        };
        let focus = window.focused(cx);
        let view = cx.new(|cx| MenuView::new(nodes, label, cx));
        view.update(cx, |view, cx| view.focus(window, cx));
        let subscription = cx.subscribe_in(&view, window, |this, _, event: &MenuViewEvent, window, cx| {
            this.on_menu_view(event.clone(), window, cx);
        });
        self.menu = Some(OpenMenu {
            view,
            at,
            by,
            focus,
            _subscription: subscription,
        });
        // A native preview draws above GPUI: it steps aside while the menu covers it.
        preview::cover(cx);
        cx.notify();
    }

    /// Closes the menu without choosing anything; `give_back` returns the keyboard to what had it.
    fn close_menu(&mut self, give_back: bool, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(open) = self.menu.take() {
            preview::uncover(cx);
            if let (true, Some(focus)) = (give_back, open.focus) {
                focus.focus(window, cx);
            }
            cx.notify();
        }
    }

    fn on_menu_view(&mut self, event: MenuViewEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = self.menu.take() else { return };
        preview::uncover(cx);
        cx.notify();
        match event {
            MenuViewEvent::Chose(run) => {
                if let Some(focus) = &open.focus {
                    focus.focus(window, cx);
                }
                self.run_chosen(run, window, cx);
            }
            MenuViewEvent::Dismissed => {
                // A press on the button that opened it closed the menu: that button's click is the same press.
                let on_its_button = self
                    .anchors
                    .borrow()
                    .get(open.by)
                    .is_some_and(|bounds| bounds.contains(&window.mouse_position()));
                self.dismissed = on_its_button.then(|| (open.by, Instant::now()));
                // Escape gives the keyboard back; a press outside lets the thing pressed have it, unless that took
                // nothing.
                if let Some(focus) = open.focus.clone() {
                    let menu = open.view.read(cx).focus_handle(cx);
                    window.defer(cx, move |window, cx| {
                        if window.focused(cx).is_none_or(|now| now == menu) {
                            focus.focus(window, cx);
                        }
                    });
                }
            }
        }
    }

    /// Does what a chosen row says.
    fn run_chosen(&mut self, run: Run, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(pick) = Pick::of(&run) {
            return self.pick(&pick, window, cx);
        }
        match run {
            Run::Command(command) => self.dispatch(command.action(), window, cx),
            Run::Do(MenuTask::OpenTerminal(folder)) => self.open_terminal(folder, window, cx),
            Run::Ask(event) => cx.emit(CommandBarEvent::Menu(event)),
            Run::Do(_) | Run::Nothing => {}
        }
    }

    fn show_new(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let kinds = self.explorer.update(cx, Explorer::new_kinds);
        self.open_menu("new", menus::new_menu(&kinds), t!("New"), window, cx);
    }

    fn show_sizes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let nodes = menus::sizes_menu(self.facts.tile_size);
        self.open_menu("sizes", nodes, t!("Tile size in the grid"), window, cx);
    }

    fn show_tools(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let selected = facts::selected_entries(self.explorer.read(cx));
        let nodes = menus::tools_menu(&self.facts, &selected, self.folding.fold(), self.sizing);
        self.open_menu("tools", nodes, t!("Tools"), window, cx);
    }

    /// Opens the basket's drawer over its pill, or closes it (Alt+B, the pill). With nothing in the basket it says
    /// so instead.
    pub fn toggle_basket(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.drawer.read(cx).is_open() {
            self.drawer.update(cx, |drawer, cx| drawer.close(window, cx));
            return;
        }
        if self.explorer.read(cx).basket().is_empty() {
            window.push_notification(
                Notification::info(t!("Ctrl+Shift+B puts the selection in it, from any folder."))
                    .title(t!("The basket is empty")),
                cx,
            );
            return;
        }
        self.close_menu(false, window, cx);
        self.drawer_focus = window.focused(cx);
        self.drawer.update(cx, |drawer, cx| drawer.open(window, cx));
        // A native preview draws above GPUI: it steps aside while the drawer covers it.
        preview::cover(cx);
        cx.notify();
    }

    /// The drawer closed, or chose a job.
    fn on_drawer_event(
        &mut self,
        _: &Entity<BasketDrawer>,
        event: &BasketDrawerEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            BasketDrawerEvent::Menu(menu) => cx.emit(CommandBarEvent::Menu(menu.clone())),
            BasketDrawerEvent::Closed => {
                preview::uncover(cx);
                if let Some(focus) = self.drawer_focus.take() {
                    focus.focus(window, cx);
                }
                cx.notify();
            }
            BasketDrawerEvent::Dismissed => {
                preview::uncover(cx);
                self.drawer_focus = None;
                cx.notify();
            }
        }
    }

    /// The basket's menu: what can be done with what it holds, and what it holds. What was moved or deleted since
    /// it was filled is dropped first, so the menu says what is true.
    fn show_basket(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let pruning = self.explorer.update(cx, Explorer::prune_basket);
        cx.spawn_in(window, async move |this, cx| {
            pruning.await;
            this.update_in(cx, |this, window, cx| {
                let items = this.explorer.read(cx).basket().to_vec();
                let nodes = menus::basket_menu(&items, &this.facts);
                this.open_menu("basket", nodes, t!("Basket"), window, cx);
            })
            .ok();
        })
        .detach();
    }

    fn show_view(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let nodes = menus::view_menu(&self.facts, self.folding.fold());
        self.open_menu("view", nodes, t!("View"), window, cx);
    }

    fn show_edits(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let nodes = menus::edits_menu(&self.facts);
        self.open_menu("edits", nodes, t!("Cut, copy, paste, rename, delete"), window, cx);
    }
}

// ---- Drawing the buttons ------------------------------------------------------------------------------------

/// A ghost button in the bar's colors: muted until hovered, tinted with the accent while it is pressed.
fn ghost(cx: &App, t: &Tokens, id: impl Into<ElementId>, pressed: bool, labelled: bool) -> Button {
    let clear = hsla(0., 0., 0., 0.);
    Button::new(id).custom(
        ButtonCustomVariant::new(cx)
            .color(if pressed { t.primary.opacity(0.15) } else { clear })
            .foreground(if pressed {
                t.primary
            } else if labelled {
                t.foreground
            } else {
                t.muted_foreground
            })
            .hover(if pressed { t.primary.opacity(0.2) } else { t.accent })
            .active(if pressed { t.primary.opacity(0.25) } else { t.accent }),
    )
}

/// An icon button: its tooltip is its name. `pressed` makes it a toggle.
fn tool(cx: &App, t: &Tokens, id: &'static str, icon: IconName, name: SharedString, pressed: Option<bool>) -> Button {
    let button = ghost(cx, t, id, pressed == Some(true), false)
        .icon(icon)
        .accessibility_label(name.clone())
        .tooltip(name);
    match pressed {
        Some(on) => button.toggled(on),
        None => button,
    }
}

/// What a [`word`] button shows and does.
struct Word {
    id: &'static str,
    icon: IconName,
    label: SharedString,
    /// The word is drawn (the bar has the room); it stays the button's accessible name either way.
    shown: bool,
    tip: SharedString,
    /// `Some` for a toggle, whether it is on.
    pressed: Option<bool>,
}

/// A button with a word beside its icon; the word goes when the bar folds, and stays its accessible name.
fn word(cx: &App, t: &Tokens, spec: Word) -> Button {
    let Word {
        id,
        icon,
        label,
        shown,
        tip,
        pressed,
    } = spec;
    let button = ghost(cx, t, id, pressed == Some(true), true)
        .icon(icon)
        .accessibility_label(label.clone())
        .tooltip(tip);
    let button = if shown { button.label(label) } else { button };
    match pressed {
        Some(on) => button.toggled(on),
        None => button,
    }
}

/// A button that opens a menu. With its word it is a [`word`] with the kit's arrow at its end. Folded to its
/// picture, the kit would size it as a square and cut the arrow off: the picture and a small arrow are its
/// content instead, and the button is as wide as the two.
fn menu_word(
    cx: &App,
    t: &Tokens,
    id: &'static str,
    picture: IconName,
    label: SharedString,
    shown: bool,
    tip: SharedString,
) -> Button {
    if shown {
        return word(
            cx,
            t,
            Word {
                id,
                icon: picture,
                label,
                shown: true,
                tip,
                pressed: None,
            },
        )
        .dropdown_caret(true);
    }
    ghost(cx, t, id, false, true)
        .accessibility_label(label)
        .tooltip(tip)
        .child(
            row_start()
                .items_center()
                .gap(space(0.5))
                .child(icon(picture).size_4())
                .child(icon(IconName::ChevronDown).size_3().opacity(0.6)),
        )
}

/// The little arrow beside a button that opens a menu.
fn arrow(cx: &App, t: &Tokens, id: &'static str, name: SharedString) -> Button {
    ghost(cx, t, id, false, false)
        .icon(IconName::ChevronDown)
        .xsmall()
        .accessibility_label(name.clone())
        .tooltip(name)
}

/// `el` fading in over a short moment when it first arrives (a button that comes with the selection or the place);
/// it stays as it is while it is there, and is plain with reduce motion. `key` makes a fresh fade when it changes.
fn fade(name: &'static str, key: usize, el: Div, cx: &App) -> AnyElement {
    if cx.reduce_motion() {
        return el.into_any_element();
    }
    el.with_animation(
        (name, key),
        Animation::new(theme::motion::FAST).with_easing(theme::motion::glide),
        Styled::opacity,
    )
    .into_any_element()
}

/// How the island's width moves from one size to the next: easing between the two, not jumping, while buttons
/// come and go or a label changes length. Pure arithmetic over measured widths and the clock.
#[derive(Default)]
struct Ease {
    /// The width the island rests at (the last one settled on).
    shown: Option<f32>,
    /// The move in flight: where it started, where it goes, when.
    going: Option<(f32, f32, Instant)>,
    /// The dock's width the last time, and when it last changed (a window being resized snaps).
    dock: f32,
    dock_moved: Option<Instant>,
}

/// How long the island takes to find its new width.
const EASE: Duration = theme::motion::BASE;
/// A resize of the window snaps for this long after the last change of the dock's width.
const RESIZING: Duration = Duration::from_millis(250);

impl Ease {
    /// What the island is drawn at now.
    fn current(&self, now: Instant) -> Option<f32> {
        match self.going {
            Some((from, to, at)) => {
                let t = (now.saturating_duration_since(at).as_secs_f32() / EASE.as_secs_f32()).clamp(0., 1.);
                Some(from + (to - from) * theme::motion::glide(t))
            }
            None => self.shown,
        }
    }

    /// Takes the width the last paint measured (`natural`, the island's own) and the dock's width, and says what
    /// width to hold the island at this frame: `None` leaves it to its content (the first frame, a window being
    /// resized, reduce motion). While `Some` the island is pinned and clips what is wider, so new buttons never
    /// show their full width before the island has grown to them.
    fn step(&mut self, natural: Option<f32>, dock: f32, snap: bool, now: Instant) -> Option<f32> {
        if (dock - self.dock).abs() > 0.5 {
            self.dock = dock;
            self.dock_moved = Some(now);
        }
        let resizing = self
            .dock_moved
            .is_some_and(|at| now.saturating_duration_since(at) < RESIZING);
        let cur = self.current(now);
        let Some(n) = natural else {
            return cur;
        };
        let Some(cur) = cur.filter(|_| !snap && !resizing) else {
            self.going = None;
            self.shown = Some(n);
            return None;
        };
        let target = self.going.map_or(self.shown.unwrap_or(n), |(_, to, _)| to);
        if (target - n).abs() > 0.5 {
            self.going = Some((cur, n, now));
        }
        if let Some((_, to, at)) = self.going
            && now.saturating_duration_since(at) >= EASE
        {
            self.going = None;
            self.shown = Some(to);
        }
        self.current(now)
    }

    /// A move is in flight (another frame is needed).
    fn moving(&self) -> bool {
        self.going.is_some()
    }
}

fn divider(t: &Tokens) -> Div {
    div().mx(space(1.)).h(space(5.)).w(px(1.)).flex_none().bg(t.border)
}

/// Where a button that opens a menu is, for the menu to open under it.
fn anchor_probe(anchors: &Rc<RefCell<HashMap<&'static str, Bounds<Pixels>>>>, name: &'static str) -> impl IntoElement {
    let anchors = anchors.clone();
    canvas(
        move |bounds, _, _| {
            anchors.borrow_mut().insert(name, bounds);
        },
        |_, (), _, _| {},
    )
    .absolute()
    .size_full()
}

/// Records the width of a group (or of the whole bar) while painting, and asks for another frame after this
/// one when it changed. Not `cx.notify` here: GPUI drops a redraw asked for during a draw.
fn width_probe(cell: &Rc<Measured>, which: Width, fold: usize, signature: u64, id: EntityId) -> impl IntoElement {
    let measured = cell.clone();
    canvas(
        move |bounds, window, _| {
            let width = f32::from(bounds.size.width);
            let seen = match which {
                Width::Bar => &measured.bar,
                Width::Left => &measured.left,
                Width::Right => &measured.right,
                Width::Island => &measured.island,
            };
            let mut changed = (seen.get() - width).abs() > 0.5;
            seen.set(width);
            if which == Width::Bar {
                changed |= measured.fold.get() != fold || measured.signature.get() != signature;
                measured.fold.set(fold);
                measured.signature.set(signature);
            }
            if changed {
                window.on_next_frame(move |_, cx| cx.notify(id));
            }
        },
        |_, (), _, _| {},
    )
    .absolute()
    .size_full()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Width {
    Bar,
    Left,
    Right,
    Island,
}

impl Render for CommandBar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _span = crate::perf::span("command bar");
        if self.dirty {
            self.refresh(cx);
        }
        let t = theme::tokens(cx).clone();
        let rem = f32::from(window.rem_size());
        let signature = self.signature(rem);
        // What the last paint measured: the dock's width, and what the two groups need at the fold it was drawn at.
        let m = &self.measured;
        // The island's own padding and divider, and a little air it keeps from the dock's edges.
        let pad = rem * (ISLAND_PAD + 0.5);
        let measured = (m.left.get() > 0. && m.right.get() > 0.)
            .then(|| (m.signature.get(), m.fold.get(), m.left.get() + m.right.get() + pad));
        // What the island may take of the dock: all but the room the status bar's words keep at each side.
        let dock = m.bar.get();
        let sides = (dock - rem * ISLAND_FIRST).clamp(0., rem * self.side_room * 2.);
        let room = if dock > 0. { (dock - sides).max(1.) } else { 0. };
        let fold = self.folding.settle(signature, room, measured);

        // The island's own width for the content last painted: its two groups, its padding, border and divider.
        // Measured while the island sizes itself (its padding and divider are what it is wider than the groups by),
        // so a different text size or theme can't leave the last button clipped.
        if !self.was_pinned && m.island.get() > 0. && m.left.get() > 0. && m.right.get() > 0. {
            self.overhead = (m.island.get() + 2. - m.left.get() - m.right.get()) / rem;
        }
        let natural =
            (m.left.get() > 0. && m.right.get() > 0.).then(|| m.left.get() + m.right.get() + rem * self.overhead);
        let pinned = self.ease.step(natural, dock, cx.reduce_motion(), Instant::now());
        self.was_pinned = pinned.is_some();
        if self.ease.moving() {
            window.request_animation_frame();
        }

        let left = self.left_group(fold, &t, cx);
        let right = self.right_group(fold, &t, cx);
        let id = cx.entity_id();
        let menu = self.menu_popup();
        let drawer = self.drawer_popup(window, cx);
        // The island: a raised pill holding the two groups, as wide as they are.
        let island = row_start()
            .id("command-bar")
            .role(Role::Toolbar)
            .aria_label(t!("Commands"))
            .test_support()
            .key_context("CommandBar")
            .track_focus(&self.focus)
            // Whatever of the status bar is under it is not pressed through it.
            .occlude()
            .relative()
            .flex_none()
            .h(space(HEIGHT))
            .px(space(1.5))
            // Held at the width it is easing to (a hair more, for rounding), clipping what hasn't been grown into.
            .when_some(pinned, |island, width| island.w(px(width + 1.)).overflow_hidden())
            .rounded(theme::size::RADIUS_SHEET)
            .border_1()
            .border_color(t.stroke)
            .bg(t.popover)
            .shadow(theme::elevation::raised(cx))
            .child(left)
            .child(divider(&t))
            .child(right)
            .child(width_probe(&self.measured, Width::Island, fold, 0, id))
            .children(menu)
            .children(drawer)
            // Files dragged onto the dock go into the basket (the drag's words say so); nothing moves or copies.
            .on_drag_move(cx.listener(|_, event: &DragMoveEvent<ExternalPaths>, _, cx| {
                if event.bounds.contains(&event.event.position) {
                    crate::drops::answer(
                        cx,
                        Answer::Accept(Under {
                            name: String::new(),
                            copy: t!("Add to the basket").to_string(),
                            moves: t!("Add to the basket").to_string(),
                            always_move: false,
                        }),
                    );
                }
            }))
            .on_drop(cx.listener(|this, drop: &ExternalPaths, _, cx| {
                let paths = crate::drops::paths(drop);
                this.explorer.update(cx, |e, cx| e.add_to_basket(paths, cx));
            }));
        // The dock's whole width is measured, and the island sits in its middle. Nothing here takes the mouse
        // but the island: the status bar under the rest stays live.
        row_start()
            .relative()
            .size_full()
            .justify_center()
            .child(island)
            .child(width_probe(&self.measured, Width::Bar, fold, signature, id))
    }
}
