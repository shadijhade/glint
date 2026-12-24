//! The copy queue's events, new files, deleting, copying paths, Settings and opening.

use crate::components::copy_queue::{CopyQueue, CopyQueueEvent};
use crate::components::settings;
use crate::dialogs::plugin::market;
use crate::explorer::Tab;
use crate::kit::prelude::*;
use crate::workspace::Workspace;
use crate::{clipboard, dialogs, explorer, t};
use glint_model::entries::FileEntry;
use glint_model::format::plural;
use glint_model::location::Location;
use glint_model::paths::into_text;
use std::path::PathBuf;

/// Where Delete sends the selection.
pub(in crate::workspace) use crate::explorer::Deleting;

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
                None => e.new_item(explorer::NewItem::File, cx).detach(),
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
                Self::explorer(cx, |e, cx| e.compare_with_version(now, then, cx).detach());
            }
        });
    }

    /// The active tab's selection, in the order the rows show it.
    pub(in crate::workspace) fn selection(cx: &App) -> Vec<PathBuf> {
        explorer::explorer(cx).read(cx).selected_paths()
    }

    /// What to select once the selection is deleted, as Explorer does: the row after it, or else before it. A search's
    /// results can have what is in a selected folder, which goes with it.
    fn after_deleting(cx: &App) -> Option<PathBuf> {
        let explorer = explorer::explorer(cx);
        let explorer = explorer.read(cx);
        let tab = explorer.active_tab()?;
        let rows: Vec<&FileEntry> = tab.rows.iter().collect();
        let last = rows.iter().rposition(|entry| tab.selection.contains(&entry.path))?;
        let first = rows.iter().position(|entry| tab.selection.contains(&entry.path))?;
        let stays = |entry: &&&FileEntry| !entry.path.ancestors().any(|at| tab.selection.contains(at));
        rows[last + 1..]
            .iter()
            .find(stays)
            .or_else(|| rows[..first].iter().rev().find(stays))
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
                let entries = e
                    .active_tab()
                    .map(|tab| super::recycled_rows(tab, &paths))
                    .unwrap_or_default();
                e.purge_recycled(&entries, next.as_deref(), cx);
            } else {
                e.delete_paths(paths, how, next, cx).detach();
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
        clipboard::copy_paths(&paths, window, cx);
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
        match section {
            // The marketplace is a dialog of its own. A secondary window asks for it as it asks for a section.
            Some(market::SECTION) => market::open(market::Place::Browse, window, cx),
            Some(market::MAKE_SECTION) => market::make_one(window, cx),
            _ => {
                settings::open_at(window, cx, section);
            }
        }
    }

    /// Asks whether to open `files`, which are many, and opens them on a yes.
    pub(super) fn open_many(files: Vec<FileEntry>, window: &mut Window, cx: &mut Context<Self>) {
        let what = plural(files.len(), "file");
        dialogs::confirm(
            window,
            cx,
            t!("Open files"),
            t!("Open {what}?", what = what),
            t!("Open {what}", what = what),
            dialogs::Question::Plain,
            move |_, cx| Self::explorer(cx, |e, cx| e.open_entries(&files, cx)),
        );
    }

    /// Asks whether to open `folders`, which are many, in tabs, and opens them on a yes.
    pub(super) fn open_tabs(folders: Vec<Location>, window: &mut Window, cx: &mut Context<Self>) {
        // Archives can be among them.
        let what = plural(folders.len(), "item");
        dialogs::confirm(
            window,
            cx,
            t!("Open in new tabs"),
            // For translators: {what} is a count of folders and archives, such as “300 items”.
            t!("Open {what} in new tabs?", what = what),
            t!("Open {what}", what = what),
            dialogs::Question::Plain,
            move |_, cx| Self::explorer(cx, |e, cx| e.open_in_tabs(folders.clone(), cx)),
        );
    }
}
