use super::testing::{FakeDialog, asked_with};
use super::*;
use crate::platform::secondary::{as_secondary, window_on};
use crate::testing;
use glint_model::file_dialog::Wants;
use glint_model::store::{AppState, Session, SessionPane};
use gpui_kit::TestAppContext;
use std::sync::Arc;

#[test]
fn the_command_line_names_the_dialog_and_the_main_glint_and_reads_back() {
    let dialog = Hwnd::from_raw(0x4_0f2a);
    assert_eq!(parse(&command_line(dialog)), Ok(Some((dialog, std::process::id()))));
    // A handle is a number with a sign.
    let high = Hwnd::from_raw(-2);
    assert_eq!(
        parse(&command_line(high)).unwrap().map(|(dialog, _)| dialog),
        Some(high)
    );
    let args = |list: &[&str]| -> Vec<OsString> { list.iter().map(OsString::from).collect() };
    for other in [
        &[][..],
        &["C:\\Work"],
        &["--window", "C:\\Work", "--main", "4"],
        &["--tray"],
    ] {
        assert_eq!(parse(&args(other)), Ok(None), "{other:?}");
    }
    for wrong in [
        &["--file-dialog"][..],
        &["--file-dialog", "12"],
        &["--file-dialog", "a window", "--main", "4"],
        &["--file-dialog", "12", "--main", "4", "C:\\Work"],
    ] {
        assert!(parse(&args(wrong)).is_err(), "{wrong:?}");
    }
}

/// The saved state of a Glint with two tabs open, whose dialog for Paint was used in `D:\Scans`.
fn kept() -> AppState {
    let mut app = AppState {
        session: Some(Session {
            panes: vec![SessionPane {
                paths: vec![Location::parse("D:\\Work"), Location::parse("D:\\Photos")],
                active: 1,
                ..Default::default()
            }],
            ..Default::default()
        }),
        ..Default::default()
    };
    app.file_dialogs.used("paint.exe", &Location::parse("D:\\Scans"));
    app
}

#[gpui_kit::test]
fn the_window_opens_where_the_program_is_or_else_where_it_was(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let _secondary = as_secondary(window_on("C:\\"));
    cx.update(testing::init);
    cx.update(|cx| {
        persistence::init_with(cx, kept());
        assert!(!is_one(cx));
        let mut asked = asked_with(&Arc::new(FakeDialog::default()), Wants::Save);
        answer(cx, asked.clone());
        assert!(is_one(cx));
        assert_eq!(first_folder(cx), Some(Location::parse("C:\\a")));
        // Both lists are the main window's, whose tabs this one doesn't open.
        let offered = offered(cx);
        assert_eq!(
            offered.open,
            [Location::parse("D:\\Photos"), Location::parse("D:\\Work")]
        );
        assert_eq!(offered.used, [Location::parse("D:\\Scans")]);
        // A dialog that shows Home, say.
        asked.folder = None;
        answer(cx, asked.clone());
        assert_eq!(first_folder(cx), Some(Location::parse("D:\\Scans")));
        asked.program = Some("C:\\Apps\\Other.exe".into());
        answer(cx, asked);
        assert_eq!(first_folder(cx), Some(Location::parse("D:\\Photos")));
    });
}

#[gpui_kit::test]
fn the_main_glint_keeps_what_a_dialog_said(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    cx.update(testing::init);
    cx.update(|cx| persistence::init_with(cx, AppState::default()));
    cx.update(follow);
    let say = |cx: &mut TestAppContext, said: Said| {
        let app = cx.read(|cx| cx.global::<Core>().app.clone());
        app.emit(CoreEvent::FileDialog {
            program: "paint.exe".into(),
            said,
        });
        cx.run_until_parked();
    };
    let folder = Location::parse("D:\\Scans");
    say(cx, Said::Answered { folder: folder.clone() });
    say(
        cx,
        Said::Closes {
            width: 900,
            height: 600,
            preview: true,
        },
    );
    say(cx, Said::LeaveProgram);
    cx.read(|cx| {
        let memory = &persistence::app(cx).expect("a saved state").file_dialogs;
        assert_eq!(
            (memory.folders("paint.exe"), memory.size, memory.preview),
            (&[folder][..], Some((900, 600)), true)
        );
        assert_eq!(state::settings(cx).file_dialogs.left_to_windows, ["paint.exe"]);
    });
}
