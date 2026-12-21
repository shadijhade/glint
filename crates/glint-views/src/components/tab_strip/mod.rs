//! The tabs: a list of the open folders at the top of the side rail, one under the other.
//!
//! [`TabStrip`] is one entity drawing a list for each shown pane. It keeps no copy of what the explorer holds: it
//! acts through the explorer's methods and redraws when the explorer changes. A list grows with its tabs up to
//! `MOST_SHOWN` rows, then scrolls. Dragging uses GPUI's `on_drag` with [`DraggedTab`], and [`PaneDropZone`] is
//! the drop zone over a pane's files.
//!
//! A tab dropped on nothing that took it, beyond the window's edge or well away (90 px) from where the drag began,
//! opens its folder in a window of its own and closes, unless it is the last tab. Whatever takes a tab says so with
//! `drop_taken`.

use crate::components::menus::{Entry, Node};
use crate::components::peek_card::PeekHost;
use crate::components::this_pc::drive_title;
use crate::explorer::{self, DriveKind, Explorer, Pane, Tab, TabId};
use crate::kit::prelude::*;
use crate::platform::secondary;
use crate::{i18n, state, t, theme};
use glint_model::location::{Location, Place};
use glint_model::paths::is_shadow_path;
use std::cell::Cell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

/// How long files held over a tab that isn't showing wait before it opens (450 ms).
const SPRING_DELAY: Duration = Duration::from_millis(450);
/// A tab's height: 30 px at the usual size, as a place's row under it.
const TAB_HEIGHT: Rems = rems(1.875);
/// How many tabs a pane's list shows before it scrolls.
const MOST_SHOWN: f32 = 8.;
/// The height of the line over a list, that says whose it is (28 px).
const HEADER_HEIGHT: Rems = rems(1.75);
/// The room between one pane's part and the next one's.
const BETWEEN: Rems = rems(0.25);

/// How far from where a tab's drag began a release counts as pulling it out of the strip.
const PULL_AWAY: Pixels = px(90.);

thread_local! {
    /// Set by whatever took the tab that was just dropped (a strip, a pane's drop zone); read after the drop
    /// to tell a tab dropped on nothing.
    static DROP_TAKEN: Cell<bool> = const { Cell::new(false) };
}

/// Says that the dropped tab was taken, so it isn't torn off into a window.
fn drop_taken() {
    DROP_TAKEN.with(|taken| taken.set(true));
}

/// What a tab released at some place does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TearOff {
    /// Nothing: it was dropped in the strip or near it.
    No,
    /// A window of its own, at once: past the window's edge no strip or zone can take it.
    Now,
    /// A window of its own, unless the drop that follows is taken by a strip or a pane's zone.
    IfNotTaken,
}

/// What a row of a tab's or a pane's menu does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TabAction {
    /// Opens a copy of the tab beside it.
    Duplicate(TabId),
    /// Shows the tab's folder in the other pane, opening it if there is one pane.
    Side(TabId),
    /// Moves the tab to the other pane.
    Move(TabId),
    Close(TabId),
    /// Closes the other tabs of the tab's pane.
    CloseOthers(TabId),
    /// Opens the tab closed last again.
    Reopen,
    /// Swaps the two panes.
    Swap,
    /// Shows the folder of the pane with this index in the other pane.
    ShowInOther(usize),
    /// Gives the panes the same width again.
    Even,
    /// Closes the pane with this index.
    ClosePane(usize),
}

/// Whether a tab released inside the window (or not) and `away` from where its drag began is torn off.
fn tear_off_for(inside: bool, away: Pixels) -> TearOff {
    if !inside {
        TearOff::Now
    } else if away > PULL_AWAY {
        TearOff::IfNotTaken
    } else {
        TearOff::No
    }
}

/// The icon a tab gets, and the head of a pane.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Glyph {
    Search,
    ThisPc,
    RecycleBin,
    Recent,
    Gallery,
    Folder,
    /// Home, Documents…: the known folder's emblem in the rail, or its sculpted folder at header sizes.
    Known(explorer::KnownId),
    Drive {
        kind: DriveKind,
        letter: Option<char>,
        nearly_full: bool,
    },
}

