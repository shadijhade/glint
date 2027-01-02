//! Places and the folder tree.
//!
//! [`Sidebar`] draws `rows::Line`s built by `rows::build_rows`, a pure function tested without a window, with
//! GPUI's `list`. The rows are rebuilt only when something they are made from changed. The view keeps its own state:
//! the keyboard's row, the open folders ([`tree::Tree`]), cloud space and saved-search counts. The folder shown, the
//! drives and the known folders are the explorer's; the pinned folders, saved searches and connections are the
//! saved state's. `sources.rs` reads them, `reads.rs` has the reads, `interact.rs` the keys, drags and drops. A place's
//! menu is the window's shared menu ([`SidebarRequest::ContextMenu`]). [`workspaces`] has the Workspaces button,
//! [`hidden`] what of it all isn't shown, `order.rs` the order of its sections and pinned places, and `edit.rs` the way to
//! change both.
//!
//! In a window that answers a program's dialog the folders to offer come first (`rows::Offer`), and what Glint's own
//! window keeps is left out: the Workspaces button, the pinned files, the connections to add and the menus that arrange
//! the sidebar.

mod draw;
mod drop;
mod edit;
mod files;
mod foot;
pub mod groups;
mod guides;
pub mod hidden;
mod interact;
mod keys;
mod order;
pub mod pins;
mod reads;
mod rows;
mod sources;
mod tag_dialogs;
mod tree;
pub mod workspaces;

use crate::components::file_grid::SmallFolders;
use crate::components::menus::SidebarSeat;
use crate::components::plugin_pages::ways;
use crate::components::row_facts;
use crate::components::seen_listing::SeenListing;
use crate::components::slim::{self, SlimCell};
use crate::components::tab_strip::menu as tab_menu;
use crate::core_bridge;
use crate::explorer::tags;
use crate::explorer::{Explorer, ExplorerEvent, explorer};
use crate::kit::prelude::*;
use crate::persistence::Persistence;
use crate::platform::file_dialog;
use crate::state::UiState;
use crate::{i18n, persistence, state, t, theme};
pub use foot::foot_buttons;
use glint_core::fsx::CloudDrive;
use glint_core::recycle::Held;
use glint_model::entries::{FileEntry, RawEntry, with_details};
use glint_model::file_types::kind_of;
use glint_model::i18n::Language;
use glint_model::location::Location;
use glint_model::marks::Label as MarkLabel;
use glint_model::paths::into_text;
use glint_model::plugins::Plugin;
use glint_model::sidebar::{SidebarPart, SidebarSection};
use glint_model::store::{CloudSettings, PinKind, PinnedSet, RemoteConnection, SavedSearch};
use order::Landing;
pub(crate) use order::chip;
pub use order::{DraggedPlace, place_is_dragged};
use rows::{
    Glyph, Inputs, Label, LabelRow, Line, Offer, Row, Tiled, build_edit_rows, build_rows, is_label, lines as lay_out,
    shown_labels, shown_tags,
};
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;
use theme::{KindTone, Tokens};

/// What a press on a label or a tag runs (the window's tests run it as the sidebar would).
pub use rows::{label_search, tag_search};
pub use sources::Sources;
pub use tree::{Tree, reveal_chain};

/// Rows the list draws beyond the visible ones, so scrolling doesn't show blanks.
const OVERDRAW: Pixels = px(300.);

/// The most lines that come in one after another when a section or a folder opens, where the rail has room
/// for so many: they are all drawn from the first frame on, with no height yet. The lines after the ones
/// there is room for are under them as they are, and go out of sight as these come.
const MOST_UNFOLDED: usize = 48;

/// What the person has just opened or folded, until the list shows what that put under it or took away.
#[derive(Clone, Debug)]
enum Cue {
    Section(SidebarSection),
    Folder(Location),
}

impl Cue {
    /// Whether `row` is the title or the folder it is about.
    fn is(&self, row: &Row) -> bool {
        match self {
            Cue::Section(section) => matches!(row, Row::Heading { section: titled, .. } if titled == section),
            Cue::Folder(folder) => row.tree_path().is_some_and(|path| path.same(folder)),
        }
    }
}

/// Lines on their way, after the person opened or folded a section or a folder. Every other change of the
/// list is simply there.
enum Shift {
    /// Lines were put in from `from` on, and the first of them, as many as `tall` has, come one after another,
    /// as one sheet drawn out from under the line over them: what is under them is pushed down as they come.
    /// `tall` is how tall each is in full, once a frame has measured it.
    In {
        from: usize,
        began: Instant,
        tall: Rc<RefCell<Vec<Option<Pixels>>>>,
    },
    /// Lines were taken out over line `from`: it and the lines after it come up the `by` they were under.
    Out { from: usize, by: Pixels, began: Instant },
}

/// What a change of the list's lines means for the lines on their way.
enum Turn {
    /// They go on: the list has the same lines, with something about them changed (a folder now known to hold
    /// folders).
    On,
    /// They are where they belong, and these go instead, if any do.
    Over(Option<Shift>),
}

impl Shift {
    /// How far along it is at `now`, from 0 to 1.
    fn along(&self, now: Instant) -> f32 {
        let (Shift::In { began, .. } | Shift::Out { began, .. }) = self;
        let over = theme::motion::BASE.mul_f32(theme::motion::slowed());
        let t = (now.saturating_duration_since(*began) + theme::motion::HEAD_START).as_secs_f32() / over.as_secs_f32();
        if t >= 1. { 1. } else { theme::motion::glide(t) }
    }
}

/// A tree folder's text (`text-[13px]`): between the theme's `XS` and `SM`.
const TREE_TEXT: Rems = rems(0.8125);

/// Spacing units above and below a row's words: with them a row is 30 px at the usual text size (it was 36), and
/// the whole rail of a new PC is in sight without a scroll.
pub(super) fn row_pad() -> Rems {
    theme::size::row_pad(space(1.))
}

