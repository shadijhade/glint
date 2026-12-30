//! Folders a later launch hands over while Glint runs: File Explorer's "Open in Glint", a double-click on a folder, the
//! command line; and the item an app's "Show in folder" asks for in one of them a moment later.

use super::model::Explorer;
use super::tab::Tab;
use super::types::{LaunchTarget, NavOptions, TabId};
use gpui_kit::Context;

impl Explorer {
    /// Goes to each target's folder, selecting the file a target names, and shows the last one: in the tab that shows it
    /// already, or else in one of its own at the end of the active pane (as [`Explorer::new_tab`] shows its tab). So a
    /// folder opened from the desktop time after time has one tab (#76), and what an app's "Show in folder" asks for once
    /// the folder was handed over (`platform::shell_window`, #13) is selected in that one. False when there was nothing
    /// to open.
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
        let on_screen = self.visible_tabs();
        let Some(last) = self.place_outside_tabs(targets, cx) else {
            return false;
        };
        self.activate_tab(last, cx);
        // Over the tab in front too: the folder was asked for, not what is looked at.
        self.set_quick_look(false, cx);
        // Of a set, the folder that had the keyboard last has it now.
        if let Some(pane) = self.pane_showing(last) {
            self.focus_pane(pane, cx);
        }
        // One that was on screen is read again, as one that comes there is: the folder may not have opened the last time.
        let is_idle = |tab: &Tab| !tab.loading && !tab.nav.selecting;
        if on_screen.contains(&last) && self.tabs.get(&last).is_some_and(is_idle) {
            self.show_tab(last, cx);
        }
        true
    }

    /// [`Explorer::open_requested`] with the window still in the tray as the folders were asked for: they are opened
    /// instead of the start folder, as at a start, where the window has nothing else.
    pub fn open_from_tray(&mut self, targets: &[LaunchTarget], cx: &mut Context<Self>) -> bool {
        let start = self.unused_start_tab().filter(|id| {
            let folder = self.tabs.get(id).map(|tab| &tab.location);
            !targets
                .iter()
                .any(|target| folder.is_some_and(|folder| folder.same(&target.path)))
        });
        if !self.open_requested(targets, cx) {
            return false;
        }
        if let Some(start) = start {
            let before = self.before();
            self.leave_list(start);
            let held = self.tabs.remove(&start);
            self.let_tab_go(start, held, cx);
            self.settle(&before, cx);
        }
        true
    }

    /// The tab on the start folder, if it is all that is open and nobody went anywhere in it.
    fn unused_start_tab(&self) -> Option<TabId> {
        let id = self.startup.start_tab?;
        let tab = self.tabs.get(&id)?;
        let used = !tab.back.is_empty() || !tab.forward.is_empty() || tab.find.is_some();
        (self.tabs.len() == 1 && !used).then_some(id)
    }
}