impl Glyph {
    /// The tab's picture: a folder, or the place's sculpted emblem (waking into its place's color when `active`).
    pub(crate) fn picture(self, across: Pixels, active: bool, cx: &App) -> Div {
        use crate::art::{Emblem, emblem, is_system_drive};
        use theme::Place;
        let (mark, tone, lit) = match self {
            Glyph::Folder => return crate::art::folder(across, theme::folder_tone(cx), None, cx),
            Glyph::Known(id) => {
                if across >= px(28.) {
                    return crate::art::known_folder(id, across, cx);
                }
                (Emblem::for_known(id), theme::place_tone(Place::Known(id), cx), active)
            }
            Glyph::Search => (Emblem::Search, theme::tokens(cx).primary, active),
            Glyph::ThisPc => (Emblem::ThisPc, theme::tokens(cx).primary, active),
            Glyph::RecycleBin => (Emblem::RecycleBin, theme::place_tone(Place::RecycleBin, cx), active),
            Glyph::Recent => (Emblem::Recent, theme::place_tone(Place::Recent, cx), active),
            Glyph::Gallery => (Emblem::Gallery, theme::place_tone(Place::Gallery, cx), active),
            Glyph::Drive {
                kind,
                letter,
                nearly_full,
            } => {
                let mark = match kind {
                    DriveKind::Fixed | DriveKind::Ram | DriveKind::Unknown => Emblem::Drive {
                        letter,
                        system: letter.is_some_and(is_system_drive),
                        nearly_full,
                    },
                    DriveKind::Removable => Emblem::Removable { nearly_full },
                    DriveKind::Network => Emblem::Network,
                    DriveKind::Cdrom => Emblem::Disc,
                    DriveKind::Wsl => Emblem::Wsl,
                };
                let tone = if nearly_full {
                    theme::tokens(cx).destructive
                } else if kind == DriveKind::Wsl {
                    theme::place_tone(Place::Wsl, cx)
                } else {
                    theme::place_tone(Place::Drive, cx)
                };
                (mark, tone, active || nearly_full)
            }
        };
        emblem(mark, across, tone, lit, cx)
    }
}

/// A tab as drawn, worked out once per render from the explorer.
struct TabData {
    id: TabId,
    /// The name, for the accessibility tree.
    name: SharedString,
    /// The name, isolated for display (an Arabic file name in an English strip).
    shown: SharedString,
    /// The tooltip: the path, or what the special place is.
    tooltip: SharedString,
    glyph: Glyph,
    /// A loading folder or a running search: the icon pulses.
    busy: bool,
    /// The folder files dropped on the tab go into: not a search, an archive, a closed folder, This PC, Recent or the
    /// Gallery.
    drop_into: Option<PathBuf>,
    /// The folder the tab's peek card is about, when it has one: a tab on a folder, not a search or a place that
    /// is no folder (This PC, the Recycle Bin, Recent, the Gallery).
    peek: Option<Location>,
}

/// A pane's strip as drawn.
struct PaneData {
    index: usize,
    tabs: Vec<TabData>,
    active: TabId,
    /// The pane the keyboard acts on.
    current: bool,
}

/// What a tab is called: a search's query, the fixed names translated, a drive's name, a folder's name.
pub(crate) fn name_of(explorer: &Explorer, tab: Option<&Tab>) -> String {
    if let Some(find) = tab.and_then(|t| t.find.as_ref()) {
        return find.query.clone();
    }
    let this_pc = Location::default();
    let location = tab.map_or(&this_pc, |t| &t.location);
    match location {
        Location::Place(Place::ThisPc) => t!("This PC").to_string(),
        Location::Place(Place::RecycleBin) => t!("Recycle Bin").to_string(),
        Location::Place(Place::Recent) => t!("Recent").to_string(),
        Location::Place(Place::Gallery) => t!("Gallery").to_string(),
        // A shadow copy is told by its text, and a root no drive has is named by its path.
        _ if location.is_root() && !is_shadow_path(&location.text()) => {
            explorer::drive_at(explorer.drives(), location).map_or_else(|| location.text().into_owned(), drive_title)
        }
        _ => explorer.tab_name(location),
    }
}

/// The picture for what a tab shows: a search, a special place, a known folder, a drive, else a folder.
pub(crate) fn glyph_of(explorer: &Explorer, tab: Option<&Tab>) -> Glyph {
    if tab.is_some_and(|t| t.find.is_some()) {
        return Glyph::Search;
    }
    let this_pc = Location::default();
    let location = tab.map_or(&this_pc, |t| &t.location);
    match location {
        Location::Place(Place::ThisPc) => Glyph::ThisPc,
        Location::Place(Place::RecycleBin) => Glyph::RecycleBin,
        Location::Place(Place::Recent) => Glyph::Recent,
        Location::Place(Place::Gallery) => Glyph::Gallery,
        _ => {
            if let Some(known) = explorer
                .known_folders()
                .iter()
                .find(|k| location.same(&Location::from_path(&k.path)))
            {
                Glyph::Known(known.id)
            } else if !location.is_root() {
                Glyph::Folder
            } else {
                let drive = explorer::drive_at(explorer.drives(), location);
                let kind = drive.map_or(DriveKind::Fixed, |d| d.kind);
                let letter = crate::art::drive_letter(&location.text());
                let nearly_full = drive.is_some_and(|d| is_nearly_full(d.total, d.free));
                Glyph::Drive {
                    kind,
                    letter,
                    nearly_full,
                }
            }
        }
    }
}