/// `row` marked as the place that is shown: a quiet fill, or what else the person has things marked by.
pub(super) fn shown_here<E: Styled + ParentElement>(row: E, cx: &App) -> E {
    let mark = theme::here_mark(cx);
    row.bg(mark.fill)
        .border_color(mark.edge)
        .children(mark.line.map(|line| edge_line(line, LineAt::Start)))
        .children(mark.trim(theme::size::RADIUS_ROW.now(), cx))
}

/// The rail's width, in rems, from which a drive's line has room for how much is free on it after its whole name
/// (at the width the rail starts with, the number would cut "New Volume (D:)" before its letter; the bar says how
/// full it is at any width, and the tooltip the numbers).
const FREE_SHOWN_FROM: f32 = 17.;

/// Spacing units ([`space`]): how far in a tree folder's icon is below a place (`pl-[38px]`), and a step a level.
const TREE_INDENT: f32 = 9.5;
const TREE_STEP: f32 = 3.5;

/// What the sidebar asks its owner to do. The window wires each to the part that does it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SidebarEvent {
    /// A saved search was clicked: open its folder in the active tab, put its query in the search box and run it (the
    /// window has the explorer do it). A tag is one too: `tag:"name"` at This PC.
    RunSavedSearch(SavedSearch),
    /// "Add a connection" was clicked; the window opens the connection dialog.
    AddConnection,
}

/// What else the sidebar asks its owner for. A second type, so adding to it never breaks the window's exhaustive
/// match on [`SidebarEvent`]; subscribe to both.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SidebarRequest {
    /// The menu of a place or a tree folder, from a right-click or from the menu key or Shift+F10 on the row the
    /// keyboard is on. `position` is in the window: the pointer, or the row's bottom-start corner. `seat` is where in
    /// the sidebar the place is. The window opens
    /// `components::menus::MenuHost::open_sidebar_menu(&path, seat, position, ..)`.
    ContextMenu {
        path: Location,
        seat: SidebarSeat,
        position: Point<Pixels>,
    },
}

/// The settings that change what the tree shows.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Switches {
    folder_tree: bool,
    tree_follows: bool,
    show_hidden: bool,
}

/// What [`Sidebar::refresh`] builds the rows from, kept to compare against: shared lists by pointer (a new listing
/// or list of drives is a new `Arc`; holding the ones seen keeps their addresses from being reused), the rest by
/// value.
struct Seen {
    /// What the places and the drives are called in.
    language: Language,
    location: Location,
    known: Arc<[crate::explorer::KnownFolder]>,
    drives: Arc<[crate::explorer::Drive]>,
    plugins: Arc<[Plugin]>,
    listing: Option<SeenListing>,
    switches: Switches,
    clouds: CloudSettings,
    /// The sections that are tiles, the ones folded, the parts hidden, and the sections' order (the settings').
    tiles: Tiled,
    folded: Vec<String>,
    hidden: Vec<String>,
    order: Vec<String>,
    foot_order: Vec<String>,
    compact_footer: bool,
    pinned: Vec<Location>,
    pinned_files: Vec<Location>,
    pin_names: BTreeMap<String, String>,
    quick_pins: BTreeSet<String>,
    /// The pinned groups, and the one that is on screen.
    groups: Vec<PinnedSet>,
    front_group: Option<String>,
    saved: Vec<SavedSearch>,
    remotes: Vec<RemoteConnection>,
    labels: Vec<MarkLabel>,
    /// The settings' find exclusions, which a search for a tag skips.
    exclusions: Vec<String>,
}

/// The path of the folder shown and the entries in it.
type ShownListing = (String, Arc<[FileEntry]>);

/// The active tab's listing, when it is a folder the tree can hold (not in an archive).
fn tree_listing(explorer: &Explorer) -> Option<&crate::explorer::Listed> {
    explorer
        .active_tab()
        .and_then(|t| t.listing.as_ref())
        .filter(|l| l.archive.is_none())
}

/// What a frame saw, to act on in the next.
#[derive(Clone, Copy)]
struct Frame {
    /// Whether the list had more below its last row at the last frame: the edge fades while it has.
    fade_below: bool,
    /// Whether the rail was wide enough at the last frame for a drive's line to say how much is free. Read in
    /// `render`, never while the list draws: the list holds its own state then (reading it there panics).
    roomy: bool,
}

/// The cloud drives (`read_clouds`).
#[derive(Default)]
struct Clouds {
    /// As they were last found while they were wanted.
    found: Vec<CloudDrive>,
    /// Whether they are being looked for.
    reading: bool,
}

/// The Recycle Bin (`read_bin`).
#[derive(Default)]
struct Bin {
    /// What it held when it was last asked. `None` where that isn't known.
    held: Option<Held>,
    /// Whether it is being asked.
    reading: bool,
    /// Whether something went in or out since then.
    has_changed: bool,
}

/// The files a drag has, and those among them that can be pinned.
type DraggedPins = (Vec<PathBuf>, Vec<(Location, PinKind)>);

