//! What the window does for the views' events, the menus' commands and the command bar.

mod events;
mod files;
mod menu;

use super::{MAIN, Workspace};
use crate::components::address_bar::{AddressBar, AddressBarEvent};
use crate::components::command_bar::CommandBarEvent;
use crate::components::copy_queue::{CopyQueue, CopyQueueEvent};
use crate::components::disk_usage::{self, DiskUsageEvent};
use crate::components::file_grid::{FileGrid, FileGridEvent};
use crate::components::file_list::FileListEvent;
use crate::components::menus::{self, MenuEvent};
use crate::components::preview;
use crate::components::settings;
use crate::components::sidebar::{Sidebar, SidebarEvent, SidebarRequest};
use crate::components::status_bar::{Insight, StatusBar, StatusBarEvent};
use crate::components::this_pc::ThisPcEvent;
use crate::components::time_machine::{self, TimeMachineEvent};
use crate::dialogs::batch_rename::quick;
use crate::explorer;
use crate::explorer::same_item;
use crate::explorer::{Explorer, Tab};
use crate::kit::prelude::*;
use crate::platform::haptics::{self, HapticCue};
use crate::platform::{dragdrop, pickers, secondary};
use crate::{actions, core_bridge, dialogs, notices, state, t};
use glint_core::host::Manager as _;
use glint_model::entries::FileEntry;
use glint_model::format::plural;
use glint_model::paths::{base_name, into_text, same_path};
use glint_model::store::ViewMode;
use std::collections::HashSet;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

impl Workspace {
    /// "Search here" on a folder (the folder menu, the sidebar's): the folder opens in this tab and the search
    /// box takes the keyboard. What is typed there is looked for in names and inside the files.
    fn search_in(folder: &str, window: &mut Window, cx: &mut Context<Self>) {
        let folder = folder.to_string();
        let opening = explorer::explorer(cx).update(cx, |e, cx| {
            if same_path(e.current_path(), &folder) {
                gpui_kit::Task::ready(true)
            } else {
                e.navigate_task(folder, explorer::NavOptions::default(), cx)
            }
        });
        cx.spawn_in(window, async move |this, cx| {
            if opening.await {
                this.update_in(cx, |this, window, cx| {
                    this.address.update(cx, |bar, cx| bar.focus_search(window, cx));
                })
                .ok();
            }
        })
        .detach();
    }

    /// Items inside an archive dragged out: extracted first, then dragged as copies (the same items dragged again
    /// go at once). `grid` is the grid they were dragged from, whose tiles stop looking lifted afterwards.
    pub(super) fn drag_from_archive(paths: Vec<String>, grid: Option<Entity<FileGrid>>, cx: &mut App) {
        let explorer = explorer::explorer(cx);
        let extracting = explorer.update(cx, |e, cx| e.drag_from_archive(paths.clone(), cx));
        cx.spawn(async move |cx| {
            // A failure was told already (and a cancel says nothing).
            let copies = extracting.await;
            let effect = match &copies {
                // The staged copies are named as text.
                Ok(copies) => {
                    let copies = copies.iter().map(PathBuf::from).collect();
                    Some(cx.update(|cx| dragdrop::drag_out(cx, MAIN, copies, true)).await)
                }
                Err(_) => None,
            };
            cx.update(|cx| {
                if let Some(grid) = grid {
                    grid.update(cx, FileGrid::end_drag);
                }
                match (copies, effect) {
                    (Ok(copies), Some(Ok(effect))) if effect == "released" => {
                        explorer.update(cx, |e, cx| e.drag_released(&paths, copies, cx));
                    }
                    (_, Some(Err(message))) => explorer.update(cx, |_, cx| Explorer::drag_failed(message, cx)),
                    _ => {}
                }
            });
        })
        .detach();
    }

    /// The file the menu names, as the active tab lists it (an archive's items open from their entries).
    fn entry_of(path: &Path, cx: &App) -> Option<FileEntry> {
        let explorer = explorer::explorer(cx);
        let explorer = explorer.read(cx);
        explorer
            .active_tab()?
            .rows
            .iter()
            .find(|entry| entry.path == path)
            .cloned()
    }

    /// A file inside an archive, extracted first, then opened `how`.
    fn open_archived(path: &Path, how: explorer::OpenHow, cx: &mut App) {
        if let Some(entry) = Self::entry_of(path, cx) {
            Self::explorer(cx, |_, cx| Explorer::open_archived_with(&entry, how, cx).detach());
        }
    }