/// The tab as drawn.
fn tab_data(explorer: &Explorer, id: TabId) -> TabData {
    let tab = explorer.tab(id);
    let this_pc = Location::default();
    let location = tab.map_or(&this_pc, |t| &t.location);
    let query = tab.and_then(|t| t.find.as_ref()).map(|f| f.query.as_str());
    let name = name_of(explorer, tab);
    let place: String = match location {
        Location::Place(Place::ThisPc) => t!("This PC").to_string(),
        Location::Place(Place::RecycleBin) => t!("Recycle Bin").to_string(),
        Location::Place(Place::Recent) => t!("Recent: the files opened lately").to_string(),
        Location::Place(Place::Gallery) => t!("Gallery: your photos and videos").to_string(),
        // The tooltip shows a folder's path as text.
        _ => location.text().into_owned(),
    };
    let tooltip = match query {
        Some(query) => t!("Search results for “{query}” in {place}", query = query, place = place).to_string(),
        None => place,
    };
    let glyph = glyph_of(explorer, tab);
    TabData {
        id,
        shown: isolate(name.clone()),
        name: name.into(),
        tooltip: tooltip.into(),
        glyph,
        busy: tab.is_some_and(|t| t.loading || t.find.as_ref().is_some_and(|f| f.running)),
        drop_into: tab
            .filter(|t| {
                t.find.is_none()
                    && !t.is_this_pc()
                    && t.listing.as_ref().is_none_or(|l| l.archive.is_none())
                    && !t.is_closed()
                    && !t.location.in_archive_path()
                    && !t.location.is_recent()
                    && !t.location.is_gallery()
            })
            .map(|t| t.location.to_path_buf()),
        peek: tab
            .filter(|t| {
                t.find.is_none()
                    && !t.is_this_pc()
                    && !t.is_recycle_bin()
                    && !t.location.is_recent()
                    && !t.location.is_gallery()
            })
            .map(|t| t.location.clone()),
    }
}

/// A tab being dragged (GPUI's drag payload). The strips take it to reorder or to move it to the other pane;
/// the file panes take it too, with [`PaneDropZone`], to move it into the pane or open it side by side.
#[derive(Clone, Debug)]
pub struct DraggedTab {
    pub id: TabId,
    name: SharedString,
    glyph: Glyph,
}

/// What follows the pointer while a tab is dragged: the tab's chip.
struct DragChip {
    name: SharedString,
    glyph: Glyph,
}

/// The chip of the tab dragged last, which GPUI holds until that drag is over.
struct TabDrag(WeakEntity<DragChip>);

impl Global for TabDrag {}

/// Whether a tab is being dragged, and not files or a row of the places.
fn tab_is_dragged(cx: &App) -> bool {
    cx.try_global::<TabDrag>()
        .is_some_and(|drag| drag.0.upgrade().is_some())
}

impl Render for DragChip {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        row_start()
            .gap(space(1.5))
            .h(TAB_HEIGHT)
            .px(space(2.5))
            .max_w(space(52.))
            .rounded(theme::size::RADIUS_LG)
            .border_1()
            .border_color(t.stroke)
            .bg(t.popover)
            .text_color(t.foreground)
            .text_size(theme::size::SM)
            .shadow(theme::elevation::floating(cx))
            .child(self.glyph.picture(theme::rem_size(cx) * 1.125, true, cx))
            .child(div().min_w_0().truncate().child(isolate(self.name.clone())))
    }
}

/// Where a dragged tab would land: the gap before tab `index` of pane `pane` (counted with the dragged tab
/// still where it was, as [`Explorer::place_tab`] takes it).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Slot {
    pane: usize,
    index: usize,
}

/// Where a tab sits in its pane, and how it stands there.
#[derive(Clone, Copy)]
struct Seat {
    pane: usize,
    index: usize,
    /// How many tabs the pane has.
    count: usize,
    /// Where a dragged tab's drop marker is drawn on this one.
    mark: Option<Edge>,
    /// It is the pane's active tab.
    selected: bool,
    /// It is the active tab of the pane the keyboard acts on.
    current: bool,
    /// A tab can be closed: the pane has others, or there is a second pane.
    can_close: bool,
    /// How far below its place it is drawn, on its way there: a tab above it has just closed, or opened.
    off: Pixels,
    /// How much of it, from its top and from its bottom, is still under a tab on its way out of its place.
    under: (Pixels, Pixels),
}

