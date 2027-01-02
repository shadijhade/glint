//! Headless tests of the window that answers another program's dialog: what it shows and leaves out, where the keyboard
//! starts, and the keys that are the dialog's. The dialog and the disk are made up.

use super::super::Workspace;
use crate::actions;
use crate::components::answer_bar::{AnswerBarEvent, Done};
use crate::components::shown::{Shown, shown_in};
use crate::explorer::fake::{FakeDisk, file};
use crate::explorer::{self, LaunchTarget};
use crate::kit::prelude::*;
use crate::platform::file_dialog;
use crate::platform::file_dialog::testing::{Call, FakeDialog, asked_with};
use crate::testing;
use glint_core::file_dialog::Outcome;
use glint_model::file_dialog::{Answer, Wants};
use glint_model::location::Location;
use gpui_kit::{TestAppContext, VisualTestContext};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

const AT: &str = "C:\\a";

/// A window that answers a dialog that `wants` something of `C:\a`, which has two texts.
struct Rig {
    visual: VisualTestContext,
    workspace: Entity<Workspace>,
    dialog: Arc<FakeDialog>,
    events: Rc<RefCell<Vec<AnswerBarEvent>>>,
    _lock: std::sync::MutexGuard<'static, ()>,
}

fn rig(cx: &mut TestAppContext, wants: Wants) -> Rig {
    let lock = testing::lock();
    let disk = FakeDisk::new();
    disk.folder(AT, vec![file(AT, "notes.txt", 120, 0), file(AT, "report.txt", 2048, 0)]);
    let dialog = Arc::new(FakeDialog::default());
    let asked = asked_with(&dialog, wants);
    cx.update(|cx| {
        testing::init(cx);
        explorer::init_with(cx, disk.source());
        file_dialog::answer(cx, asked);
    });
    let (mut visual, workspace) = testing::open_window(cx, |window, cx| cx.new(|cx| Workspace::new(window, cx)));
    let events = Rc::new(RefCell::new(Vec::new()));
    visual.update(|window, cx| {
        window.activate_window();
        let strip = workspace.read(cx).answer_bar().expect("the strip of a dialog's window");
        let heard = events.clone();
        cx.subscribe(&strip, move |_, event: &AnswerBarEvent, _| {
            heard.borrow_mut().push(event.clone());
        })
        .detach();
        let first = LaunchTarget {
            path: Location::from_path(AT),
            select: None,
        };
        explorer::explorer(cx).update(cx, |e, cx| e.init_explorer(vec![first], cx).detach());
    });
    visual.run_until_parked();
    Rig {
        visual,
        workspace,
        dialog,
        events,
        _lock: lock,
    }
}

impl Rig {
    fn press(&mut self, keys: &str) {
        self.visual.simulate_keystrokes(keys);
        self.visual.run_until_parked();
    }

    /// What the strip told the window since this was last asked.
    fn said(&self) -> Vec<AnswerBarEvent> {
        self.events.take()
    }

    fn name_has_the_keyboard(&mut self) -> bool {
        let strip = self
            .workspace
            .read_with(&self.visual, |workspace, _| workspace.answer_bar());
        let input = strip.map(|strip| strip.read_with(&self.visual, |strip, _| strip.name_input().clone()));
        input.is_some_and(|input| {
            self.visual
                .update(|window, cx| input.read(cx).focus_handle(cx).is_focused(window))
        })
    }

    fn files_have_the_keyboard(&mut self) {
        self.workspace.update_in(&mut self.visual, Workspace::focus_files);
        self.visual.run_until_parked();
    }

    fn select(&mut self, name: &str) {
        let path = PathBuf::from(AT).join(name);
        self.visual
            .update(|_, cx| explorer::explorer(cx).update(cx, |e, cx| e.select_only(Some(&path), cx)));
        self.visual.run_until_parked();
    }
}

#[gpui_kit::test]
fn the_window_has_the_strip_in_place_of_the_tabs_the_dock_the_mark_and_settings(cx: &mut TestAppContext) {
    let mut rig = rig(cx, Wants::Save);
    rig.visual
        .update(|_, cx| crate::state::update(cx, |s| s.title_bar.mode_switch = true));
    rig.visual.run_until_parked();
    assert!(testing::has_id(&mut rig.visual, "answer-bar"));
    assert!(
        testing::has_id(&mut rig.visual, "asking"),
        "the program that asks, where the mark is"
    );
    for gone in [
        "dock",
        "glint-mark",
        "mode-switch",
        "sidebar-plugins",
        "sidebar-themes",
        "sidebar-settings",
    ] {
        assert!(!testing::has_id(&mut rig.visual, gone), "{gone} is left out");
    }
    // The program's title for its dialog.
    assert!(testing::has(&mut rig.visual, "Save"));
}

