//! The copy queue's events, new files, deleting, copying paths, Settings and opening.

use crate::components::copy_queue::{CopyQueue, CopyQueueEvent};
use crate::components::settings;
use crate::explorer::Tab;
use crate::kit::prelude::*;
use crate::workspace::Workspace;
use crate::{clipboard, dialogs, explorer, t};
use glint_model::format::plural;
use glint_model::paths::into_text;
use std::collections::HashSet;
use std::ffi::OsStr;
use std::path::PathBuf;

/// Where Delete sends the selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::workspace) enum Deleting {
    /// To the Recycle Bin (Delete).
    ToRecycleBin,
    /// Gone for good (Shift+Delete).
    ForGood,
}

impl Workspace {
    pub(in crate::workspace) fn on_queue_event(
        &mut self,
        _: &Entity<CopyQueue>,
        event: &CopyQueueEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            CopyQueueEvent::Hidden => self.focus_files(window, cx),
        }
    }

    /// A kind of the New menu by its extension (".txt"), or a plain new file when Windows doesn't list it.
    pub(super) fn new_of_kind(ext: &str, cx: &mut App) {
        Self::explorer(cx, |e, cx| {
            let wanted = if ext.starts_with('.') {
                ext.to_string()
            } else {
                format!(".{ext}")
            };
            match e
                .new_kinds(cx)
                .iter()
                .find(|kind| kind.ext.eq_ignore_ascii_case(&wanted))
                .cloned()
            {
                Some(kind) => e.new_of_kind(kind, cx).detach(),
                None => e.new_item(false, cx).detach(),
            }
        });
    }

    /// Previous versions of `path`, with what the dialog hands back done here.
    pub(super) fn previous_versions(path: String, window: &mut Window, cx: &mut App) {
        dialogs::versions::open(window, cx, path, |request, window, cx| match request {
            dialogs::versions::Request::OpenFolderInNewTab(folder) => {
                Self::explorer(cx, |e, cx| e.open_in_new_tab(folder, cx));
            }
            dialogs::versions::Request::Show { folder, select } => Self::explorer(cx, |e, cx| {
                let options = explorer::NavOptions {
                    select: Some(vec![select]),
                    ..Default::default()
                };
                e.navigate(folder, options, cx);
            }),
            // The dialog closed itself first; how it was goes on the left.
            dialogs::versions::Request::CompareFiles { then, now } => {
                dialogs::compare_files::open(window, cx, then, now);
            }
            // This folder now beside how it was, compared in the two panes.
            dialogs::versions::Request::CompareFolders { now, then } => {
                Self::explorer(cx, |e, cx| e.compare_with_version(&now, &then, cx).detach());
            }
        });
    }

    /// The active tab's selection, in the order the rows show it.
    pub(in crate::workspace) fn selection(cx: &App) -> Vec<PathBuf> {
        explorer::explorer(cx).read(cx).selected_paths()
    }

    /// What to select once the selection is deleted, as Explorer does: the row after it, or else before it.
    fn after_deleting(cx: &App) -> Option<PathBuf> {
        let explorer = explorer::explorer(cx);
        let explorer = explorer.read(cx);
        let tab = explorer.active_tab()?;
        let rows: Vec<&glint_model::entries::FileEntry> = tab.rows.iter().collect();
        let last = rows.iter().rposition(|entry| tab.selection.contains(&entry.path))?;
        let first = rows.iter().position(|entry| tab.selection.contains(&entry.path))?;
        rows[last + 1..]
            .iter()
            .find(|entry| !tab.selection.contains(&entry.path))
            .or_else(|| {
                rows[..first]
                    .iter()
                    .rev()
                    .find(|entry| !tab.selection.contains(&entry.path))
            })
            .map(|entry| entry.path.clone())
    }

    /// Delete (or Shift+Delete): to the Recycle Bin, or for good; in the Recycle Bin itself, for good after asking.
    pub(in crate::workspace) fn delete_selection(how: Deleting, cx: &mut App) {
        let paths = Self::selection(cx);
        if paths.is_empty() {
            return;
        }
        let next = Self::after_deleting(cx);
        Self::explorer(cx, |e, cx| {
            if e.active_tab().is_some_and(Tab::is_recycle_bin) {
                let entries: Vec<_> = e
                    .active_tab()
                    .map(|tab| {
                        // A set: restoring or purging thousands of a big bin's items compared every row with each.
                        let wanted: HashSet<&OsStr> = paths.iter().map(|path| path.as_os_str()).collect();
                        tab.rows
                            .iter()
                            .filter(|entry| wanted.contains(entry.path.as_os_str()))
                            .cloned()
                            .collect()
                    })
                    .unwrap_or_default();
                e.purge_recycled(&entries, next.as_deref(), cx);
            } else {
                e.delete_paths(paths, how == Deleting::ForGood, next, cx).detach();
            }
        });
    }

    /// Ctrl+Shift+C: the selection's paths as text, one per line (the folder shown when nothing is selected).
    pub(in crate::workspace) fn copy_paths(window: &mut Window, cx: &mut App) {
        // The paths go to the clipboard as text.
        let mut paths: Vec<String> = Self::selection(cx).into_iter().map(into_text).collect();
        if paths.is_empty() {
            // With nothing selected, the folder's own path (as the address bar's button says): not This PC's, nor a
            // search's.
            let explorer = explorer::explorer(cx).read(cx);
            let in_folder = explorer
                .active_tab()
                .is_some_and(|tab| tab.find.is_none() && tab.location.is_folder_path());
            if !in_folder {
                return;
            }
            // The clipboard takes the path as text.
            paths.push(explorer.current_location().text().into_owned());
        }
        let count = paths.len();
        let notice = match clipboard::copy_text(cx, paths.join("\r\n")) {
            Ok(()) => Notification::success(Self::paths_copied(count)),
            Err(clipboard::NotCopied) => clipboard::not_copied(Self::paths_not_copied(count)),
        };
        window.push_notification(notice, cx);
    }

    /// What the notice says when `count` paths couldn't be put on the clipboard.
    pub(in crate::workspace) fn paths_not_copied(count: usize) -> SharedString {
        if count == 1 {
            t!("Couldn't copy the path")
        } else {
            t!("Couldn't copy the paths")
        }
    }

    /// What the notice says once `count` paths are on the clipboard.
    pub(in crate::workspace) fn paths_copied(count: usize) -> SharedString {
        if count == 1 {
            t!("Copied the path")
        } else {
            t!("Copied {what}", what = plural(count, "path"))
        }
    }

    /// Settings, at its top.
    pub(in crate::workspace) fn open_settings(window: &mut Window, cx: &mut Context<Self>) {
        Self::open_settings_at(None, window, cx);
    }

    /// Settings scrolled to `section` ("about"; a secondary window asks the main one for it). A secondary window has
    /// none of its own: it asks the main window.
    pub(crate) fn open_settings_at(section: Option<&str>, window: &mut Window, cx: &mut Context<Self>) {
        if settings::handed_to_main(window, cx, section) {
            return;
        }
        settings::open_at(window, cx, section);
    }

    /// Opening more than ten files at once asks first. The lists emit this only above ten, so it always asks.
    pub(in crate::workspace) fn open_many(paths: Vec<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        let files = plural(paths.len(), "file");
        dialogs::confirm(
            window,
            cx,
            t!("Open files"),
            t!("Open {what}?", what = files),
            t!("Open {what}", what = files),
            dialogs::Question::Plain,
            move |_, cx| {
                Self::explorer(cx, |e, cx| {
                    for path in &paths {
                        e.open_file(path, None, cx).detach();
                    }
                });
            },
        );
    }
}