/// Which edge of a tab the drop marker is drawn on: above it, or below the last one.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Edge {
    Start,
    End,
}

/// The gap a tab dropped at height `y` would take: before the first tab whose middle is below `y`, else at the
/// end. `tabs` are the tabs' bounds in order, top to bottom.
fn slot_at(y: Pixels, tabs: &[Bounds<Pixels>]) -> usize {
    tabs.iter()
        .position(|b| y < b.origin.y + b.size.height / 2.)
        .unwrap_or(tabs.len())
}

/// The overlay shown over a pane's files while a tab is dragged: dropping there moves the tab into that pane (not its
/// pane's only tab), or, with one pane, from its far half, opens a second pane beside it. Put it last in the pane's
/// container (which must be `relative`); it draws nothing, and takes no mouse, unless a tab is being dragged.
#[derive(IntoElement)]
pub struct PaneDropZone {
    pane: usize,
}

impl PaneDropZone {
    #[must_use]
    pub fn new(pane: usize) -> Self {
        Self { pane }
    }
}

impl RenderOnce for PaneDropZone {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        if !tab_is_dragged(cx) {
            return div().into_any_element();
        }
        let pane = self.pane;
        let explorer = explorer::explorer(cx);
        let (dual, from_len_ok) = {
            let e = explorer.read(cx);
            (e.is_dual(), e.panes().iter().any(|p| p.tabs.len() > 1))
        };
        let t = theme::tokens(cx).clone();
        let rtl = i18n::is_rtl();
        // With two panes: the whole pane (not for a pane's only tab). With one: the far half.
        let zone = |split: bool| {
            let label = if split {
                t!("Open side by side")
            } else {
                t!("Move the tab here")
            };
            let card = div()
                .id(SharedString::from(format!("pane-drop-{pane}")))
                .role(Role::Group)
                .aria_label(label.clone())
                .test_support()
                .absolute()
                .top_0()
                .bottom_0()
                .map(|d| {
                    if split {
                        // The far half: the right in English, the left in Arabic.
                        let d = d.w_1_2();
                        if rtl { d.left_0() } else { d.right_0() }
                    } else {
                        d.left_0().right_0()
                    }
                })
                .m(space(2.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(theme::size::RADIUS_SHEET)
                .border_1()
                .border_color(t.stroke)
                .bg(t.primary.opacity(0.08))
                .shadow(theme::elevation::raised(cx))
                .child(
                    row_start()
                        .gap(space(1.5))
                        .px(space(3.))
                        .py(space(1.5))
                        .rounded(theme::size::RADIUS_LG)
                        .border_1()
                        .border_color(t.stroke)
                        .bg(t.popover.opacity(0.95))
                        .text_size(theme::size::SM)
                        .text_color(t.primary)
                        .shadow(theme::elevation::floating(cx))
                        .child(icon(IconName::Columns2).size_4())
                        .child(label),
                )
                .on_drop({
                    let explorer = explorer.clone();
                    move |dragged: &DraggedTab, _, cx| {
                        drop_taken();
                        let id = dragged.id;
                        explorer.update(cx, |e, cx| {
                            if split {
                                e.split_with_tab(id, cx);
                            } else {
                                e.move_tab_to_pane(id, pane, cx);
                            }
                        });
                    }
                });
            arrives(("pane-drop-in", pane), card, Arrival::fade())
        };
        if dual {
            if from_len_ok {
                zone(false)
            } else {
                div().into_any_element()
            }
        } else {
            zone(true)
        }
    }
}

/// The tabs of the title bar: one strip for each pane on screen (two in dual-pane view), each with its `+`
/// button and, in dual-pane view, its pane menu button.
pub struct TabStrip {
    explorer: Entity<Explorer>,
    /// Each pane's strip scroll, by pane.
    scrolls: Vec<ScrollHandle>,
    /// Around each pane's + button, to show it while the keyboard is on it (it is hidden otherwise).
    plus_focus: Vec<FocusHandle>,
    /// Where each pane's menu button sits, so keyboard invocation opens its menu below it.
    pane_menu_bounds: Vec<Rc<Cell<Bounds<Pixels>>>>,
    /// The tab last scrolled into view in each pane, to scroll again only when another becomes active.
    scrolled_to: Vec<Option<TabId>>,
    /// Where a dragged tab would drop.
    slot: Option<Slot>,
    /// The tab being dragged and the pointer where the drag began, for pulling it out of the window.
    drag_from: Option<(TabId, Point<Pixels>)>,
    /// The tab's menu or the pane's, while one is open (one at a time).
    popup: Option<menu::Popup>,
    /// What had the keyboard before the menu took it.
    popup_focus: Option<FocusHandle>,
    /// The tab files are held over, lit while they are.
    spring: Option<TabId>,
    /// Opens the sprung tab when its delay passes.
    spring_timer: Option<Task<()>>,
    /// The keyboard focus of each tab, for Tab, Enter and the arrows.
    focus: HashMap<TabId, FocusHandle>,
    /// Around each tab's × button, so Tab focus keeps it visible.
    close_focus: HashMap<TabId, FocusHandle>,
    /// The card a background tab shows when the pointer rests on it: what its folder holds.
    peek: Entity<PeekHost>,
    /// How tall the second pane's part was when last drawn, the room over it included: given up on the way
    /// once that pane has closed.
    beside: Rems,
    _subscriptions: Vec<Subscription>,
}

impl TabStrip {
    /// The strip, reading the app's explorer (`explorer::explorer(cx)`, so `explorer::init` must have run).
    pub fn new(_window: &mut Window, cx: &mut Context<Self>) -> Self {
        let explorer = explorer::explorer(cx);
        let subscriptions = vec![cx.observe(&explorer, |_, _, cx| cx.notify())];
        let peek = {
            let explorer = explorer.clone();
            cx.new(|cx| PeekHost::new(explorer, cx))
        };
        Self {
            explorer,
            scrolls: Vec::new(),
            plus_focus: Vec::new(),
            pane_menu_bounds: Vec::new(),
            scrolled_to: Vec::new(),
            slot: None,
            drag_from: None,
            popup: None,
            popup_focus: None,
            spring: None,
            spring_timer: None,
            focus: HashMap::new(),
            close_focus: HashMap::new(),
            peek,
            beside: rems(0.),
            _subscriptions: subscriptions,
        }
    }

