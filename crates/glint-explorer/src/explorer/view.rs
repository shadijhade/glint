//! What the views ask of the explorer besides opening and selecting one item: the keyboard's focus on its own, the
//! marquee's selection, the list's columns and grouping, a folder's own view, the address bar's editing flag, and
//! ejecting a drive.

use super::errors::EjectError;
use super::model::{Explorer, Prefs};
use super::tab::{PathSet, Selection, Tab};
use super::types::{ExplorerEvent, TabId};
use super::view_mode::views_per_folder;
use glint_model::columns::{ColumnId, with_hidden};
use glint_model::entries::FoldersAt;
use glint_model::format::now_ms;
use glint_model::groups::GroupBy;
use glint_model::location::Location;
use glint_model::store::FolderViewPatch;
use gpui_kit::{App, Context, Task};
use std::path::Path;
use std::sync::Arc;

impl Explorer {
    /// Moves the keyboard's focus in the active tab without touching the selection (Ctrl+arrows; a press on one
    /// item of a multi-selection, which keeps the others selected until the button comes up). `anchor`, when
    /// given, is where a Shift-selection will grow from; `None` leaves the anchor where it is. A path is
    /// not checked against the rows.
    pub fn set_focus(&mut self, path: Option<&Path>, anchor: Option<&Path>, cx: &mut Context<Self>) {
        let id = self.active_tab_id();
        let Some(tab) = self.tabs.get(&id) else {
            return;
        };
        let focus = path.map(Path::to_path_buf);
        let anchor = anchor.map(Path::to_path_buf).or_else(|| tab.selection.anchor.clone());
        if focus == tab.selection.focus && anchor == tab.selection.anchor {
            return;
        }
        let selection = Selection {
            paths: Arc::clone(&tab.selection.paths),
            anchor,
            focus,
        };
        self.apply_selection(id, selection, cx);
    }

    /// Selects exactly `paths`, with the anchor and the focus given (the marquee: dragging a rectangle over empty
    /// space selects what it covers; over a list, [`Explorer::select_rows`] does). The active tab's. Nothing is raised
    /// when nothing changes, so a marquee can call it on every pointer move. What a move drops isn't kept for
    /// [`Explorer::reselect`].
    pub fn set_selection<S: AsRef<Path>>(
        &mut self,
        paths: impl IntoIterator<Item = S>,
        anchor: Option<&Path>,
        focus: Option<&Path>,
        cx: &mut Context<Self>,
    ) {
        let id = self.active_tab_id();
        let Some(tab) = self.tabs.get(&id) else {
            return;
        };
        let mut set = PathSet::default();
        for path in paths {
            set.insert(path.as_ref());
        }
        let (anchor, focus) = (anchor.map(Path::to_path_buf), focus.map(Path::to_path_buf));
        let current = &tab.selection;
        let same = current.anchor == anchor
            && current.focus == focus
            && current.len() == set.len()
            && set.iter().all(|p| current.contains(p));
        if same {
            return;
        }
        let selection = Selection {
            paths: Arc::new(set),
            anchor,
            focus,
        };
        self.put_selection(id, selection, cx);
    }

    /// Chooses the columns the active tab's list shows (the header menu's Columns): a folder keeps its own
    /// (with Settings → "Each folder keeps its own view"), otherwise every folder shows these.
    pub fn set_columns(&mut self, columns: Vec<ColumnId>, cx: &mut Context<Self>) {
        let columns = self.with_hidden_on_disk(columns, cx);
        let own = FolderViewPatch {
            columns: Some(columns.clone()),
            ..Default::default()
        };
        if !self.keep_in_folder(self.active_tab_id(), own, cx) {
            crate::state::update(cx, |settings| settings.list_columns = columns);
        }
        self.refresh_views(cx);
        // What draws from the explorer as a whole, such as the other pane on the same folder, draws it again.
        cx.notify();
    }

    /// The `columns` chosen for the active tab's list, and the size on disk in its place where that was chosen before and the
    /// list leaves it out: Settings has it off, or nothing is known of it there, as in an archive.
    fn with_hidden_on_disk(&self, columns: Vec<ColumnId>, cx: &App) -> Vec<ColumnId> {
        let tab = self.tabs.get(&self.active_tab_id());
        let Some(tab) = tab.filter(|tab| !tab.columns.contains(&ColumnId::OnDisk)) else {
            return columns;
        };
        let own = self.memory.folder_view(&tab.location).filter(|_| views_per_folder(cx));
        let chosen = own
            .and_then(|own| own.columns.as_ref())
            .unwrap_or_else(|| &crate::state::settings(cx).list_columns);
        with_hidden(&columns, chosen, ColumnId::OnDisk)
    }

