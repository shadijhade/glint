//! Convert to UTF-8.

use super::super::convert::{Convert, ConvertError, can_convert_to_utf8, failure_title, init_convert_with};
use super::{RECYCLED, marked, old_arabic_read, preview, settle};
use crate::components::preview::sources::fake;
use crate::components::preview::text::convert_to_utf8;
use crate::dialogs::action_run::CoreError;
use crate::explorer::UndoWhat;
use crate::kit::prelude::*;
use crate::testing::{self, Host, entry_of, read_of};
use glint_core::actions::Report;
use glint_model::entries::attr;
use glint_model::format::plural;
use gpui_kit::test::TestWindowExt;
use gpui_kit::{TestAppContext, VisualTestContext};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

#[test]
fn convert_to_utf8_is_for_files_on_disk_that_are_not_utf8() {
    // Read as an old encoding, on disk: offered.
    let on_disk = entry_of("C:\\old\\a.txt");
    assert!(can_convert_to_utf8(&on_disk, Some("windows-1256")));
    assert!(can_convert_to_utf8(&on_disk, Some("UTF-16LE")));
    // Plain UTF-8 (no encoding noted, or named as such in any case): nothing to convert.
    assert!(!can_convert_to_utf8(&on_disk, None));
    assert!(!can_convert_to_utf8(&on_disk, Some("UTF-8")));
    assert!(!can_convert_to_utf8(&on_disk, Some("utf-8")));
    // A file in an archive, the Recycle Bin or a closed folder is read, never rewritten where it is.
    let inside = marked("C:\\old\\bundle.zip\\a.txt", attr::IN_ARCHIVE);
    assert!(!can_convert_to_utf8(&inside, Some("windows-1256")));
    assert!(!can_convert_to_utf8(
        &marked(RECYCLED, attr::RECYCLED),
        Some("windows-1256")
    ));
    let closed = marked("C:\\Users\\Other\\a.txt", attr::CLOSED);
    assert!(!can_convert_to_utf8(&closed, Some("windows-1256")));
}

/// What a fake conversion was asked: the files, and the encoding.
type Asked = Arc<Mutex<Vec<(String, Option<String>)>>>;

/// A conversion that answers `report` and remembers what it was asked.
fn fake_convert(cx: &mut VisualTestContext, report: Report) -> Asked {
    let asked: Asked = Arc::new(Mutex::new(Vec::new()));
    let log = asked.clone();
    let convert: Convert = Arc::new(move |files, encoding| {
        if let Ok(mut log) = log.lock() {
            log.push((files.join("|"), encoding));
        }
        let report = report.clone();
        Box::pin(async move { Ok(report) })
    });
    cx.update(|_, cx| init_convert_with(cx, convert));
    asked
}

fn made(path: &str) -> Report {
    Report {
        made: vec![path.to_string()],
        recycled: vec![glint_core::actions::Recycled {
            path: path.to_string(),
            bin: "C:\\$Recycle.Bin\\S-1\\$R1.txt".to_string(),
        }],
        ..Default::default()
    }
}

/// The explorer Ctrl+Z reaches, on a fake disk.
fn with_explorer(cx: &mut VisualTestContext) -> Entity<crate::explorer::Explorer> {
    let disk = crate::explorer::fake::FakeDisk::new();
    disk.folder("C:\\", Vec::new());
    let source = disk.source();
    cx.update(|_, cx| {
        crate::explorer::init_with(cx, source);
        crate::explorer::explorer(cx)
    })
}

fn next_undo(cx: &VisualTestContext, explorer: &Entity<crate::explorer::Explorer>) -> Option<UndoWhat> {
    explorer.read_with(cx, |e, _| e.next_undo().map(|(_, what)| what.clone()))
}

#[gpui_kit::test]
fn converting_asks_core_for_the_file_as_read_offers_undo_and_reads_it_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let (view, mut visual) = preview(cx, "C:\\old\\a.txt", old_arabic_read());
    let explorer = with_explorer(&mut visual);
    let convert_asked = fake_convert(&mut visual, made("C:\\old\\a.txt"));
    let read_asked = visual.update(|_, cx| fake::texts(cx, || Ok(read_of("مرحبا"))));

    visual.update(|window, cx| view.update(cx, |v, cx| v.convert(window, cx)));
    settle(&mut visual, |_| !read_asked.borrow().is_empty());

    // Core was asked for that one file, read as the encoding on screen.
    assert_eq!(
        convert_asked.lock().ok().map(|a| a.clone()),
        Some(vec![("C:\\old\\a.txt".to_string(), Some("windows-1256".to_string()))])
    );
    // Ctrl+Z (and the notification's Undo) take it back.
    assert_eq!(next_undo(&visual, &explorer), Some(UndoWhat::ConvertToUtf8(1)));
    // The file is read again as detected, not as the old encoding.
    assert_eq!(*read_asked.borrow(), [(PathBuf::from("C:\\old\\a.txt"), None)]);
    // The notification offers Undo.
    let offered = visual.update(|window, cx| {
        window.render_frame(cx);
        window.try_find("action-undo").is_some()
    });
    assert!(offered, "the notification has an Undo button");
}