    /// What to draw, from the explorer; also makes the scroll handles and focus handles it needs.
    fn collect(&mut self, cx: &mut Context<Self>) -> Vec<PaneData> {
        let explorer = self.explorer.clone();
        let (panes, active_pane, data): (Vec<Pane>, usize, HashMap<TabId, TabData>) = {
            let e = explorer.read(cx);
            let panes = e.shown_panes().to_vec();
            let data = panes
                .iter()
                .flat_map(|p| p.tabs.iter().copied())
                .map(|id| (id, tab_data(e, id)))
                .collect();
            (panes, e.active_pane(), data)
        };
        while self.scrolls.len() < panes.len() {
            self.scrolls.push(ScrollHandle::new());
            self.plus_focus.push(cx.focus_handle());
            self.pane_menu_bounds.push(Rc::default());
            self.scrolled_to.push(None);
        }
        self.focus.retain(|id, _| data.contains_key(id));
        self.close_focus.retain(|id, _| data.contains_key(id));
        for id in data.keys() {
            self.focus.entry(*id).or_insert_with(|| cx.focus_handle());
            self.close_focus.entry(*id).or_insert_with(|| cx.focus_handle());
        }
        let mut data = data;
        panes
            .into_iter()
            .enumerate()
            .map(|(index, pane)| PaneData {
                index,
                active: pane.active,
                current: index == active_pane,
                tabs: pane.tabs.iter().filter_map(|id| data.remove(id)).collect(),
            })
            .collect()
    }

    /// Opens `nodes` as the strip's menu at `at`; what is chosen comes back to [`Self::chose`].
    fn open_popup(
        &mut self,
        nodes: Vec<Node>,
        label: SharedString,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let focus = self.popup_focus.take().or_else(|| window.focused(cx));
        let popup = menu::Popup::show(nodes, label, at, window, cx, |this, chose, window, cx| {
            this.close_popup(window, cx);
            if let Some(action) = chose {
                this.chose(action, cx);
            }
        });
        if popup.is_some() {
            self.popup_focus = focus;
        }
        self.popup = popup;
        cx.notify();
    }

    /// Closes the menu and gives the keyboard back to what had it.
    fn close_popup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.popup = None;
        if let Some(focus) = self.popup_focus.take() {
            window.defer(cx, move |window, cx| {
                // Only when the choice (a new tab, a dialog) didn't take the keyboard itself.
                if window.focused(cx).is_none() {
                    focus.focus(window, cx);
                }
            });
        }
        cx.notify();
    }

    /// Opens a tab's menu at the pointer.
    fn open_tab_menu(&mut self, id: TabId, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let nodes = tab_menu(self.explorer.read(cx), id);
        self.open_popup(nodes, t!("Tab"), at, window, cx);
    }

