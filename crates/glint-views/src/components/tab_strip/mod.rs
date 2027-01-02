//! The tabs: a list of the open folders at the top of the side rail, one under the other.
//!
//! [`TabStrip`] is one entity drawing the list of tabs, and dual-pane view's second one under it. It keeps no copy of
//! what the explorer holds: it acts through the explorer's methods and redraws when the explorer changes. A list grows
//! with its tabs while there is room for them ([`TabStrip::grows_over`]), then scrolls. Dragging uses GPUI's `on_drag`
//! with [`DraggedTab`], which the panes take too ([`TileZone`](crate::components::mosaic::TileZone)).
//!
//! Several folders tiled in one tab (a group, [`TabSet`]) are one row, with a picture of how
//! they are laid out. Folders dropped on it open among them, and a pane that is carried here by its head has a tab of its
//! own again.
//!
//! A tab dropped on nothing that took it, beyond the window's edge or well away (90 px) from where the drag began,
//! opens its folder in a window of its own and closes, unless it is the last tab. Whatever takes a tab says so with
//! `drop_taken`.

use crate::components::cursor::{asks_for_menu, menu_under};
use crate::components::file_grid::{SmallFolders, folder_at, given_icon};
use crate::components::held_files::SPRING_DELAY;
use crate::components::keyed::keys_of;
use crate::components::menus::{Entry, Node};
use crate::components::mosaic::miniature::as_icon;
use crate::components::mosaic::{Carried, MosaicHand};
use crate::components::pane_head::SheetTop;
use crate::components::peek_card::PeekHost;
use crate::components::places::KnownPlace;
use crate::components::plugin_pages::{about, icon_at};
use crate::components::row_facts;
use crate::components::sidebar;
use crate::components::slim::{self, SlimCell};
use crate::explorer::{self, DriveKind, Explorer, Tab, TabId, TabSet};
use crate::kit::joined::JoinedTabs;
use crate::kit::prelude::*;
use crate::platform::secondary;
use crate::theme::Tokens;
use crate::{i18n, persistence, state, t, theme};
use glint_model::file_types::kind_of_name;
use glint_model::location::{Location, Place};
use glint_model::mosaic::{Mosaic, Side};
use room::Room;
use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;

/// A tab's height: 30 px at the usual size, as a place's row under it.
const TAB_HEIGHT: theme::size::Row = theme::size::Row::of_tab(1.875);
/// The height of the line over a list, that says whose it is (28 px).
const HEADER_HEIGHT: Rems = rems(1.75);
/// How wide a tab in a row is while there is room, and the least it is made before the row scrolls.
const TAB_WIDTH: Rems = rems(12.5);
const TAB_WIDTH_LEAST: Rems = rems(6.5);
/// The room between one pane's part and the next one's.
const BETWEEN: Rems = rems(0.25);

/// A right-click on the head of a list of tabs, at a point of the window: it opens the sidebar's own menu, as one on the
/// empty part under the places does. That part is gone once the tabs have taken all of it.
#[derive(Clone, Debug, PartialEq)]
pub struct AsksForSidebarMenu(pub Point<Pixels>);

impl EventEmitter<AsksForSidebarMenu> for TabStrip {}

/// How far from where a tab's drag began a release counts as pulling it out of the strip.
const PULL_AWAY: Pixels = px(90.);

thread_local! {
    /// Set by whatever took the tab that was just dropped (a strip, the panes); read after the drop to tell a tab
    /// dropped on nothing.
    static DROP_TAKEN: Cell<bool> = const { Cell::new(false) };
}

/// Says that the dropped tab was taken, so it isn't torn off into a window.
pub(crate) fn drop_taken() {
    DROP_TAKEN.with(|taken| taken.set(true));
}

/// What a tab released at some place does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TearOff {
    /// Nothing: it was dropped in the strip or near it.
    No,
    /// A window of its own, at once: past the window's edge no strip or zone can take it.
    Now,
    /// A window of its own, unless the drop that follows is taken by a strip or by the panes.
    IfNotTaken,
}

/// What a row of a tab's or a pane's menu does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TabAction {
    /// Opens a copy of the tab beside it.
    Duplicate(TabId),
    /// Shows the tab's folder in the other pane, or tiles the tab beside the one in front while there is one pane.
    Side(TabId),
    /// Moves the tab to the other list.
    Move(TabId),
    /// Gives each folder of the group a tab of its own.
    Ungroup(TabId),
    /// Keeps the group in the sidebar.
    Pin(TabId),
    /// Takes it off the sidebar.
    Unpin(TabId),
    Close(TabId),
    /// Closes the other tabs of the tab's pane.
    CloseOthers(TabId),
    /// Opens the tab closed last again.
    Reopen,
    /// Swaps the two panes.
    Swap,
    /// Shows the folder of the pane with this index in the other pane.
    ShowInOther(usize),
    /// Shows the other pane's folder in the pane with this index.
    OtherHere(usize),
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
    /// An archive that is open like a folder. The folders in it are folders.
    Archive,
    /// A plugin's page, by the icon it has.
    Plugin(IconName),
    /// Home, Documents…: the known folder's emblem in the rail, or its sculpted folder at header sizes.
    Known(explorer::KnownId),
    Drive {
        kind: DriveKind,
        letter: Option<char>,
        nearly_full: bool,
    },
}