/// The places and the folder tree.
pub struct Sidebar {
    explorer: Entity<Explorer>,
    sources: Sources,
    focus: FocusHandle,
    list: ListState,
    rows: Vec<Row>,
    /// The lines the rows are drawn in: the list's items ([`rows::lines`]).
    lines: Vec<Line>,
    /// What the person has just opened or folded.
    cue: Option<Cue>,
    /// The lines that are on their way because of it.
    shift: Option<Shift>,
    /// The row the keyboard is on, drawn with a ring while the sidebar has focus.
    cursor: Option<usize>,
    tree: Tree,
    /// Saved searches' counts, by [`rows::count_key`].
    counts: HashMap<String, String>,
    clouds: Clouds,
    bin: Bin,
    /// Every tag instant search lists, with its count (empty where it lists none), and how many times it was asked
    /// (an older answer arriving late is dropped).
    indexed_tags: Vec<(String, u64)>,
    /// Every label the index and the ledger count, with its count (empty where they count none).
    indexed_labels: Vec<(String, u64)>,
    tags_asked: u64,
    /// The settings' "show hidden" and find exclusions the counts were last asked with: a search leaves out what
    /// they do.
    counted_with: (bool, Vec<String>),
    /// A tag's menu, or a section title's, while it is open.
    row_menu: Option<tab_menu::Popup>,
    // What the last refresh saw, to do each thing once per change.
    last_hidden: bool,
    last_reveal: Option<(bool, bool, Location)>,
    last_listing: Option<SeenListing>,
    last_saved: Vec<SavedSearch>,
    last_drives: Option<Arc<[crate::explorer::Drive]>>,
    /// What the last frame saw.
    frame: Frame,
    /// The Workspaces menu while it is open.
    workspace_menu: Option<crate::components::tab_strip::menu::Popup>,
    /// Where the Workspaces trigger sits so mouse and keyboard open the menu flush beneath it.
    workspace_bounds: Rc<Cell<Bounds<Pixels>>>,
    /// What the rows were last built from. The explorer, the saved state and the settings change far more often
    /// than anything the sidebar shows (a selection, a scroll, a sort, a visit): such a change rebuilds nothing.
    seen: Option<Seen>,
    /// How many times the rows were built.
    #[cfg(test)]
    built: usize,
    /// Scroll to the folder shown once its row exists (after the tree opened down to it).
    scroll_to_current: bool,
    /// How text was drawn when the rows were measured.
    measured_at: theme::TextLook,
    folder_tone: Option<KindTone>,
    /// The labels of the folders in sight.
    folders: SmallFolders,
    /// The row (its [`Row::key`]) a drag of files is over and would drop into: lit while the drag is.
    drop_hover: Option<String>,
    /// Where the files that are being dragged are over the rows.
    over: drop::Over,
    /// The row that files are held over, its closed folder, and the wait before that opens.
    held_over: Option<(usize, Location, Task<()>)>,
    /// The files that a drag over a title that pins has, and those among them that can be pinned.
    dragged_pins: Option<DraggedPins>,
    /// What the pinned files are drawn from.
    files: files::Files,
    /// Where a title or a pinned place that is being dragged would land.
    landing: Option<Landing>,
    /// The sidebar is being edited (`edit.rs`).
    editing: bool,
    /// How many times the edit began or ended: what is drawn from then on arrives.
    switched: usize,
    /// What is offered beside the dialog of a program, in a window that answers one.
    offer: Option<Offer>,
    /// The eject buttons' focus, by drive, so Tab reaches them.
    eject_focus: HashMap<String, FocusHandle>,
    slim: SlimCell,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<SidebarEvent> for Sidebar {}
impl EventEmitter<SidebarRequest> for Sidebar {}

impl Sidebar {
    /// The sidebar, reading from glint-core. Needs the explorer ([`crate::explorer::init`]) to exist. Put it in the
    /// resizable panel at the start edge; it fills it.
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut sources = Sources::core();
        if let Some(core) = cx.try_global::<core_bridge::Core>() {
            sources.tagged = Sources::core_tagged(core.app.clone());
        }
        Self::with_sources(sources, window, cx)
    }

    /// [`Sidebar::new`] reading from `sources` (tests, tools).
    pub fn with_sources(sources: Sources, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let explorer = explorer(cx);
        let focus = cx.focus_handle().tab_stop(true);
        let files = files::Files::new(cx);
        let facts = row_facts::shared(cx);
        let subscriptions = vec![
            cx.observe(&explorer, |this, _, cx| this.refresh_if_changed(cx)),
            cx.subscribe(&explorer, Self::on_explorer_event),
            cx.observe_global::<Persistence>(Sidebar::refresh_if_changed),
            cx.observe_global::<UiState>(Sidebar::refresh_if_changed),
            // A tag was set on something: the recent tags changed, and instant search lists what it has now.
            {
                let tags = tags::hub(cx);
                cx.subscribe(&tags, |this, _, _: &tags::TagsChanged, cx| {
                    this.read_tags(cx);
                    // The recent tags changed even if instant search's list did not.
                    this.refresh(cx);
                })
            },
            // Coming back to the window: the saved searches' counts, the cloud drives and the pinned files in sight are
            // read again.
            cx.observe_window_activation(window, |this, window, cx| {
                if window.is_window_active() {
                    this.recount(cx);
                    this.read_clouds(cx);
                    this.read_files_in_sight(cx);
                }
            }),
            cx.observe(&files.thumbs, |this, _, cx| this.pictures_came(cx)),
            cx.observe(&facts, |this, _, cx| {
                if this.folders.changed(cx) {
                    cx.notify();
                }
            }),
            cx.on_release(|this, cx| this.files.release(cx)),
        ];
        let offer = file_dialog::asked(cx).map(|asked| Offer {
            folders: file_dialog::offered(cx),
            program: asked.program_title.clone().into(),
        });
        let mut this = Sidebar {
            explorer,
            sources,
            focus,
            list: ListState::new(0, ListAlignment::Top, OVERDRAW),
            rows: Vec::new(),
            lines: Vec::new(),
            cue: None,
            shift: None,
            cursor: None,
            tree: Tree::default(),
            counts: HashMap::new(),
            clouds: Clouds::default(),
            bin: Bin::default(),
            indexed_tags: Vec::new(),
            indexed_labels: Vec::new(),
            tags_asked: 0,
            counted_with: (false, Vec::new()),
            row_menu: None,
            last_hidden: state::settings(cx).show_hidden,
            last_reveal: None,
            last_listing: None,
            last_saved: Vec::new(),
            last_drives: None,
            workspace_menu: None,
            workspace_bounds: Rc::default(),
            frame: Frame {
                fade_below: false,
                roomy: true,
            },
            seen: None,
            #[cfg(test)]
            built: 0,
            scroll_to_current: false,
            measured_at: theme::text_look(cx),
            folder_tone: None,
            folders: SmallFolders::default(),
            drop_hover: None,
            over: drop::Over::default(),
            held_over: None,
            dragged_pins: None,
            files,
            landing: None,
            editing: false,
            switched: 0,
            offer,
            eject_focus: HashMap::new(),
            slim: SlimCell::default(),
            _subscriptions: subscriptions,
        };
        // The bottom edge's fade follows the scroll: the view is drawn again only when it flips. The list still
        // holds its state while this handler runs, so it's read once the scroll is done (reading it here panicked
        // inside the window procedure, and Windows closed Glint: 0.16.0).
        let weak = cx.entity().downgrade();
        this.list.set_scroll_handler(move |_, _, cx| {
            let weak = weak.clone();
            cx.defer(move |cx| {
                weak.update(cx, |this, cx| {
                    if this.more_below() != this.frame.fade_below {
                        cx.notify();
                    }
                })
                .ok();
            });
        });
        this.read_tags(cx);
        this.refresh(cx);
        this
    }

