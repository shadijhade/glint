//! Places and the folder tree.
//!
//! - [`Sidebar`] draws [`rows::Row`]s from [`rows::build_rows`].
//! - [`tree::Tree`] and its functions: the folder tree's data.
//! - `Row::Folder` rows, drawn by [`Sidebar::draw_folder`]: the tree's folders.
//! - [`Sidebar::on_key_down`]: the keys.
//! - [`Sidebar::recount`]: the saved searches' counts.
//! - [`rows::shown_tags`], [`Sidebar::read_tags`], [`Sidebar::draw_tag`]: the tags.
//! - [`SidebarRequest::ContextMenu`]: a place's menu is the window's shared menu.
//! - [`drop::target_of`], [`Sidebar::drag_over`], [`Sidebar::drop_on`]: files dropped on a row.
//!
//! **One flat, virtualised list.** A tree of thousands of folders is possible, so the sidebar lists what is on screen
//! as plain rows ([`rows::build_rows`], a pure function, tested without a window) and draws only the visible ones with
//! GPUI's `list` (rows differ in height: a drive has its space bar). The rows are rebuilt only when something they are
//! made from changed, and only the part of the list that differs is replaced, so scrolling and measurements stay.
//!
//! **State.** The view keeps only its own: the keyboard's row, the open folders and what was read of them
//! ([`tree::Tree`]), cloud space and saved-search counts. The folder shown, the drives and the known folders are
//! the explorer's; the pinned folders, saved searches and connections are the saved state's; the folder tree
//! settings are the settings'. The view observes all three.
//!
//! **Also here:** the Workspaces button at the top ([`workspaces`]: the window's tabs and panes
//! kept under a name, switched to from its menu or from Ctrl+K).
//!
//! **Compact, since 0.17.** The list's items are [`rows::Line`]s, not rows: Quick access is tiles, two to a line
//! (or a list again, from the switch at its title: a tile has no room for the folder tree); the labels are one
//! line of dots after their title and the tags are chips after theirs; a section folds to its title (kept in
//! `settings.sidebar_folded`); and This PC comes before what finds things, so the drives are in sight without a
//! scroll. A row is still a row to everything that acts on one (the keyboard, a click, a drop, its menu, Hop):
//! only where it is drawn changed. The arrows move by lines, and Left and Right along a line of tiles, dots or
//! chips.

mod draw;
mod drop;
mod keys;
pub mod pins;
mod rows;
mod tag_dialogs;
mod tree;
pub mod workspaces;

use crate::components::tab_strip::menu as tab_menu;
use crate::core_bridge;
use crate::dialogs::tags;
use crate::explorer::{Explorer, NavOptions, explorer};
use crate::kit::prelude::*;
use crate::persistence::Persistence;
use crate::platform::dragdrop::{Answer, DropEffect};
use crate::state::UiState;
use crate::{drops, persistence, state, t, theme};
use glint_model::entries::{FileEntry, RawEntry, with_details};
use glint_model::file_types::kind_of;
use glint_model::format::{format_size, plural};
use glint_model::marks::Label as MarkLabel;
use glint_model::paths::{RECYCLE_BIN, THIS_PC};
use glint_model::store::{RemoteConnection, SavedSearch};
use rows::{
    Glyph, Inputs, Label, LabelRow, Line, Place, Row, build_rows, count_key, is_label, lines as lay_out, reads_files,
    shown_labels, shown_tags,
};
/// What a press on a label or a tag runs (the window's tests run it as the sidebar would).
pub(crate) use rows::{label_search, tag_search};
use std::cell::Cell;
use std::collections::{BTreeMap, HashMap};
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::sync::Arc;
use tag_dialogs::{open_rename_tag, open_take_off_tag};
use theme::{KindTone, Tokens};

pub use tree::{SubfolderSource, Tree, core_subfolders, reveal_chain};

/// Rows the list draws beyond the visible ones, so scrolling doesn't show blanks.
const OVERDRAW: Pixels = px(300.);

/// A tree folder's text (`text-[13px]`): between the theme's `XS` and `SM`.
const TREE_TEXT: Rems = rems(0.8125);

/// Spacing units above and below a row's words: with them a row is 30 px at the usual text size (it was 36), and
/// the whole rail of a new PC is in sight without a scroll.
pub(super) const ROW_PAD: f32 = 1.;

/// The rail's width, in rems, from which a drive's line has room for how much is free on it after its whole name
/// (at the width the rail starts with, the number would cut "New Volume (D:)" before its letter; the bar says how
/// full it is at any width, and the tooltip the numbers).
const FREE_SHOWN_FROM: f32 = 17.;

