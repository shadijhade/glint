//! Headless tests of what goes into a zip or a 7z that is there already (`into_archive.rs`), and of the originals that
//! an archive takes the place of. They run on the fake disk of the archive actions' tests.

use super::archive_tests::{ARCHIVE, Harness, harness};
use super::fake::*;
use super::*;
use crate::platform::dragdrop::DropPlace;
use crate::testing;
use gpui_kit::TestAppContext;
use std::path::{Path, PathBuf};

/// A folder in the archive.
const DOCS: &str = "C:\\a\\أرشيف.zip\\docs";
const ONE: &str = "C:\\a\\one.txt";
const TWO: &str = "C:\\a\\two.txt";
const REPORT: &str = "C:\\a\\تقرير.pdf";

fn paths(of: &[&str]) -> Vec<PathBuf> {
    of.iter().map(PathBuf::from).collect()
}

/// What glint-core is asked for, to add the files `of` to `folder` of the archive.
fn request(of: &[&str], folder: &str, check: bool) -> AddRequest {
    AddRequest {
        paths: paths(of),
        archive: ARCHIVE.into(),
        folder: folder.into(),
        check,
    }
}

impl Harness {
    fn drop_on(&self, cx: &mut TestAppContext, files: &[&str], dest: &str, action: DropAction) {
        self.task(cx, |_, cx| {
            Explorer::drop_files(paths(files), Path::new(dest), action, cx)
        });
    }

    /// Everything that was asked to be added to an archive.
    fn added(&self) -> Vec<AddRequest> {
        self.disk.additions().into_iter().map(|(request, _)| request).collect()
    }

    /// What was said but for how far the work was.
    fn told(&self) -> Vec<ArchiveNotice> {
        let ends = |notice: &ArchiveNotice| matches!(notice, ArchiveNotice::Ended { .. });
        self.said().into_iter().filter(|notice| !ends(notice)).collect()
    }

    /// Two panes: the left on `C:\a` with the keyboard, the right on `folder`.
    fn beside(&self, cx: &mut TestAppContext, folder: &str) {
        if self.read(cx, |e| !e.is_dual()) {
            self.two_panes(cx);
        }
        assert!(self.go(cx, "C:\\a"));
        self.run(cx, |e, cx| e.focus_pane(1, cx));
        assert!(self.go(cx, folder));
        self.run(cx, |e, cx| e.focus_pane(0, cx));
    }

    fn other_selected(&self, cx: &TestAppContext) -> Vec<PathBuf> {
        self.read(cx, |e| {
            let other = e.pane_tab(1).expect("right pane");
            other.selection.iter().map(Path::to_path_buf).collect()
        })
    }
}

fn set_archives(cx: &mut TestAppContext, change: impl FnOnce(&mut glint_model::store::ArchiveSettings)) {
    cx.update(|cx| crate::state::update(cx, |s| change(&mut s.archives)));
}

#[gpui_kit::test]
fn files_dropped_on_an_archive_are_added_at_its_top_and_it_is_selected(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, "C:\\a"));
    let before = h.names(cx);
    h.drop_on(cx, &[ONE, "C:\\a\\sub"], ARCHIVE, DropAction::Copy);

    let lane = "tab1.1".to_owned();
    assert_eq!(
        h.disk.additions(),
        [(request(&[ONE, "C:\\a\\sub"], "", false), lane)],
        "a job works in a lane of its own beside the tab's"
    );
    assert_eq!(h.disk.archive_names(ARCHIVE), ["readme.txt", "one.txt", "sub"]);
    assert_eq!(h.names(cx), before, "no archive is made beside it");
    assert_eq!(h.selected(cx), [ARCHIVE]);
    assert_eq!(h.read(cx, |e| e.active_tab().and_then(|t| t.renaming.clone())), None);
    assert_eq!(h.told(), []);
    assert!(h.next_undo(cx).is_none(), "the archive was rewritten in place");
    assert_eq!(h.disk.ops(), [], "the originals are left alone");
}

