//! Folders a later launch hands over while Glint runs: File Explorer's "Open in Glint", a double-click on a folder, the
//! command line; and the item an app's "Show in folder" asks for in one of them a moment later.

use super::model::Explorer;
use super::tab::Tab;
use super::types::{LaunchTarget, NavOptions};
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
}