/// Spacing units ([`space`]): how far in a tree folder's icon is below a place (`pl-[38px]`), and a step a level.
const TREE_INDENT: f32 = 9.5;
const TREE_STEP: f32 = 3.5;

/// What the sidebar asks its owner to do. The window wires each to the part that does it.
#[derive(Clone, Debug, PartialEq)]
pub enum SidebarEvent {
    /// A saved search was clicked: open its folder in the active tab, put its query in the search box and run it (the
    /// window has the explorer do it). A tag is one too: `tag:"name"` at This PC.
    RunSavedSearch(SavedSearch),
    /// "Add a connection" was clicked; the window opens the connection dialog.
    AddConnection,
}

/// What else the sidebar asks its owner for. A second type, so adding to it never breaks the window's exhaustive
/// match on [`SidebarEvent`]; subscribe to both.
#[derive(Clone, Debug, PartialEq)]
pub enum SidebarRequest {
    /// The menu of a place or a tree folder, from a right-click or from the menu key or Shift+F10 on the row the
    /// keyboard is on. `position` is in the window: the pointer, or the row's bottom-start corner. The window opens
    /// `components::menus::MenuHost::open_folder_menu(&path, position, ..)`.
    ContextMenu { path: String, position: Point<Pixels> },
}

/// How many items a saved search finds now, as text ("1,000+"), from instant search: the query and the folders
/// searched. `None` where the index cannot say.
pub type SavedCountSource = Arc<
    dyn Fn(String, Vec<String>) -> Pin<Box<dyn Future<Output = Result<Option<String>, String>> + Send>> + Send + Sync,
>;

/// Every tag on the drives instant search covers, with how many items have it, most used first (`tags_all`); an
/// error where instant search is off or from before tags.
pub type TagsSource =
    Arc<dyn Fn() -> Pin<Box<dyn Future<Output = Result<Vec<(String, u64)>, String>> + Send>> + Send + Sync>;

/// Every label and every tag in use, each with how many items have it (glint-core's `marks_all`: the index's counts
/// with the ledger's), most used first: `(labels, tags)`. An error where marks can't be counted; the tags are asked
/// of [`TagsSource`] then.
pub type MarksSource = Arc<
    dyn Fn() -> Pin<Box<dyn Future<Output = Result<(Vec<(String, u64)>, Vec<(String, u64)>), String>> + Send>>
        + Send
        + Sync,
>;

/// The paths that have a tag, on every drive that can be searched (at most [`MOST_TAGGED`]).
pub type TaggedSource =
    Arc<dyn Fn(String) -> Pin<Box<dyn Future<Output = Result<Vec<String>, String>> + Send>> + Send + Sync>;

/// The most paths a tag's menu works on.
pub const MOST_TAGGED: usize = 100_000;

/// Where the sidebar reads what is not in the explorer or the saved state: glint-core in the app, fakes in tests.
#[derive(Clone)]
pub struct Sources {
    /// The folders in a folder, for the tree.
    pub subfolders: SubfolderSource,
    /// What a saved search finds.
    pub saved_count: SavedCountSource,
    /// The tags on the drives instant search covers.
    pub tags: TagsSource,
    /// The labels and tags in use, with their counts: asked first, `tags` only when this fails.
    pub marks: MarksSource,
    /// What has a tag (its menu's *Rename everywhere…* and *Take off every file…*).
    pub tagged: TaggedSource,
}

impl Sources {
    /// glint-core.
    pub fn core() -> Sources {
        Sources {
            subfolders: core_subfolders(),
            saved_count: Arc::new(|query, roots| {
                Box::pin(async move {
                    let found = glint_core::index::index_count(query, roots, 1000)
                        .await
                        .map_err(|e| e.to_string())?;
                    Ok(found.map(|(n, more)| {
                        let n = glint_model::format::format_count(usize::try_from(n).unwrap_or(usize::MAX));
                        if more { format!("{n}+") } else { n }
                    }))
                })
            }),
            tags: Arc::new(|| Box::pin(async { glint_core::tags::tags_all().await.map_err(|e| e.to_string()) })),
            marks: Arc::new(|| {
                Box::pin(async {
                    glint_core::marks::marks_all()
                        .await
                        .map(|counts| (counts.labels, counts.tags))
                        .map_err(|e| e.to_string())
                })
            }),
            // Needs the app handle, which `Sidebar::new` gives it ([`Sources::core_tagged`]).
            tagged: Arc::new(|_| Box::pin(async { Err("Glint's search isn't ready yet".to_string()) })),
        }
    }