    /// Where the window says how far open the sidebar is, where it opens on hover.
    #[must_use]
    pub fn slim(&self) -> &SlimCell {
        &self.slim
    }

    /// Whether the list has rows below the ones in view (as of the last layout).
    fn more_below(&self) -> bool {
        let max = self.list.max_offset_for_scrollbar().y;
        let at = -self.list.scroll_px_offset_for_scrollbar().y;
        max - at > px(1.)
    }

    /// What the bin holds is asked when that may have changed. The window coming to the front is such a time, so the first
    /// answer doesn't hold up the start.
    fn on_explorer_event(&mut self, _: Entity<Explorer>, event: &ExplorerEvent, cx: &mut Context<Self>) {
        if matches!(event, ExplorerEvent::BinChanged) {
            self.read_bin(cx);
        }
    }

    /// Whether the Recycle Bin has a line.
    fn has_bin(&self) -> bool {
        let is_bin = |row: &Row| matches!(row.plain(), Row::Place(place) if place.glyph == Glyph::RecycleBin);
        self.rows.iter().any(is_bin)
    }

    /// The rows now, top to bottom (for the window's tests).
    #[cfg(test)]
    fn rows(&self) -> &[Row] {
        &self.rows
    }

    /// The tags and the labels the sidebar lists: instant search's, else the ones used here lately.
    fn tag_and_label_rows(&self, labels: &[MarkLabel], cx: &mut App) -> (Vec<rows::Tag>, Vec<LabelRow>) {
        // A tag that is a label's name is listed under Labels, so it doesn't take a place among the twelve.
        let indexed: Vec<(String, u64)> = self
            .indexed_tags
            .iter()
            .filter(|(name, _)| !is_label(labels, name))
            .cloned()
            .collect();
        let recent: Vec<String> = tags::hub(cx)
            .read(cx)
            .recent()
            .iter()
            .filter(|name| !is_label(labels, name))
            .cloned()
            .collect();
        (
            shown_tags(&indexed, &recent),
            shown_labels(labels, &self.indexed_labels, &self.indexed_tags),
        )
    }

    /// What the folder shown holds keeps its place in the tree up to date.
    fn tell_tree_the_listing(&mut self, switches: Switches, listing: Option<&ShownListing>) {
        if switches.folder_tree {
            if let Some((listed, entries)) = listing
                && self.last_listing.as_ref().is_none_or(|seen| !seen.is(entries))
            {
                self.last_listing = Some(SeenListing::of(entries));
                self.tree.saw(listed, entries, switches.show_hidden);
            }
        } else {
            self.last_listing = None;
        }
    }

    /// What the rows are built from now, and the folder shown's listing (which the tree is told about, and `Seen`
    /// holds only weakly).
    fn gather(&self, cx: &App) -> (Seen, Option<ShownListing>) {
        let (location, known, drives, plugins, listing) = {
            let e = self.explorer.read(cx);
            // The tree holds its folders as text.
            let listing = tree_listing(e).map(|l| (l.path.text().into_owned(), l.entries.clone()));
            (
                e.current_location().clone(),
                e.known_folders().clone(),
                e.drives().clone(),
                e.plugins().clone(),
                listing,
            )
        };
        let (switches, tiles, folded, hidden, order, foot_order, compact_footer, labels, exclusions) = {
            let s = state::settings(cx);
            (
                Switches {
                    folder_tree: s.sidebar.folder_tree,
                    tree_follows: s.sidebar.tree_follows,
                    show_hidden: s.show_hidden,
                },
                Self::tiled(cx),
                s.sidebar_folded.clone(),
                s.sidebar_hidden.clone(),
                s.sidebar_order.clone(),
                s.sidebar_foot_order.clone(),
                s.rail.compact_footer,
                s.labels.clone(),
                s.find_exclusions.clone(),
            )
        };
        let (pinned, pinned_files, pin_names, quick_pins, saved, remotes) = persistence::app(cx)
            .map(|a| {
                (
                    a.pinned.clone(),
                    a.pinned_files.clone(),
                    a.pin_names.clone(),
                    a.quick_pins.clone(),
                    a.saved_searches.clone(),
                    a.remotes.clone(),
                )
            })
            .unwrap_or_default();
        let seen = Seen {
            language: i18n::language(),
            known,
            drives,
            plugins,
            listing: listing.as_ref().map(|(_, entries)| SeenListing::of(entries)),
            location,
            switches,
            clouds: state::settings(cx).clouds,
            tiles,
            folded,
            hidden,
            order,
            foot_order,
            compact_footer,
            pinned,
            pinned_files,
            pin_names,
            quick_pins,
            groups: persistence::pinned_sets(cx).to_vec(),
            front_group: groups::front(self.explorer.read(cx)).map(str::to_string),
            saved,
            remotes,
            labels,
            exclusions,
        };
        (seen, listing)
    }

