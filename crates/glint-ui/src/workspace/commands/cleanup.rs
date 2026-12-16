//! Clean up from the keyboard: the folder shown, or a notice saying why it can't look there.

use super::Workspace;
use crate::components::menus::{NoCleanup, why_not_clean_up};
use crate::explorer;
use crate::kit::prelude::*;
use crate::{dialogs, t};

impl Workspace {
    /// Ctrl+Shift+K: Clean up for the folder shown. A place, an archive, a folder Windows keeps closed or a
    /// read-only one gets a notice with the reason instead, the same gating the menus use.
    pub(in crate::workspace) fn clean_up(window: &mut Window, cx: &mut Context<Self>) {
        let shown = explorer::explorer(cx).read(cx).active_tab().map(|tab| {
            let in_archive = tab.archive().is_some();
            let shut = tab.is_closed();
            // Clean up moves what it finds to the Recycle Bin, so a place that can't take that can't run it either.
            let read_only = in_archive || shut || (tab.is_recycle_bin() && tab.find.is_none());
            (tab.location.clone(), in_archive, shut, read_only)
        });
        let why = match shown {
            Some((place, in_archive, shut, read_only)) => match why_not_clean_up(&place, in_archive, shut, read_only) {
                None => {
                    dialogs::cleanup::open(window, cx, &place);
                    return;
                }
                Some(why) => why,
            },
            None => NoCleanup::NotAFolder,
        };
        window.push_notification(Notification::info(why.reason()).title(t!("Clean up")), cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::actions;
    use crate::explorer::fake::{FakeDisk, file};
    use crate::testing;
    use glint_model::location::Location;
    use glint_model::paths::THIS_PC;
    use gpui_kit::{TestAppContext, VisualTestContext};

    /// A window over a fake disk, C:\Work open in the first tab.
    fn open(cx: &mut TestAppContext) -> (VisualTestContext, Entity<Workspace>) {
        let disk = FakeDisk::new();
        disk.folder("C:\\Work", vec![file("C:\\Work", "notes.txt", 120, 0)]);
        cx.update(|cx| {
            testing::init(cx);
            explorer::init_with(cx, disk.source());
        });
        let (mut visual, workspace) = testing::open_window(cx, |window, cx| cx.new(|cx| Workspace::new(window, cx)));
        visual.update(|_, cx| {
            explorer::explorer(cx).update(cx, |e, cx| {
                e.init_explorer(
                    vec![explorer::LaunchTarget {
                        path: Location::from_path("C:\\Work"),
                        select: None,
                    }],
                    cx,
                )
                .detach();
            });
        });
        visual.run_until_parked();
        (visual, workspace)
    }

    #[gpui_kit::test]
    fn the_clean_up_action_opens_the_dialog_for_the_folder_shown(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (mut visual, _workspace) = open(cx);
        visual.dispatch_action(actions::CleanUp);
        visual.update(|window, cx| {
            assert!(window.has_active_dialog(cx), "Clean up opens for a folder on a disk");
        });
    }

    #[gpui_kit::test]
    fn the_clean_up_action_says_why_not_for_a_place(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (mut visual, _workspace) = open(cx);
        // This PC is a place Glint lists, not a folder on a disk.
        visual.update(|_, cx| {
            explorer::explorer(cx).update(cx, |e, cx| {
                e.navigate(Location::parse(THIS_PC), explorer::NavOptions::default(), cx);
            });
        });
        visual.run_until_parked();
        visual.dispatch_action(actions::CleanUp);
        assert_eq!(testing::notices(&mut visual), 1, "the reason is told");
        visual.update(|window, cx| {
            assert!(!window.has_active_dialog(cx), "no dialog for This PC");
        });
    }
}