impl Glyph {
    /// The picture of a tab on `place`: a folder, or the place's sculpted emblem (waking into its place's color when
    /// `active`). A folder that was given an icon in Windows has that.
    pub(crate) fn picture(self, place: Option<&Location>, across: Pixels, active: bool, cx: &App) -> Div {
        use crate::art::{Emblem, emblem, is_system_drive};
        use theme::Place;
        if matches!(self, Glyph::Folder | Glyph::Known(_))
            && let Some(icon) = place.and_then(|place| given_icon(place, across, cx))
        {
            return icon;
        }
        let (mark, tone, lit) = match self {
            Glyph::Folder => return crate::art::folder(across, theme::folder_tone(cx), None, cx),
            Glyph::Archive => return crate::art::kind(kind_of_name("a.zip"), across, cx),
            Glyph::Plugin(sign) => return crate::art::place(sign, across, theme::tokens(cx).primary, active, cx),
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
                    DriveKind::Fixed | DriveKind::External(_) | DriveKind::Ram | DriveKind::Unknown => Emblem::Drive {
                        letter,
                        system: letter.is_some_and(is_system_drive),
                        nearly_full,
                    },
                    DriveKind::Removable => Emblem::Removable { nearly_full },
                    DriveKind::Device => Emblem::Phone { nearly_full },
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

/// What the row of a tab with several folders shows of them.
#[derive(Clone, Debug)]
struct Group {
    /// How they are laid out.
    laid: Rc<Mosaic<TabId>>,
    /// The one that has the keyboard, or had it last.
    active: TabId,
}

/// What a tab's picture is drawn from.
#[derive(Clone, Debug)]
struct Pictured {
    glyph: Glyph,
    /// Its folder, when it is on one: not for a search or a place that is no folder (This PC, the Recycle Bin, Recent, the
    /// Gallery). The tab has a peek card about it.
    folder: Option<Location>,
    /// The color of its folder's label.
    label: Option<Hsla>,
    /// Its folders, when it has several.
    group: Option<Group>,
}

impl Pictured {
    /// The tab's picture: its folders in small when it has several, else its folder or what its glyph is.
    fn drawn(&self, across: Pixels, active: bool, cx: &App) -> Div {
        match (&self.group, &self.folder, self.label) {
            (Some(group), ..) => as_icon(&group.laid, Some(group.active), across, active, cx),
            (None, Some(folder), Some(_)) => folder_at(folder, self.label, across, cx),
            (None, folder, _) => self.glyph.picture(folder.as_ref(), across, active, cx),
        }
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
    picture: Pictured,
    /// A loading folder or a running search: the icon pulses.
    busy: bool,
    /// The folder files dropped on the tab go into: not a search, an archive, a closed folder, This PC, Recent or the
    /// Gallery.
    drop_into: Option<PathBuf>,
}

/// A list of tabs as drawn.
struct ListData {
    /// Which list it is: 0 for the first, 1 for dual-pane view's second.
    index: usize,
    /// The number of the pane it is the list of.
    pane: usize,
    tabs: Vec<TabData>,
    active: TabId,
    /// The keyboard acts on its pane, or on another folder of the group that is in front there.
    current: bool,
    /// While there are two lists, the side its panes are at.
    side: Option<Side>,
}

/// What the pane at `side` is called.
fn pane_at(side: Side) -> SharedString {
    match if i18n::is_rtl() { side.mirrored() } else { side } {
        Side::Start => t!("Left pane"),
        Side::End => t!("Right pane"),
        Side::Top => t!("Top pane"),
        Side::Bottom => t!("Bottom pane"),
    }
}

/// What a tab is called: a search by its query, else what the explorer calls the place.
pub(crate) fn name_of(explorer: &Explorer, tab: Option<&Tab>) -> String {
    match tab.map(|tab| (&tab.find, &tab.location)) {
        Some((Some(find), _)) => find.query.clone(),
        Some((None, location)) => explorer.tab_name(location),
        None => explorer.tab_name(&Location::default()),
    }
}

/// The picture for what a tab shows: a search, a special place, a known folder, a drive, an archive, else a folder.
pub(crate) fn glyph_of(explorer: &Explorer, tab: Option<&Tab>) -> Glyph {
    match tab {
        Some(tab) if tab.find.is_some() => Glyph::Search,
        // Its listing knows better than its name: a folder can be called "backup.zip", and an archive be called anything
        // and be in another.
        Some(tab) => match (glyph_at(explorer, &tab.location), tab.archive()) {
            (_, Some(archive)) if tab.location.same(&archive.path) => Glyph::Archive,
            (Glyph::Archive, None) if tab.listing.is_some() => Glyph::Folder,
            (glyph, _) => glyph,
        },
        None => Glyph::ThisPc,
    }
}

/// The picture for a place: a special one, a known folder, a drive, an archive, else a folder.
pub(crate) fn glyph_at(explorer: &Explorer, location: &Location) -> Glyph {
    match location {
        Location::Place(Place::ThisPc) => Glyph::ThisPc,
        Location::Place(Place::RecycleBin) => Glyph::RecycleBin,
        Location::Place(Place::Recent) => Glyph::Recent,
        Location::Place(Place::Gallery) => Glyph::Gallery,
        Location::Place(Place::Plugin(place)) => Glyph::Plugin(icon_at(explorer, *place)),
        Location::Archive { inside, .. } => {
            if inside.is_empty() {
                Glyph::Archive
            } else {
                Glyph::Folder
            }
        }
        Location::Device(_) if !location.is_root() => Glyph::Folder,
        // One that was unplugged is no drive any more.
        Location::Device(_) => Glyph::Drive {
            kind: DriveKind::Device,
            letter: None,
            nearly_full: false,
        },
        Location::Disk(_) => {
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

/// What a group is called, as it is said and as it is drawn: what a person named it when it was pinned, or its folders in
/// the order they read in.
fn group_name(explorer: &Explorer, set: &TabSet, cx: &App) -> (String, SharedString) {
    let given = set.pin.as_deref().and_then(|pin| {
        let kept = persistence::pinned_sets(cx).iter().find(|kept| kept.id == pin)?;
        kept.name.clone()
    });
    if let Some(name) = given {
        let shown = isolate(name.clone());
        return (name, shown);
    }
    let names = set
        .laid
        .panes()
        .into_iter()
        .map(|tab| name_of(explorer, explorer.tab(tab)));
    let names: Vec<String> = names.collect();
    (i18n::list(&names), names_drawn(&names))
}

/// The `names` of a group's folders as a line of text: it runs as the interface does, whatever way each name does.
pub(crate) fn names_drawn(names: &[String]) -> SharedString {
    let apart: Vec<String> = names.iter().map(|name| format!("\u{2068}{name}\u{2069}")).collect();
    let line = i18n::list(&apart);
    if i18n::is_rtl() {
        format!("\u{202B}{line}\u{202C}").into()
    } else {
        line.into()
    }
}

/// A tab with several folders, as drawn.
fn group_data(explorer: &Explorer, lead: TabId, set: &TabSet, cx: &App) -> TabData {
    let (name, shown) = group_name(explorer, set, cx);
    let tabs = set.laid.panes();
    let paths = tabs.iter().filter_map(|&tab| explorer.tab(tab));
    let paths: Vec<String> = paths
        .map(|tab| isolate(tab.location.text().into_owned()).to_string())
        .collect();
    TabData {
        id: lead,
        shown,
        name: name.into(),
        tooltip: paths.join("\n").into(),
        picture: Pictured {
            glyph: Glyph::Folder,
            folder: None,
            label: None,
            group: Some(Group {
                laid: Rc::new(set.laid.clone()),
                active: set.active,
            }),
        },
        busy: tabs.iter().any(|&tab| explorer.tab(tab).is_some_and(is_busy)),
        drop_into: None,
    }
}

/// Whether the tab's folder is being read, or its search is running.
fn is_busy(tab: &Tab) -> bool {
    tab.loading || tab.find.as_ref().is_some_and(|find| find.running)
}

/// The tab as drawn.
fn tab_data(explorer: &Explorer, id: TabId, cx: &App) -> TabData {
    if let Some(set) = explorer.set_of(id) {
        return group_data(explorer, id, set, cx);
    }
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
        Location::Place(Place::Plugin(place)) => {
            let about = about(explorer, *place).unwrap_or_default();
            i18n::join(&[name.as_str(), about.as_ref()], i18n::Separator::Dot)
        }
        // The tooltip shows a folder's path as text.
        _ => location.text().into_owned(),
    };
    let tooltip = match query {
        Some(query) => t!("Search results for “{query}” in {place}", query = query, place = place).to_string(),
        None => place,
    };
    let folder = tab.filter(|t| {
        t.find.is_none()
            && !t.location.is_page()
            && !t.is_recycle_bin()
            && !t.location.is_recent()
            && !t.location.is_gallery()
    });
    TabData {
        id,
        shown: isolate(name.clone()),
        name: name.into(),
        tooltip: tooltip.into(),
        picture: Pictured {
            glyph: glyph_of(explorer, tab),
            folder: folder.map(|t| t.location.clone()),
            label: None,
            group: None,
        },
        busy: tab.is_some_and(is_busy),
        drop_into: tab
            .filter(|t| {
                let archived = t.location.in_archive_path() || t.archive().is_some();
                t.find.is_none()
                    && !t.location.is_page()
                    && !t.is_closed()
                    && !t.location.is_recent()
                    && !t.location.is_gallery()
                    && (!archived || explorer.adds_to_archive(&t.location.to_path_buf()))
            })
            .map(|t| t.location.to_path_buf()),
    }
}

/// A tab being dragged (GPUI's drag payload). The strips take it to reorder or to move it to the other list, and the
/// panes to tile it among them.
#[derive(Clone, Debug)]
pub struct DraggedTab {
    pub id: TabId,
    name: SharedString,
    picture: Pictured,
}

/// What follows the pointer while a tab is dragged: the tab's chip.
struct DragChip {
    name: SharedString,
    picture: Pictured,
}

/// The chip of the tab dragged last, which GPUI holds until that drag is over.
struct TabDrag(WeakEntity<DragChip>);

impl Global for TabDrag {}

/// Whether a tab is being dragged, and not files or a row of the places.
pub(crate) fn tab_is_dragged(cx: &App) -> bool {
    cx.try_global::<TabDrag>()
        .is_some_and(|drag| drag.0.upgrade().is_some())
}

impl Render for DragChip {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        row_start()
            .gap(space(1.5))
            .h(TAB_HEIGHT)
            .px(space(2.5))
            .max_w(space(52.))
            .rounded(theme::size::RADIUS_LG)
            .text_size(theme::size::SM)
            .floats(cx)
            .child(self.picture.drawn(theme::rem_size(cx) * 1.125, true, cx))
            .child(div().min_w_0().truncate().child(isolate(self.name.clone())))
    }
}

/// Where a dragged tab would land: the gap before tab `index` of list `list` (counted with the dragged tab
/// still where it was, as [`Explorer::place_tab`] takes it).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Slot {
    list: usize,
    index: usize,
}

/// Where a tab sits in its list, and how it stands there.
#[derive(Clone, Copy)]
struct Seat {
    list: usize,
    index: usize,
    /// How many tabs the list has.
    count: usize,
    /// Where a dragged tab's drop marker is drawn on this one.
    mark: Option<Edge>,
    /// It is the tab in front of its list.
    selected: bool,
    /// It is in front, and the keyboard acts on it.
    current: bool,
    /// A tab can be closed: the list has others, or there is a second one.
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

/// [`slot_at`] for tabs in a row, dropped at `x`. The row runs from the right when it is `mirrored`; `tabs` are in
/// their own order either way.
fn slot_along(x: Pixels, tabs: &[Bounds<Pixels>], mirrored: bool) -> usize {
    let before = |b: &Bounds<Pixels>| {
        let middle = b.origin.x + b.size.width / 2.;
        if mirrored { x > middle } else { x < middle }
    };
    tabs.iter().position(before).unwrap_or(tabs.len())
}

/// The open tabs: a list, and dual-pane view's second one, each with its `+` button and, in dual-pane view, its pane menu
/// button.
pub struct TabStrip {
    explorer: Entity<Explorer>,
    /// Each list's scroll.
    scrolls: Vec<ScrollHandle>,
    /// Around each list's + button, to show it while the keyboard is on it (it is hidden otherwise).
    plus_focus: Vec<FocusHandle>,
    /// Where each pane menu button sits, so keyboard invocation opens its menu below it.
    pane_menu_bounds: Vec<Rc<Cell<Bounds<Pixels>>>>,
    /// The tab last scrolled into view in each list, to scroll again only when another becomes active.
    scrolled_to: Vec<Option<TabId>>,
    /// Where a dragged tab would drop.
    slot: Option<Slot>,
    /// The tab being dragged and the pointer where the drag began, for pulling it out of the window.
    drag_from: Option<(TabId, Point<Pixels>)>,
    /// The tab that was in front of the list until the one that is pressed came there.
    behind: Option<TabId>,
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
    /// The tab under the pointer, as the strip was painted last.
    pointed: Rc<Cell<Option<TabId>>>,
    /// The tab whose × has the keyboard.
    on_close: Option<TabId>,
    /// A finger came down last where a × wasn't in sight yet: it is the tab that was pressed, on the end of its name.
    missed_close: bool,
    /// Whether a pen or a finger makes the press that is being told. Tests have their own.
    by_hand: fn() -> bool,
    /// The card a background tab shows when the pointer rests on it: what its folder holds.
    peek: Entity<PeekHost>,
    /// How tall the second pane's part was when last drawn, the room over it included: given up on the way
    /// once that pane has closed.
    beside: Rems,
    /// The tabs are in a row, and not in a list in the rail.
    across: bool,
    /// Where the tabs are that are a part of what is under them.
    joined: JoinedTabs,
    /// What each list's shown tab goes on with where it is one of those.
    under: Vec<SheetTop>,
    /// The places the shown folders are in.
    places: [KnownPlace; 2],
    slim: SlimCell,
    /// The panes that two lists in a row stand over.
    panes: MosaicHand,
    /// The labels of the folders its tabs are on.
    folders: SmallFolders,
    room: Room,
    _subscriptions: Vec<Subscription>,
}

impl TabStrip {
    /// The strip, reading the app's explorer (`explorer::explorer(cx)`, so `explorer::init` must have run).
    pub fn new(_window: &mut Window, cx: &mut Context<Self>) -> Self {
        let explorer = explorer::explorer(cx);
        let facts = row_facts::shared(cx);
        let subscriptions = vec![
            cx.observe(&explorer, |_, _, cx| cx.notify()),
            cx.observe(&facts, |this: &mut Self, _, cx| {
                if this.folders.changed(cx) {
                    cx.notify();
                }
            }),
        ];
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
            behind: None,
            popup: None,
            popup_focus: None,
            spring: None,
            spring_timer: None,
            focus: HashMap::new(),
            close_focus: HashMap::new(),
            pointed: Rc::default(),
            on_close: None,
            missed_close: false,
            by_hand: glint_win::input::by_pen_or_finger,
            peek,
            beside: rems(0.),
            across: is_across(cx),
            joined: JoinedTabs::default(),
            under: Vec::new(),
            places: Default::default(),
            slim: SlimCell::default(),
            panes: MosaicHand::default(),
            folders: SmallFolders::default(),
            room: Room::default(),
            _subscriptions: subscriptions,
        }
    }

    /// Where the window says how far open the sidebar is that the tabs are in, where it opens on hover.
    #[must_use]
    pub fn slim(&self) -> &SlimCell {
        &self.slim
    }

    /// Has two lists in a row stand over the panes that `hand` draws, each over its own.
    pub fn stand_over(&mut self, hand: &MosaicHand) {
        self.panes = hand.follow();
    }

    /// What to draw, from the explorer; also makes the scroll handles and focus handles it needs.
    fn collect(&mut self, cx: &mut Context<Self>) -> Vec<ListData> {
        let mut lists: Vec<ListData> = {
            let e = self.explorer.read(cx);
            let current = e.list_of(e.active_pane());
            let lists = e.lists().iter().enumerate();
            let list = |(index, &pane): (usize, &usize)| {
                let held = e.panes().get(pane)?;
                Some(ListData {
                    index,
                    pane,
                    active: held.active,
                    current: pane == current,
                    side: e.list_side(index),
                    tabs: held.tabs.iter().map(|&id| tab_data(e, id, cx)).collect(),
                })
            };
            lists.filter_map(list).collect()
        };
        self.folders.begin();
        for tab in lists.iter_mut().flat_map(|list| &mut list.tabs) {
            let picture = &mut tab.picture;
            if picture.glyph == Glyph::Folder
                && let Some(folder) = &picture.folder
            {
                picture.label = self.folders.label_of(folder, cx);
            }
        }
        while self.scrolls.len() < lists.len() {
            self.scrolls.push(ScrollHandle::new());
            self.plus_focus.push(cx.focus_handle());
            self.pane_menu_bounds.push(Rc::default());
            self.scrolled_to.push(None);
        }
        let tabs: HashSet<TabId> = lists.iter().flat_map(|list| &list.tabs).map(|tab| tab.id).collect();
        self.focus.retain(|id, _| tabs.contains(id));
        self.close_focus.retain(|id, _| tabs.contains(id));
        for id in tabs {
            self.focus.entry(id).or_insert_with(|| cx.focus_handle());
            self.close_focus.entry(id).or_insert_with(|| cx.focus_handle());
        }
        lists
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

    /// Closes the menu and gives the keyboard back to what had it, unless a press outside has given it to something else.
    fn close_popup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let had_keyboard = self.popup.take().is_some_and(|popup| popup.has_keyboard(window, cx));
        if let Some(focus) = self.popup_focus.take().filter(|_| had_keyboard) {
            focus.focus(window, cx);
        }
        cx.notify();
    }

    /// Opens a tab's menu at the pointer, or under the tab from the keyboard.
    fn open_tab_menu(&mut self, id: TabId, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        self.peek.update(cx, PeekHost::hide);
        let nodes = tab_menu(self.explorer.read(cx), id);
        self.open_popup(nodes, t!("Tab"), at, window, cx);
    }

    /// Opens the pane menu under its button.
    fn open_pane_menu(&mut self, pane: usize, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let nodes = pane_menu(self.explorer.read(cx), pane);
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
                let in_front = e.lead_of(e.active_tab_id()) == id;
                if !in_front && !e.is_dual() {
                    // It joins what is in front instead of having a tab of its own.
                    let spot = e.spot_beside(e.active_pane());
                    e.tile_tab(id, &spot, cx);
                    return;
                }
                let location = e.tab(id).map(|t| t.location.clone());
                let from = e.pane_of(id);
                if let Some(location) = location {
                    e.open_in_other_pane(location, from, cx).detach();
                }
            }),
            TabAction::Ungroup(id) => explorer.update(cx, |e, cx| e.split_up(id, cx)),
            TabAction::Pin(id) => sidebar::groups::pin(id, cx),
            TabAction::Unpin(id) => explorer.update(cx, |e, cx| {
                if let Some(pin) = e.set_of(id).and_then(|set| set.pin.clone()) {
                    e.unpin_set(&pin, cx);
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
                let location = e.pane_tab(of).map(|t| t.location.clone()).filter(|l| !l.is_page());
                if let Some(location) = location {
                    e.open_in_other_pane(location, Some(of), cx).detach();
                }
            }),
            TabAction::OtherHere(pane) => explorer.update(cx, |e, cx| e.show_the_others_in(pane, cx).detach()),
            TabAction::Even => explorer.update(cx, Explorer::even_out),
            TabAction::ClosePane(pane) => {
                explorer.update(cx, |e, cx| e.close_side(pane, cx));
            }
        }
    }

    /// Tab `id` is pressed: it comes in front at once.
    fn press(&mut self, id: TabId, cx: &mut Context<Self>) {
        self.peek.update(cx, PeekHost::hide);
        let e = self.explorer.read(cx);
        let front = e
            .pane_of(id)
            .and_then(|pane| e.panes().get(pane))
            .map(|pane| pane.active);
        self.behind = front.filter(|&front| front != id);
        self.explorer.update(cx, |e, cx| e.activate_tab(id, cx));
    }

    /// The press on a tab became a drag, at `position`: the tab that was in front comes back, whose folders the dragged
    /// one can be tiled with.
    fn drag_began(&mut self, id: TabId, position: Point<Pixels>, cx: &mut Context<Self>) {
        self.drag_from = Some((id, position));
        if let Some(behind) = self.behind.take() {
            self.explorer.update(cx, |e, cx| e.activate_tab(behind, cx));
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
        let e = self.explorer.read(cx);
        let in_front = |list: &usize| e.panes().get(*list).is_some_and(|pane| pane.active == id);
        if e.lists().iter().any(in_front) {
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

    /// Folders dropped on a group's tab are opened among its own.
    fn drop_folders_on(&mut self, group: TabId, folders: &[PathBuf], cx: &mut Context<Self>) {
        self.spring_to(None, cx);
        let folders: Vec<Location> = folders.iter().map(Location::from_path).collect();
        self.explorer.update(cx, |e, cx| {
            e.activate_tab(group, cx);
            let spot = e.spot_beside(e.active_pane());
            e.tile_folders(folders, &spot, cx);
        });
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

    /// Where something dropped on list `list` (of `count` tabs) goes: into the gap it was shown for, else at the end.
    fn take_slot(&mut self, list: usize, count: usize) -> usize {
        let slot = self.slot.take().filter(|slot| slot.list == list);
        slot.map_or(count, |slot| slot.index)
    }

    /// A tab dropped on list `list` (of `count` tabs) goes there.
    fn drop_tab(&mut self, list: usize, count: usize, id: TabId, cx: &mut Context<Self>) {
        drop_taken();
        let to = self.take_slot(list, count);
        self.explorer.update(cx, |e, cx| {
            if let Some(&pane) = e.lists().get(list) {
                e.place_tab(id, pane, to, cx);
            }
        });
        cx.notify();
    }

    /// Has `rail`, which the strip is at the top of, take a pane that is carried to it by its head: its folder has a tab of
    /// its own there, in the gap of the list that it is held at.
    #[must_use]
    pub fn takes_panes(strip: &Entity<Self>, rail: Stateful<Div>) -> Stateful<Div> {
        let (over, lands) = (strip.downgrade(), strip.downgrade());
        rail.on_drag_move(move |event: &DragMoveEvent<Carried>, _, cx| {
            let (at, bounds) = (event.event.position, event.bounds);
            let pane = event.drag(cx).pane;
            over.update(cx, |strip, cx| {
                let at = Some(at).filter(|at| slim::is_at(strip.slim.get(), bounds, *at, cx));
                strip.pane_over(pane, at, cx);
            })
            .ok();
        })
        .on_drop(move |carried: &Carried, _, cx| {
            lands.update(cx, |strip, cx| strip.drop_pane(carried.pane, cx)).ok();
        })
    }

    /// Pane `pane` is carried over the rail at `at`, or somewhere else: the gap it would have is marked.
    fn pane_over(&mut self, pane: usize, at: Option<Point<Pixels>>, cx: &mut Context<Self>) {
        let slot = at.zip(self.list_taking(pane, cx)).and_then(|(at, (list, count))| {
            let index = gap_at(self.across, at, count, self.scrolls.get(list)?);
            Some(Slot { list, index })
        });
        if self.slot != slot {
            self.slot = slot;
            cx.notify();
        }
    }

    /// A pane was let go of over the rail: its folder has a tab of its own in the gap that was marked.
    fn drop_pane(&mut self, pane: usize, cx: &mut Context<Self>) {
        if let Some((list, count)) = self.list_taking(pane, cx) {
            let to = self.take_slot(list, count);
            self.explorer.update(cx, |e, cx| e.untile(pane, Some(to), cx));
        }
        cx.notify();
    }

    /// The list that takes pane `pane`, and how many tabs it has: the one with the tab of the group the pane is of.
    fn list_taking(&self, pane: usize, cx: &App) -> Option<(usize, usize)> {
        let e = self.explorer.read(cx);
        let of = e.is_in_set(pane).then_some(e.list_of(pane))?;
        let list = e.lists().iter().position(|&list| list == of)?;
        Some((list, e.panes().get(of)?.tabs.len()))
    }

    /// The tab `dragged` would land in `slot`, or nowhere in list `list`. A list's only tab isn't taken by another one
    /// ([`Explorer::place_tab`]), so nothing is marked for it there.
    fn slot_over(&mut self, list: usize, slot: Option<Slot>, dragged: TabId, cx: &mut Context<Self>) {
        let e = self.explorer.read(cx);
        let stays = |(at, &pane): (usize, &usize)| {
            let alone = e.panes().get(pane).is_some_and(|pane| pane.tabs == [dragged]);
            alone && at != list
        };
        let slot = slot.filter(|_| !e.lists().iter().enumerate().any(stays));
        let new = slot.or_else(|| self.slot.filter(|slot| slot.list != list));
        if new != self.slot {
            self.slot = new;
            cx.notify();
        }
    }

    /// The mouse button went up outside the strip while a tab was dragged: a tab pulled out of the window opens its
    /// folder in a window of its own where it was dropped.
    fn released(&mut self, position: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let Some((id, from)) = self.drag_from.take() else {
            return;
        };
        let viewport = Bounds::new(point(px(0.), px(0.)), window.viewport_size());
        // The list runs down the rail: pulled sideways is pulled out of it. Out of a row it is up or down.
        let away = if self.across {
            (position.y - from.y).abs()
        } else {
            (position.x - from.x).abs()
        };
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
    /// tab, unless it is the last one or a group, of which a window takes the one folder. A window that can't start leaves
    /// the tab where it was.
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
                if tabs > 1 && e.set_of(id).is_none() {
                    e.close_tab(Some(id), cx);
                }
            });
        });
    }

    /// Where the tab `id` of list `list` is in the window.
    fn bounds_of_tab(&self, list: usize, id: TabId, cx: &App) -> Option<Bounds<Pixels>> {
        let e = self.explorer.read(cx);
        let tabs = &e.panes().get(*e.lists().get(list)?)?.tabs;
        let here = tabs.iter().position(|&tab| tab == id)?;
        let scroll = self.scrolls.get(list)?;
        let place = scroll.bounds_for_item(child_of(self.across, here, tabs.len()))?;
        Some(place + scroll.offset())
    }

    /// A key on a focused tab: Enter and Space show it, the arrows (Home, End) move to and show the next tab
    /// (Down and Up; Right and Left too, in the reading direction, as when the tabs were a strip), Delete closes it, and
    /// the menu key opens its menu. All but Enter and Space, which are its own, also on its close button.
    fn key(&mut self, list: usize, id: TabId, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if asks_for_menu(&event.keystroke) {
            if let Some(tab) = self.bounds_of_tab(list, id, cx) {
                self.open_tab_menu(id, menu_under(tab), window, cx);
            }
            cx.stop_propagation();
            return;
        }
        if event.keystroke.modifiers.modified() {
            return;
        }
        let rtl = i18n::is_rtl();
        let e = self.explorer.read(cx);
        let held = e.lists().get(list).and_then(|&pane| e.panes().get(pane));
        let tabs = held.map(|pane| pane.tabs.clone()).unwrap_or_default();
        let here = tabs.iter().position(|&t| t == id).unwrap_or(0);
        let on_tab = self.focus.get(&id).is_some_and(|tab| tab.is_focused(window));
        let go_to = match event.keystroke.key.as_str() {
            "enter" | "space" if on_tab => Some(here),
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

/// Whether Settings has the tabs in a row: over the files, or in the title bar.
fn is_across(cx: &App) -> bool {
    state::settings(cx).style.tabs.are_in_a_row()
}

/// Whether the tab shown is a part of what is under the row, as the tab of a paper folder is.
fn is_joined(cx: &App) -> bool {
    state::settings(cx).style.tabs_are_joined()
}

/// How high a row of tabs is now.
#[must_use]
pub fn row_height(cx: &App) -> Pixels {
    TAB_HEIGHT.to_pixels(theme::rem_size(cx))
}

/// Which of a list's children tab `i` of `count` is. A row that is read from the right has its tabs the other way round,
/// so that it scrolls as a row from the left does.
fn child_of(across: bool, i: usize, count: usize) -> usize {
    if across && i18n::is_rtl() {
        count.saturating_sub(i + 1)
    } else {
        i
    }
}

/// The gap of a list of `count` tabs, scrolled as `scroll` is, that `at` is over.
fn gap_at(across: bool, at: Point<Pixels>, count: usize, scroll: &ScrollHandle) -> usize {
    let tabs: Vec<Bounds<Pixels>> = (0..count)
        .filter_map(|i| scroll.bounds_for_item(child_of(across, i, count)))
        .collect();
    // These are the tabs' bounds with the list at its start: the pointer's place is found there too.
    let at = at - scroll.offset();
    if across {
        slot_along(at.x, &tabs, i18n::is_rtl())
    } else {
        slot_at(at.y, &tabs)
    }
}

impl TabStrip {
    /// Where the tabs are that are a part of what is under them, as they are drawn. None where no tab is.
    #[must_use]
    pub fn joined(&self, cx: &App) -> Option<JoinedTabs> {
        is_joined(cx).then(|| self.joined.clone())
    }

    /// The tabs in a row: each list with its buttons after its last tab, and two lists beside each other as their panes
    /// are, each from where its pane begins ([#125](https://github.com/shadijhade/glint/issues/125)).
    fn row_of_lists(
        &mut self,
        lists: &[ListData],
        slot: Option<Slot>,
        t: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut rows = Vec::with_capacity(lists.len());
        for data in lists {
            let index = data.index;
            if self.scrolled_to[index] != Some(data.active) {
                self.scrolled_to[index] = Some(data.active);
                if let Some(at) = data.tabs.iter().position(|d| d.id == data.active) {
                    self.scrolls[index].scroll_to_item(child_of(true, at, data.tabs.len()));
                }
            }
            rows.push(self.tab_row(data, lists.len() > 1, slot, t, cx));
        }
        match <[_; 2]>::try_from(rows) {
            Ok([one, other]) => {
                let (edge, is_swapped) = self.edge_of_lists(lists, cx);
                let (first, second) = if is_swapped { (other, one) } else { (one, other) };
                beside::beside(first, second, edge).into_any_element()
            }
            Err(rows) => row_start().w_full().children(rows).into_any_element(),
        }
    }

    /// Where the panes of the list begin that is second in the row, where they are beside those of the other, and whether
    /// that is the first of the two `lists`.
    fn edge_of_lists(&self, lists: &[ListData], cx: &App) -> (Option<Pixels>, bool) {
        let e = self.explorer.read(cx);
        let mosaic = e.mosaic();
        let panes_of = |list: usize| {
            let lead = lists.get(list).map(|list| list.pane);
            let panes = mosaic.panes().into_iter();
            panes.filter(|&pane| Some(e.list_of(pane)) == lead).collect::<Vec<_>>()
        };
        let (one, other) = (panes_of(0), panes_of(1));
        if let Some(edge) = self.panes.edge_between(mosaic, &one, &other) {
            return (Some(edge), false);
        }
        if let Some(edge) = self.panes.edge_between(mosaic, &other, &one) {
            return (Some(edge), true);
        }
        (None, false)
    }
}

impl Render for TabStrip {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _span = crate::perf::span("tab strip");
        let t = theme::tokens(cx).clone();
        let lists = self.collect(cx);
        self.joined.forget();
        self.under.clear();
        if is_joined(cx) {
            let under = lists.iter().zip(&mut self.places);
            self.under
                .extend(under.map(|(list, place)| SheetTop::of(list.pane, place, cx)));
        }
        if self.across != is_across(cx) {
            self.across = !self.across;
            // What was scrolled to is somewhere else now.
            self.scrolled_to.fill(None);
        }
        let on_close = |tab: &&TabData| self.close_focus[&tab.id].contains_focused(window, cx);
        let on_close = lists.iter().flat_map(|list| &list.tabs).find(on_close);
        self.on_close = on_close.map(|tab| tab.id);
        let dual = lists.len() > 1;
        let dragging = cx.has_active_drag();
        let slot = self.slot.filter(|_| dragging);
        if !dragging {
            self.drag_from = None;
        }

        // A second pane's list comes under the first one's, and what is under the strip would jump: the list
        // unfolds, and its room is given up as it goes. `more` is how many lists more than there are the strip
        // is drawn with, on the way.
        let across = self.across;
        let counts = lists.iter().filter(|_| !across).map(|list| list.tabs.len());
        if self.room.is_for(counts.collect(), window) {
            // The tab shown may be under the edge now.
            self.scrolled_to.fill(None);
        }
        let more = settling("tab-strips", lists.len(), !across, window, cx);
        let mut strips = Vec::with_capacity(lists.len());
        if across {
            strips.push(self.row_of_lists(&lists, slot, &t, cx));
        }
        for data in lists.iter().filter(|_| !across) {
            let index = data.index;
            // Another tab became active: keep it in view.
            if self.scrolled_to[index] != Some(data.active) {
                self.scrolled_to[index] = Some(data.active);
                if let Some(at) = data.tabs.iter().position(|d| d.id == data.active) {
                    self.scrolls[index].scroll_to_item(at);
                }
            }
            let list = self.tab_list(data, dual, slot, &t, window, cx);
            let header_group = SharedString::from(format!("tab-section-{index}"));
            let header = self.list_header(data, dragging, header_group.clone(), &t, cx);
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
            let rows = data.tabs.len().min(self.room.shown());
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
            .relative()
            .w_full()
            .flex_none()
            .child(self.room.measured())
            // Where a tab's drag began, and where it ended if that was outside the lists.
            .on_drag_move(cx.listener(|this, event: &DragMoveEvent<DraggedTab>, _, cx| {
                if this.drag_from.is_none() {
                    this.drag_began(event.drag(cx).id, event.event.position, cx);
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

/// The tab's menu: duplicate, show beside, move, close, close the others, reopen; and for a group, give its folders tabs
/// of their own and keep it in the sidebar. Built when it opens, so what can't apply is left out, and what can't now (the
/// last tab's close) is grey.
fn tab_menu(e: &Explorer, id: TabId) -> Vec<Node> {
    let dual = e.is_dual();
    let pane = e.pane_of(id);
    let tabs = pane.and_then(|p| e.panes().get(p)).map_or(0, |p| p.tabs.len());
    let group = e.set_of(id);
    // A group has no one folder to show elsewhere, and in front it is what others are shown beside.
    let in_front = e.lead_of(e.active_tab_id()) == id;
    let beside = e.tab(id).is_some() && (group.is_none() || !in_front && !dual);
    let side = if dual {
        t!("Open in the other pane")
    } else {
        t!("Open side by side")
    };
    let mut side = Entry::pick(side, IconName::Columns2, TabAction::Side(id));
    // The key is for the folder in front.
    side.hint = keys_of(&crate::actions::ShowInOtherPane).filter(|_| in_front);
    let close = if group.is_some() {
        t!("Close group")
    } else {
        t!("Close tab")
    };
    let mut close = Entry::pick(close, IconName::X, TabAction::Close(id)).disabled(tabs < 2 && !dual);
    // Ctrl+W closes one folder of a group.
    close.hint = keys_of(&crate::actions::CloseTab).filter(|_| group.is_none());
    let mut reopen =
        Entry::pick(t!("Reopen closed tab"), IconName::RotateCcw, TabAction::Reopen).disabled(!e.can_reopen_tab());
    reopen.hint = keys_of(&crate::actions::ReopenClosedTab);
    let pin = group.map(|group| {
        if group.pin.is_some() {
            Entry::pick(t!("Unpin group"), IconName::PinOff, TabAction::Unpin(id))
        } else {
            Entry::pick(t!("Pin group"), IconName::Pin, TabAction::Pin(id))
        }
    });
    let duplicate = if group.is_some() {
        t!("Duplicate group")
    } else {
        t!("Duplicate tab")
    };
    vec![
        pin.map(Entry::node),
        group
            .is_some()
            .then(|| Entry::pick(t!("Ungroup"), IconName::Rows3, TabAction::Ungroup(id)))
            .map(Entry::node),
        group.is_some().then_some(Node::Separator),
        Some(Entry::pick(duplicate, IconName::Copy, TabAction::Duplicate(id)).node()),
        beside.then(|| side.node()),
        // Moving to the other pane is for two lists (and one with another tab to keep).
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
fn pane_menu(e: &Explorer, pane: usize) -> Vec<Node> {
    let is_folder = |of: usize| e.pane_tab(of).is_some_and(|t| !t.location.is_page());
    let mut swap = Entry::pick(t!("Swap panes"), IconName::ArrowLeftRight, TabAction::Swap);
    swap.hint = keys_of(&crate::actions::SwapPanes);
    let mut show = Entry::pick(
        t!("Show this folder in the other pane"),
        IconName::Columns2,
        TabAction::ShowInOther(pane),
    );
    let mut bring = Entry::pick(
        t!("Open the other pane's folder here"),
        IconName::FolderInput,
        TabAction::OtherHere(pane),
    );
    // The keys are for the pane the keyboard is in.
    if pane == e.active_pane() {
        show.hint = keys_of(&crate::actions::ShowInOtherPane);
        bring.hint = keys_of(&crate::actions::OtherPaneHere);
    }
    vec![
        Some(swap.node()),
        is_folder(pane).then(|| show.node()),
        e.other_pane(pane).is_some_and(is_folder).then(|| bring.node()),
        Some(Node::Separator),
        // Already even: nothing to do, so no row.
        e.is_uneven()
            .then(|| Entry::pick(t!("Even out the panes"), IconName::Columns2, TabAction::Even))
            .map(Entry::node),
        Some(Entry::pick(t!("Close this pane"), IconName::X, TabAction::ClosePane(pane)).node()),
    ]
    .into_iter()
    .flatten()
    .collect()
}

mod beside;
mod draw;
pub mod menu;
mod room;

#[cfg(test)]
mod tests;