    /// Does once what a change since the last refresh calls for: reads the open folders again when hidden ones
    /// were shown or hidden, opens the tree down to the folder shown, tells it what a listing holds, and counts
    /// the saved searches again.
    fn follow_changes(&mut self, now: &Seen, listing: Option<&ShownListing>, cx: &mut Context<Self>) {
        let Switches {
            folder_tree,
            tree_follows,
            show_hidden,
        } = now.switches;
        // The cloud drives: once they are wanted, and when the drives change, as they do when a cloud's program starts.
        let looked = |seen: &Seen| seen.clouds.in_sidebar && Arc::ptr_eq(&seen.drives, &now.drives);
        if now.clouds.in_sidebar && !self.seen.as_ref().is_some_and(looked) {
            self.read_clouds(cx);
        }
        // The pinned files: when they change, and when a drive comes or goes, as one of them may be there now.
        let read = |seen: &Seen| {
            let drives = now.drives.iter().map(|drive| &drive.path);
            seen.pinned_files == now.pinned_files && seen.drives.iter().map(|drive| &drive.path).eq(drives)
        };
        if self.offer.is_none() && !self.seen.as_ref().is_some_and(read) {
            self.files.keep(&now.pinned_files);
            // Somebody asks for one by pinning it, wherever it is.
            let had = self.seen.as_ref().map(|seen| &seen.pinned_files);
            let is_new = |file: &Location| had.is_some_and(|had| !had.contains(file));
            let (new, others) = now.pinned_files.iter().cloned().partition(is_new);
            self.read_files(new, cx);
            Self::read_quick_files(others, cx);
        }
        // Hidden folders shown or hidden: what is open is read again.
        if show_hidden != self.last_hidden {
            self.last_hidden = show_hidden;
            for path in self.tree.hidden_changed() {
                self.load(path, cx);
            }
        }
        // What a search leaves out changed, so what it finds with a tag did: the counts are asked again.
        if show_hidden != self.counted_with.0 || now.exclusions != self.counted_with.1 {
            self.read_tags(cx);
        }

        // The tree opens down to the folder shown, when asked; only when the folder shown (or the settings)
        // change: places coming and going don't open it again.
        let reveal = (folder_tree, tree_follows, now.location.clone());
        if self.last_reveal.as_ref() != Some(&reveal) {
            self.last_reveal = Some(reveal);
            self.scroll_to_current = false;
            if folder_tree && tree_follows {
                // The places whose folders the sidebar draws: a tile hangs none, and a hidden place isn't there.
                // The tree holds its folders as text.
                let is_tile = |p: &Location| now.tiles.has_pin(p, &now.quick_pins);
                let roots: Vec<String> = now
                    .known
                    .iter()
                    .filter(|k| !now.tiles.quick_access && !SidebarPart::Known(k.id).is_hidden(&now.hidden))
                    .map(|k| into_text(&k.path))
                    .chain(now.pinned.iter().filter(|p| !is_tile(p)).map(|p| p.text().into_owned()))
                    .chain(
                        now.drives
                            .iter()
                            .filter(|d| !now.tiles.has_drive(d))
                            .map(|d| d.path.clone()),
                    )
                    .chain(
                        self.shown_clouds(now)
                            .iter()
                            .map(|c| into_text(&c.path))
                            .filter(|c| !now.tiles.this_pc && !now.hidden.contains(c)),
                    )
                    .collect();
                self.reveal_in_tree(&now.location.text(), &roots, cx);
            }
        }

        self.tell_tree_the_listing(now.switches, listing);

        // Saved searches' counts: when the searches or the drives change.
        let drives_changed = self.last_drives.as_ref().is_none_or(|d| !Arc::ptr_eq(d, &now.drives));
        if now.saved != self.last_saved || drives_changed {
            self.last_saved.clone_from(&now.saved);
            self.last_drives = Some(now.drives.clone());
            self.recount(cx);
        }
    }

    /// The cloud drives, while the settings have them in the sidebar.
    fn shown_clouds(&self, now: &Seen) -> &[CloudDrive] {
        if now.clouds.in_sidebar { &self.clouds.found } else { &[] }
    }