/// What it offers beside the dialog are words, and the window is gone before anyone learned which icon is which.
#[gpui_kit::test]
fn the_window_keeps_its_whole_sidebar_where_others_open_it_on_hover(cx: &mut TestAppContext) {
    let mut rig = rig(cx, Wants::Save);
    let before = testing::bounds_of(&mut rig.visual, "content");
    rig.visual
        .update(|_, cx| crate::state::update(cx, |s| s.rail.opens_on_hover = true));
    rig.visual.run_until_parked();
    assert_eq!(testing::bounds_of(&mut rig.visual, "content"), before);
}

#[gpui_kit::test]
fn the_keyboard_starts_in_the_name_box_and_alt_n_brings_it_back(cx: &mut TestAppContext) {
    let mut rig = rig(cx, Wants::Save);
    assert!(rig.name_has_the_keyboard());
    rig.files_have_the_keyboard();
    assert!(!rig.name_has_the_keyboard());
    rig.press("alt-n");
    assert!(rig.name_has_the_keyboard());
}

#[gpui_kit::test]
fn escape_over_the_files_cancels_the_dialog(cx: &mut TestAppContext) {
    let mut rig = rig(cx, Wants::Open { several: false });
    rig.select("notes.txt");
    rig.files_have_the_keyboard();
    rig.press("escape");
    // In a dialog Escape doesn't stop at the selection, as in Windows' dialog.
    assert_eq!(rig.said(), [AnswerBarEvent::Done(Done::Cancelled)]);
}

#[gpui_kit::test]
fn ctrl_w_closes_the_dialog_as_its_one_tab(cx: &mut TestAppContext) {
    let mut rig = rig(cx, Wants::Open { several: false });
    rig.files_have_the_keyboard();
    rig.press("ctrl-w");
    assert_eq!(rig.said(), [AnswerBarEvent::Done(Done::Cancelled)]);
    let tabs = rig
        .visual
        .update(|_, cx| explorer::explorer(cx).read(cx).tabs().count());
    assert_eq!(tabs, 1, "the tab stays as the window closes");
}

#[gpui_kit::test]
fn alt_and_the_underlined_letter_press_the_dialogs_button(cx: &mut TestAppContext) {
    let mut rig = rig(cx, Wants::Open { several: false });
    rig.dialog.then([Outcome::Closed]);
    rig.select("notes.txt");
    rig.files_have_the_keyboard();
    // "&Open": Alt+O, wherever the keyboard is.
    rig.press("alt-o");
    let given = Call::Give(Answer::Files(vec![PathBuf::from(AT).join("notes.txt")]));
    assert_eq!(rig.dialog.calls(), [given]);
}

/// "&Save" is Alt+S, as the key for the sidebar is in every other window.
#[gpui_kit::test]
fn the_key_for_the_sidebar_saves_in_a_dialogs_window_and_changes_no_sidebar(cx: &mut TestAppContext) {
    let mut rig = rig(cx, Wants::Save);
    rig.dialog.then([Outcome::Closed]);
    rig.select("report.txt");
    rig.press("alt-s");
    let calls = rig.dialog.calls();
    assert!(matches!(&calls[..], [Call::Give(Answer::Save(_))]), "{calls:?}");
    rig.files_have_the_keyboard();
    rig.visual.dispatch_action(actions::ToggleSidebar);
    rig.visual.run_until_parked();
    let opens_on_hover = rig
        .visual
        .update(|_, cx| crate::state::settings(cx).rail.opens_on_hover);
    assert!(!opens_on_hover);
}

#[gpui_kit::test]
fn the_tools_that_open_over_the_files_do_nothing_in_a_dialogs_window(cx: &mut TestAppContext) {
    let mut rig = rig(cx, Wants::Open { several: false });
    rig.files_have_the_keyboard();
    rig.visual.dispatch_action(actions::DiskUsage);
    rig.visual.run_until_parked();
    let shown = rig.visual.update(|_, cx| shown_in(0, cx));
    assert_eq!(shown, Some(Shown::List), "the files to choose from stay");
}