    /// Opens the pane menu below the click (the pane button).
    fn open_pane_menu(&mut self, pane: usize, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let nodes = pane_menu(self.explorer.read(cx), pane, state::settings(cx).dual_split.is_none());
        self.open_popup(nodes, t!("Pane"), at, window, cx);
    }

    /// Does what a row of the tab's or the pane's menu says.
    fn chose(&mut self, action: TabAction, cx: &mut Context<Self>) {
        let explorer = self.explorer.clone();
        match action {
            TabAction::Duplicate(id) => {
                explorer.update(cx, |e, cx| e.duplicate_tab(id, cx));
            }
            TabAction::Side(id) => explorer.update(cx, |e, cx| {
                let location = e.tab(id).map(|t| t.location.clone());
                let from = e.pane_of(id);
                if let Some(location) = location {
                    e.open_in_other_pane(location, from, cx).detach();
                }
            }),
            TabAction::Move(id) => {
                explorer.update(cx, |e, cx| e.move_tab_to_other_pane(id, cx));
            }
            TabAction::Close(id) => {
                explorer.update(cx, |e, cx| e.close_tab(Some(id), cx));
            }
            TabAction::CloseOthers(id) => {
                explorer.update(cx, |e, cx| e.close_other_tabs(id, cx));
            }
            TabAction::Reopen => explorer.update(cx, Explorer::reopen_closed_tab),
            TabAction::Swap => explorer.update(cx, Explorer::swap_panes),
            TabAction::ShowInOther(of) => explorer.update(cx, |e, cx| {
                let location = e.pane_tab(of).map(|t| t.location.clone()).filter(|l| !l.is_this_pc());
                if let Some(location) = location {
                    e.open_in_other_pane(location, Some(of), cx).detach();
                }
            }),
            TabAction::Even => state::update(cx, |settings| settings.dual_split = None),
            TabAction::ClosePane(pane) => {
                explorer.update(cx, |e, cx| e.close_pane(pane, cx));
            }
        }
    }

    /// Files are held over `tab` (or over no tab: `None`): it lights, and one that isn't showing opens after
    /// [`SPRING_DELAY`], so the files can go into its folder.
    fn spring_to(&mut self, tab: Option<TabId>, cx: &mut Context<Self>) {
        if self.spring == tab {
            return;
        }
        self.spring = tab;
        self.spring_timer = None;
        cx.notify();
        let Some(id) = tab else {
            return;
        };
        let hidden = !self.explorer.read(cx).shown_panes().iter().any(|p| p.active == id);
        if !hidden {
            return;
        }
        self.spring_timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SPRING_DELAY).await;
            this.update(cx, |this, cx| {
                // The drag may have ended, or moved on, while it waited.
                if this.spring == Some(id) && cx.has_active_drag() {
                    this.explorer.update(cx, |e, cx| e.activate_tab(id, cx));
                }
                cx.notify();
            })
            .ok();
        }));
    }

    /// Files dropped on a tab go into its folder: copied, moved or linked, as the drop says.
    fn drop_files_on(&mut self, dest: Option<&Path>, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        self.spring_to(None, cx);
        let Some(dest) = dest else {
            return;
        };
        let Some(action) = crate::drops::action(&paths, dest, cx) else {
            return;
        };
        self.explorer.update(cx, |_, cx| {
            Explorer::drop_files(paths, dest, action, cx).detach();
        });
    }

    /// A tab dropped on pane `pane`'s strip (`count` tabs): into the gap it was shown for, else at the end.
    fn drop_tab(&mut self, pane: usize, count: usize, id: TabId, cx: &mut Context<Self>) {
        drop_taken();
        let to = self.slot.filter(|s| s.pane == pane).map_or(count, |s| s.index);
        self.slot = None;
        self.explorer.update(cx, |e, cx| e.place_tab(id, pane, to, cx));
        cx.notify();
    }

    /// The mouse button went up outside the strip while a tab was dragged: a tab pulled out of the window opens its
    /// folder in a window of its own where it was dropped.
    fn released(&mut self, position: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let Some((id, from)) = self.drag_from.take() else {
            return;
        };
        let viewport = Bounds::new(point(px(0.), px(0.)), window.viewport_size());
        // The list runs down the rail: pulled sideways is pulled out of it.
        let away = (position.x - from.x).abs();
        match tear_off_for(viewport.contains(&position), away) {
            TearOff::No => {}
            TearOff::Now => self.tear_off(id, position, window, cx),
            TearOff::IfNotTaken => {
                DROP_TAKEN.with(|taken| taken.set(false));
                // The drop handlers run after this (the capture phase); the deferred call sees what they did.
                let strip = cx.entity();
                window.defer(cx, move |window, cx| {
                    if !DROP_TAKEN.with(Cell::get) {
                        strip.update(cx, |this, cx| this.tear_off(id, position, window, cx));
                    }
                });
            }
        }
    }

    /// Opens tab `id`'s folder in a window of its own with its corner at `position` (in this window), then closes the
    /// tab unless it is the last one. A window that can't start leaves the tab where it was.
    fn tear_off(&mut self, id: TabId, position: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let explorer = self.explorer.clone();
        let folder = {
            let e = explorer.read(cx);
            e.tab(id).map(|tab| e.new_window_folder(Some(&tab.location)))
        };
        let Some(folder) = folder else {
            return;
        };
        let at = secondary::screen_point(window, position);
        secondary::open_window(window, cx, &folder, Some(at), move |_, cx| {
            explorer.update(cx, |e, cx| {
                let tabs: usize = e.panes().iter().map(|pane| pane.tabs.len()).sum();
                if tabs > 1 {
                    e.close_tab(Some(id), cx);
                }
            });
        });
    }

    /// A key on a focused tab: Enter and Space show it, the arrows (Home, End) move to and show the next tab
    /// (Down and Up; Right and Left too, in the reading direction, as when the tabs were a strip), Delete closes it.
    fn key(&mut self, pane: usize, id: TabId, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.modifiers.modified() {
            return;
        }
        let rtl = i18n::is_rtl();
        let tabs = self
            .explorer
            .read(cx)
            .panes()
            .get(pane)
            .map(|p| p.tabs.clone())
            .unwrap_or_default();
        let here = tabs.iter().position(|&t| t == id).unwrap_or(0);
        let go_to = match event.keystroke.key.as_str() {
            "enter" | "space" => Some(here),
            "down" => Some((here + 1).min(tabs.len() - 1)),
            "up" => Some(here.saturating_sub(1)),
            "right" => Some(if rtl {
                here.saturating_sub(1)
            } else {
                (here + 1).min(tabs.len() - 1)
            }),
            "left" => Some(if rtl {
                (here + 1).min(tabs.len() - 1)
            } else {
                here.saturating_sub(1)
            }),
            "home" => Some(0),
            "end" => Some(tabs.len() - 1),
            "delete" => {
                let can_close = tabs.len() > 1 || self.explorer.read(cx).is_dual();
                if can_close {
                    self.explorer.update(cx, |e, cx| e.close_tab(Some(id), cx));
                }
                cx.stop_propagation();
                return;
            }
            _ => None,
        };
        let Some(target) = go_to.and_then(|i| tabs.get(i).copied()) else {
            return;
        };
        cx.stop_propagation();
        self.explorer.update(cx, |e, cx| e.activate_tab(target, cx));
        if let Some(handle) = self.focus.get(&target) {
            window.focus(handle, cx);
        }
    }
}

