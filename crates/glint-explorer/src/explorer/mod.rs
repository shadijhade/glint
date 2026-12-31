//! The explorer's state: panes, tabs, history, listings, selection.
//!
//! # What this is
//!
//! One [`Explorer`] entity holds everything about *what Glint is showing*: one or two [`Pane`]s of tabs,
//! the active pane, the drives, the known folders and the tabs that were closed. Each [`Tab`] holds its path,
//! back/forward history, listing (shared, never copied), load state, view mode, sort, group, selection,
//! scroll memory and the rows the list draws. Every central view (file list, grid, tab strip, address bar,
//! sidebar, status bar) builds on it; none of them keeps a copy of its own.
//!
//! The state is one entity, and what changes it are its methods.
//!
//! # Using it from a view
//!
//! ```ignore
//! let explorer = crate::explorer::explorer(cx);             // Entity<Explorer>, from the global
//! // Redraw whenever anything changes, or only for the kinds of change you need:
//! cx.observe(&explorer, |this, _, cx| cx.notify()).detach();
//! cx.subscribe(&explorer, |this, _, event: &ExplorerEvent, cx| match event { ... }).detach();
//!
//! // Read (every getter is `&self`):
//! let tab = explorer.read(cx).active_tab();                  // Option<&Tab>
//! let rows = &tab.rows;                                      // sorted, filtered, grouped; cheap to clone
//!
//! // Change:
//! explorer.update(cx, |explorer, cx| explorer.go_back(cx).detach());
//! explorer.update(cx, |explorer, cx| explorer.select_only(Some(&path), cx));
//! ```
//!
//! Anything that reads the disk returns a `gpui::Task` that resolves `true` when it worked. `.detach()` it
//! to let it run, or `.await` it. A dropped task is cancelled.
//!
//! [`ExplorerEvent`] says what changed (`ListingChanged`, `SelectionChanged`, `TabsChanged`…). It also
//! carries what is shown as toasts: [`Notice`]s, which the workspace turns into notifications. The model itself never
//! touches the interface.
//!
//! # How listings work
//!
//! [`Explorer::navigate_task`] asks the [`Source`] for the folder. In the app that is [`CoreSource`]: glint-core
//! lists and sorts the folder on its runtime and the binary buffer is decoded on a blocking thread, so the UI
//! thread never waits. The tab keeps its old folder on screen, flagged [`Tab::loading`], until the new one
//! arrives. Each tab numbers its navigations; a result that arrives for an older number is dropped. The
//! listing arrives presorted (folders first, natural order); [`Tab::rows`] is that, narrowed by the hidden
//! items setting and the filter and re-sorted for any other sort (`rows`). A listing of more than
//! `ROWS_IN_BACKGROUND` (5,000, in `model.rs`) entries that needs real sorting is sorted on a background thread, and
//! the rows the tab has of the same folder or search stay until it is.
//!
//! # Adding to it
//!
//! Each of the explorer's areas is an `impl Explorer { … }` block in a file of its own (the table below). A new one
//! goes in a file next to these, `mod`ded here, and changes a tab through the helpers marked `pub(super)`:
//! `update_tab`, `tab_changed`, `changed` and `rebuild_rows`.
//!
//! # Files
//!
//! | File | Holds |
//! |---|---|
//! | `types.rs` | ids, [`LoadState`], [`Drive`], [`ExplorerEvent`], [`Notice`], [`NavOptions`] |
//! | `source.rs` | [`Source`] (what the model reads from) |
//! | `core_source.rs` | [`CoreSource`] (glint-core) |
//! | `errors.rs` | why a call through the [`Source`] failed, with one type for each kind of call |
//! | `tab.rs` | [`Tab`] and [`Selection`] |
//! | `rows.rs` | [`Rows`], `RowSpec` and `build_rows`: sorting, hidden items, filter, groups |
//! | `memory.rs` | [`Memory`]: last folder, session, visits, folders' own views |
//! | `model.rs` | the [`Explorer`] struct, getters, settings and rows plumbing |
//! | `nav.rs` | navigate, up, reload, prefetch, drives |
//! | `history.rs` | Back and Forward: [`Visit`]s (folders and searches, as they were left), walking them, Backspace |
//! | `tabs.rs` | tabs and panes |
//! | `tiles.rs` | the size of the grid's tiles, a tab's own or Settings' |
//! | `select.rs` | selection |
//! | `open.rs` | opening files and entries, go to, Get access |
//! | `pages.rs` | the pages that plugins add, and what they are called |
//! | `start.rs` | start-up, session, watches, hints |
//! | `requested.rs` | folders a later launch hands over |
//! | `archive_types.rs` | archives' types: [`CompressFormat`], [`Staged`], [`Packed`], [`Doing`], [`ArchiveNotice`]… |
//! | `archive.rs` | compress, extract here, copy out, drag out, open from an archive, mount, previous versions |
//! | `into_archive.rs` | what is dropped, pasted, copied or moved into a zip or a 7z, and the originals of a move |
//! | `passwords.rs` | the passwords of archives: when Glint forgets them, and what is on screen then |
//! | `ops_types.rs` | file operations' types: [`FileOp`], [`OpNotice`], [`Ask`], [`Failing`]… |
//! | `ops.rs` | copy, move, delete, drops, the busy toast |
//! | `gone.rs` | what a move or a delete took, out of the lists at once, and back in with Undo |
//! | `moved.rs` | what Glint renamed or moved: tabs, pins and the rest go along |
//! | `ops_state.rs` | the file operations' state in the [`Explorer`] |
//! | `undo.rs` | Ctrl+Z and Ctrl+Y |
//! | `undo_types.rs` | Undo's types: [`UndoId`], [`UndoWhat`], [`UndoAction`], [`UndoRunner`]… |
//! | `clipboard.rs` | cut, copy and paste |
//! | `queue.rs` | the copy queue: queueing files, a finished job |
//! | `recycle.rs` | the Recycle Bin: restore, delete for good, empty |
//! | `rename.rs` | rename (F2) |
//! | `rest.rs` | Do the rest: what two renames by hand offer for the items like them |
//! | `create.rs` | New folder, New file and the New menu's kinds |
//! | `into_folder.rs` | Put in a new folder (F7), and Take everything out of a folder |
//! | `view.rs` | focus, marquee selection, columns, the address bar's editing flag, eject |
//! | `view_mode.rs` | list, grid or columns: the folder's own, or the tab's |
//! | `everything.rs` | which drives an installed Everything answers for, while Settings wants it asked |
//! | `find_types.rs` | searching's types: `FindOptions`, `Found`, [`Wider`], `SearchIndex`, [`FindNotice`] |
//! | `find.rs` | searching by name: run, as typed, stop, leave, clear, saved searches |
//! | `inside.rs` | searching inside files in a search: the engines, core's events, the files and their matching lines |
//! | `actions_types.rs` | the menu actions' types: [`SizeRun`], [`ActionNotice`], [`Request`]… |
//! | `actions.rs` | open with, Sandbox, new window, reveal, Recent, wallpaper, rotate, cloud pins, scripts, on demand |
//! | `sizes.rs` | folder sizes and what reads them |
//! | `compare.rs` | compare panes: the [`Comparison`] of each pane, diff only, Ctrl+Shift+M |
//! | `shell_win.rs` | the shell calls the actions make directly: `open`, and reveal in File Explorer |