    /// Something the list is made from may have changed: reads it, follows what changed
    /// ([`Sidebar::follow_changes`]), then rebuilds the rows and replaces the part of the list that differs.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        let (now, listing) = self.gather(cx);
        self.follow_changes(&now, listing.as_ref(), cx);
        let (shown, label_rows) = self.tag_and_label_rows(&now.labels, cx);
        let rows_of = if self.editing { build_edit_rows } else { build_rows };
        let built = rows_of(&Inputs {
            location: &now.location,
            known: &now.known,
            drives: &now.drives,
            clouds: self.shown_clouds(&now),
            bin: self.bin.held,
            pinned: &now.pinned,
            files: &now.pinned_files,
            pin_names: &now.pin_names,
            quick_pins: &now.quick_pins,
            groups: &groups::listed(&now.groups, now.front_group.as_deref()),
            saved: &now.saved,
            remotes: &now.remotes,
            pages: &ways(&now.plugins),
            labels: &label_rows,
            tags: &shown,
            folder_tree: now.switches.folder_tree,
            tiles: now.tiles,
            folded: &now.folded,
            hidden: &now.hidden,
            order: &now.order,
            foot_order: &now.foot_order,
            compact_footer: now.compact_footer,
            tree: &self.tree,
            counts: &self.counts,
            offer: self.offer.as_ref(),
        });
        let had_bin = self.has_bin();
        self.set_rows(built, cx);
        #[cfg(test)]
        {
            self.built += 1;
        }
        // It wasn't asked about while it had no line. The first rows come before there is a window to see.
        let is_first = self.seen.replace(now).is_none();
        if !had_bin && !is_first {
            self.read_bin(cx);
        }
    }

    /// [`Sidebar::refresh`], unless everything the rows are built from is as the last refresh saw it.
    fn refresh_if_changed(&mut self, cx: &mut Context<Self>) {
        if !self.unchanged(cx) {
            self.refresh(cx);
        }
    }

    fn unchanged(&self, cx: &App) -> bool {
        let Some(seen) = &self.seen else {
            return false;
        };
        let e = self.explorer.read(cx);
        let s = state::settings(cx);
        let kept = match persistence::app(cx) {
            Some(app) => {
                seen.pinned == app.pinned
                    && seen.pinned_files == app.pinned_files
                    && seen.pin_names == app.pin_names
                    && seen.quick_pins == app.quick_pins
                    && seen.groups == app.pinned_sets
                    && seen.saved == app.saved_searches
                    && seen.remotes == app.remotes
            }
            None => seen.pinned.is_empty() && seen.saved.is_empty() && seen.remotes.is_empty(),
        };
        let same_listing = match (&seen.listing, tree_listing(e)) {
            (Some(seen), Some(now)) => seen.is(&now.entries),
            (None, None) => true,
            _ => false,
        };
        kept && same_listing
            && seen.language == i18n::language()
            && seen.labels == s.labels
            && seen.front_group.as_deref() == groups::front(e)
            && seen.location == *e.current_location()
            && Arc::ptr_eq(&seen.known, e.known_folders())
            && Arc::ptr_eq(&seen.drives, e.drives())
            && Arc::ptr_eq(&seen.plugins, e.plugins())
            && seen.switches
                == Switches {
                    folder_tree: s.sidebar.folder_tree,
                    tree_follows: s.sidebar.tree_follows,
                    show_hidden: s.show_hidden,
                }
            && seen.clouds == s.clouds
            && seen.tiles == Self::tiled(cx)
            && seen.folded == s.sidebar_folded
            && seen.hidden == s.sidebar_hidden
            && seen.order == s.sidebar_order
            && seen.foot_order == s.sidebar_foot_order
            && seen.compact_footer == s.rail.compact_footer
            && seen.exclusions == s.find_exclusions
    }

    /// The sections that are tiles. In a sidebar that opens on hover none is: the strip has room for one icon a line.
    fn tiled(cx: &App) -> Tiled {
        if slim::is_on(cx) {
            return Tiled::default();
        }
        let settings = state::settings(cx);
        Tiled {
            quick_access: settings.sidebar.sidebar_tiles,
            pinned: settings.pinned.tiles,
            this_pc: settings.drive_tiles.this_pc,
            network: settings.drive_tiles.network,
        }
    }

    /// Replaces the rows, and the part of the list that differs. The keyboard's row stays on the same thing.
    fn set_rows(&mut self, built: Vec<Row>, cx: &mut Context<Self>) {
        if built != self.rows {
            let laid = lay_out(&built);
            // The list's items are lines. A line is the same while it draws the same rows the same way, wherever
            // in the list those rows now are.
            let (same_start, same_end) = {
                let same = |a: &Line, b: &Line| {
                    let (was, is) = (a.rows(), b.rows());
                    std::mem::discriminant(a) == std::mem::discriminant(b)
                        && was.len() == is.len()
                        && was.iter().zip(&is).all(|(o, n)| self.rows.get(*o) == built.get(*n))
                };
                let (old, new) = (self.lines.len(), laid.len());
                let same_start = self.lines.iter().zip(&laid).take_while(|(a, b)| same(a, b)).count();
                let same_end = self
                    .lines
                    .iter()
                    .rev()
                    .zip(laid.iter().rev())
                    .take(old.min(new) - same_start)
                    .take_while(|(a, b)| same(a, b))
                    .count();
                (same_start, same_end)
            };
            let (old, new) = (self.lines.len(), laid.len());
            let kept = self
                .cursor
                .and_then(|c| self.rows.get(c))
                .map(|r| (r.key(), self.cursor.unwrap_or(0)));
            // Read while the list still has the lines that go.
            let next = self.shift_to(&built, &laid, cx);
            if cx.has_active_drag() && !built.iter().map(Row::key).eq(self.rows.iter().map(Row::key)) {
                self.over.rows_moved(cx);
            }
            self.rows = built;
            self.files.ask_again();
            self.lines = laid;
            self.list
                .splice(same_start..old - same_end, new - same_start - same_end);
            // Lines that were coming in are where they are now; one that went out of sight before it was whole
            // was measured as it was then.
            if let Turn::Over(next) = next
                && let Some(Shift::In { .. }) = std::mem::replace(&mut self.shift, next)
            {
                self.list.remeasure();
            }
            self.cursor = kept.and_then(|(key, at)| {
                (0..self.rows.len())
                    .filter(|&i| self.rows[i].key() == key)
                    .min_by_key(|&i| i.abs_diff(at))
            });
            cx.notify();
        }
        // The folder shown, once the tree has a row for it.
        if self.scroll_to_current
            && let Some(at) = self.rows.iter().position(|r| matches!(r, Row::Folder(f) if f.active))
        {
            self.scroll_to_current = false;
            self.list.scroll_to_reveal_item(self.line_of(at));
        }
    }

    /// The way the lines go from the ones the list has to `laid`, the lines of `built`, when what differs is
    /// what the person has just opened or folded: lines put in right under its line and nothing else, or lines
    /// taken out from there and nothing else.
    fn shift_to(&mut self, built: &[Row], laid: &[Line], cx: &App) -> Turn {
        if self.cue.is_none() && self.shift.is_none() {
            return Turn::On;
        }
        if cx.reduce_motion() {
            self.cue = None;
            return Turn::Over(None);
        }
        // The same things in the same lines, however they stand now: a title is its section's, folded or not.
        let alike = |a: &Line, b: &Line| {
            let (was, is) = (a.rows(), b.rows());
            std::mem::discriminant(a) == std::mem::discriminant(b)
                && was.len() == is.len()
                && was
                    .iter()
                    .zip(&is)
                    .all(|(o, n)| match (self.rows.get(*o), built.get(*n)) {
                        (Some(o), Some(n)) => o.key() == n.key(),
                        _ => false,
                    })
        };
        let (old, new) = (self.lines.len(), laid.len());
        let start = self.lines.iter().zip(laid).take_while(|(a, b)| alike(a, b)).count();
        let end = self
            .lines
            .iter()
            .rev()
            .zip(laid.iter().rev())
            .take(old.min(new) - start)
            .take_while(|(a, b)| alike(a, b))
            .count();
        let (gone, come) = (old - start - end, new - start - end);
        if (gone, come) == (0, 0) {
            return Turn::On;
        }
        let under = self.cue.as_ref().is_some_and(|cue| {
            start
                .checked_sub(1)
                .and_then(|over| laid.get(over))
                .is_some_and(|line| {
                    line.rows()
                        .iter()
                        .any(|ix| built.get(*ix).is_some_and(|row| cue.is(row)))
                })
        });
        if !under {
            return Turn::Over(None);
        }
        let began = cx.background_executor().now();
        let shift = match (gone, come) {
            (0, _) => {
                let room = start.checked_sub(1).and_then(|over| self.fits_under(over));
                let first = come.min(room.unwrap_or(MOST_UNFOLDED)).min(MOST_UNFOLDED);
                Some(Shift::In {
                    from: start,
                    began,
                    tall: Rc::new(RefCell::new(vec![None; first])),
                })
            }
            (_, 0) => self
                .room_of(start..start + gone)
                .map(|by| Shift::Out { from: start, by, began }),
            _ => return Turn::Over(None),
        };
        self.cue = None;
        Turn::Over(shift)
    }

    /// How many lines as tall as line `over` the rail has room for under it, and one more: the lines put in
    /// under it that are seen coming.
    fn fits_under(&self, over: usize) -> Option<usize> {
        let (line, view) = (self.list.bounds_for_item(over)?, self.list.viewport_bounds());
        let room = (view.bottom() - line.bottom()).max(px(0.));
        (line.size.height > px(0.)).then(|| glint_model::num::saturating_usize((room / line.size.height).ceil()) + 1)
    }

    /// How much of the rail the list's lines `gone` take, which the lines after them come up once they are
    /// taken out. None where they take none of it, and where the list would scroll back to fill what they
    /// leave: that moves the lines over them too.
    fn room_of(&self, gone: std::ops::Range<usize>) -> Option<Pixels> {
        let view = self.list.viewport_bounds();
        let top = self.list.bounds_for_item(gone.start)?.top();
        // Down to the first that is out of sight, or was never measured.
        let mut bottom = top;
        let mut whole = true;
        for line in gone {
            match self.list.bounds_for_item(line) {
                Some(bounds) if bottom < view.bottom() => bottom = bounds.bottom(),
                _ => {
                    whole = false;
                    break;
                }
            }
        }
        let scrolled = -self.list.scroll_px_offset_for_scrollbar().y;
        let below = self.list.max_offset_for_scrollbar().y - scrolled;
        if scrolled > px(0.5) && (!whole || bottom - top > below) {
            return None;
        }
        let by = bottom.min(view.bottom()) - top.max(view.top());
        (by > px(0.)).then_some(by)
    }

    /// Where the rail had its lines when it was laid out last.
    #[must_use]
    pub fn list_bounds(&self) -> Bounds<Pixels> {
        self.list.viewport_bounds()
    }

    /// How much room the rail has under its last line, as it was laid out last: all of it with every place hidden. Below 0
    /// where some are out of sight, by as much as there is no room for. None before it is known which places there are.
    #[must_use]
    pub fn room_left(&self) -> Option<Pixels> {
        let cut = self.list.max_offset_for_scrollbar().y;
        if cut > px(0.) {
            return Some(-cut);
        }
        let view = self.list.viewport_bounds();
        let Some(last) = self.lines.len().checked_sub(1) else {
            return self.seen.is_some().then_some(view.size.height);
        };
        Some(view.bottom() - self.list.bounds_for_item(last)?.bottom())
    }

    /// The line row `ix` is drawn in.
    fn line_of(&self, ix: usize) -> usize {
        self.lines.iter().position(|line| line.holds(ix)).unwrap_or(0)
    }

    /// Folds `section` to its title, or opens it again (kept in the settings).
    fn toggle_fold(&mut self, section: SidebarSection, cx: &mut Context<Self>) {
        self.cue = Some(Cue::Section(section));
        let title = section.title();
        state::update(cx, |s| match s.sidebar_folded.iter().position(|f| f == title) {
            Some(at) => {
                s.sidebar_folded.remove(at);
            }
            None => s.sidebar_folded.push(title.to_string()),
        });
    }

    /// What is in `section` as tiles, or as a list whose places open their folders.
    fn toggle_tiles(section: SidebarSection, cx: &mut Context<Self>) {
        state::update(cx, |s| {
            let tiles = match section {
                SidebarSection::Pinned => &mut s.pinned.tiles,
                SidebarSection::ThisPc => &mut s.drive_tiles.this_pc,
                SidebarSection::Network => &mut s.drive_tiles.network,
                _ => &mut s.sidebar.sidebar_tiles,
            };
            *tiles = !*tiles;
        });
    }

    /// Opens or closes a folder in the tree; opening reads what is in it again.
    fn toggle_folder(&mut self, folder: &Location, open: Option<bool>, cx: &mut Context<Self>) {
        // The tree keeps its folders as text, as glint-core lists them.
        let path = folder.text();
        let open = open.unwrap_or_else(|| !self.tree.is_open(&path));
        self.cue = Some(Cue::Folder(folder.clone()));
        self.tree.set_open(&path, open);
        if open {
            self.load(path.into_owned(), cx);
        }
        self.refresh(cx);
    }

    /// Opens the tree down to `path` (File Explorer's "Expand to open folder"), below the closest of `roots` it is in,
    /// and scrolls to it once its row is there. The folders are read side by side.
    fn reveal_in_tree(&mut self, path: &str, roots: &[String], cx: &mut Context<Self>) {
        let chain = reveal_chain(path, roots);
        if chain.is_empty() {
            return;
        }
        // What the last reveal opened elsewhere closes again.
        for folder in self.tree.reveal(&chain) {
            self.load(folder, cx);
        }
        self.scroll_to_current = true;
    }
}