    /// The two files Ctrl+M compares: the two selected here, the one selected here against the one selected in the
    /// other pane, or its namesake in the other pane's folder. The first pane's is on the left.
    pub(super) fn compare_pair(cx: &App) -> Option<(String, String)> {
        let explorer = explorer::explorer(cx);
        let explorer = explorer.read(cx);
        let here = explorer.active_pane().min(1);
        let files_chosen = |tab: &explorer::Tab| -> Vec<FileEntry> {
            tab.rows
                .chosen(&tab.selection)
                .into_iter()
                .filter(|e| !e.dir && menus::on_disk(e))
                .cloned()
                .collect()
        };
        let tab = explorer.active_tab()?;
        // The compare dialog opens files by their paths as text.
        let text = |entry: &FileEntry| into_text(entry.path.clone());
        let own = files_chosen(tab);
        if own.len() == 2 && tab.selection.len() == 2 {
            return Some((text(&own[0]), text(&own[1])));
        }
        let [one] = own.as_slice() else { return None };
        if !explorer.is_dual() {
            return None;
        }
        let other = explorer.pane_tab(1 - here)?;
        let ordered = |a: &FileEntry, b: &FileEntry| {
            if here == 0 {
                (text(a), text(b))
            } else {
                (text(b), text(a))
            }
        };
        if let [theirs] = files_chosen(other).as_slice()
            && !same_item(&one.path, &theirs.path)
        {
            return Some(ordered(one, theirs));
        }
        if other.archive().is_some() || same_path(&tab.path, &other.path) {
            return None;
        }
        let namesake = other
            .entries()
            .iter()
            .find(|e| !e.dir && e.lower == one.lower && menus::on_disk(e))?;
        Some(ordered(one, namesake))
    }

    /// Ctrl+M: compares the pair, or says how to choose one.
    pub(super) fn compare_selected(window: &mut Window, cx: &mut App) {
        match Self::compare_pair(cx) {
            Some((left, right)) => dialogs::compare_files::open(window, cx, left, right),
            None => window.push_notification(
                Notification::info(t!("Or one in each pane, side by side (Ctrl+Shift+D)."))
                    .title(t!("Select two files to compare")),
                cx,
            ),
        }
    }

    /// Compress to: a .zip, .7z or .tar.zst beside the items.
    fn compress(paths: Vec<String>, format: explorer::CompressFormat, _window: &mut Window, cx: &mut App) {
        Self::explorer(cx, |e, cx| e.compress(paths, format, None, cx).detach());
    }

    /// Compress with a password: the password (a .7z by default; a .zip keeps its names readable), then the archive
    /// beside the items.
    fn compress_with_password(paths: Vec<String>, window: &mut Window, cx: &mut App) {
        let what = match paths.as_slice() {
            [one] => format!("“{}”", base_name(one)),
            _ => plural(paths.len(), "item"),
        };
        dialogs::password::ask_compress_password(
            window,
            cx,
            what,
            dialogs::password::Format::SevenZ,
            move |format, password, _, cx| {
                let format = match format {
                    dialogs::password::Format::Zip => explorer::CompressFormat::Zip,
                    dialogs::password::Format::SevenZ => explorer::CompressFormat::SevenZ,
                };
                let password = (!password.is_empty()).then_some(password);
                let paths = paths.clone();
                Self::explorer(cx, |e, cx| e.compress(paths, format, password, cx).detach());
            },
        );
    }

    /// The list or the grid for the active tab: a map or Time Machine it showed goes first.
    pub(super) fn choose_view(view: ViewMode, cx: &mut App) {
        let tab = explorer::explorer(cx).read(cx).active_tab_id();
        disk_usage::set(cx, tab, false);
        time_machine::set(cx, tab, false);
        Self::explorer(cx, |e, cx| e.set_view(view, None, cx));
    }

    /// Disk usage, or back to the file list, for the active tab: only in a folder, not a search.
    pub(super) fn toggle_disk_usage(cx: &mut App) {
        let tab = explorer::explorer(cx).read(cx).active_tab_id();
        if Self::can_map(cx) {
            time_machine::set(cx, tab, false);
            disk_usage::toggle(cx, tab);
        }
    }

    /// Live Folder Time-Machine Scrubber, or back to the file list, for the active tab.
    pub(super) fn toggle_time_machine(cx: &mut App) {
        let tab = explorer::explorer(cx).read(cx).active_tab_id();
        if Self::can_map(cx) {
            disk_usage::set(cx, tab, false);
            time_machine::toggle(cx, tab);
        }
    }
}

/// The explorer's name for the archive format a menu offers.
fn compress_format(format: menus::CompressFormat) -> explorer::CompressFormat {
    match format {
        menus::CompressFormat::Zip => explorer::CompressFormat::Zip,
        menus::CompressFormat::SevenZ => explorer::CompressFormat::SevenZ,
        menus::CompressFormat::TarZst => explorer::CompressFormat::TarZst,
    }
}

/// The explorer's name for the cloud pinning a menu offers.
fn pin_state(state: menus::CloudPin) -> explorer::PinState {
    match state {
        menus::CloudPin::Keep => explorer::PinState::Keep,
        menus::CloudPin::Free => explorer::PinState::Free,
        menus::CloudPin::Auto => explorer::PinState::Auto,
    }
}

/// The title and reason of the notice for an Unblock, `failed` being the files it couldn't take the mark off and
/// why; `None` when there were none. The reason is the first failure's.
pub(super) fn unblock_failure(failed: &[(&str, String)]) -> Option<(SharedString, String)> {
    let (path, reason) = failed.first()?;
    let title = match failed.len() {
        1 => t!("Couldn't unblock “{name}”", name = base_name(path)),
        n => t!("Couldn't unblock {n}", n = plural(n, "file")),
    };
    Some((title, reason.clone()))
}

/// Folder sizes: stopped while they are being worked out, started otherwise.
fn toggle_sizes(e: &mut Explorer, cx: &mut Context<Explorer>) {
    if e.is_sizing() {
        e.stop_sizes();
    } else {
        e.calc_sizes(cx);
    }
}