    /// Groups the active tab's list by `group` (Group by in the header's menu, the folder's and the palette): a folder
    /// keeps its own grouping (with Settings → "Each folder keeps its own view"), otherwise every folder is grouped so.
    /// What is chosen for a search's results is theirs alone.
    pub fn set_group(&mut self, group: GroupBy, cx: &mut Context<Self>) {
        let id = self.active_tab_id();
        if views_per_folder(cx) && self.tabs.get(&id).is_some_and(|t| t.find.is_some()) {
            self.update_tab(id, |t| t.results_group = Some(group));
        } else {
            let own = FolderViewPatch {
                group_by: Some(group),
                ..Default::default()
            };
            let kept = self.keep_in_folder(id, own, cx);
            // The folders without a grouping of their own share Settings'. It is left from when there was one for every
            // folder, and each would have to be ungrouped by itself: Nothing, chosen in any of them, is for all these.
            // Downloads goes by its own setting where no folder keeps a grouping: it would have the last word there.
            let tab = self.tabs.get(&id).filter(|tab| tab.find.is_none());
            let is_downloads = tab.is_some_and(|tab| self.is_downloads(&tab.location));
            if !kept && is_downloads && group != GroupBy::Date && Prefs::one(cx, |s| s.list.group_downloads) {
                crate::state::update(cx, |settings| settings.list.group_downloads = false);
            }
            let shared = Prefs::one(cx, |settings| settings.group_by);
            if group != shared && (!kept || group == GroupBy::None) {
                crate::state::update(cx, |settings| settings.group_by = group);
            }
        }
        self.refresh_views(cx);
        cx.notify();
    }

    /// Where `folder` has its folders among its files when it is open: its own place for them, else Settings'.
    #[must_use]
    pub fn folders_at(&self, folder: &Location, cx: &App) -> FoldersAt {
        let own = self.memory.folder_view(folder).filter(|_| views_per_folder(cx));
        own.and_then(|own| own.folders_at)
            .unwrap_or_else(|| Prefs::one(cx, |settings| settings.folders_at))
    }

    /// Keeps `change` in the own view of the folder that tab `id` shows. Returns false, having changed nothing, where
    /// no folder keeps one: without Settings → "Each folder keeps its own view", on a page and in a search's results.
    pub(super) fn keep_in_folder(&mut self, id: TabId, change: FolderViewPatch, cx: &mut Context<Self>) -> bool {
        let keeps = |t: &&Tab| t.find.is_none() && !t.location.is_page() && views_per_folder(cx);
        let Some(tab) = self.tabs.get(&id).filter(keeps) else {
            return false;
        };
        self.memory.set_folder_view(&tab.location, Some(change), now_ms());
        cx.emit(ExplorerEvent::MemoryChanged);
        true
    }

    /// "Like other folders again": clears the columns, order, grouping and view kept for `folder`.
    pub fn reset_folder_view(&mut self, folder: &Location, cx: &mut Context<Self>) {
        self.memory.set_folder_view(folder, None, now_ms());
        cx.emit(ExplorerEvent::MemoryChanged);
        self.forget_view_of(folder, cx);
        self.refresh_views(cx);
        cx.notify();
    }

    /// The address bar is being typed in, or isn't any more. Anything that changes the folder shown ends it too.
    pub fn set_editing_address(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.editing_address == on {
            return;
        }
        self.editing_address = on;
        cx.notify();
    }

    /// Ejects a drive: a USB stick or hard disk made safe to remove, a mounted disc image, a disc. Windows shows messages
    /// of its own, but none for a hard disk; the task says whether it worked, or why not.
    #[must_use = "dropping the task cancels waiting for it; `.detach()` it to let it run"]
    pub fn eject(&mut self, path: &str, cx: &mut Context<Self>) -> Task<Result<(), EjectError>> {
        let ejecting = self.source.eject(path);
        cx.spawn(async move |_, _| ejecting.await)
    }
}