#[gpui_kit::test]
fn a_taken_name_is_numbered_what_is_left_out_is_told_and_so_is_an_archive_that_is_not_shown(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    h.disk.archive_contents(ARCHIVE, &[("one.txt", 5)]);
    h.disk.skip_in_archive(TWO, "Access is denied");
    assert!(h.go(cx, "C:\\b"));
    h.drop_on(cx, &[ONE, TWO], ARCHIVE, DropAction::Copy);

    assert_eq!(h.disk.archive_names(ARCHIVE), ["one.txt", "one (2).txt"]);
    assert_eq!(
        h.told(),
        [
            ArchiveNotice::Skipped {
                count: 1,
                names: vec!["two.txt".into()],
                more: 0,
                reason: "Access is denied".into(),
                verb: SkippedVerb::Added,
            },
            ArchiveNotice::Added {
                what: Subject::Many(2),
                archive: ARCHIVE.into(),
            }
        ]
    );
    assert_eq!(h.names(cx), ["b1.txt"], "the folder on screen is left alone");
}

#[gpui_kit::test]
fn an_add_that_fails_says_why_and_one_that_is_stopped_nothing(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, "C:\\a"));
    let why = "Files can't be added to a password-protected archive";
    h.disk.fail_archive_next(why);
    h.drop_on(cx, &[ONE], ARCHIVE, DropAction::Move);
    let failed = ArchiveNotice::Failed {
        what: ArchiveFailure::AddTo {
            what: Subject::One("one.txt".into()),
            archive: "أرشيف.zip".into(),
        },
        message: why.into(),
    };
    assert_eq!(h.told(), [failed]);

    h.disk.stop_archive_next();
    h.drop_on(cx, &[ONE], ARCHIVE, DropAction::Move);
    // Nothing to add does nothing.
    h.drop_on(cx, &[], ARCHIVE, DropAction::Move);
    assert_eq!(h.told().len(), 1);
    assert_eq!(h.added(), []);
    assert_eq!(h.disk.ops(), [], "what isn't in the archive isn't deleted");
    assert_eq!(h.disk.archive_names(ARCHIVE), ["readme.txt"]);
}

/// Issue #148.
#[gpui_kit::test]
fn files_go_into_the_folder_that_an_open_archive_shows_and_are_selected_there(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    h.disk.folder("C:\\c", vec![file("C:\\c", "deep.md", 3, 1)]);
    assert!(h.go(cx, DOCS));
    h.drop_on(cx, &["C:\\b\\b1.txt"], DOCS, DropAction::Copy);
    assert_eq!(h.added(), [request(&["C:\\b\\b1.txt"], "docs", false)]);
    assert_eq!(h.names(cx), ["b1.txt", "deep.md"]);
    assert_eq!(h.selected(cx), [format!("{DOCS}\\b1.txt")]);
    // One whose name is taken is found under the one it got.
    h.drop_on(cx, &["C:\\c\\deep.md"], DOCS, DropAction::Copy);
    assert_eq!(h.selected(cx), [format!("{DOCS}\\deep (2).md")]);
    assert_eq!(h.told(), [], "they are there to be seen");

    // On a folder in the archive, which shows them once it is opened.
    assert!(h.go(cx, ARCHIVE));
    h.drop_on(cx, &[ONE], DOCS, DropAction::Copy);
    assert_eq!(h.added().last(), Some(&request(&[ONE], "docs", false)));
    let added = ArchiveNotice::Added {
        what: Subject::One("one.txt".into()),
        archive: ARCHIVE.into(),
    };
    assert_eq!(h.told(), [added]);
    assert!(h.disk.exists(&format!("{DOCS}\\one.txt")));
}