#[gpui_kit::test]
fn several_files_are_one_undo_step_and_a_failure_is_not_one(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    cx.update(testing::init);
    let (mut visual, _view) = testing::open_window(cx, |_, cx| cx.new(|_| Host));
    let explorer = with_explorer(&mut visual);
    let mut two = made("C:\\old\\a.txt");
    two.made.push("C:\\old\\b.txt".to_string());
    two.recycled.push(glint_core::actions::Recycled {
        path: "C:\\old\\b.txt".to_string(),
        bin: "C:\\$Recycle.Bin\\S-1\\$R2.txt".to_string(),
    });
    let asked = fake_convert(&mut visual, two);
    let task = visual
        .update(|window, cx| convert_to_utf8(vec!["C:\\old\\a.txt".into(), "C:\\old\\b.txt".into()], None, window, cx));
    let done = visual.foreground_executor().block_test(task);
    visual.run_until_parked();
    assert!(done);
    // As detected (no encoding), both files in one call, one step.
    assert_eq!(
        asked.lock().ok().map(|a| a.clone()),
        Some(vec![("C:\\old\\a.txt|C:\\old\\b.txt".to_string(), None)])
    );
    assert_eq!(next_undo(&visual, &explorer), Some(UndoWhat::ConvertToUtf8(2)));

    // A file core couldn't convert makes nothing to undo, and the task says so.
    let failed = Report {
        failed: vec![("C:\\old\\c.txt".to_string(), "It's UTF-8 already".to_string())],
        ..Default::default()
    };
    fake_convert(&mut visual, failed);
    let task = visual.update(|window, cx| convert_to_utf8(vec!["C:\\old\\c.txt".into()], None, window, cx));
    assert!(!visual.foreground_executor().block_test(task));
    visual.run_until_parked();
    assert_eq!(
        next_undo(&visual, &explorer),
        Some(UndoWhat::ConvertToUtf8(2)),
        "nothing new to undo"
    );
}

/// A conversion whose marks couldn't be kept is still a conversion: the marks get a notice of their own, not
/// "not converted".
#[gpui_kit::test]
fn a_conversion_that_couldnt_keep_the_marks_says_so_apart_from_a_failure(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    cx.update(testing::init);
    let (mut visual, _view) = testing::open_window(cx, |_, cx| cx.new(|_| Host));
    with_explorer(&mut visual);
    let mut report = made("C:\\old\\a.txt");
    report
        .failed
        .push(("C:\\old\\b.txt".to_string(), "It's UTF-8 already".to_string()));
    report.marks_left.push((
        "C:\\old\\a.txt".to_string(),
        "Couldn't keep the marks on this PC".to_string(),
    ));
    fake_convert(&mut visual, report);
    let task = visual.update(|window, cx| convert_to_utf8(vec!["C:\\old\\a.txt".into()], None, window, cx));
    assert!(visual.foreground_executor().block_test(task));
    visual.run_until_parked();
    // The conversion with its Undo, the failure, and the marks: three notices.
    assert_eq!(visual.update(|window, cx| window.notifications(cx).len()), 3);
}

/// When some files were converted and others weren't, the title counts the others in the forms the interface's
/// language has for a count, such as Arabic's for two.
#[test]
fn what_wasnt_converted_is_counted_in_the_languages_own_forms() {
    use glint_model::i18n::{Language, speaking};
    let _guard = testing::lock();
    assert_eq!(failure_title(1, 1), "1 file not converted");
    assert_eq!(failure_title(0, 3), "Couldn't convert it to UTF-8");
    let (said, two) = speaking(Language::Ar, || (failure_title(1, 2), plural(2, "file")));
    assert!(said.contains(&two), "{said}");
}

#[gpui_kit::test]
fn a_conversion_with_no_window_to_own_it_says_why_and_makes_nothing(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    cx.update(testing::init);
    let (mut visual, _view) = testing::open_window(cx, |_, cx| cx.new(|_| Host));
    let convert: Convert = Arc::new(|_, _| Box::pin(async { Err(ConvertError::Unavailable(CoreError::NoWindow)) }));
    visual.update(|_, cx| init_convert_with(cx, convert));
    let task = visual.update(|window, cx| convert_to_utf8(vec!["C:\\old\\a.txt".into()], None, window, cx));
    assert!(!visual.foreground_executor().block_test(task));
    visual.run_until_parked();
    assert_eq!(visual.update(|window, cx| window.notifications(cx).len()), 1);
}
