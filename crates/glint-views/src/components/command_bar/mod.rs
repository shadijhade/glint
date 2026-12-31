//! The command bar: New, Cut, Copy, Paste, Rename, Delete, the view buttons, Tools...
//!
//! An island in the middle of the dock under the files. It keeps no copy of what the explorer holds: [`Facts`]
//! (`facts.rs`) is worked out when the explorer, the settings or the disk usage map change, so a draw scans nothing.
//! Buttons act through the workspace's actions, through explorer methods, or, for what the window owns, through a
//! [`CommandBarEvent`]. As its place narrows buttons move into menus, and then words go (see [`Fold`]).
//! Make one per window, subscribe to its events, place it over the dock, and tell it the room each side keeps with
//! [`CommandBar::set_side_room`]. docs/architecture/ui.md says how the widths are measured. While Settings hides the
//! toolbar, only the basket's pill is there, once something is in the basket. Whoever wants a low row has it beside the
//! address instead (`beside.rs`).

pub mod beside;
mod facts;
mod groups;
mod menus;
pub mod paste;
mod place;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_paste;

pub use facts::{Facts, Fold, Folding, Pair, compare_pair};
pub use menus::Pick;

use crate::actions;
use crate::components::basket_drawer::{BasketDrawer, BasketDrawerEvent};
use crate::components::keyed::keyed;
use crate::components::menus::{
    MenuEvent, MenuViewEvent, Node, OpenMenu, Opens, Run, Task as MenuTask, quick, visible_items,
};
use crate::components::pane_head::has_strip;
use crate::components::shown::{choose_tiles, choose_view, cover};
use crate::components::{disk_usage, time_machine};
use crate::dialogs::action_run::CoreError;
use crate::explorer::{self, Explorer, JobKind};
use crate::kit::joined::bar_fill;
use crate::kit::parts::{Part, probe};
use crate::kit::prelude::*;
use crate::platform::dragdrop::{Answer, Under};
use crate::theme::glass::{OnPane as _, Pane, is_glass};
use crate::theme::{self, Region, Tokens};
use crate::{aware, i18n, notices, state, t};
use glint_model::aware::Clip;
use glint_model::format::now_ms;
use glint_model::grid::TileSize;
use glint_model::location::Location;
use glint_model::num::saturating_u32;
use glint_model::paths::into_text;
use glint_model::store::ViewMode;
use glint_model::style::{Bar, BarAlign, BarAt, BarEdge, BarPart, BarParts, BarShape, BarWords};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::future::Future;
use std::hash::{Hash, Hasher};
use std::pin::Pin;
use std::rc::Rc;
use std::time::{Duration, Instant};

/// The island's height: `h-10`.
const HEIGHT: f32 = 10.;
/// Its height beside the address.
const LOW: f32 = 8.;
/// The island's own padding and its divider, in rems: what it is wider than its two groups by.
const ISLAND_PAD: f32 = 1.75;
/// What the island keeps for itself, in rems, before it leaves any room at its sides
/// ([`CommandBar::set_side_room`]): between this and the width at which both sides have their room, the island's
/// room stays as it is while the sides grow, so a narrower place never has more room for it than a wider one.
const ISLAND_FIRST: f32 = 30.;
/// [`ISLAND_FIRST`] and the room at each side, in rems, for whoever chose to have notices in the status bar: the words of
/// the buttons go a little earlier, so that a window of an ordinary width has room for a notice.
const BESIDE_NOTICES: (f32, f32) = (24., 12.5);
/// What the island adds to its two groups besides its border, in rems: its padding and its divider with its margins.
const ISLAND_OWN: f32 = 1.25;
/// The island's border, in pixels (one at each side, one px wide, and the divider's own line).
const ISLAND_BORDER: f32 = 3.;
/// The room between the island and the edge of the sheet it is aligned to.
pub const ISLAND_EDGE: Pixels = px(8.);
/// A press that closed a menu is the press of the button that opened it if it comes this soon after.
const SAME_PRESS: Duration = Duration::from_millis(300);

/// What the window should do for the bar.
#[derive(Clone, Debug, PartialEq, Eq)]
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

type Fut<T> = Pin<Box<dyn Future<Output = Result<T, CoreError>> + Send>>;

/// What the bar reads and starts that isn't the explorer: glint-core in the app, fakes in tests.
#[derive(Clone)]
pub struct Sources {
    /// Opens a terminal window in a folder.
    pub terminal: Rc<dyn Fn(Location) -> Fut<()>>,
}