/// Issue #148.
#[gpui_kit::test]
fn a_cut_pasted_into_an_archive_goes_to_the_recycle_bin_and_undo_brings_it_back(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, ARCHIVE));
    h.disk.set_clipboard(&[ONE], ClipboardMode::Copy);
    h.task(cx, |e, cx| e.paste(None, cx));
    assert_eq!(h.added(), [request(&[ONE], "", false)]);
    assert_eq!(h.selected(cx), [format!("{ARCHIVE}\\one.txt")]);
    assert_eq!(h.disk.ops(), [], "a copy leaves the originals");
    assert!(h.disk.clipboard().is_some());

    h.disk.set_clipboard(&[TWO, REPORT], ClipboardMode::Cut);
    h.task(cx, |e, cx| e.paste(None, cx));
    assert_eq!(h.added().last(), Some(&request(&[TWO, REPORT], "", true)));
    assert_eq!(
        h.disk.ops(),
        [FileOp::Delete {
            paths: paths(&[TWO, REPORT]),
            how: Deleting::ToRecycleBinAlone,
            confirm: Confirmation::Skip,
        }]
    );
    assert!(h.disk.clipboard().is_none(), "what was cut is there once");
    let (id, what) = h.next_undo(cx).expect("the originals can come back");
    assert_eq!(what, UndoWhat::Delete(2));
    assert_eq!(
        h.told(),
        [ArchiveNotice::Moved {
            what: Subject::Many(2),
            archive: ARCHIVE.into(),
            undo: Some(id),
        }]
    );
    h.task(cx, |e, cx| e.undo(Some(id), cx));
    assert!(h.disk.exists(TWO) && h.disk.exists(REPORT));
    assert!(h.disk.exists(&format!("{ARCHIVE}\\two.txt")), "the archive keeps them");
}

/// Issue #148.
#[gpui_kit::test]
fn only_what_the_archive_holds_whole_is_deleted_and_the_rest_is_told(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, "C:\\a"));
    h.disk.change_while_packed(TWO);
    h.disk.skip_in_archive(REPORT, "Access is denied");
    h.drop_on(cx, &[ONE, TWO, REPORT], ARCHIVE, DropAction::Move);
    assert!(!h.disk.exists(ONE) && h.disk.exists(TWO) && h.disk.exists(REPORT));
    assert!(matches!(
        &h.told()[..],
        [
            ArchiveNotice::Skipped { count: 1, .. },
            ArchiveNotice::Moved { what: Subject::One(moved), undo: Some(_), .. },
            ArchiveNotice::Stayed { what: Subject::Many(2), .. },
        ] if moved == "one.txt"
    ));

    // One that can't be deleted is in the archive, and stays: Windows says why.
    let before = (h.told().len(), h.next_undo(cx));
    h.disk.set_in_use("C:\\b\\b1.txt");
    h.drop_on(cx, &["C:\\b\\b1.txt"], ARCHIVE, DropAction::Move);
    assert!(h.disk.exists("C:\\b\\b1.txt"));
    assert_eq!((h.told().len(), h.next_undo(cx)), before, "nothing was moved");
    h.disk.fail_next("The disk is write-protected");
    h.drop_on(cx, &["C:\\a\\disc.iso"], ARCHIVE, DropAction::Move);
    assert!(matches!(
        h.operations().last(),
        Some(OpNotice::Failed { what: Failing::DeleteItems { count: 1 }, message })
            if message.contains("write-protected")
    ));
    assert_eq!(h.read(cx, Explorer::busy_count), 0);
}

/// Issue #148.
#[gpui_kit::test]
fn files_are_copied_and_moved_into_the_archive_in_the_other_pane(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    h.beside(cx, DOCS);
    h.task(cx, |e, cx| e.copy_to_other_pane(JobKind::Copy, Some(paths(&[ONE])), cx));
    assert_eq!(h.other_selected(cx), paths(&[&format!("{DOCS}\\one.txt")]));
    h.task(cx, |e, cx| e.copy_to_other_pane(JobKind::Move, Some(paths(&[TWO])), cx));
    assert_eq!(
        h.added(),
        [request(&[ONE], "docs", false), request(&[TWO], "docs", true)]
    );
    assert!(h.disk.exists(ONE) && !h.disk.exists(TWO));
    assert!(!h.names(cx).contains(&"two.txt".to_owned()));
    assert_eq!(h.other_selected(cx), paths(&[&format!("{DOCS}\\two.txt")]));
    assert_eq!(h.read(cx, Explorer::active_pane), 0, "the keyboard stays where it was");

    // What is in the archive goes to another folder of it, and not to the one that it is in.
    assert!(h.go(cx, ARCHIVE));
    let inner = format!("{ARCHIVE}\\inner.txt");
    h.task(cx, |e, cx| {
        e.copy_to_other_pane(JobKind::Copy, Some(paths(&[&inner])), cx)
    });
    let job = h.archive_job().expect("the job");
    h.task(cx, |_, cx| Explorer::run_archive_job(job, cx));
    assert_eq!(h.other_selected(cx), paths(&[&format!("{DOCS}\\inner.txt")]));
    assert_eq!(h.disk.unstaged().len(), 1, "nothing is left of the way it took");
    assert!(h.go(cx, DOCS));
    h.task(cx, |e, cx| {
        e.copy_to_other_pane(JobKind::Copy, Some(paths(&[&format!("{DOCS}\\deep.md")])), cx)
    });
    assert!(matches!(
        h.operations().last(),
        Some(OpNotice::OtherPane(OtherPane::Same))
    ));
}