    /// What has a tag, from glint-core's search (`find_files`, as the address bar's): `tag:"name"` on every fixed and
    /// removable drive, at most [`MOST_TAGGED`] paths. An error where the search fails.
    pub fn core_tagged(app: glint_core::host::AppHandle) -> TaggedSource {
        use glint_core::find::{FindEvent, FindOptions, IndexOptions, find_files};
        Arc::new(move |tag| {
            let app = app.clone();
            let (sender, receiver) = async_channel::unbounded::<FindEvent>();
            // Runs on core's search thread; the paths are collected below, off the UI thread.
            let channel = glint_core::host::ipc::Channel::new(move |event| {
                sender
                    .try_send(event)
                    .map_err(|_| glint_core::host::Error::from("the search was left"))
            });
            let running = core_bridge::run(async move {
                use glint_core::host::Manager as _;
                let state = app
                    .try_state::<glint_core::AppState>()
                    .ok_or_else(|| "Glint's search isn't ready yet".to_string())?;
                let roots: Vec<String> = glint_core::fsx::list_drives()
                    .await
                    .map_err(|e| e.to_string())?
                    .into_iter()
                    .filter(|d| {
                        matches!(
                            d.kind,
                            glint_core::fsx::DriveKind::Fixed | glint_core::fsx::DriveKind::Removable
                        )
                    })
                    .map(|d| d.path)
                    .collect();
                let options = FindOptions {
                    hidden: true,
                    respect_ignore: false,
                    exclude: Vec::new(),
                    max_results: Some(MOST_TAGGED),
                    index: IndexOptions::default(),
                };
                let query = tag_search(&tag).query;
                find_files(&state, roots, query, options, channel, "sidebar-tag".to_string()).map_err(|e| e.to_string())
            });
            Box::pin(async move {
                running.await.and_then(|started| started)?;
                let mut paths = Vec::new();
                while let Ok(event) = receiver.recv().await {
                    match event {
                        FindEvent::Found(entries) => paths.extend(entries.into_iter().filter_map(|e| e.path)),
                        FindEvent::Error { message } => return Err(message),
                        FindEvent::Finished { .. } => break,
                        FindEvent::Started { .. } | FindEvent::Marked(_) => {}
                    }
                }
                paths.truncate(MOST_TAGGED);
                Ok(paths)
            })
        })
    }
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
    path: String,
    known: Arc<[crate::explorer::KnownFolder]>,
    drives: Arc<[crate::explorer::Drive]>,
    listing: Option<std::sync::Weak<[FileEntry]>>,
    switches: Switches,
    /// Quick access as tiles, and the sections folded (the settings').
    tiles: bool,
    folded: Vec<String>,
    pinned: Vec<String>,
    pin_names: BTreeMap<String, String>,
    saved: Vec<SavedSearch>,
    remotes: Vec<RemoteConnection>,
    labels: Vec<MarkLabel>,
}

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

