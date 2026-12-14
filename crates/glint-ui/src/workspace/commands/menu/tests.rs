//! Tests of the window running the commands a person added to the menus. What a program is started with is tested where
//! it is started (`glint_core::shell`).

use super::*;
use crate::explorer::fake::{FakeDisk, file};
use crate::testing;
use glint_model::custom::CustomCommand;
use gpui_kit::{TestAppContext, VisualTestContext};

const NOTES: &str = "C:\\Work\\notes.txt";

/// A window whose person has one command, for a program that isn't on this PC.
fn open(cx: &mut TestAppContext) -> (VisualTestContext, Entity<Workspace>) {
    let disk = FakeDisk::new();
    disk.folder("C:\\Work", vec![file("C:\\Work", "notes.txt", 120, 0)]);
    cx.update(|cx| {
        testing::init(cx);
        explorer::init_with(cx, disk.source());
        state::update(cx, |settings| {
            settings.custom_commands = vec![CustomCommand {
                id: "cmd-1".into(),
                label: "Open in no such program".into(),
                program: "no-such-program-of-glint".into(),
                args: vec!["{path}".into()],
                ..CustomCommand::default()
            }];
        });
    });
    testing::open_window(cx, |window, cx| cx.new(|cx| Workspace::new(window, cx)))
}

/// Chooses the command `id` in a menu of the one file.
fn choose(id: &str, visual: &mut VisualTestContext, workspace: &Entity<Workspace>) {
    let event = MenuEvent::CustomCommand {
        id: id.into(),
        targets: Arc::new([Target {
            path: NOTES.into(),
            is_folder: false,
        }]),
    };
    visual.update(|window, cx| workspace.update(cx, |_, cx| Workspace::menu_command(&event, window, cx)));
}

#[gpui_kit::test]
fn a_command_that_cannot_run_is_told_once_core_says_so(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, workspace) = open(cx);
    choose("cmd-1", &mut visual, &workspace);
    assert_eq!(
        testing::notices(&mut visual),
        0,
        "core hasn't looked for the program yet"
    );
    testing::settle(&mut visual, "the failure is told", |visual| {
        testing::notices(visual) == 1
    });
}

#[gpui_kit::test]
fn a_command_taken_out_of_settings_while_its_menu_was_open_is_told_as_gone(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, workspace) = open(cx);
    visual.update(|_, cx| state::update(cx, |settings| settings.custom_commands.clear()));
    choose("cmd-1", &mut visual, &workspace);
    assert_eq!(testing::notices(&mut visual), 1);
}
