//! What each way to end tells the dialog, and that it is told once. The dialog is made up.

use super::*;
use crate::explorer::fake::FakeDisk;
use crate::platform::file_dialog::testing::{Call, FakeDialog, asked_with};
use crate::testing;
use glint_model::file_dialog::Wants;
use gpui_kit::TestAppContext;
use std::path::PathBuf;
use std::sync::Arc;

const SIZE: Option<(u32, u32)> = Some((900, 600));

fn told(done: &Done, size: Option<(u32, u32)>) -> Vec<Call> {
    let dialog = FakeDialog::default();
    tell(&dialog, done, &[], size, true);
    dialog.calls()
}

fn closes() -> Call {
    Call::Say(Said::Closes {
        width: 900,
        height: 600,
        preview: true,
    })
}

#[test]
fn an_answered_dialog_has_its_folder_remembered() {
    let folder = PathBuf::from("C:\\a");
    let answered = Done::Answered {
        folder: Some(folder.clone()),
    };
    let remembered = Call::Say(Said::Answered {
        folder: Location::from_path(folder),
    });
    assert_eq!(told(&answered, SIZE), [remembered, closes()]);
    // A place that is no folder isn't remembered, and a window that has gone says no size.
    assert_eq!(told(&Done::Answered { folder: None }, None), []);
}

#[test]
fn a_cancelled_dialog_is_closed_and_a_left_one_shown_again() {
    assert_eq!(told(&Done::Cancelled, SIZE), [Call::Cancel, closes()]);
    assert_eq!(told(&Done::Left { always: false }, SIZE), [Call::Leave, closes()]);
    assert_eq!(
        told(&Done::Left { always: true }, SIZE),
        [Call::Leave, Call::Say(Said::LeaveProgram), closes()],
        "and the program keeps Windows' dialogs from now on"
    );
}

#[gpui_kit::test]
fn the_dialog_is_told_once_however_often_it_ends(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let dialog = Arc::new(FakeDialog::default());
    let disk = FakeDisk::new();
    cx.update(|cx| {
        testing::init(cx);
        explorer::init_with(cx, disk.source());
        file_dialog::answer(cx, asked_with(&dialog, Wants::Save));
        cx.set_global(Standing {
            stage: Stage::Up,
            shown: true,
            told: false,
            waits: Vec::new(),
            program: None,
        });
        finish(Done::Cancelled, cx);
        // The window's close button, and the dialog going, after it.
        finish(Done::Cancelled, cx);
        finish(Done::Left { always: true }, cx);
    });
    cx.run_until_parked();
    // No copy runs: it ends once the dialog was told.
    assert_eq!(dialog.calls(), [Call::Cancel]);
    let (stage, told) = cx.update(|cx| (stage(cx), cx.global::<Standing>().told));
    assert_eq!((stage, told), (Some(Stage::Over), true));
}