/// The places and the folder tree.
pub struct Sidebar {
    explorer: Entity<Explorer>,
    sources: Sources,
    focus: FocusHandle,
    list: ListState,
    rows: Vec<Row>,
    /// The lines the rows are drawn in: the list's items ([`rows::lines`]).
    lines: Vec<Line>,
    /// The row the keyboard is on, drawn with a ring while the sidebar has focus.
    cursor: Option<usize>,
    tree: Tree,
    /// Saved searches' counts, by [`count_key`].
    counts: HashMap<String, String>,
    /// Every tag instant search lists, with its count (empty where it lists none), and how many times it was asked
    /// (an older answer arriving late is dropped).
    indexed_tags: Vec<(String, u64)>,
    /// Every label the index and the ledger count, with its count (empty where they count none).
    indexed_labels: Vec<(String, u64)>,
    tags_asked: u64,
    /// A tag's menu while it is open.
    tag_menu: Option<tab_menu::Popup>,
    // What the last refresh saw, to do each thing once per change.
    last_hidden: bool,
    last_reveal: Option<(bool, bool, String)>,
    last_listing: Option<std::sync::Weak<[FileEntry]>>,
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
    /// The pixels in a rem the rows were measured at.
    measured_at: Pixels,
    folder_tone: Option<KindTone>,
    /// The row (its [`Row::key`]) a drag of files is over and would drop into: lit while the drag is.
    drop_hover: Option<String>,
    /// The eject buttons' focus, by drive, so Tab reaches them.
    eject_focus: HashMap<String, FocusHandle>,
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
        let subscriptions = vec![
            cx.observe(&explorer, |this, _, cx| this.refresh_if_changed(cx)),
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
            // Coming back to the window: the saved searches' counts are read again.
            cx.observe_window_activation(window, |this, window, cx| {
                if window.is_window_active() {
                    this.recount(cx);
                }
            }),
        ];
        let mut this = Sidebar {
            explorer,
            sources,
            focus,
            list: ListState::new(0, ListAlignment::Top, OVERDRAW),
            rows: Vec::new(),
            lines: Vec::new(),
            cursor: None,
            tree: Tree::default(),
            counts: HashMap::new(),
            indexed_tags: Vec::new(),
            indexed_labels: Vec::new(),
            tags_asked: 0,
            tag_menu: None,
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
            measured_at: theme::rem_size(cx),
            folder_tone: None,
            drop_hover: None,
            eject_focus: HashMap::new(),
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

    /// Whether the list has rows below the ones in view (as of the last layout).
    fn more_below(&self) -> bool {
        let max = self.list.max_offset_for_scrollbar().y;
        let at = -self.list.scroll_px_offset_for_scrollbar().y;
        max - at > px(1.)
    }

    /// The rows now, top to bottom (for the window's tests).
    #[cfg(test)]
    fn rows(&self) -> &[Row] {
        &self.rows
    }

    // ---- Keeping the list up to date ----------------------------------------------------------------------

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
    fn tell_tree_the_listing(
        &mut self,
        folder_tree: bool,
        show_hidden: bool,
        listing: Option<&(String, Arc<[FileEntry]>)>,
    ) {
        if folder_tree {
            if let Some((listed, entries)) = listing {
                let new = self.last_listing.as_ref().is_none_or(|seen| {
                    seen.strong_count() == 0 || !std::ptr::addr_eq(std::sync::Weak::as_ptr(seen), Arc::as_ptr(entries))
                });
                if new {
                    self.last_listing = Some(Arc::downgrade(entries));
                    self.tree.saw(listed, entries, show_hidden);
                }
            }
        } else {
            self.last_listing = None;
        }
    }

    /// Something the list is made from may have changed: does what follows from it once (opens the tree down to
    /// the folder shown, tells the tree what a listing holds, asks for cloud space and counts), then rebuilds
    /// the rows and replaces the part of the list that differs.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        let (path, known, drives, listing) = {
            let e = self.explorer.read(cx);
            let listing = tree_listing(e).map(|l| (l.path.clone(), l.entries.clone()));
            (
                e.current_path().to_string(),
                e.known_folders().clone(),
                e.drives().clone(),
                listing,
            )
        };
        let (folder_tree, tree_follows, show_hidden, tiles, folded) = {
            let s = state::settings(cx);
            (
                s.sidebar.folder_tree,
                s.sidebar.tree_follows,
                s.show_hidden,
                s.sidebar.sidebar_tiles,
                s.sidebar_folded.clone(),
            )
        };
        let labels = state::settings(cx).labels.clone();
        let (pinned, pin_names, saved, remotes) = persistence::app(cx)
            .map(|a| {
                (
                    a.pinned.clone(),
                    a.pin_names.clone(),
                    a.saved_searches.clone(),
                    a.remotes.clone(),
                )
            })
            .unwrap_or_default();

        // Hidden folders shown or hidden: what is open is read again.
        if show_hidden != self.last_hidden {
            self.last_hidden = show_hidden;
            for path in self.tree.hidden_changed() {
                self.load(path, cx);
            }
        }

        // The tree opens down to the folder shown, when asked; only when the folder shown (or the settings)
        // change: places coming and going don't open it again.
        let reveal = (folder_tree, tree_follows, path.clone());
        if self.last_reveal.as_ref() != Some(&reveal) {
            self.last_reveal = Some(reveal);
            self.scroll_to_current = false;
            if folder_tree && tree_follows {
                let roots: Vec<String> = known
                    .iter()
                    .map(|k| k.path.clone())
                    .chain(pinned.iter().cloned())
                    .chain(drives.iter().map(|d| d.path.clone()))
                    .collect();
                self.reveal_in_tree(&path, &roots, cx);
            }
        }

        self.tell_tree_the_listing(folder_tree, show_hidden, listing.as_ref());

        // Saved searches' counts: when the searches or the drives change.
        let drives_changed = self.last_drives.as_ref().is_none_or(|d| !Arc::ptr_eq(d, &drives));
        if saved != self.last_saved || drives_changed {
            self.last_saved.clone_from(&saved);
            self.last_drives = Some(drives.clone());
            self.recount(cx);
        }