/// The ring a row shows while the keyboard is on it; transparent otherwise (so rows don't move).
pub(super) fn ring(t: &Tokens, focused: bool) -> Hsla {
    if focused { t.ring } else { transparent_black() }
}

/// What a title, a place or a folder is called (the drag picture's words).
fn row_name(row: &Row) -> String {
    match row {
        Row::Heading { section, .. } => t!(section.title()).to_string(),
        Row::Edit(edit) => row_name(&edit.row),
        Row::Place(p) => match &p.label {
            Label::Fixed(text) => t!(*text).to_string(),
            Label::Plain(text) => text.to_string(),
        },
        Row::Folder(f) => f.name.to_string(),
        Row::Group(group) => group.name.clone(),
        Row::Workspaces => t!("Workspaces").to_string(),
        Row::AddConnection => t!("Add a connection").to_string(),
        Row::Foot(foot) => t!(foot.title()).to_string(),
        _ => String::new(),
    }
}

impl Sidebar {
    /// What a frame needs before it draws: where the keyboard starts, the rows measured at the text size, the
    /// folder's tone, and whether there are more rows below and room for how much is free on a drive.
    fn prepare_frame(&mut self, window: &Window, cx: &App) {
        // Tabbing in puts the keyboard on the folder shown, else the first place. (Checked here rather than in a
        // focus listener, which GPUI only calls while the window is active.)
        if self.cursor.is_none() && self.focus.is_focused(window) {
            self.cursor = self
                .rows
                .iter()
                .position(|r| matches!(r, Row::Place(p) if p.active))
                .or_else(|| self.rows.iter().position(Row::focusable));
        }
        // Lines on their way are drawn again until they are there.
        if let Some(shift) = &self.shift {
            if shift.along(cx.background_executor().now()) < 1. {
                window.request_animation_frame();
            } else if let Some(Shift::In { from, tall, .. }) = self.shift.take() {
                // One that went out of sight before it was whole was measured as it was then.
                let count = tall.borrow().len();
                self.list.remeasure_items(from..from + count);
            }
        }
        // Rows are measured in rems, and the tags wrap by how wide they are: text drawn another way means measuring again.
        let look = theme::text_look(cx);
        if look != self.measured_at {
            self.measured_at = look;
            self.list.remeasure();
        }
        self.folder_tone = {
            static FOLDER: std::sync::OnceLock<FileEntry> = std::sync::OnceLock::new();
            let entry = FOLDER.get_or_init(|| {
                with_details(
                    RawEntry {
                        dir: true,
                        ..Default::default()
                    },
                    "",
                )
            });
            Some(theme::kind_tone(kind_of(entry), cx))
        };
        self.frame.fade_below = self.more_below();
        // Before the first layout the list has no width: a drive's line starts with its free space said.
        let wide = self.list.viewport_bounds().size.width;
        self.frame.roomy = wide <= px(0.) || wide >= theme::rem_size(cx) * FREE_SHOWN_FROM;
    }

