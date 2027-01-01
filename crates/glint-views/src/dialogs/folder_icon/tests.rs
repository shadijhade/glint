//! Tests of the dialog that gives a folder an icon of its own, over scratch folders.

use super::*;
use crate::platform::pickers::fake;
use crate::testing::{self, Host, Scratch, by_id, click, has, has_id, press, settle};
use gpui_kit::{TestAppContext, VisualTestContext};
use std::cell::Cell;
use std::fs;
use std::rc::Rc;

/// A window with the dialog for a new folder in `scratch`, which was looked at. Beside it is the folder, and how often it
/// was told that the folder looks another way.
fn opened(cx: &mut TestAppContext, scratch: &Scratch) -> (VisualTestContext, PathBuf, Rc<Cell<usize>>) {
    cx.update(testing::init);
    cx.executor().allow_parking();
    let folder = scratch.join("Trip");
    fs::create_dir(&folder).expect("the folder is made");
    let (mut visual, _) = testing::open_window(cx, |_, cx| cx.new(|_| Host));
    let told = Rc::new(Cell::new(0));
    again(&mut visual, &folder, &told);
    (visual, folder, told)
}

/// Opens the dialog for `folder`, and waits until that was looked at.
fn again(cx: &mut VisualTestContext, folder: &Path, told: &Rc<Cell<usize>>) {
    let (folder, told) = (folder.to_path_buf(), told.clone());
    cx.update(|window, cx| open(folder, window, cx, move |_, _| told.set(told.get() + 1)));
    settle(cx, "the folder was looked at", |cx| {
        has_id(cx, "folder-icon-file") && is_offered(cx, "folder-icon-file")
    });
}

/// Whether the button `id` can be pressed.
fn is_offered(cx: &mut VisualTestContext, id: &'static str) -> bool {
    by_id(cx, id).disabled() != Some(true)
}

/// Waits until the folder looks another way, for the `nth` time, and the dialog is gone.
fn is_done(cx: &mut VisualTestContext, told: &Rc<Cell<usize>>, nth: usize) {
    settle(cx, "the folder looks another way", |_| told.get() == nth);
    testing::settle_notifications(cx);
    assert!(!has_id(cx, "folder-icon-save"), "the dialog closes");
}

fn drawn(folder: &Path) -> Option<Drawn> {
    folder_icon::of(folder).and_then(|folder| folder.drawn())
}

/// What is in the folder, but for the `desktop.ini`.
fn icons_in(folder: &Path) -> Vec<String> {
    let entries = fs::read_dir(folder).expect("the folder is there");
    let names = entries.map(|entry| entry.expect("an item").file_name().into_string().expect("a text"));
    names.filter(|name| name != "desktop.ini").collect()
}

#[gpui_kit::test]
fn a_folder_gets_the_color_and_the_sign_that_were_chosen(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let scratch = Scratch::new("folder-icon-drawn");
    let (mut cx, folder, told) = opened(cx, &scratch);
    // One is offered from the start, and there is nothing to remove.
    assert!(is_offered(&mut cx, "folder-icon-save") && !is_offered(&mut cx, "folder-icon-remove"));
    click(&mut cx, ("folder-icon-ground", 3_usize));
    click(&mut cx, "folder-icon-sign-music");
    click(&mut cx, "folder-icon-save");
    is_done(&mut cx, &told, 1);
    let green = |sign: Option<&str>| Drawn {
        color: PALETTE[3],
        sign: sign.map(str::to_owned),
    };
    assert_eq!(drawn(&folder), Some(green(Some("music"))));
    assert_eq!(icons_in(&folder), [green(Some("music")).file_name()]);
    // The next time it begins with that, and to save it again would change nothing.
    again(&mut cx, &folder, &told);
    assert_eq!(by_id(&mut cx, "folder-icon-sign-music").checked(), Some(true));
    assert!(!is_offered(&mut cx, "folder-icon-save"));
    // Enter does what the button does. The file of the last one goes with it.
    click(&mut cx, "folder-icon-no-sign");
    press(&mut cx, "enter");
    is_done(&mut cx, &told, 2);
    assert_eq!(drawn(&folder), Some(green(None)));
    assert_eq!(icons_in(&folder), [green(None).file_name()]);
    // And it is a folder like every other one again.
    again(&mut cx, &folder, &told);
    click(&mut cx, "folder-icon-remove");
    is_done(&mut cx, &told, 3);
    assert_eq!(folder_icon::of(&folder), Some(Folder { icon: None }));
    assert_eq!(icons_in(&folder), Vec::<String>::new());
}

#[gpui_kit::test]
fn an_icon_can_come_from_a_file_and_cancelling_changes_nothing(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let scratch = Scratch::new("folder-icon-file");
    let (mut cx, folder, told) = opened(cx, &scratch);
    let own = folder.join("own, blue.ico");
    fake::answer_with(vec![Ok(Vec::new()), Ok(vec![format!("{},0", own.display())])]);
    click(&mut cx, "folder-icon-file");
    cx.run_until_parked();
    assert_eq!(folder_icon::of(&folder), Some(Folder { icon: None }));
    assert!(has_id(&mut cx, "folder-icon-save"), "the dialog stays");
    // One in the folder is named from there.
    click(&mut cx, "folder-icon-file");
    is_done(&mut cx, &told, 1);
    let icon = Place {
        file: "own, blue.ico".into(),
        index: 0,
    };
    assert_eq!(folder_icon::of(&folder), Some(Folder { icon: Some(icon) }));
    // It can be removed, and Escape leaves everything as it is.
    again(&mut cx, &folder, &told);
    assert!(is_offered(&mut cx, "folder-icon-remove"));
    press(&mut cx, "escape");
    testing::settle_notifications(&mut cx);
    assert!(!has_id(&mut cx, "folder-icon-save"));
    assert_eq!(told.get(), 1);
}

#[gpui_kit::test]
fn a_folder_that_windows_names_itself_keeps_its_icon(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    cx.update(testing::init);
    cx.executor().allow_parking();
    let scratch = Scratch::new("folder-icon-windows");
    let folder = scratch.join("Music");
    fs::create_dir(&folder).expect("the folder is made");
    let ini = "[.ShellClassInfo]\r\nLocalizedResourceName=@%SystemRoot%\\system32\\windows.storage.dll,-21790\r\n";
    fs::write(folder.join("desktop.ini"), ini).expect("the file is written");
    let (mut cx, _) = testing::open_window(cx, |_, cx| cx.new(|_| Host));
    cx.update(|window, cx| open(folder, window, cx, |_, _| {}));
    settle(&mut cx, "it is said", |cx| {
        has(cx, "This folder can't have an icon of its own.")
    });
    for button in ["folder-icon-save", "folder-icon-file", "folder-icon-remove"] {
        assert!(!is_offered(&mut cx, button), "{button}");
    }
}