#[gpui_kit::test]
fn an_archive_that_takes_no_files_says_so(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    let (rar, nested) = ("C:\\a\\old.rar", "C:\\a\\أرشيف.zip\\in.zip");
    h.disk.archive_folder(rar, rar, vec![folder(rar, "docs")]);
    h.disk.archive_folder(nested, ARCHIVE, vec![folder(nested, "docs")]);
    h.disk.set_clipboard(&[ONE], ClipboardMode::Copy);
    for (nth, archive) in [rar, nested].into_iter().enumerate() {
        h.beside(cx, archive);
        h.task(cx, |e, cx| e.copy_to_other_pane(JobKind::Copy, Some(paths(&[ONE])), cx));
        assert!(matches!(
            h.operations().last(),
            Some(OpNotice::OtherPane(OtherPane::ReadOnly))
        ));
        assert!(h.go(cx, archive));
        h.task(cx, |e, cx| e.paste(None, cx));
        h.task(cx, |e, cx| e.paste_queued(None, cx));
        assert_eq!(h.notices(), vec![Notice::ReadOnly; 2 * (nth + 1)], "{archive}");
        for place in [archive.to_owned(), format!("{archive}\\docs")] {
            let place = Path::new(&place);
            assert!(!h.read(cx, |e| e.takes_files(place) || e.adds_to_archive(place)));
        }
    }
    assert_eq!(h.added(), []);

    // In one that takes files, nothing else can be made: no link, and no file of a picture or text on the clipboard.
    assert!(h.go(cx, ARCHIVE));
    h.task(cx, |e, cx| e.paste_as_links(None, cx));
    assert_eq!(h.notices().len(), 5);
    h.disk.set_clipboard(&[] as &[&str], ClipboardMode::Copy);
    h.disk.set_paste_file(Some("Picture.png"));
    h.task(cx, |e, cx| e.paste(None, cx));
    assert_eq!(h.operations().last(), Some(&OpNotice::NoFilesOnClipboard));
    assert_eq!(h.added(), []);
    assert_eq!(h.disk.linked(), []);
}

#[gpui_kit::test]
fn a_folder_called_like_an_archive_is_a_folder_like_any_other(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    let (site, lib) = ("C:\\w\\site.zip", "C:\\w\\app.jar\\lib");
    h.disk
        .folder("C:\\w", vec![folder("C:\\w", "site.zip"), folder("C:\\w", "app.jar")]);
    h.disk.folder(site, vec![]);
    h.disk.folder("C:\\w\\app.jar", vec![folder("C:\\w\\app.jar", "lib")]);
    h.disk.folder(lib, vec![]);
    // No tab tells what it is: the disk does.
    assert!(h.go(cx, "C:\\a"));
    h.drop_on(cx, &[ONE], site, DropAction::Copy);
    h.drop_on(cx, &[TWO], lib, DropAction::Move);
    assert!(h.disk.exists("C:\\w\\site.zip\\one.txt") && h.disk.exists("C:\\w\\app.jar\\lib\\two.txt"));

    let place = |h: &Harness, cx: &mut TestAppContext, path: &str| {
        let is_folder = h.read(cx, |e| {
            e.takes_files(Path::new(path)) && !e.adds_to_archive(Path::new(path))
        });
        let place = h.run(cx, |e, cx| e.drop_place(Path::new(path), cx));
        is_folder && matches!(place, DropPlace::Folder { .. })
    };
    for (shown, asked) in [
        ("C:\\w", site),
        (site, site),
        ("C:\\w\\app.jar", lib),
        (lib, lib),
        (lib, "C:\\w\\app.jar"),
    ] {
        assert!(h.go(cx, shown));
        assert!(place(&h, cx, asked), "{asked} seen from {shown}");
    }
    h.disk.set_clipboard(&[REPORT], ClipboardMode::Copy);
    h.task(cx, |e, cx| e.paste(None, cx));
    assert!(h.disk.exists("C:\\w\\app.jar\\lib\\تقرير.pdf"));
    assert_eq!((h.added(), h.notices()), (vec![], vec![]));
}