impl Sources {
    /// glint-core.
    #[must_use]
    pub fn core() -> Sources {
        Sources {
            terminal: Rc::new(|folder| {
                Box::pin(async move {
                    glint_core::shell::open_terminal(folder.to_path_buf())
                        .await
                        .map_err(CoreError::failed)
                })
            }),
        }
    }

    /// No terminal opens (tests).
    #[cfg(test)]
    #[must_use]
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
}

/// The button for a copied path.
#[derive(Default)]
struct Copied {
    /// The path on the clipboard, when it leads out of the folder on screen: the button is in the island only then.
    path: Option<String>,
    /// The last press was on the button. The island changes with the folder, so the second press of a double click
    /// would land on what came under the pointer: Paste, or Cut for the file just selected.
    pressed: bool,
}

/// What the room it needs beside the address depends on: how text is drawn, the display's scale and the parts it is without.
type NeedOf = (theme::TextLook, f32, BarParts);

/// The command bar for the active tab.
pub struct CommandBar {
    explorer: Entity<Explorer>,
    sources: Sources,
    focus: FocusHandle,
    facts: Facts,
    /// The explorer, the settings or the map changed since `facts` was made.
    dirty: bool,
    folding: Folding,
    /// How text was drawn when the buttons were measured.
    measured_at: theme::TextLook,
    /// The room kept free at each side of the island's place, in rems (see `set_side_room`).
    side_room: f32,
    /// Where the bar is and how it is drawn, as the settings have it, or as it is beside the address.
    style: Bar,
    /// How wide its place beside the address is, while it is there, as of the last draw.
    beside: Option<Pixels>,
    /// What it needs there, and what that was measured for ([`Self::need_beside`]).
    need_beside: Option<(NeedOf, beside::Need)>,
    measured: Rc<Measured>,
    /// The island's width easing from one size to the next.
    ease: Ease,
    /// What the island is wider than its two groups by (padding, border, divider), in rems, as last measured
    /// while it was free to size itself.
    overhead: f32,
    /// The island was held to a width in the last frame.
    was_pinned: bool,
    /// Draws the bar again once the window is resized no longer (see [`Self::settle_after_a_resize`]).
    settling: Option<Task<()>>,
    /// Where the buttons that open menus were painted, by name.
    anchors: Rc<RefCell<HashMap<&'static str, Bounds<Pixels>>>>,
    /// Folder sizes are being measured (the window says so).
    sizing: bool,
    /// What carries the bar to another place.
    grip: place::Grip,
    /// The menu on screen, and which button opened it.
    menu: Option<(&'static str, OpenMenu)>,
    /// What is on the clipboard, as the Aware entity last said.
    clip: Clip,
    /// The button for the path in it.
    copied: Copied,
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
        // Whether a tab shows its map or Time Machine, those two know.
        let (usage, moments) = (disk_usage::shared(cx), time_machine::shared(cx));
        subscriptions.push(cx.observe(&usage, |this: &mut Self, _, cx| {
            this.dirty = true;
            cx.notify();
        }));
        subscriptions.push(cx.observe(&moments, |this: &mut Self, _, cx| {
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
            measured_at: theme::text_look(cx),
            side_room: 0.,
            style: state::settings(cx).style.bar,
            beside: None,
            need_beside: None,
            measured: Rc::new(Measured::default()),
            ease: Ease::default(),
            overhead: ISLAND_OWN + ISLAND_BORDER / 16.,
            was_pinned: false,
            settling: None,
            anchors: Rc::new(RefCell::new(HashMap::new())),
            sizing: false,
            grip: place::Grip::default(),
            menu: None,
            clip: Clip::Empty,
            copied: Copied::default(),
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
    #[must_use]
    pub fn facts(&self) -> &Facts {
        &self.facts
    }

    /// How far the bar is folded now.
    #[cfg(test)]
    #[must_use]
    pub fn fold(&self) -> Fold {
        self.folding.fold()
    }

    /// Whether a menu of the bar is open.
    #[cfg(test)]
    #[must_use]
    pub fn menu_open(&self) -> bool {
        self.menu.is_some()
    }

    /// The menu on screen, for tests and screen-reader checks.
    #[cfg(test)]
    #[must_use]
    pub fn menu_view(&self) -> Option<&Entity<crate::components::menus::MenuView>> {
        self.menu.as_ref().map(|(_, open)| open.view())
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

    /// Draws the bar once more when a resize is over. Left to its content the island is a hair narrower than it is
    /// held at, and it was held again in the next frame that anything drew: after a start that was the pointer's
    /// first move over the window.
    fn settle_after_a_resize(&mut self, cx: &mut Context<Self>) {
        if self.settling.is_some() || cx.reduce_motion() {
            return;
        }
        let Some(wait) = self.ease.snaps_for(Instant::now()) else {
            return;
        };
        self.settling = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(wait).await;
            this.update(cx, |this, cx| {
                this.settling = None;
                cx.notify();
            })
            .ok();
        }));
    }

    /// What the last paint measured, in pixels: the width of the island's place (the dock) and of the island
    /// itself. Zeros until it has been drawn once.
    #[must_use]
    pub fn widths(&self, rem: f32) -> (f32, f32) {
        let m = &self.measured;
        // Either group can have nothing in it: the buttons at its start can all be left out, and of a hidden toolbar
        // there is the basket's pill at most.
        let groups = m.left.get() + m.right.get();
        let island = if groups > 0. { groups + rem * ISLAND_PAD } else { 0. };
        (m.bar.get(), island)
    }

    /// Folder sizes are being measured (or stopped): the button says Stop while they are.
    pub fn set_folder_sizes_running(&mut self, running: bool, cx: &mut Context<Self>) {
        if self.sizing != running {
            self.sizing = running;
            cx.notify();
        }
    }

    /// Makes the facts again.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        self.dirty = false;
        let settings = state::settings(cx);
        self.style = settings.style.bar;
        if settings.hides.toolbar {
            // What there is of it is at the foot of the window, whatever its edge is.
            self.style.edge = BarEdge::Bottom;
        } else if self.beside.is_some() {
            // What it opens goes down from there, and it has no words.
            (self.style.edge, self.style.words) = (BarEdge::Top, BarWords::Icons);
            if self.style.shape == BarShape::Strip && !has_strip(&settings.style, Some(BarAt::BesideAddress)) {
                // There is no strip there for it to be.
                self.style.shape = BarShape::Flat;
            }
        }
        let facts = {
            let explorer = self.explorer.read(cx);
            Facts::read(explorer, cover(explorer.active_tab_id(), cx), state::settings(cx))
        };
        let clip = aware::try_shared(cx)
            .map(|aware| aware.read(cx).clip().clone())
            .unwrap_or_default();
        if clip != self.clip && matches!(clip, Clip::Files { .. } | Clip::Promised) {
            self.clip_turn += 1;
        }
        self.clip = clip;
        self.copied.path = match &self.clip {
            Clip::Path(path) if facts.leads_out(path) => Some(path.clone()),
            _ => None,
        };
        self.basket = self.explorer.read(cx).basket().len();
        self.drawer
            .update(cx, |drawer, cx| drawer.set_here(facts.takes_files(), cx));
        self.facts = facts;
    }

    /// What the island needs at `fold`: its two groups are laid out and not drawn, so a frame with other buttons or words
    /// is drawn at the fold that fits them, and none is drawn only to find it.
    fn need(&self, fold: Fold, t: &Tokens, window: &mut Window, cx: &mut Context<Self>) -> f32 {
        let all = size(AvailableSpace::MaxContent, AvailableSpace::MaxContent);
        let groups = [self.left_group(fold, t, cx).0, self.right_group(fold, t, cx)];
        let wide = groups.map(|group| group.into_any_element().layout_as_root(all, window, cx).width);
        // Its own padding and divider, and a little air it keeps from the dock's edges.
        let own = window.rem_size() * (ISLAND_PAD + 0.5);
        f32::from(wide[0] + wide[1] + own)
    }

    /// How wide the bar is beside the address, as symbols. It is measured for a folder with something selected in it,
    /// whatever is shown: the bar doesn't come and go with what is selected, or with the folder.
    pub fn need_beside(&mut self, window: &mut Window, cx: &mut Context<Self>) -> beside::Need {
        let hides = state::settings(cx).style.bar.hides;
        let of = (theme::text_look(cx), window.scale_factor(), hides);
        if let Some((_, need)) = self.need_beside.as_ref().filter(|(was, _)| *was == of) {
            return *need;
        }
        let t = theme::tokens(cx).clone();
        let there = Bar {
            words: BarWords::Icons,
            hides,
            ..self.style
        };
        // The bar as it would be there, and back as it is.
        let facts = std::mem::replace(&mut self.facts, Facts::usual());
        let style = std::mem::replace(&mut self.style, there);
        let (basket, copied) = (std::mem::take(&mut self.basket), self.copied.path.take());
        let [least, open] =
            [Fold::Pictures, Fold::Open].map(|fold| self.need(fold, &t, window, cx) + f32::from(ISLAND_EDGE) * 2.);
        (self.facts, self.style) = (facts, style);
        (self.basket, self.copied.path) = (basket, copied);
        let need = beside::Need { least, open };
        self.need_beside = Some((of, need));
        need
    }

    /// What the measurements depend on: the buttons there are and their words, the text size, the display's scale and the
    /// language. When it changes the bar measures again.
    fn signature(&self, window: &Window, cx: &App) -> u64 {
        let f = &self.facts;
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        (
            f.panes.dual,
            f.pair.is_some(),
            // Cut, Copy, Rename and Delete are there only while something is selected.
            f.selected > 0,
            (f.access.read_only, f.access.adds_files),
            f.access.closed,
            f.access.bin,
            f.whole_archive.is_some(),
            f.keeper().map(notices::list_of),
            self.sizing,
            i18n::language(),
            saturating_u32(f32::from(window.rem_size()) * 10.),
            saturating_u32(window.scale_factor() * 100.),
        )
            .hash(&mut hasher);
        // What else comes and goes with the place.
        (
            f.folder.in_folder,
            f.shows.find,
            f.folder.has_folders,
            f.folder.can_flat || f.shows.flat,
            f.view.is_some_and(ViewMode::is_tiles),
            f.shows.mapped,
            f.panes.other,
            f.can_view(),
        )
            .hash(&mut hasher);
        // Paste's words change how much room the island needs, and so do the two that come and go beside it.
        (paste::paste_words(&self.clip), self.copied.path.is_some()).hash(&mut hasher);
        (self.basket, self.drawer.read(cx).size_words()).hash(&mut hasher);
        (self.style.words, self.style.hides).hash(&mut hasher);
        hasher.finish()
    }

    /// Runs a workspace action as its key would. A button doesn't take the keyboard when pressed, so with
    /// nothing focused the action would start at the window's root and miss the workspace's handlers: the bar
    /// takes the keyboard first then.
    pub fn dispatch(&self, action: Box<dyn Action>, window: &mut Window, cx: &mut App) {
        if window.focused(cx).is_none() {
            self.focus.focus(window, cx);
        }
        window.dispatch_action(action, cx);
    }

    /// The tile size `steps` bigger than the active tab's, or smaller below zero.
    fn zoomed_size(&self, steps: i64, cx: &App) -> TileSize {
        self.explorer.read(cx).zoomed_size(steps, None, cx)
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
            Pick::View(view) => choose_view(view, cx),
            Pick::Tiles(size) => choose_tiles(size, cx),
            Pick::Larger => choose_tiles(self.zoomed_size(1, cx), cx),
            Pick::Smaller => choose_tiles(self.zoomed_size(-1, cx), cx),
            Pick::Palette => action(Box::new(actions::CommandPalette), self, window, cx),
            Pick::DiskUsage => action(Box::new(actions::DiskUsage), self, window, cx),
            Pick::FolderSizes => {
                let stop = self.sizing;
                cx.emit(CommandBarEvent::FolderSizes { stop });
            }
            Pick::CopyToOther => self
                .explorer
                .update(cx, |e, cx| e.copy_to_other_pane(JobKind::Copy, None, cx).detach()),
            Pick::MoveToOther => self
                .explorer
                .update(cx, |e, cx| e.copy_to_other_pane(JobKind::Move, None, cx).detach()),
            Pick::GoToCopied => action(Box::new(actions::GoToCopied), self, window, cx),
            Pick::BarEdge(_)
            | Pick::BarBeside
            | Pick::BarAlign(_)
            | Pick::BarPart(_)
            | Pick::BarShape(_)
            | Pick::BarFill(_)
            | Pick::BarIcons
            | Pick::BarSettings => Self::pick_place(pick, window, cx),
        }
    }

