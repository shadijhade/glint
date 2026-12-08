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
//! A tree of thousands of folders is possible, so the sidebar lists what is on screen
//! as plain rows ([`rows::build_rows`], a pure function, tested without a window) and draws only the visible ones with
//! GPUI's `list` (rows differ in height: a drive has its space bar). The rows are rebuilt only when something they are
//! made from changed, and only the part of the list that differs is replaced, so scrolling and measurements stay.
//!
//! The view keeps only its own: the keyboard's row, the open folders and what was read of them
//! ([`tree::Tree`]), cloud space and saved-search counts. The folder shown, the drives and the known folders are
//! the explorer's; the pinned folders, saved searches and connections are the saved state's; the folder tree
//! settings are the settings'. The view observes all three.
//!
//! Also here: the Workspaces button at the top ([`workspaces`]: the window's tabs and panes
//! kept under a name, switched to from its menu or from Ctrl+K).
//!
//! The list's items are [`rows::Line`]s, not rows: Quick access is tiles, two to a line
//! (or a list again, from the switch at its title: a tile has no room for the folder tree); the labels are one
//! line of dots after their title and the tags are chips after theirs; a section folds to its title (kept in
//! `settings.sidebar_folded`); and This PC comes before what finds things, so the drives are in sight without a
//! scroll. A row is still a row to everything that acts on one (the keyboard, a click, a drop, its menu, Hop):
//! only where it is drawn changed. The arrows move by lines, and Left and Right along a line of tiles, dots or
//! chips.

mod draw;
mod drop;
mod interact;
mod keys;
pub mod pins;
mod reads;
mod rows;
mod sources;
mod tag_dialogs;
mod tree;
pub mod workspaces;

use crate::components::tab_strip::menu as tab_menu;
use crate::core_bridge;
use crate::dialogs::action_run::CoreError;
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
use std::path::Path;
use std::pin::Pin;
use std::rc::Rc;
use std::sync::Arc;
use tag_dialogs::{open_rename_tag, open_take_off_tag};
use theme::{KindTone, Tokens};

pub use sources::Sources;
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
    /// keyboard is on. `position` is in the window: the pointer, or the row's bottom-start corner. The window opens
    /// `components::menus::MenuHost::open_folder_menu(&path, position, ..)`.
    ContextMenu { path: String, position: Point<Pixels> },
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
    fn tell_tree_the_listing(&mut self, folder_tree: bool, show_hidden: bool, listing: Option<&ShownListing>) {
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

    /// What the rows are built from now, and the folder shown's listing (which the tree is told about, and `Seen`
    /// holds only weakly).
    fn gather(&self, cx: &App) -> (Seen, Option<ShownListing>) {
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
        let (switches, tiles, folded, labels) = {
            let s = state::settings(cx);
            (
                Switches {
                    folder_tree: s.sidebar.folder_tree,
                    tree_follows: s.sidebar.tree_follows,
                    show_hidden: s.show_hidden,
                },
                s.sidebar.sidebar_tiles,
                s.sidebar_folded.clone(),
                s.labels.clone(),
            )
        };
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
        let seen = Seen {
            known,
            drives,
            listing: listing.as_ref().map(|(_, entries)| Arc::downgrade(entries)),
            path,
            switches,
            tiles,
            folded,
            pinned,
            pin_names,
            saved,
            remotes,
            labels,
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
        // Hidden folders shown or hidden: what is open is read again.
        if show_hidden != self.last_hidden {
            self.last_hidden = show_hidden;
            for path in self.tree.hidden_changed() {
                self.load(path, cx);
            }
        }

        // The tree opens down to the folder shown, when asked; only when the folder shown (or the settings)
        // change: places coming and going don't open it again.
        let reveal = (folder_tree, tree_follows, now.path.clone());
        if self.last_reveal.as_ref() != Some(&reveal) {
            self.last_reveal = Some(reveal);
            self.scroll_to_current = false;
            if folder_tree && tree_follows {
                let roots: Vec<String> = now
                    .known
                    .iter()
                    .map(|k| k.path.clone())
                    .chain(now.pinned.iter().cloned())
                    .chain(now.drives.iter().map(|d| d.path.clone()))
                    .collect();
                self.reveal_in_tree(&now.path, &roots, cx);
            }
        }

        self.tell_tree_the_listing(folder_tree, show_hidden, listing);

        // Saved searches' counts: when the searches or the drives change.
        let drives_changed = self.last_drives.as_ref().is_none_or(|d| !Arc::ptr_eq(d, &now.drives));
        if now.saved != self.last_saved || drives_changed {
            self.last_saved.clone_from(&now.saved);
            self.last_drives = Some(now.drives.clone());
            self.recount(cx);
        }
    }

    /// Something the list is made from may have changed: reads it, follows what changed
    /// ([`Sidebar::follow_changes`]), then rebuilds the rows and replaces the part of the list that differs.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        let (now, listing) = self.gather(cx);
        self.follow_changes(&now, listing.as_ref(), cx);
        let (shown, label_rows) = self.tag_and_label_rows(&now.labels, cx);
        let built = build_rows(&Inputs {
            path: &now.path,
            known: &now.known,
            drives: &now.drives,
            pinned: &now.pinned,
            pin_names: &now.pin_names,
            saved: &now.saved,
            remotes: &now.remotes,
            labels: &label_rows,
            tags: &shown,
            folder_tree: now.switches.folder_tree,
            tiles: now.tiles,
            folded: &now.folded,
            tree: &self.tree,
            counts: &self.counts,
        });
        self.set_rows(built, cx);
        #[cfg(test)]
        {
            self.built += 1;
        }
        self.seen = Some(now);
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
        self.frame.fade_below = self.more_below();
        // Before the first layout the list has no width: a drive's line starts with its free space said.
        let wide = self.list.viewport_bounds().size.width;
        self.frame.roomy = wide <= px(0.) || wide >= rem * FREE_SHOWN_FROM;
    }

    /// The edge over the last visible row while more rows are below: a delicate hairline over translucent
    /// Mica/aurora, or a soft gradient fade on opaque chrome.
    fn fade_below(t: &Tokens, cx: &App) -> AnyElement {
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
    }
}

impl Render for Sidebar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _span = crate::perf::span("sidebar");
        let t = theme::tokens(cx).clone();
        self.prepare_frame(window, cx);
        let fade = self.frame.fade_below.then(|| Self::fade_below(&t, cx));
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
