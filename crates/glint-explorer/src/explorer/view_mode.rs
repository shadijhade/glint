//! Whether a tab shows its folder as a list, as a grid or in columns.
//!
//! With Settings → "Each folder keeps its own view" a list or a grid is the folder's, as its sort, its grouping and its
//! columns are: chosen in a folder, it is how that one opens from then on, in any tab, and the other folders stay as
//! they are. A folder with none of its own opens as its kind does, the Gallery as a grid and the others as lists. Two
//! things are the tab's all the same ([`Usual`]):
//!
//! - Columns are a way to walk from folder to folder, so they stay from one to the next until a list or a grid is
//!   chosen.
//! - A tab that showed every folder as a grid, as tabs do while no folder keeps its own, goes on with grids for the
//!   folders without one until a list is chosen in it.
//!
//! A search's results are shown as the folder was, or as chosen for them alone; the folder is as before once they are
//! left. Without the setting a tab shows everything one way.

use super::history::{Visit, same_location};
use super::model::{Explorer, Prefs};
use super::tab::Tab;
use super::types::{ExplorerEvent, TabId, ViewMode};
use glint_model::format::now_ms;
use glint_model::location::Location;
use glint_model::store::FolderViewPatch;
use gpui_kit::{App, Context};

/// How a tab shows the folders that have no list or grid of their own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Usual {
    /// As grids, not as lists.
    grids: bool,
    /// In columns, as it does the folders that have their own.
    columns: bool,
}

impl Usual {
    /// As the session, a workspace or another tab has it ([`Usual::view`]).
    pub(super) fn of(view: ViewMode) -> Usual {
        Usual {
            grids: view == ViewMode::Grid,
            columns: view == ViewMode::Columns,
        }
    }

    /// What the session and the workspaces keep of it, and what a new tab takes over.
    pub(super) fn view(self) -> ViewMode {
        if self.columns {
            ViewMode::Columns
        } else {
            self.list_or_grid()
        }
    }

    fn list_or_grid(self) -> ViewMode {
        if self.grids { ViewMode::Grid } else { ViewMode::List }
    }

    /// `view` was chosen in the tab. A grid that the folder keeps (`kept`) says nothing about the other folders.
    fn choose(&mut self, view: ViewMode, kept: bool) {
        self.columns = view == ViewMode::Columns;
        match view {
            ViewMode::List => self.grids = false,
            ViewMode::Grid if !kept => self.grids = true,
            ViewMode::Grid | ViewMode::Columns => {}
        }
    }
}

/// Settings → "Each folder keeps its own view".
pub(super) fn views_per_folder(cx: &App) -> bool {
    Prefs::one(cx, |settings| settings.folder.per_folder_views)
}

impl Explorer {
    /// Shows a tab's items (the active tab's by default) as a list, as a grid or in columns: from now on in the folder
    /// it is in, in the results it shows, or in all of the tab, as the module's notes say.
    pub fn set_view(&mut self, view: ViewMode, tab: Option<TabId>, cx: &mut Context<Self>) {
        // Columns are for walking about. A window that answers a program's dialog has none, and lists what it asks for.
        if view == ViewMode::Columns && self.choosing().is_some() {
            return;
        }
        let id = tab.unwrap_or_else(|| self.active_tab_id());
        let per_folder = views_per_folder(cx);
        let Some(tab) = self.tabs.get(&id) else {
            return;
        };
        let (shown, was) = (tab.view, tab.usual);
        let mut usual = was;
        // Results keep to themselves what is chosen for them.
        if !per_folder || tab.find.is_none() {
            let kept = per_folder && view != ViewMode::Columns && !tab.location.is_page();
            if kept && self.memory.folder_view(&tab.location).and_then(|own| own.view) != Some(view) {
                self.memory.set_folder_view(
                    &tab.location,
                    Some(FolderViewPatch {
                        view: Some(view),
                        ..Default::default()
                    }),
                    now_ms(),
                );
                cx.emit(ExplorerEvent::MemoryChanged);
            }
            usual.choose(view, kept);
        }
        if (shown, was) == (view, usual) {
            return;
        }
        self.update_tab(id, |t| {
            t.view = view;
            t.usual = usual;
        });
        if shown != view {
            // Only the list has group headers: the rows change with the view.
            self.rebuild_rows(id, cx);
            // Only the columns show the folder above.
            self.sync_watches();
            cx.emit(ExplorerEvent::ViewChanged(id));
        }
        self.tab_changed(id, cx);
    }

    /// Shows a tab's folder as it is kept: as it opens, and again once a search in it is left. `left` is the place Back
    /// or Forward brings back, whose results are shown as they were.
    pub(super) fn show_as_kept(&mut self, id: TabId, left: Option<&Visit>, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get(&id) else {
            return;
        };
        let view = if !views_per_folder(cx) {
            tab.usual.view()
        } else if let Some(results) = left.filter(|visit| visit.search.is_some()) {
            results.view
        } else {
            self.kept_view(tab, left.map(|visit| visit.view))
        };
        if view != tab.view {
            self.update_tab(id, |t| t.view = view);
            self.sync_watches();
            cx.emit(ExplorerEvent::ViewChanged(id));
        }
    }

    /// How a tab shows the folder it is in while each folder keeps its own view: as the folder's own, else as its
    /// kind's, else as it was when the tab `left` it, else as the tab shows such folders.
    fn kept_view(&self, tab: &Tab, left: Option<ViewMode>) -> ViewMode {
        let of_its_kind = tab.kind.def().view;
        if tab.usual.columns && of_its_kind.is_none() {
            return ViewMode::Columns;
        }
        // Columns are never a folder's, though an old saved state can have them as one.
        let a_folders = |view: &ViewMode| *view != ViewMode::Columns;
        self.memory
            .folder_view(&tab.location)
            .and_then(|own| own.view)
            .filter(a_folders)
            .or(of_its_kind)
            .or_else(|| left.filter(a_folders))
            .unwrap_or_else(|| tab.usual.list_or_grid())
    }

    /// The view kept for `folder` is gone: the tabs on it show it as they do the folders without one.
    pub(super) fn forget_view_of(&mut self, folder: &Location, cx: &mut Context<Self>) {
        let on_it: Vec<TabId> = self
            .tabs
            .values()
            .filter(|tab| tab.find.is_none() && same_location(&tab.location, folder))
            .map(|tab| tab.id)
            .collect();
        for id in on_it {
            self.show_as_kept(id, None, cx);
        }
    }

    /// "Each folder keeps its own view" was switched in Settings, or came with imported ones. On, each tab shows its
    /// folder as that is kept; off, each goes on as it is, now in every folder.
    pub(super) fn follow_view_setting(&mut self, cx: &mut Context<Self>) {
        let on = views_per_folder(cx);
        if std::mem::replace(&mut self.view_setting, on) == on {
            return;
        }
        let ids: Vec<TabId> = self.tabs.keys().copied().collect();
        for id in ids {
            if !on {
                self.update_tab(id, |t| t.usual = Usual::of(t.view));
            } else if self.tabs.get(&id).is_some_and(|t| t.find.is_none()) {
                self.show_as_kept(id, None, cx);
            }
        }
        self.save_session(cx);
    }
}