    /// A terminal window in the folder shown ("Open in Terminal"), telling the person if it can't.
    fn open_terminal(&self, folder: Location, window: &mut Window, cx: &mut Context<Self>) {
        let opening = (self.sources.terminal)(folder);
        notices::report(t!("Couldn't open a terminal"), opening, window, cx);
    }

    /// Shows `nodes` over the button `by`, taking the keyboard.
    fn open_menu(
        &mut self,
        by: &'static str,
        nodes: Vec<Node>,
        label: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let pressed = cx.background_executor().now();
        self.open_menu_at(by, nodes, label, pressed, window, cx);
    }

    /// [`Self::open_menu`] for a press at `pressed`: the moment the person pressed, not the moment the menu can open
    /// (the basket prunes first), so that a slow one doesn't turn the same press into a new one.
    fn open_menu_at(
        &mut self,
        by: &'static str,
        nodes: Vec<Node>,
        label: SharedString,
        pressed: Instant,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The press that closed this button's menu is this click's own: it closes the menu, not opens it again.
        if self
            .dismissed
            .take()
            .is_some_and(|(button, at)| button == by && pressed.saturating_duration_since(at) < SAME_PRESS)
        {
            return;
        }
        let nodes = visible_items(nodes);
        if nodes.is_empty() {
            return;
        }
        self.close_menu(cx);
        let anchor = self.anchors.borrow().get(by).copied();
        // At the button's start edge, toward the end (toward the start in Arabic): over it while the island is at the
        // foot of the window, and under it at the top.
        let (at, _) = self.opens_at(anchor, window);
        let opens = if self.at_top() { Opens::Down } else { Opens::Up };
        let open = OpenMenu::open(nodes, label, at, opens, window, cx, Self::on_menu_view);
        self.menu = Some((by, open));
        cx.notify();
    }