impl Render for TabStrip {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _span = crate::perf::span("tab strip");
        let t = theme::tokens(cx).clone();
        let panes = self.collect(cx);
        let dual = panes.len() > 1;
        let dragging = cx.has_active_drag();
        let slot = self.slot.filter(|_| dragging);
        if !dragging {
            self.drag_from = None;
        }

        // A second pane's list comes under the first one's, and what is under the strip would jump: the list
        // unfolds, and its room is given up as it goes. `more` is how many lists more than there are the strip
        // is drawn with, on the way.
        let more = settling("tab-strips", panes.len(), true, window, cx);
        let mut strips = Vec::with_capacity(panes.len());
        for pane in &panes {
            let index = pane.index;
            // Another tab became active: keep it in view.
            if self.scrolled_to[index] != Some(pane.active) {
                self.scrolled_to[index] = Some(pane.active);
                if let Some(at) = pane.tabs.iter().position(|d| d.id == pane.active) {
                    self.scrolls[index].scroll_to_item(at);
                }
            }
            let list = self.tab_list(pane, dual, slot, &t, window, cx);
            let header_group = SharedString::from(format!("tab-section-{index}"));
            let header = self.pane_header(pane, dual, dragging, header_group.clone(), &t, cx);
            let strip = col()
                .id(SharedString::from(format!("tab-strip-{index}")))
                .test_support()
                .group(header_group)
                .w_full()
                .flex_none()
                .child(header)
                .child(list);
            if index == 0 {
                strips.push(strip.into_any_element());
                continue;
            }
            let rows = pane.tabs.len().min(glint_model::num::saturating_usize(MOST_SHOWN));
            let tall = BETWEEN + HEADER_HEIGHT + TAB_HEIGHT * glint_model::num::nearest_f32(rows);
            self.beside = tall;
            strips.push(
                div()
                    .w_full()
                    .flex_none()
                    .pt(BETWEEN)
                    // Shown as far as it has unfolded: cut there, not squeezed.
                    .when(more < 0., |part| part.h(tall * (1. + more)).overflow_hidden())
                    .child(strip)
                    .into_any_element(),
            );
        }
        // The second pane has closed: the room its list had, as far as it is still to give up.
        let closing = (!dual && more > 0.).then(|| div().w_full().flex_none().h(self.beside * more));

