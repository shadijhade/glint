//! Escape, once nothing in the window has used it.

use crate::components::menus;
use crate::explorer::{self, Explorer};
use crate::kit::prelude::*;
use crate::notices::corner;
use crate::platform::file_dialog;
use crate::workspace::Workspace;

/// What the window does with an Escape that nothing in it used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fallback {
    /// The active tab's search goes, as it does with the list's own Escape.
    ClearSearch,
    /// The newest notice in the corner goes, unless it is of work that goes on.
    CloseNotice,
    /// There is nothing left to back out of: the window is minimized, as with its own button.
    Minimize,
    /// The same in a window that answers a program's dialog, which can't be minimized: the dialog is given up.
    GiveUp,
}

impl Fallback {
    /// What `event` asks for: nothing, unless it is a plain Escape that is the window's to use.
    fn of(event: &KeyDownEvent, window: &mut Window, cx: &mut App) -> Option<Self> {
        // Held down, the key repeats: the press that cleared the search or closed a menu must not minimize as well.
        if event.keystroke.key != "escape" || event.keystroke.modifiers.modified() || event.is_held {
            return None;
        }
        if is_covered(window, cx) {
            return None;
        }
        let searching = explorer::explorer(cx)
            .read(cx)
            .active_tab()
            .is_some_and(|tab| tab.find.is_some() || !tab.filter.is_empty());
        if searching {
            Some(Self::ClearSearch)
        } else if corner::has_one_to_close(window, cx) {
            Some(Self::CloseNotice)
        } else if file_dialog::is_one(cx) {
            Some(Self::GiveUp)
        } else {
            window.is_minimizable().then_some(Self::Minimize)
        }
    }
}

/// Whether a dialog, a menu (or one on its way) or a drag is over the window, even when the keyboard is still in it.
pub(super) fn is_covered(window: &mut Window, cx: &mut App) -> bool {
    window.has_active_dialog(cx) || menus::showing(cx) || cx.has_active_drag()
}

/// Whether the keyboard is in the sidebar or the preview, from where Escape goes back to the files first.
fn is_beside_the_files(window: &Window) -> bool {
    let parts = window.context_stack();
    parts
        .iter()
        .any(|part| part.contains("Sidebar") || part.contains("Preview"))
}

impl Workspace {
    /// The window's own Escape, for when every view has passed the key on.
    ///
    /// It is a listener on the root, the last place a key comes to, and not a row of `actions::BINDINGS`: a binding runs
    /// before every listener, so it would take the key from the list, the menus and the panels.
    pub(super) fn escape_fallback(root: Stateful<Div>, cx: &mut Context<Self>) -> Stateful<Div> {
        root.on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
            match Fallback::of(event, window, cx) {
                Some(Fallback::ClearSearch) => Self::explorer(cx, Explorer::clear_find),
                Some(Fallback::CloseNotice) => corner::close_newest(window, cx),
                Some(Fallback::GiveUp) => {
                    this.give_up_dialog(window, cx);
                }
                // Safe in a listener, where `ShowWindow` is not: GPUI uses `ShowWindowAsync`, which only posts, so
                // Windows sends the window nothing before this returns.
                Some(Fallback::Minimize) if this.take_off(window, cx) || this.close_docked(window, cx) => {}
                // As from the sidebar that opens under the pointer.
                Some(Fallback::Minimize) if is_beside_the_files(window) => this.focus_files(window, cx),
                Some(Fallback::Minimize) => window.minimize_window(),
                None => return,
            }
            cx.stop_propagation();
        }))
    }
}