#[gpui_kit::test]
fn a_place_tells_a_drop_what_becomes_of_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    let place = |cx: &mut TestAppContext, path: &str| h.run(cx, |e, cx| e.drop_place(Path::new(path), cx));
    assert_eq!(place(cx, ARCHIVE), DropPlace::Archive { moves: false });
    set_archives(cx, |archives| archives.deletes_originals = true);
    for shown in ["C:\\b", "C:\\a", ARCHIVE, DOCS] {
        assert!(h.go(cx, shown));
        for archive in [ARCHIVE, DOCS] {
            assert_eq!(place(cx, archive), DropPlace::Archive { moves: true }, "from {shown}");
        }
        assert_eq!(place(cx, "C:\\b"), DropPlace::Folder { drive: "C:".into() });
    }
}

#[gpui_kit::test]
fn what_is_dragged_out_of_an_archive_does_not_go_back_where_it_came_from(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, ARCHIVE));
    let dragged = [format!("{ARCHIVE}\\inner.txt"), format!("{ARCHIVE}\\ملف.txt")].to_vec();
    let copies = h.task(cx, |e, cx| e.drag_from_archive(dragged, cx)).expect("extracted");
    let copies: Vec<&str> = copies.iter().map(String::as_str).collect();
    let takes =
        |cx: &TestAppContext, files: &[&str], dest: &str| h.read(cx, |e| e.takes_drop(&paths(files), Path::new(dest)));
    assert!(!takes(cx, &copies, ARCHIVE));
    h.drop_on(cx, &copies, ARCHIVE, DropAction::Copy);
    assert_eq!(h.added(), []);
    // Windows may spell the folders above a file in another way.
    let spelled: Vec<String> = copies
        .iter()
        .map(|copy| copy.replacen("C:\\", "C:\\SHADI~1\\", 1))
        .collect();
    let spelled: Vec<&str> = spelled.iter().map(String::as_str).collect();
    assert_ne!(spelled, copies);
    assert!(!takes(cx, &spelled, ARCHIVE));

    // Another folder of the archive takes a copy, and this one takes other files.
    assert!(takes(cx, &copies, DOCS) && takes(cx, &[ONE], ARCHIVE));
    h.drop_on(cx, &copies, DOCS, DropAction::Copy);
    assert_eq!(h.added(), [request(&copies, "docs", false)]);
}

#[gpui_kit::test]
fn the_basket_and_the_copy_queue_give_an_archive_its_files(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    cx.update(|cx| crate::state::update(cx, |s| s.file_ops.copy_queue = true));
    h.run(cx, |e, cx| {
        e.add_to_basket(vec![ONE.into(), TWO.into(), "C:\\b\\b1.txt".into()], cx);
    });
    assert!(h.go(cx, ARCHIVE));
    h.task(cx, |e, cx| e.basket_to_here(JobKind::Copy, cx));
    let all = [ONE, TWO, "C:\\b\\b1.txt"];
    assert_eq!(h.added(), [request(&all, "", false)]);
    assert_eq!(h.read(cx, |e| e.basket().len()), 3, "a copy keeps the basket");
    // What the archive doesn't hold whole stays, in the basket too.
    h.disk.change_while_packed(TWO);
    h.task(cx, |e, cx| e.basket_to_here(JobKind::Move, cx));
    assert_eq!(h.read(cx, |e| e.basket().to_vec()), [TWO]);

    h.disk.set_clipboard(&[TWO], ClipboardMode::Copy);
    h.task(cx, |e, cx| e.paste_queued(None, cx));
    h.task(cx, |e, cx| e.paste(None, cx));
    h.drop_on(cx, &[TWO], ARCHIVE, DropAction::Copy);
    assert_eq!(h.added()[2..], vec![request(&[TWO], "", false); 3]);
    assert_eq!(h.disk.queued(), [], "the queue knows of folders only");
}