        let (shown, label_rows) = self.tag_and_label_rows(&labels, cx);
        let built = build_rows(&Inputs {
            path: &path,
            known: &known,
            drives: &drives,
            pinned: &pinned,
            pin_names: &pin_names,
            saved: &saved,
            remotes: &remotes,
            labels: &label_rows,
            tags: &shown,
            folder_tree,
            tiles,
            folded: &folded,
            tree: &self.tree,
            counts: &self.counts,
        });
        self.set_rows(built, cx);
        #[cfg(test)]
        {
            self.built += 1;
        }
        self.seen = Some(Seen {
            known,
            drives,
            listing: listing.as_ref().map(|(_, entries)| Arc::downgrade(entries)),
            path,
            switches: Switches {
                folder_tree,
                tree_follows,
                show_hidden,
            },
            tiles,
            folded,
            pinned,
            pin_names,
            saved,
            remotes,
            labels,
        });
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
                    && seen.pin_names == app.pin_names
                    && seen.saved == app.saved_searches
                    && seen.remotes == app.remotes
            }
            None => seen.pinned.is_empty() && seen.saved.is_empty() && seen.remotes.is_empty(),
        };
        let same_listing = match (&seen.listing, tree_listing(e)) {
            (Some(seen), Some(now)) => {
                seen.strong_count() > 0 && std::ptr::addr_eq(std::sync::Weak::as_ptr(seen), Arc::as_ptr(&now.entries))
            }
            (None, None) => true,
            _ => false,
        };
        kept && same_listing
            && seen.labels == s.labels
            && seen.path == e.current_path()
            && Arc::ptr_eq(&seen.known, e.known_folders())
            && Arc::ptr_eq(&seen.drives, e.drives())
            && seen.switches
                == Switches {
                    folder_tree: s.sidebar.folder_tree,
                    tree_follows: s.sidebar.tree_follows,
                    show_hidden: s.show_hidden,
                }
            && seen.tiles == s.sidebar.sidebar_tiles
            && seen.folded == s.sidebar_folded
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
            self.rows = built;
            self.lines = laid;
            self.list
                .splice(same_start..old - same_end, new - same_start - same_end);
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

    /// The line row `ix` is drawn in.
    fn line_of(&self, ix: usize) -> usize {
        self.lines.iter().position(|line| line.holds(ix)).unwrap_or(0)
    }

    /// Folds the section titled `title` to its title, or opens it again (kept in the settings).
    fn toggle_fold(title: &'static str, cx: &mut Context<Self>) {
        state::update(cx, |s| match s.sidebar_folded.iter().position(|f| f == title) {
            Some(at) => {
                s.sidebar_folded.remove(at);
            }
            None => s.sidebar_folded.push(title.to_string()),
        });
    }

    /// Quick access as tiles, or as a list whose places open their folders.
    fn toggle_tiles(cx: &mut Context<Self>) {
        state::update(cx, |s| s.sidebar.sidebar_tiles = !s.sidebar.sidebar_tiles);
    }

    // ---- The folder tree --------------------------------------------------------------------------------

    /// Opens or closes a folder in the tree; opening reads what is in it again.
    fn toggle_folder(&mut self, path: &str, open: Option<bool>, cx: &mut Context<Self>) {
        let open = open.unwrap_or_else(|| !self.tree.is_open(path));
        self.tree.set_open(path, open);
        if open {
            self.load(path.to_string(), cx);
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

    /// Reads (again) the folders in `path`, on core's runtime (`load`).
    fn load(&mut self, path: String, cx: &mut Context<Self>) {
        let read = self.tree.begin_read(&path);
        let hidden = state::settings(cx).show_hidden;
        let reading = (self.sources.subfolders)(path.clone(), hidden);
        cx.spawn(async move |this, cx| {
            // Two layers: the core task may panic (outer Err), the folder may not list (inner Err).
            let found = core_bridge::run(reading).await.and_then(|inner| inner);
            let _ = this.update(cx, |this, cx| {
                if this.tree.finish_read(&path, read, found) {
                    this.refresh(cx);
                }
            });
        })
        .detach();
    }

    // ---- Counts ------------------------------------------------------------------------------

    /// Asks instant search how many items each saved search finds now. Searches whose filters read the files can't be
    /// counted by the index and show nothing.
    fn recount(&mut self, cx: &mut Context<Self>) {
        let drives: Vec<String> = self.explorer.read(cx).drives().iter().map(|d| d.path.clone()).collect();
        let saved = persistence::app(cx)
            .map(|a| a.saved_searches.clone())
            .unwrap_or_default();
        for search in saved {
            if reads_files(&search.query) {
                continue;
            }
            let roots = if search.folder == THIS_PC {
                drives.clone()
            } else {
                vec![search.folder.clone()]
            };
            if roots.is_empty() {
                continue;
            }
            let key = count_key(&search);
            let reading = (self.sources.saved_count)(search.query.clone(), roots);
            cx.spawn(async move |this, cx| {
                let found = core_bridge::run(reading).await.and_then(|inner| inner);
                let _ = this.update(cx, |this, cx| {
                    let changed = match found {
                        Ok(Some(text)) => this.counts.insert(key, text.clone()).as_ref() != Some(&text),
                        _ => this.counts.remove(&key).is_some(),
                    };
                    if changed {
                        this.refresh(cx);
                    }
                });
            })
            .detach();
        }
    }

    /// Asks for every label and tag in use, with its count (`marks_all`, asked again whenever the recent tags change).
    /// Where marks can't be counted the tags are asked of instant search as before, and where it can't either (it is
    /// off, or from before tags) the recent tags show instead.
    fn read_tags(&mut self, cx: &mut Context<Self>) {
        self.tags_asked += 1;
        let asked = self.tags_asked;
        let marks = (self.sources.marks)();
        let tags = (self.sources.tags)();
        cx.spawn(async move |this, cx| {
            let found = match core_bridge::run(marks).await.and_then(|inner| inner) {
                Ok(counted) => counted,
                Err(_) => (
                    Vec::new(),
                    core_bridge::run(tags).await.and_then(|inner| inner).unwrap_or_default(),
                ),
            };
            let _ = this.update(cx, |this, cx| {
                if this.tags_asked != asked {
                    return;
                }
                let (labels, tags) = found;
                if this.indexed_tags != tags || this.indexed_labels != labels {
                    this.indexed_tags = tags;
                    this.indexed_labels = labels;
                    this.refresh(cx);
                }
            });
        })
        .detach();
    }

    // ---- Doing things -----------------------------------------------------------------------------------

    /// What a click, Enter or Space on a row does.
    fn activate(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(row) = self.rows.get(ix).cloned() else {
            return;
        };
        match row {
            Row::Place(_) | Row::Folder(_) | Row::Heading { link: Some(_), .. } => {
                if let Some(target) = row.target() {
                    self.explorer
                        .update(cx, |e, cx| e.navigate(target.to_string(), NavOptions::default(), cx));
                }
            }
            Row::Search(s) => cx.emit(SidebarEvent::RunSavedSearch(SavedSearch {
                query: s.query,
                folder: s.folder,
            })),
            Row::Label(label) => cx.emit(SidebarEvent::RunSavedSearch(label_search(&label.name))),
            Row::Tag(tag) => cx.emit(SidebarEvent::RunSavedSearch(tag_search(&tag.name))),
            Row::AddConnection => cx.emit(SidebarEvent::AddConnection),
            // A title that opens nothing folds its section, where it folds.
            Row::Heading {
                title, folded: Some(_), ..
            } => Self::toggle_fold(title, cx),
            Row::Heading { .. } | Row::Note { .. } => {}
        }
        let _ = window;
    }

    /// A click: the keyboard moves there, and the row does its thing.
    fn click(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.cursor = Some(ix);
        window.focus(&self.focus, cx);
        self.activate(ix, window, cx);
        cx.notify();
    }

    /// Hop mode (Alt+J): row `ix` is a target on show, and a hint on it is a click on it.
    fn hop<E: ParentElement>(el: E, ix: usize, name: impl Into<SharedString>, cx: &mut Context<Self>) -> E {
        crate::components::hop::mark(el, || {
            let me = cx.entity().downgrade();
            crate::components::hop::Mark::new(
                crate::components::hop::Kind::Place,
                cx.entity_id().as_u64(),
                name,
                move |window, cx| {
                    me.update(cx, |this, cx| this.click(ix, window, cx)).ok();
                },
            )
        })
    }

    /// Middle-click on a folder: a new tab for it, as in a browser.
    fn open_in_new_tab(&mut self, ix: usize, cx: &mut Context<Self>) {
        if let Some(target) = self
            .rows
            .get(ix)
            .filter(|r| matches!(r, Row::Place(_) | Row::Folder(_)))
            .and_then(Row::target)
        {
            let target = target.to_string();
            self.explorer.update(cx, |e, cx| e.open_in_new_tab(&target, cx));
        }
    }

    /// Takes a saved search out of the sidebar.
    fn remove_search(&mut self, ix: usize, cx: &mut Context<Self>) {
        if let Some(Row::Search(s)) = self.rows.get(ix) {
            let search = SavedSearch {
                query: s.query.clone(),
                folder: s.folder.clone(),
            };
            persistence::update_app(cx, |app| app.toggle_saved_search(search));
        }
    }

    /// Ejects a drive (a USB drive made safe to remove, a disc) through the explorer, says how it went, and reads
    /// the drives again.
    fn eject(&mut self, path: &str, name: String, window: &mut Window, cx: &mut Context<Self>) {
        let ejecting = self.explorer.update(cx, |e, cx| e.eject(path, cx));
        cx.spawn_in(window, async move |this, cx| {
            let result = ejecting.await;
            let _ = this.update_in(cx, |this, window, cx| match result {
                Ok(()) => {
                    window.push_notification(Notification::success(t!("Safely ejected {name}", name = name)), cx);
                    this.explorer.update(cx, |e, cx| e.refresh_drives(cx).detach());
                }
                Err(reason) => window.push_notification(
                    Notification::error(reason).title(t!("Couldn't eject {name}", name = name)),
                    cx,
                ),
            });
        })
        .detach();
    }

    // ---- Menus and drops --------------------------------------------------------------------------------

    /// Asks for the shared folder menu on row `ix` (a place or a tree folder) at `position`.
    fn open_menu(&mut self, ix: usize, position: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        if self.open_tag_menu(ix, position, window, cx) {
            return;
        }
        if let Some(path) = self
            .rows
            .get(ix)
            .filter(|r| matches!(r, Row::Place(_) | Row::Folder(_)))
            .and_then(Row::target)
        {
            cx.emit(SidebarRequest::ContextMenu {
                path: path.to_string(),
                position,
            });
        }
    }

    /// Opens row `ix`'s menu at `at`, when it is a tag: *Rename everywhere…* and *Take off every file…*.
    fn open_tag_menu(&mut self, ix: usize, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(Row::Tag(tag)) = self.rows.get(ix) else {
            return false;
        };
        let name = tag.name.clone();
        let nodes = vec![
            Some(tab_menu::row(t!("Rename everywhere…"), IconName::Tag, "rename", name.clone()).node()),
            Some(tab_menu::row(t!("Take off every file…"), IconName::Eraser, "take-off", name).node()),
        ];
        self.workspace_menu = None;
        self.tag_menu = tab_menu::Popup::open(
            nodes.into_iter().flatten().collect(),
            t!("Tag"),
            at,
            window,
            cx,
            |this, chose, window, cx| {
                this.tag_menu = None;
                // The keyboard comes back to the row it was on.
                window.focus(&this.focus, cx);
                if let Some(chose) = chose {
                    this.tag_chose(&chose.tag, chose.arg, window, cx);
                }
                cx.notify();
            },
        );
        cx.notify();
        true
    }

    /// A row of a tag's menu was chosen: finds what has the tag (off the UI thread), and asks, or says that nothing
    /// is found.
    fn tag_chose(&mut self, what: &str, tag: String, window: &mut Window, cx: &mut Context<Self>) {
        let rename = match what {
            "rename" => true,
            "take-off" => false,
            _ => return,
        };
        let finding = (self.sources.tagged)(tag.clone());
        // The dialog opens at once and says it is finding what has the tag (long where the index doesn't cover a
        // drive); what is found fills it in, or closes it with a notice when nothing is.
        let (rename_view, take_off_view) = if rename {
            (Some(open_rename_tag(tag.clone(), window, cx).downgrade()), None)
        } else {
            (None, Some(open_take_off_tag(tag.clone(), window, cx).downgrade()))
        };
        cx.spawn_in(window, async move |this, cx| {
            let found = core_bridge::run(finding).await.and_then(|inner| inner);
            let _ = this.update_in(cx, |_, window, cx| {
                let found = found.ok().filter(|paths| !paths.is_empty());
                // A dialog the person already closed is left alone, and so is whatever opened since.
                let alive = rename_view.as_ref().is_some_and(|v| v.upgrade().is_some())
                    || take_off_view.as_ref().is_some_and(|v| v.upgrade().is_some());
                if !alive {
                    return;
                }
                if let Some(paths) = found {
                    if let Some(view) = rename_view.and_then(|v| v.upgrade()) {
                        view.update(cx, |view, cx| view.found(paths, cx));
                    } else if let Some(view) = take_off_view.and_then(|v| v.upgrade()) {
                        view.update(cx, |view, cx| view.found(paths, cx));
                    }
                } else {
                    window.close_dialog(cx);
                    window.push_notification(
                        Notification::info(t!("Nothing has the tag “{tag}” where Glint can search", tag = tag)),
                        cx,
                    );
                }
            });
        })
        .detach();
    }

    /// A right-click on row `ix`: the keyboard moves there and the menu is asked for at the pointer.
    fn right_click(&mut self, ix: usize, position: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        self.cursor = Some(ix);
        window.focus(&self.focus, cx);
        self.open_menu(ix, position, window, cx);
        cx.notify();
    }

    /// The menu key or Shift+F10 on the row the keyboard is on: the menu opens at the row's bottom-start corner.
    fn keyboard_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(ix) = self.cursor else {
            return false;
        };
        let at = self.line_of(ix);
        let bounds = self
            .list
            .bounds_for_item(at)
            .unwrap_or_else(|| self.list.viewport_bounds());
        // The second tile of a line starts at the line's middle.
        let second = matches!(self.lines.get(at), Some(Line::Pair(_, Some(second))) if *second == ix);
        let x = if second {
            bounds.center().x
        } else if crate::i18n::is_rtl() {
            bounds.right()
        } else {
            bounds.left()
        };
        self.open_menu(ix, point(x, bounds.bottom()), window, cx);
        true
    }

    /// A drag of files moved over row `ix`: when the pointer is on it, says what a drop here would do (or that it would
    /// do nothing), and lights the row when it would take them.
    fn drag_over(&mut self, ix: usize, event: &DragMoveEvent<ExternalPaths>, cx: &mut Context<Self>) {
        let Some(row) = self.rows.get(ix) else {
            return;
        };
        let key = row.key();
        if !event.bounds.contains(&event.event.position) {
            if self.drop_hover.as_deref() == Some(&key) {
                self.drop_hover = None;
                cx.notify();
            }
            return;
        }
        let dragged = event
            .dragged_item()
            .downcast_ref::<ExternalPaths>()
            .map(drops::paths)
            .unwrap_or_default();
        let name = row_name(row);
        let accepted = drop::under(row, &name, &dragged);
        let hover = accepted.is_some().then_some(key);
        if let Some(under) = accepted {
            drops::answer(cx, Answer::Accept(under));
        }
        if self.drop_hover != hover {
            self.drop_hover = hover;
            cx.notify();
        }
    }

    /// Files dropped on row `ix`: copied or moved into the folder (the Recycle Bin recycles them), or sent to a
    /// paired PC. Done by the explorer.
    fn drop_on(&mut self, ix: usize, files: &ExternalPaths, cx: &mut Context<Self>) {
        self.drop_hover = None;
        cx.notify();
        let Some(target) = self.rows.get(ix).and_then(drop::target_of) else {
            return;
        };
        let paths = drops::paths(files);
        if paths.is_empty() {
            return;
        }
        // A link (Alt) is copied: the explorer makes no shortcuts.
        let moving = drops::effect(cx) == DropEffect::Move;
        match target {
            drop::Target::Folder(dest) => self
                .explorer
                .update(cx, |_, cx| Explorer::drop_files(paths, &dest, moving, cx).detach()),
            drop::Target::Bin => self
                .explorer
                .update(cx, |_, cx| Explorer::drop_files(paths, RECYCLE_BIN, true, cx).detach()),
        }
    }
}