/// GPUI's headless window can't be minimized: trying to ends the test. So a press that a test sends is also known not to
/// have minimized it, and that one would is asked of [`Fallback`].
#[cfg(test)]
mod tests {
    use super::{Fallback, is_beside_the_files};
    use crate::explorer;
    use crate::kit::prelude::*;
    use crate::notices::corner;
    use crate::state;
    use crate::testing;
    use crate::workspace::Workspace;
    use crate::workspace::pane_tests::open_workspace;
    use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};

    /// A press of `key`, as Windows sends the first one.
    fn pressed(key: &'static str) -> KeyDownEvent {
        KeyDownEvent {
            keystroke: Keystroke::parse(key).expect("a key"),
            is_held: false,
            prefer_character_input: false,
        }
    }

    /// What the window would do with `event` now, had nothing used it.
    fn fallback(visual: &mut VisualTestContext, event: &KeyDownEvent) -> Option<Fallback> {
        visual.update(|window, cx| Fallback::of(event, window, cx))
    }

    /// The active tab's filter, and whether it has a selection.
    fn filter_and_selected(visual: &mut VisualTestContext) -> (String, bool) {
        visual.update(|_, cx| {
            let explorer = explorer::explorer(cx).read(cx);
            let tab = explorer.active_tab().expect("a tab");
            (tab.filter.clone(), !tab.selection.is_empty())
        })
    }

    #[gpui_kit::test]
    fn escape_clears_the_search_with_the_keyboard_outside_the_files(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (mut visual, workspace) = open_workspace(cx);
        visual.update(|window, cx| {
            Workspace::explorer(cx, |e, cx| e.set_filter("notes", None, cx));
            let keyboard = workspace.read(cx).focus.clone();
            window.focus(&keyboard, cx);
        });
        visual.run_until_parked();
        let escape = pressed("escape");
        assert_eq!(fallback(&mut visual, &escape), Some(Fallback::ClearSearch));
        testing::press(&mut visual, "escape");
        assert_eq!(filter_and_selected(&mut visual).0, "");
        assert_eq!(fallback(&mut visual, &escape), Some(Fallback::Minimize));
    }

    /// Bug: a notice of something that failed stays until it is closed, which only the mouse could do, and Escape
    /// minimized the window under it.
    #[gpui_kit::test]
    fn escape_closes_the_newest_notice_first(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (mut visual, _) = open_workspace(cx);
        for words in ["first", "second"] {
            visual.update(|window, cx| window.push_notification(Notification::error(words).autohide(false), cx));
        }
        for left in [2, 1] {
            assert_eq!(testing::notices(&mut visual), left);
            assert_eq!(fallback(&mut visual, &pressed("escape")), Some(Fallback::CloseNotice));
            testing::press(&mut visual, "escape");
            testing::settle_notifications(&mut visual);
        }
        assert_eq!(testing::notices(&mut visual), 0);
        assert_eq!(fallback(&mut visual, &pressed("escape")), Some(Fallback::Minimize));
    }

    /// Bug: the newest one was that of work that goes on, with its Stop, which came back with the next percent. And of two
    /// quick presses the second was for the notice that was leaving already.
    #[gpui_kit::test]
    fn escape_passes_over_a_notice_of_work_that_goes_on_and_one_that_is_leaving(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (mut visual, _) = open_workspace(cx);
        visual.update(|window, cx| {
            for words in ["first", "second"] {
                window.push_notification(Notification::error(words).autohide(false), cx);
            }
            corner::show_under_way(Notification::info("Extracting…"), window, cx);
        });
        for _ in 0..2 {
            assert_eq!(fallback(&mut visual, &pressed("escape")), Some(Fallback::CloseNotice));
            testing::press(&mut visual, "escape");
        }
        testing::settle_notifications(&mut visual);
        assert_eq!(testing::notices(&mut visual), 1);
        assert_eq!(fallback(&mut visual, &pressed("escape")), Some(Fallback::Minimize));
    }

    /// F3 or Ctrl+F pressed by mistake: Escape goes back to the files, and only the next one is the window's (#44).
    #[gpui_kit::test]
    fn escape_leaves_a_search_box_nothing_was_typed_in_first(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (mut visual, workspace) = open_workspace(cx);
        let keyboard = |visual: &mut VisualTestContext| {
            visual.run_until_parked();
            visual.update(|window, cx| window.focused(cx))
        };
        visual.update(|window, cx| workspace.update(cx, |workspace, cx| workspace.focus_files(window, cx)));
        let files = keyboard(&mut visual);
        for key in ["f3", "ctrl-f"] {
            testing::press(&mut visual, key);
            assert_ne!(keyboard(&mut visual), files, "{key}");
            testing::press(&mut visual, "escape");
            assert_eq!(keyboard(&mut visual), files, "{key}");
            assert_eq!(fallback(&mut visual, &pressed("escape")), Some(Fallback::Minimize));
        }
    }

    /// A click on a place leaves the keyboard in the sidebar.
    #[gpui_kit::test]
    fn escape_goes_from_the_sidebar_to_the_files_first(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (mut visual, workspace) = open_workspace(cx);
        visual.update(|window, cx| workspace.update(cx, |workspace, cx| workspace.focus_files(window, cx)));
        visual.run_until_parked();
        let files = visual.update(|window, cx| window.focused(cx));
        testing::click_label(&mut visual, "Recycle Bin");
        assert_ne!(visual.update(|window, cx| window.focused(cx)), files);
        testing::press(&mut visual, "escape");
        assert_eq!(visual.update(|window, cx| window.focused(cx)), files);
        assert_eq!(fallback(&mut visual, &pressed("escape")), Some(Fallback::Minimize));
    }

    /// What is in the preview pane takes the keyboard too: a text, a list of what is in an archive, a button.
    #[gpui_kit::test]
    fn escape_goes_from_the_preview_to_the_files_first(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (mut visual, workspace) = open_workspace(cx);
        visual.update(|window, cx| {
            state::update(cx, |settings| settings.preview.show_preview_pane = true);
            workspace.update(cx, |workspace, cx| workspace.focus_files(window, cx));
            Workspace::explorer(cx, |e, cx| {
                e.select_only(Some("C:\\Work\\notes.txt".as_ref()), cx);
            });
        });
        visual.run_until_parked();
        let files = visual.update(|window, cx| window.focused(cx));
        let mut is_there = false;
        for _ in 0..60 {
            testing::press(&mut visual, "tab");
            is_there = visual.update(|window, _| {
                let is_in = |name| window.context_stack().iter().any(|part| part.contains(name));
                is_beside_the_files(window) && !is_in("Sidebar")
            });
            if is_there {
                break;
            }
        }
        assert!(is_there, "Tab comes to the preview");
        testing::press(&mut visual, "escape");
        assert_eq!(visual.update(|window, cx| window.focused(cx)), files);
        assert_eq!(fallback(&mut visual, &pressed("escape")), Some(Fallback::Minimize));
    }

    #[gpui_kit::test]
    fn the_files_use_escape_before_the_window_does(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (mut visual, workspace) = open_workspace(cx);
        visual.update(|window, cx| {
            workspace.update(cx, |workspace, cx| workspace.focus_files(window, cx));
            Workspace::explorer(cx, |e, cx| {
                e.set_filter("notes", None, cx);
                e.select_only(Some("C:\\Work\\notes.txt".as_ref()), cx);
            });
        });
        visual.run_until_parked();
        assert_eq!(filter_and_selected(&mut visual), ("notes".into(), true));
        testing::press(&mut visual, "escape");
        assert_eq!(filter_and_selected(&mut visual), (String::new(), true));
        testing::press(&mut visual, "escape");
        assert_eq!(filter_and_selected(&mut visual), (String::new(), false));
        assert_eq!(fallback(&mut visual, &pressed("escape")), Some(Fallback::Minimize));
    }

    #[gpui_kit::test]
    fn only_the_first_plain_press_of_escape_is_the_windows(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (mut visual, _) = open_workspace(cx);
        for key in ["a", "enter", "shift-escape", "ctrl-escape", "alt-escape"] {
            assert_eq!(fallback(&mut visual, &pressed(key)), None, "{key}");
        }
        let repeated = KeyDownEvent {
            is_held: true,
            ..pressed("escape")
        };
        assert_eq!(fallback(&mut visual, &repeated), None);
    }

    #[gpui_kit::test]
    fn escape_is_not_the_windows_under_a_dialog_a_menu_or_a_drag(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (mut visual, workspace) = open_workspace(cx);
        let escape = pressed("escape");

        visual.update(crate::dialogs::shortcuts::open);
        visual.run_until_parked();
        assert_eq!(fallback(&mut visual, &escape), None, "a dialog is up");
        testing::press(&mut visual, "escape");
        visual.update(|window, cx| assert!(!window.has_active_dialog(cx), "the press closed it"));
        assert_eq!(fallback(&mut visual, &escape), Some(Fallback::Minimize));

        visual.update(|window, cx| {
            workspace.update(cx, |workspace, cx| workspace.focus_files(window, cx));
            Workspace::explorer(cx, |e, cx| e.select_only(Some("C:\\Work\\notes.txt".as_ref()), cx));
        });
        testing::press(&mut visual, "menu");
        assert_eq!(fallback(&mut visual, &escape), None, "a menu is up, or on its way");
        // The menu's row: the preview of the file has an "Open" of its own.
        testing::settle(&mut visual, "the menu on screen", |visual| {
            visual.update(|window, cx| {
                window.render_frame(cx);
                let opens = window.find_all_by_label("Open");
                opens.iter().any(|open| open.role() == Some(Role::MenuItem))
            })
        });
        testing::press(&mut visual, "escape");
        assert_eq!(fallback(&mut visual, &escape), Some(Fallback::Minimize));

        let files = |visual: &mut VisualTestContext, event: FileDropEvent| {
            visual.update(|window, cx| window.dispatch_event(PlatformInput::FileDrop(event), cx));
        };
        files(
            &mut visual,
            FileDropEvent::Entered {
                position: point(px(400.), px(300.)),
                paths: ExternalPaths::default(),
            },
        );
        assert_eq!(
            fallback(&mut visual, &escape),
            None,
            "files are dragged over the window"
        );
        files(&mut visual, FileDropEvent::Exited);
        assert_eq!(fallback(&mut visual, &escape), Some(Fallback::Minimize));
    }
}