        let menu = self.popup.as_ref().map(menu::Popup::element);
        col()
            .id("tab-strip")
            .test_support()
            .w_full()
            .flex_none()
            // Where a tab's drag began, and where it ended if that was outside the lists.
            .on_drag_move(cx.listener(|this, event: &DragMoveEvent<DraggedTab>, _, cx| {
                if this.drag_from.is_none() {
                    this.drag_from = Some((event.drag(cx).id, event.event.position));
                }
            }))
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, event: &MouseUpEvent, window, cx| this.released(event.position, window, cx)),
            )
            .children(strips)
            .children(closing)
            .children(menu)
            .child(self.peek.clone())
    }
}

/// The key an action has, as menus word it ("Ctrl+W"), for a row that does the same.
fn key_of(action: &dyn Action) -> Option<SharedString> {
    crate::actions::BINDINGS
        .iter()
        .find(|binding| action.partial_eq(&*(binding.action)()))
        .map(|binding| crate::components::menus::key_text(binding.keys).into())
}

/// The tab's menu: duplicate, show beside, move, close, close the others, reopen. Built when it opens, so what can't
/// apply is left out, and what can't now (the last tab's close) is grey.
fn tab_menu(e: &Explorer, id: TabId) -> Vec<Node> {
    let dual = e.is_dual();
    let pane = e.pane_of(id);
    let tabs = pane.and_then(|p| e.panes().get(p)).map_or(0, |p| p.tabs.len());
    let has_path = e.tab(id).is_some();
    let side = if dual {
        t!("Open in the other pane")
    } else {
        t!("Open side by side")
    };
    let mut close = Entry::pick(t!("Close tab"), IconName::X, TabAction::Close(id)).disabled(tabs < 2 && !dual);
    close.hint = key_of(&crate::actions::CloseTab);
    let mut reopen =
        Entry::pick(t!("Reopen closed tab"), IconName::RotateCcw, TabAction::Reopen).disabled(!e.can_reopen_tab());
    reopen.hint = key_of(&crate::actions::ReopenClosedTab);
    vec![
        Some(Entry::pick(t!("Duplicate tab"), IconName::Copy, TabAction::Duplicate(id)).node()),
        has_path
            .then(|| Entry::pick(side, IconName::Columns2, TabAction::Side(id)))
            .map(Entry::node),
        // Moving to the other pane is for two panes (and a pane with another tab to keep).
        dual.then(|| {
            Entry::pick(
                t!("Move to the other pane"),
                IconName::ArrowRightLeft,
                TabAction::Move(id),
            )
            .disabled(tabs < 2)
        })
        .map(Entry::node),
        Some(Node::Separator),
        Some(close.node()),
        // Closing the others needs others.
        (tabs > 1)
            .then(|| Entry::pick(t!("Close other tabs"), IconName::X, TabAction::CloseOthers(id)))
            .map(Entry::node),
        Some(reopen.node()),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// A pane's menu: swap, show this folder in the other pane, bring the other pane's folder here, even out the panes,
/// close the pane.
fn pane_menu(e: &Explorer, pane: usize, even: bool) -> Vec<Node> {
    let other = 1 - pane.min(1);
    let folder = |of: usize| e.pane_tab(of).is_some_and(|t| !t.is_this_pc());
    vec![
        Some(Entry::pick(t!("Swap panes"), IconName::ArrowLeftRight, TabAction::Swap).node()),
        folder(pane)
            .then(|| {
                Entry::pick(
                    t!("Show this folder in the other pane"),
                    IconName::Columns2,
                    TabAction::ShowInOther(pane),
                )
            })
            .map(Entry::node),
        folder(other)
            .then(|| {
                Entry::pick(
                    t!("Open the other pane's folder here"),
                    IconName::FolderInput,
                    TabAction::ShowInOther(other),
                )
            })
            .map(Entry::node),
        Some(Node::Separator),
        // Already even: nothing to do, so no row.
        (!even)
            .then(|| Entry::pick(t!("Even out the panes"), IconName::Columns2, TabAction::Even))
            .map(Entry::node),
        Some(Entry::pick(t!("Close this pane"), IconName::X, TabAction::ClosePane(pane)).node()),
    ]
    .into_iter()
    .flatten()
    .collect()
}

mod draw;
pub mod menu;

#[cfg(test)]
mod tests;