    /// Whether the bar is over the files, and what it opens goes down.
    fn at_top(&self) -> bool {
        self.style.edge == BarEdge::Top
    }

    /// The fold the View menu is made for at `fold`: views that were left out of the bar are in it, as folded ones are.
    fn view_fold(&self, fold: Fold) -> Fold {
        if self.style.hides.has(BarPart::Views) {
            fold.max(Fold::Views)
        } else {
            fold
        }
    }

    /// The fold the Tools menu is made for at `fold`, as [`Self::view_fold`] is the View menu's.
    fn tools_fold(&self, fold: Fold) -> Fold {
        let hides = self.style.hides;
        if hides.has(BarPart::Disk) {
            fold.max(Fold::Disk)
        } else if hides.has(BarPart::Palette) {
            fold.max(Fold::Panes)
        } else {
            fold
        }
    }

    /// Whether buttons have words where there is room, and not their pictures alone.
    fn is_worded(&self) -> bool {
        self.style.words == BarWords::Auto
    }

    /// Whether the buttons have their words at `fold`, when they have them until `last`.
    fn has_words(&self, fold: Fold, last: Fold) -> bool {
        self.is_worded() && fold < last
    }

    /// Where what a button opens goes, and the corner of it that is there. `button` is where the button was painted.
    fn opens_at(&self, button: Option<Bounds<Pixels>>, window: &Window) -> (Point<Pixels>, Anchor) {
        let rtl = i18n::is_rtl();
        let (top, foot) = (self.at_top(), window.viewport_size().height);
        let at = match button {
            Some(bounds) => {
                let x = if rtl { bounds.right() } else { bounds.left() };
                let y = if top { bounds.bottom() } else { bounds.top() };
                point(x, if top { y + px(6.) } else { y - px(6.) })
            }
            None => point(px(8.), if top { px(104.) } else { foot - px(56.) }),
        };
        let corner = match (top, rtl) {
            (true, false) => Anchor::TopLeft,
            (true, true) => Anchor::TopRight,
            (false, false) => Anchor::BottomLeft,
            (false, true) => Anchor::BottomRight,
        };
        (at, corner)
    }