/// The ring a row shows while the keyboard is on it; transparent otherwise (so rows don't move).
pub(super) fn ring(t: &Tokens, focused: bool) -> Hsla {
    if focused { t.ring } else { transparent_black() }
}

/// What a place or folder row is called (the drag picture's words).
fn row_name(row: &Row) -> String {
    match row {
        Row::Place(p) => match &p.label {
            Label::Fixed(text) => t!(*text).to_string(),
            Label::Plain(text) => text.to_string(),
        },
        Row::Folder(f) => f.name.to_string(),
        _ => String::new(),
    }
}

impl Render for Sidebar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _span = crate::perf::span("sidebar");
        let t = theme::tokens(cx).clone();
        // Tabbing in puts the keyboard on the folder shown, else the first place. (Checked here rather than in a
        // focus listener, which GPUI only calls while the window is active.)
        if self.cursor.is_none() && self.focus.is_focused(window) {
            self.cursor = self
                .rows
                .iter()
                .position(|r| matches!(r, Row::Place(p) if p.active))
                .or_else(|| self.rows.iter().position(Row::focusable));
        }
        // Rows are measured in rems: a new text size or zoom means measuring again.
        let rem = theme::rem_size(cx);
        if rem != self.measured_at {
            self.measured_at = rem;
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
        // More rows below the last in view: a delicate hairline over translucent Mica/aurora, or a soft gradient
        // fade on opaque chrome.
        self.frame.fade_below = self.more_below();
        // Before the first layout the list has no width: a drive's line starts with its free space said.
        let wide = self.list.viewport_bounds().size.width;
        self.frame.roomy = wide <= px(0.) || wide >= rem * FREE_SHOWN_FROM;
        let fade = self.frame.fade_below.then(|| {
            if theme::backdrop_on(cx) {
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
                    .bg(gpui_kit::linear_gradient(
                        180.,
                        gpui_kit::linear_color_stop(t.chrome.opacity(0.), 0.),
                        gpui_kit::linear_color_stop(t.chrome, 1.),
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
        });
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
            .child(self.draw_workspaces(cx))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .child(list(self.list.clone(), cx.processor(Sidebar::draw_line)).size_full())
                    .children(fade),
            )
            .children(
                self.workspace_menu
                    .as_ref()
                    .map(crate::components::tab_strip::menu::Popup::element),
            )
            .children(self.tag_menu.as_ref().map(tab_menu::Popup::element))
    }
}

#[cfg(test)]
mod tests;
