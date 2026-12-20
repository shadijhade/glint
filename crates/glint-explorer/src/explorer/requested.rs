//! Folders a later launch hands over while Glint runs: File Explorer's "Open in Glint", a double-click on a folder, the
//! command line; and the item an app's "Show in folder" asks for in one of them a moment later.

use super::model::Explorer;
use super::tab::Selection;
use super::types::{LaunchTarget, NavOptions, TabId};
use glint_model::location::Location;
use gpui_kit::Context;

impl Explorer {
    /// Opens each target in a tab of its own at the end of the active pane, selecting the file a target names,
    /// and shows the last (as [`Explorer::new_tab`] shows its tab). False when there was nothing to open.
    ///
    /// Call it once start-up has opened the first folders (the launch hub starts delivering after
    /// [`Explorer::init_explorer`]'s task): tabs placed earlier would be replaced by the restored session. Switching
    /// back to the files mode and closing the palette belong to the views that own them.
    pub fn open_requested(&mut self, targets: &[LaunchTarget], cx: &mut Context<Self>) -> bool {
        if self.choosing.is_some()
            && let Some(target) = targets.last()
        {
            let options = match &target.select {
                Some(item) => NavOptions::default().selecting(item.clone()),
                None => NavOptions::default(),
            };
            self.navigate_task(target.path.clone(), options, cx).detach();
            return true;
        }
        let Some(last) = self.place_outside_tabs(targets, false) else {
            return false;
        };
        self.activate_tab(last, cx);
        true
    }

    /// Selects the item each target names in the tab showing its folder, and shows that tab: what an app's "Show in
    /// folder" asked for once the folder had been handed over (`platform::shell_window`, #13). The tab is the active
    /// one when it shows the folder, else the newest that does (the launch's); a folder no tab shows any more opens in
    /// a tab of its own. False when no target named an item.
    pub fn reveal_requested(&mut self, targets: Vec<LaunchTarget>, cx: &mut Context<Self>) -> bool {
        let mut any = false;
        for target in targets {
            let Some(item) = target.select.clone() else {
                continue;
            };
            any = true;
            let Some(id) = self.tab_showing(&target.path) else {
                if let Some(id) = self.place_outside_tabs(std::slice::from_ref(&target), false) {
                    self.activate_tab(id, cx);
                }
                continue;
            };
            self.activate_tab(id, cx);
            // Read again where the tab is (its own spelling of the folder), with the item selected.
            if let Some(location) = self
                .tabs
                .get(&id)
                .filter(|tab| tab.ready)
                .map(|tab| tab.location.clone())
            {
                self.navigate_task(location, NavOptions::in_tab(id).selecting(item), cx)
                    .detach();
            } else {
                // Still opening: what it was opened with is selected once its folder is read, as a tab opened on a
                // file.
                self.update_tab(id, |tab| tab.selection = Selection::of([item.as_path()]));
            }
        }
        any
    }

    /// The tab showing `folder`: the active one if it does, else the newest that does.
    fn tab_showing(&self, folder: &Location) -> Option<TabId> {
        let shows = |id: &TabId| self.tabs.get(id).is_some_and(|tab| tab.location.same(folder));
        let active = self.active_tab_id();
        if shows(&active) {
            return Some(active);
        }
        self.panes
            .iter()
            .flat_map(|pane| pane.tabs.iter().copied())
            .filter(shows)
            .max_by_key(|id| id.0)
    }
}