    /// Closes the menu without choosing anything.
    fn close_menu(&mut self, cx: &mut Context<Self>) {
        if self.menu.take().is_some() {
            cx.notify();
        }
    }

    fn on_menu_view(&mut self, event: MenuViewEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some((by, _)) = self.menu.take() else { return };
        cx.notify();
        match event {
            MenuViewEvent::Chose(run) => self.run_chosen(run, window, cx),
            MenuViewEvent::Dismissed => {
                // A press on the button that opened it closed the menu: that button's click is the same press.
                let on_its_button = self
                    .anchors
                    .borrow()
                    .get(by)
                    .is_some_and(|bounds| bounds.contains(&window.mouse_position()));
                self.dismissed = on_its_button.then(|| (by, cx.background_executor().now()));
            }
        }
    }

    /// Does what a chosen row says.
    fn run_chosen(&mut self, run: Run, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(pick) = run.picked::<Pick>() {
            return self.pick(pick, window, cx);
        }
        match run {
            Run::Command(command) => self.dispatch(command.action(), window, cx),
            Run::Do(MenuTask::OpenTerminal(folder)) => self.open_terminal(folder, window, cx),
            Run::Ask(event) => cx.emit(CommandBarEvent::Menu(event)),
            Run::Do(_) | Run::Pick(_) | Run::Toggle(_) | Run::Nothing => {}
        }
    }

    fn show_new(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let kinds = self.explorer.update(cx, Explorer::new_kinds);
        let folder = self
            .explorer
            .read(cx)
            .active_tab()
            // Quick folders are kept as text.
            .map(|tab| tab.location.text().into_owned())
            .unwrap_or_default();
        let quick = quick::folder_rows(&state::settings(cx).quick_folders, &folder, now_ms());
        self.open_menu("new", menus::new_menu(&kinds, quick), t!("New"), window, cx);
    }