#[gpui_kit::test]
fn files_that_have_no_path_are_fetched_and_added(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, DOCS));
    h.disk.promise_files(&["mail.pdf"]);
    h.task(cx, |e, cx| e.paste(None, cx));
    h.drop_on(cx, &["mail.pdf"], DOCS, DropAction::Fetch);
    assert_eq!(h.names(cx), ["deep.md", "mail (2).pdf", "mail.pdf"]);
    assert_eq!(h.selected(cx), [format!("{DOCS}\\mail (2).pdf")]);
    assert_eq!(h.disk.unstaged().len(), 2, "nothing is left of the way they took");
    assert!(h.added().iter().all(|request| !request.check));
}

/// Issue #148.
#[gpui_kit::test]
fn compress_deletes_the_originals_where_settings_say_so_and_undo_brings_them_back(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    set_archives(cx, |archives| archives.deletes_originals = true);
    assert!(h.go(cx, "C:\\a"));
    h.disk.change_while_packed(TWO);
    h.task(cx, |e, cx| {
        e.compress(vec![ONE.into(), TWO.into()], CompressFormat::Zip, None, cx)
    });
    assert!(h.disk.compressions()[0].0.check);
    let zip = PathBuf::from("C:\\a\\one.zip");
    assert!(!h.disk.exists(ONE) && h.disk.exists(TWO) && h.disk.exists("C:\\a\\one.zip"));
    assert_eq!(h.selected(cx), ["C:\\a\\one.zip"]);
    assert_eq!(
        h.read(cx, |e| e.active_tab().and_then(|t| t.renaming.clone())),
        Some(zip.clone())
    );
    let (id, what) = h.next_undo(cx).expect("the original can come back");
    assert_eq!(what, UndoWhat::Delete(1));
    assert_eq!(
        h.told(),
        [
            ArchiveNotice::Moved {
                what: Subject::One("one.txt".into()),
                archive: zip.clone(),
                undo: Some(id),
            },
            ArchiveNotice::Stayed {
                what: Subject::One("two.txt".into()),
                archive: zip,
            }
        ]
    );
    // The original first, whatever the archive is called by then, and then the archive.
    h.task(cx, |e, cx| e.undo(None, cx));
    assert!(h.disk.exists(ONE) && h.disk.exists("C:\\a\\one.zip"));
    h.task(cx, |e, cx| e.undo(None, cx));
    assert!(!h.disk.exists("C:\\a\\one.zip"));
    assert_eq!(h.disk.bin_names(), ["one.zip"]);
}

/// Issue #148.
#[gpui_kit::test]
fn compress_makes_the_archive_in_the_other_pane_where_settings_say_so(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    set_archives(cx, |archives| archives.in_other_pane = true);
    let compress = |cx: &mut TestAppContext, item: &str| {
        let made = h.disk.compressions().len();
        h.task(cx, |e, cx| e.compress(vec![item.into()], CompressFormat::Zip, None, cx));
        h.disk.compressions()[made].0.folder.clone()
    };
    h.two_panes(cx);
    assert_eq!(compress(cx, ONE), "C:\\b");
    assert_eq!(h.other_selected(cx), paths(&["C:\\b\\one.zip"]));
    let renaming = |pane| h.read(cx, |e| e.pane_tab(pane).and_then(|t| t.renaming.clone()));
    assert_eq!(
        (renaming(0), renaming(1)),
        (None, None),
        "the keyboard stays in this pane"
    );
    assert_eq!(h.told(), [], "it is there to be seen");

    // Not into an archive, nor into what is packed.
    h.beside(cx, DOCS);
    assert_eq!(compress(cx, ONE), "C:\\a");
    h.beside(cx, "C:\\a\\sub");
    assert_eq!(compress(cx, "C:\\a\\sub"), "C:\\a");
    // With one pane it is made beside them, as ever.
    h.run(cx, Explorer::toggle_dual);
    assert!(h.go(cx, "C:\\a"));
    assert_eq!(compress(cx, TWO), "C:\\a");
}