mod actions;
mod actions_types;
mod archive;
mod archive_types;
mod basket;
mod choose;
mod clipboard;
mod compare;
mod core_source;
mod create;
mod errors;
mod everything;
mod find;
mod find_types;
mod folder_icons;
mod folds;
mod freeze;
mod gone;
mod history;
mod in_comments;
mod inside;
mod into_archive;
mod into_folder;
mod memory;
mod model;
mod mosaic;
mod moved;
mod nav;
mod open;
mod ops;
mod ops_state;
mod ops_types;
mod pages;
mod passwords;
mod plan;
mod queue;
mod recycle;
mod rename;
mod requested;
mod rest;
mod rows;
mod saved_sets;
mod select;
mod sets;
mod shell_win;
mod sizes;
mod source;
mod start;
mod tab;
mod tabs;
pub mod tags;
mod tiles;
mod types;
mod undo;
mod undo_types;
mod view;
mod view_mode;
mod workspaces;

#[cfg(test)]
mod actions_tests;
#[cfg(test)]
mod archive_tests;
#[cfg(test)]
mod choose_tests;
#[cfg(test)]
mod compare_tests;
#[cfg(test)]
mod core_source_tests;
#[cfg(test)]
mod device_tests;
#[cfg(test)]
mod everything_tests;
/// A fake disk for tests: views' tests use it too (`crate::explorer::fake::{FakeDisk, file, folder}`).
#[cfg(any(test, feature = "test-support"))]
pub mod fake;
#[cfg(test)]
mod find_tests;
#[cfg(test)]
mod flat_tests;
#[cfg(test)]
mod folds_tests;
#[cfg(test)]
mod freeze_tests;
#[cfg(test)]
mod gone_tests;
#[cfg(test)]
mod group_tests;
#[cfg(test)]
mod history_tests;
#[cfg(test)]
mod inside_tests;
#[cfg(test)]
mod into_archive_tests;
#[cfg(test)]
mod into_folder_tests;
#[cfg(test)]
mod mosaic_tests;
#[cfg(test)]
mod moved_tests;
#[cfg(test)]
mod ops_tests;
#[cfg(test)]
mod pages_tests;
#[cfg(test)]
mod passwords_tests;
#[cfg(test)]
mod sets_tests;
#[cfg(test)]
mod sizes_tests;
#[cfg(test)]
mod stale_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tiles_tests;
#[cfg(test)]
mod up_tests;
#[cfg(test)]
mod view_mode_tests;