    fn show_sizes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let nodes = menus::sizes_menu(self.facts.tile_size, self.zoomed_size(-1, cx), self.zoomed_size(1, cx));
        self.open_menu("sizes", nodes, t!("Tile size in the grid"), window, cx);
    }

    fn show_tools(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let selected = facts::selected_entries(self.explorer.read(cx));
        let nodes = menus::tools_menu(
            &self.facts,
            &selected,
            self.tools_fold(self.folding.fold()),
            self.sizing,
        );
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
                Notification::info(keyed(
                    "{0} puts the selection in it, from any folder.",
                    &[&actions::AddToBasket],
                ))
                .title(t!("The basket is empty")),
                cx,
            );
            return;
        }
        self.close_menu(cx);
        self.drawer_focus = window.focused(cx);
        self.drawer.update(cx, |drawer, cx| drawer.open(window, cx));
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
                if let Some(focus) = self.drawer_focus.take() {
                    focus.focus(window, cx);
                }
                cx.notify();
            }
            BasketDrawerEvent::Dismissed => {
                self.drawer_focus = None;
                cx.notify();
            }
        }
    }

    /// The basket's menu: what can be done with what it holds, and what it holds. What was moved or deleted since
    /// it was filled is dropped first, so the menu says what is true.
    fn show_basket(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let pressed = cx.background_executor().now();
        let pruning = self.explorer.update(cx, Explorer::prune_basket);
        cx.spawn_in(window, async move |this, cx| {
            pruning.await;
            this.update_in(cx, |this, window, cx| {
                let items = this.explorer.read(cx).basket().to_vec();
                let nodes = menus::basket_menu(&items, &this.facts);
                this.open_menu_at("basket", nodes, t!("Basket"), pressed, window, cx);
            })
            .ok();
        })
        .detach();
    }

    fn show_view(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let nodes = menus::view_menu(&self.facts, self.view_fold(self.folding.fold()));
        self.open_menu("view", nodes, t!("View"), window, cx);
    }

    fn show_edits(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let fold = self.folding.fold();
        let nodes = menus::edits_menu(&self.facts, fold, self.copied.path.is_some());
        self.open_menu("edits", nodes, menus::edits_name(fold), window, cx);
    }
}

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
pub(crate) fn tool(
    cx: &App,
    t: &Tokens,
    id: &'static str,
    icon: IconName,
    name: SharedString,
    pressed: Option<bool>,
) -> Button {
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
pub(crate) struct Word {
    pub(crate) id: &'static str,
    pub(crate) icon: IconName,
    pub(crate) label: SharedString,
    /// The word is drawn (the bar has the room); it stays the button's accessible name either way.
    pub(crate) shown: bool,
    pub(crate) tip: SharedString,
    /// `Some` for a toggle, whether it is on.
    pub(crate) pressed: Option<bool>,
}

/// A button with a word beside its icon; the word goes when the bar folds, and stays its accessible name.
pub(crate) fn word(cx: &App, t: &Tokens, spec: Word) -> Button {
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
fn fade(name: &'static str, key: usize, el: Div) -> AnyElement {
    arrives((name, key), el, Arrival::fade())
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
        let resizing = self.snaps_for(now).is_some();
        let cur = self.current(now);
        let Some(n) = natural else {
            return cur;
        };
        let Some(cur) = cur.filter(|_| !snap && !resizing) else {
            self.going = None;
            self.shown = Some(n);
            return None;
        };
        let target = self.going.map_or_else(|| self.shown.unwrap_or(n), |(_, to, _)| to);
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

    /// How long the window is still taken to be resized: until then the island is left to its content.
    fn snaps_for(&self, now: Instant) -> Option<Duration> {
        let since = now.saturating_duration_since(self.dock_moved?);
        RESIZING.checked_sub(since).filter(|left| !left.is_zero())
    }

    /// A move is in flight (another frame is needed).
    fn moving(&self) -> bool {
        self.going.is_some()
    }
}

/// The room at each side of a [`divider`], in rems.
const DIVIDER_APART: f32 = 0.25;

fn divider(t: &Tokens) -> Div {
    div()
        .mx(rems(DIVIDER_APART))
        .h(space(5.))
        .w(px(1.))
        .flex_none()
        .bg(t.border)
}

/// Where a button that opens a menu is, for the menu to open over it. The probe needs its insets: without them it is
/// laid out after the button, just below it.
fn anchor_probe(anchors: &Rc<RefCell<HashMap<&'static str, Bounds<Pixels>>>>, name: &'static str) -> impl IntoElement {
    let anchors = anchors.clone();
    canvas(
        move |bounds, _, _| {
            anchors.borrow_mut().insert(name, bounds);
        },
        |_, (), _, _| {},
    )
    .absolute()
    .inset_0()
}

/// Records the width of a group (or of the whole bar) while painting, and asks for another frame after this
/// one when it changed. Not `cx.notify` here: GPUI drops a redraw asked for during a draw.
fn width_probe(cell: &Rc<Measured>, which: Width, id: EntityId) -> impl IntoElement {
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
            if (seen.replace(width) - width).abs() > 0.5 {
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

impl CommandBar {
    /// What an island that floats has under everything that is in it: all the colors of a fill that has many, and the
    /// frame that a theme has for a toolbar.
    fn island_layers(&self, cx: &App) -> (Option<AnyElement>, Option<AnyElement>) {
        if self.style.shape != BarShape::Floating {
            return (None, None);
        }
        let round = Corners::all(theme::size::RADIUS_BAR.now());
        let under = (!is_glass(Pane::Bar, cx))
            .then(|| bar_fill(cx).picture(round))
            .flatten();
        let frame = crate::art::frame(crate::art::Frame::Bar, cx);
        (under.map(IntoElement::into_any_element), frame)
    }

    /// `island` in the toolbar's shape. It has a line round it in each, to be seen or not, so the toolbar needs the same room.
    fn shaped<E: Styled>(&self, island: E, t: &Tokens, cx: &App) -> E {
        let quiet = match self.style.shape {
            BarShape::Floating => t.stroke,
            BarShape::Flat | BarShape::Strip => transparent_black(),
        };
        // A theme's frame round the toolbar is its line.
        let framed = self.style.shape == BarShape::Floating && crate::art::has_frame(crate::art::Frame::Bar, cx);
        let quiet = if framed { transparent_black() } else { quiet };
        let island = island.border_color(if self.is_carried() { t.primary } else { quiet });
        let island = island.cut_as(theme::Cornered::Bar, cx);
        match self.style.shape {
            BarShape::Floating => {
                island
                    .ruled(cx)
                    .shadow(theme::elevation::raised(cx))
                    .pane(Pane::Bar, bar_fill(cx).under_picture(), cx)
            }
            // In a color of its own it is to be seen, without a strip there to have it.
            BarShape::Flat if Region::now() == Region::Bar => island.bg(t.ground),
            BarShape::Flat | BarShape::Strip => island,
        }
    }

    /// `island`, taking the files that are dragged onto it into the basket (the drag's words say so): nothing moves or copies.
    fn takes_files<E: InteractiveElement>(island: E, cx: &mut Context<Self>) -> E {
        island
            .on_drag_move(cx.listener(|_, event: &DragMoveEvent<ExternalPaths>, _, cx| {
                if crate::drops::are_over(event) {
                    crate::drops::answer(
                        cx,
                        Answer::Accept(Under {
                            copy: t!("Add to the basket").to_string(),
                            moves: t!("Add to the basket").to_string(),
                            ..Under::default()
                        }),
                    );
                }
            }))
            .on_drop(cx.listener(|this, drop: &ExternalPaths, _, cx| {
                // The basket holds its items as text.
                let paths = drop.paths().iter().map(into_text).collect();
                this.explorer.update(cx, |e, cx| e.add_to_basket(paths, cx));
            }))
    }

    /// The dock, whose whole width is measured, with `island` in its middle or at one of its ends. Nothing here takes the
    /// mouse but the island: the status bar under the rest stays live.
    fn in_dock(&self, island: impl IntoElement, cx: &Context<Self>) -> Div {
        row_start()
            .relative()
            .size_full()
            .px(ISLAND_EDGE)
            .map(|dock| match self.style.align {
                BarAlign::Start if i18n::is_rtl() => dock.justify_end(),
                BarAlign::Start => dock.justify_start(),
                BarAlign::Center => dock.justify_center(),
                BarAlign::End => dock.pack_end(),
            })
            .child(island)
            .child(width_probe(&self.measured, Width::Bar, cx.entity_id()))
    }

    /// What there is of a hidden toolbar: the basket's pill, once something is in the basket, and what opens from it. The
    /// keyboard can be here without it, for what is run from here ([`Self::dispatch`]).
    fn hidden(&self, t: &Tokens, window: &Window, cx: &mut Context<Self>) -> Div {
        self.measured.right.set(0.);
        let rest = div()
            .id("basket-alone")
            .key_context("CommandBar")
            .track_focus(&self.focus)
            .relative()
            .flex_none()
            .child(width_probe(&self.measured, Width::Left, cx.entity_id()));
        let rest = match self.basket_button(Fold::Open, t, cx) {
            Some(pill) => Self::takes_files(rest, cx)
                .occlude()
                .child(pill)
                .children(self.menu_popup())
                .children(self.drawer_popup(window, cx)),
            None => rest,
        };
        self.in_dock(rest, cx)
    }
}

impl Render for CommandBar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _span = crate::perf::span("command bar");
        let before = std::mem::replace(&mut self.beside, beside::room(cx));
        self.dirty |= before.is_some() != self.beside.is_some();
        if self.dirty {
            self.refresh(cx);
        }
        let t = theme::tokens(cx).clone();
        if state::settings(cx).hides.toolbar {
            return self.hidden(&t, window, cx);
        }
        let rem = f32::from(window.rem_size());
        // What the island may take of the dock: all but the room the status bar's words keep at each side.
        let dock = match self.beside {
            // Known before it is drawn there.
            Some(place) => f32::from(place - ISLAND_EDGE * 2.),
            None => self.measured.bar.get(),
        };
        let (first, side_room) = match self.side_room {
            // Over the files it is alone.
            _ if self.at_top() => (ISLAND_FIRST, 0.),
            room if room > 0. && state::settings(cx).status.notices => BESIDE_NOTICES,
            room => (ISLAND_FIRST, room),
        };
        let sides = (dock - rem * first).clamp(0., rem * side_room * 2.);
        let room = if dock > 0. { (dock - sides).max(1.) } else { 0. };
        let look = theme::text_look(cx);
        if look != self.measured_at {
            self.measured_at = look;
            self.folding.forget();
        }
        let signature = self.signature(window, cx);
        // Out of the bar while it asks the bar what a fold needs.
        let mut folding = std::mem::take(&mut self.folding);
        let fold = folding.settle(signature, room, |fold| self.need(fold, &t, window, cx));
        self.folding = folding;

        // The island's own width for the content last painted: its two groups, its padding, border and divider.
        // Measured while the island sizes itself (its padding and divider are what it is wider than the groups by),
        // so a different text size or theme can't leave the last button clipped.
        let m = &self.measured;
        if !self.was_pinned && m.island.get() > 0. && m.left.get() > 0. && m.right.get() > 0. {
            self.overhead = (m.island.get() + 2. - m.left.get() - m.right.get()) / rem;
        }
        // With nothing at its start there is no line between two groups either.
        let line = if m.left.get() > 0. {
            0.
        } else {
            rem * DIVIDER_APART * 2. + 1.
        };
        let natural = (m.right.get() > 0.).then(|| m.left.get() + m.right.get() + rem * self.overhead - line);
        let pinned = self.ease.step(natural, dock, cx.reduce_motion(), Instant::now());
        self.was_pinned = pinned.is_some();
        if self.ease.moving() {
            window.request_animation_frame();
        }
        self.settle_after_a_resize(cx);

        let (left, starts) = self.left_group(fold, &t, cx);
        let right = self.right_group(fold, &t, cx);
        let id = cx.entity_id();
        let menu = self.menu_popup();
        let drawer = self.drawer_popup(window, cx);
        let (under, frame) = self.island_layers(cx);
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
            // A double click that went to the copied path ends with its first press.
            .capture_any_mouse_down(cx.listener(|this, event: &MouseDownEvent, _, cx| {
                this.copied.pressed &= event.click_count > 1;
                if this.copied.pressed {
                    cx.stop_propagation();
                }
            }))
            .relative()
            .flex_none()
            .h(space(if self.beside.is_some() { LOW } else { HEIGHT }))
            .px(space(1.5))
            // The first frame only finds out how much room there is: at a fold that doesn't fit, the island would be
            // seen over what is beside the dock.
            .when(dock <= 0., Styled::invisible)
            // Held at the width it is easing to (a hair more, for rounding), clipping what hasn't been grown into.
            .when_some(pinned, |island, width| island.w(px(width + 1.)).overflow_hidden())
            .rounded(theme::size::RADIUS_BAR)
            .border_1()
            .map(|island| self.shaped(island, &t, cx))
            .children(under)
            .children(frame)
            .child(left)
            .children(starts.then(|| divider(&t)))
            .child(right)
            .child(width_probe(&self.measured, Width::Island, id))
            .child(probe(Part::Toolbar))
            // Beside the address there is nowhere to carry it: its menu puts it elsewhere.
            .children(self.beside.is_none().then(|| self.grip(&t, cx)))
            .children(menu)
            .children(drawer);
        let island = Self::takes_files(Self::with_place_menu(island, cx), cx);
        self.in_dock(island, cx).child(self.grip_probe(cx))
    }
}