    /// The edge over the last visible row while more rows are below: a delicate hairline over translucent
    /// Mica/aurora, a picture or a color that goes to another, or a soft gradient fade on chrome of one color.
    fn fade_below(t: &Tokens, cx: &App) -> AnyElement {
        if theme::chrome_clear(cx) {
            div()
                .id("places-fade")
                .absolute()
                .left_0()
                .right_0()
                .bottom_0()
                .h(px(1.))
                .bg(t.stroke)
                .into_any_element()
        } else {
            let layer = div()
                .id("places-fade")
                .absolute()
                .left_0()
                .right_0()
                .bottom_0()
                .h(space(8.))
                .bg(linear_gradient(
                    180.,
                    linear_color_stop(t.chrome.opacity(0.), 0.),
                    linear_color_stop(t.chrome, 1.),
                ));
            if cx.reduce_motion() {
                layer.into_any_element()
            } else {
                layer
                    .with_animation("places-fade-in", Animation::new(theme::motion::FAST), |layer, delta| {
                        layer.opacity(delta)
                    })
                    .into_any_element()
            }
        }
    }
}

impl Render for Sidebar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _span = crate::perf::span("sidebar");
        let t = theme::tokens(cx).clone();
        self.prepare_frame(window, cx);
        self.show_pictures(window, cx);
        self.folders.begin();
        let fade = self.frame.fade_below.then(|| Self::fade_below(&t, cx));
        // The edit lists the places closer together and more of them, so none stays where it was as it begins or ends.
        let switched = self.switched;
        let arriving = move |part: &'static str, drawn: Div| match switched {
            0 => drawn.into_any_element(),
            _ => arrives((part, switched), drawn, Arrival::fade()),
        };
        let head = match &self.offer {
            _ if self.editing => Some(Self::draw_edit_head(cx)),
            Some(_) => None,
            None => (!SidebarPart::Workspaces.is_hidden(&state::settings(cx).sidebar_hidden))
                .then(|| self.draw_workspaces(cx).into_any_element()),
        };
        div()
            .id("places")
            .role(Role::Navigation)
            .aria_label(t!("Places"))
            .test_support()
            .key_context("Sidebar")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key_down))
            .size_full()
            .flex()
            .flex_col()
            .px(space(2.))
            .pt(space(2.))
            .text_size(theme::size::SM)
            .text_color(t.foreground)
            .children(head.map(|head| arriving("places-head", div().flex_none().w_full().child(head))))
            .child(arriving(
                "places-list",
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .on_drag_move(cx.listener(Self::reorder_over))
                    .on_drop(cx.listener(Self::reorder))
                    .on_mouse_up(
                        MouseButton::Right,
                        cx.listener(|this, event: &MouseUpEvent, window, cx| {
                            this.open_empty_menu(event.position, window, cx);
                        }),
                    )
                    .child(list(self.list.clone(), cx.processor(Sidebar::draw_line)).size_full())
                    .children(fade)
                    .children(self.landing_mark(&t, cx)),
            ))
            .children(
                self.workspace_menu
                    .as_ref()
                    .map(crate::components::tab_strip::menu::Popup::element),
            )
            .children(self.row_menu.as_ref().map(tab_menu::Popup::element))
    }
}

#[cfg(test)]
mod tests;