pub use actions_types::*;
pub use archive_types::*;
pub use choose::Choosing;
pub use compare::{Alike, Comparison};
pub use core_source::CoreSource;
pub use everything::Beside;
#[cfg(any(test, feature = "test-support"))]
pub use find_types::Found;
pub use find_types::{FindEngine, FindNotice, SearchIndex, Wider};
pub use folder_icons::Reach;
pub use freeze::FrozenInfo;
pub use history::Visit;
pub use memory::Memory;
pub use model::Explorer;
pub use model::let_go;
pub use nav::same_item;
pub use nav::{Opening, Refresh};
pub use open::{OPENED_UNASKED, is_disk_image};
pub use ops::{droppable, is_bin};
pub use ops_types::*;
pub use passwords::KEPT_FOR;
pub use plan::{Plan, PlanDone};
pub use rest::Rest;
pub use rows::{HitLine, Line, RowCells, RowFileMarks, RowFileMedia, Rows};
pub use rows::{RowSpec, build_rows};
pub use select::matching;
pub use sets::TabSet;
pub use source::{DriveList, Fut, Source};
pub use tab::{Selection, Tab};
pub use types::*;
pub use undo::put_labels_back;
pub use undo_types::*;

use crate::core_bridge::Core;
use gpui_kit::{App, AppContext as _, Entity, Global};
use std::rc::Rc;

/// The one explorer, in a GPUI `Global`: `explorer(cx)` gets the entity.
pub struct ExplorerHandle(pub Entity<Explorer>);

impl Global for ExplorerHandle {}

/// Makes the explorer, reading from glint-core, and puts it in the global. Call it in `run` after
/// `core_bridge::init` (it needs core's app handle) and `state::init` (it follows the settings). It opens
/// nothing yet: when the saved state is loaded, give it to the explorer with [`Explorer::set_memory`], then
/// call [`Explorer::init_explorer`].
pub fn init(cx: &mut App) {
    let source: Rc<dyn Source> = Rc::new(CoreSource::new(cx.global::<Core>().app.clone()));
    init_with(cx, source);
}

/// [`init`] with a source of your own (tests, tools).
pub fn init_with(cx: &mut App, source: Rc<dyn Source>) {
    let explorer = cx.new(|cx| Explorer::new(source, cx));
    cx.set_global(ExplorerHandle(explorer));
}

/// The explorer. Panics if [`init`] hasn't run (a start-up order mistake, never a runtime condition).
pub fn explorer(cx: &App) -> Entity<Explorer> {
    cx.global::<ExplorerHandle>().0.clone()
}

/// The explorer, if [`init`] has run.
pub fn try_explorer(cx: &App) -> Option<Entity<Explorer>> {
    cx.try_global::<ExplorerHandle>().map(|h| h.0.clone())
}
