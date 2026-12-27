//! Whether a tab shows its folder as a list, as a grid, as photos or in columns.
//!
//! With Settings → "Each folder keeps its own view" all but the columns are the folder's, as its sort, its grouping and
//! the columns of its list are: chosen in a folder, it is how that one opens from then on, in any tab, and the other
//! folders stay as they are. A folder with none of its own opens as its kind does, the Gallery as a grid, and the others
//! as Settings → "Folders open as" says. Two things are the tab's all the same ([`Usual`]):
//!
//! - Columns are a way to walk from folder to folder, so they stay from one to the next until another view is chosen.
//! - A tab that showed every folder as a grid or as photos, as tabs do while no folder keeps its own, goes on so for the
//!   folders without one until a list is chosen in it.
//!
//! A search's results are shown as the folder was, or as chosen for them alone; the folder is as before once they are
//! left. Without the setting a tab shows everything one way: as Settings says, until another view is chosen in it.

use super::history::{Visit, same_location};
use super::model::{Explorer, Prefs};
use super::tab::Tab;
use super::types::{ExplorerEvent, TabId, ViewMode};
use glint_model::format::now_ms;
use glint_model::location::Location;
use glint_model::store::FolderViewPatch;
use gpui_kit::{App, Context};

/// How a tab shows the folders that have no view of their own.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Usual {
    /// As Settings says, or as was chosen in the tab for all of them. Columns only where Settings says so.
    others: ViewMode,
    /// In columns, as it does the folders that have a view of their own: chosen in the tab.
    columns: bool,
}

impl Usual {
    /// What the session and the workspaces keep of it.
    pub(super) fn view(self) -> ViewMode {
        if self.columns { ViewMode::Columns } else { self.others }
    }

    /// `view` was chosen in the tab. One that the folder keeps (`kept`) says nothing about the other folders, but a list
    /// ends what was chosen for them: they are as Settings says.
    fn choose(&mut self, view: ViewMode, kept: bool, setting: ViewSetting) {
        self.columns = view == ViewMode::Columns;
        if self.columns {
            return;
        }
        if !kept {
            self.others = view;
        } else if view == ViewMode::List {
            self.others = setting.view;
        }
    }
}

/// Settings → "Each folder keeps its own view".
pub(super) fn views_per_folder(cx: &App) -> bool {
    Prefs::one(cx, |settings| settings.folder.per_folder_views)
}

/// Settings' ways to show a folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct ViewSetting {
    /// "Each folder keeps its own view".
    per_folder: bool,
    /// "Folders open as", for those that have none.
    view: ViewMode,
}

impl ViewSetting {
    pub(super) fn read(cx: &App) -> Self {
        Self {
            per_folder: views_per_folder(cx),
            view: Prefs::one(cx, |settings| settings.view),
        }
    }

    /// How a tab shows folders in which nothing else was chosen.
    pub(super) fn usual(self) -> Usual {
        self.usual_of(self.view)
    }

    /// How a tab does that is kept as `view` ([`Usual::view`]).
    pub(super) fn usual_of(self, view: ViewMode) -> Usual {
        let columns = view == ViewMode::Columns && self.view != ViewMode::Columns;
        Usual {
            others: if columns { self.view } else { view },
            columns,
        }
    }
}

impl Explorer {
    /// Shows a tab's items (the active tab's by default) in another way: from now on in the folder it is in, in the results
    /// it shows, or in all of the tab, as the module's notes say.
    pub fn set_view(&mut self, view: ViewMode, tab: Option<TabId>, cx: &mut Context<Self>) {
        // Columns are for walking about. A window that answers a program's dialog has none, and lists what it asks for.
        if view == ViewMode::Columns && self.choosing().is_some() {
            return;
        }
        let id = tab.unwrap_or_else(|| self.active_tab_id());
        let setting = ViewSetting::read(cx);
        let Some(tab) = self.tabs.get(&id) else {
            return;
        };
        let (shown, was) = (tab.view, tab.usual);
        let mut usual = was;
        // Results keep to themselves what is chosen for them.
        if !setting.per_folder || tab.find.is_none() {
            let kept = setting.per_folder && view != ViewMode::Columns && !tab.location.is_page();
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
            usual.choose(view, kept, setting);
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
        // Settings can say columns, which a window that answers a dialog doesn't have.
        let view = if view == ViewMode::Columns && self.choosing().is_some() {
            ViewMode::List
        } else {
            view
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
        // Where folders open as photos, so does what would be a grid.
        let of_its_kind = tab.kind.def().view.map(|view| match (view, tab.usual.others) {
            (ViewMode::Grid, ViewMode::Photos) => ViewMode::Photos,
            _ => view,
        });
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
            .unwrap_or(tab.usual.others)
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

    /// "Each folder keeps its own view" was switched in Settings, or another view was chosen for the folders that have
    /// none, or either came with imported ones. While folders keep theirs, each tab shows its folder as that is kept;
    /// from when they don't, each goes on as it is, now in every folder. Another view for the others is every tab's, also
    /// where one was chosen: so it is seen.
    pub(super) fn follow_view_setting(&mut self, cx: &mut Context<Self>) {
        let now = ViewSetting::read(cx);
        let before = std::mem::replace(&mut self.view_setting, now);
        if before == now {
            return;
        }
        let ids: Vec<TabId> = self.tabs.keys().copied().collect();
        for id in ids {
            if before.view != now.view {
                self.update_tab(id, |t| t.usual = now.usual());
            } else if !now.per_folder {
                self.update_tab(id, |t| t.usual = now.usual_of(t.view));
            }
            // Results are as they were chosen to be, unless a tab shows everything one way.
            if !now.per_folder || self.tabs.get(&id).is_some_and(|t| t.find.is_none()) {
                self.show_as_kept(id, None, cx);
            }
        }
        self.save_session(cx);
    }
}
