//! Headless tests of Put in a new folder (F7) and Take everything out of a folder, on the fake disk behind the same
//! `Source` the app uses: what ends up on the disk, what the tab shows and names, what the person is told, and that one
//! Ctrl+Z takes it all back.

use super::fake::*;
use super::*;
use crate::testing;
use glint_core::shell::Mover;
use glint_model::entries::{FileEntry, attr};
use gpui_kit::{Entity, TestAppContext};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

const NONE: [String; 0] = [];
const PICS: &str = "C:\\pics";
const ROME: &str = "C:\\pics\\Holiday Rome";
const PHOTOS: &str = "C:\\pics\\photos";
/// What is in `C:\pics`, as it is listed.
const BEFORE: [&str; 4] = ["photos", "Holiday Rome 01.jpg", "Holiday Rome 02.jpg", "notes.txt"];

struct Rig {
    explorer: Entity<Explorer>,
    disk: FakeDisk,
    events: Rc<RefCell<Vec<ExplorerEvent>>>,
}

/// `C:\pics` with two pictures of a trip, a note, and a folder `photos` with a folder, a picture and a hidden file in it.
/// The tab shows it.
fn rig(cx: &mut TestAppContext) -> Rig {
    let (explorer, disk, events) = explorer_on_disk(cx);
    disk.folder("C:\\", vec![folder("C:\\", "pics"), folder("C:\\", "other")]);
    disk.folder("C:\\other", vec![file("C:\\other", "else.txt", 1, 1)]);
    disk.folder(
        PICS,
        vec![
            folder(PICS, "photos"),
            file(PICS, "Holiday Rome 01.jpg", 1, 1),
            file(PICS, "Holiday Rome 02.jpg", 2, 2),
            file(PICS, "notes.txt", 3, 3),
        ],
    );
    disk.folder(
        PHOTOS,
        vec![
            folder(PHOTOS, "2024"),
            file(PHOTOS, "a.jpg", 1, 1),
            hidden(PHOTOS, "b.ini"),
        ],
    );
    disk.folder(
        "C:\\pics\\photos\\2024",
        vec![file("C:\\pics\\photos\\2024", "deep.jpg", 1, 1)],
    );
    let r = Rig { explorer, disk, events };
    r.go(cx, PICS);
    r
}

impl ExplorerRig for Rig {
    fn explorer(&self) -> &Entity<Explorer> {
        &self.explorer
    }
}

impl GoAsserts for Rig {}

impl EventRig for Rig {
    fn event_log(&self) -> &Rc<RefCell<Vec<ExplorerEvent>>> {
        &self.events
    }
}

impl Rig {
    /// Selects the rows called `names`.
    fn select(&self, cx: &mut TestAppContext, names: &[&str]) {
        self.run(cx, |e, cx| {
            e.select_only(None, cx);
            for name in names {
                let rows = e.active_tab().expect("a tab").rows.clone();
                let row = rows.iter().find(|row| row.name == *name).expect("the row is there");
                e.toggle_selected(&row.path, cx);
            }
        });
    }

    /// F7 with the rows called `names` selected.
    fn gather(&self, cx: &mut TestAppContext, names: &[&str]) {
        self.select(cx, names);
        self.task(cx, |e, cx| e.put_in_new_folder(None, cx));
    }

    /// "Take everything out of" the folder `name` in `dir`.
    fn take_out(&self, cx: &mut TestAppContext, dir: &str, name: &str) {
        self.task(cx, |e, cx| e.take_out(&folder(dir, name), cx));
    }

    /// "Take everything out of" the folder `name` in `C:\pics`, with `meanwhile` run on the disk after the first step of it.
    fn take_out_with(&self, cx: &mut TestAppContext, name: &str, meanwhile: impl FnOnce(&FakeDisk)) {
        let gate = self.disk.hold_ops();
        let taking = self.explorer.update(cx, |e, cx| e.take_out(&folder(PICS, name), cx));
        cx.run_until_parked();
        gate.try_send(()).expect("the first step is let through");
        cx.run_until_parked();
        meanwhile(&self.disk);
        drop(gate);
        cx.foreground_executor().block_test(taking);
        cx.run_until_parked();
    }

    fn undo(&self, cx: &mut TestAppContext) {
        self.task(cx, |e, cx| e.undo(None, cx));
    }

    fn redo(&self, cx: &mut TestAppContext) {
        self.task(cx, Explorer::redo);
    }

    fn renaming(&self, cx: &TestAppContext) -> Option<PathBuf> {
        self.read(cx, |e| e.active_tab().and_then(|t| t.renaming.clone()))
    }

    /// How many items the newest notice of a move names, and where they went.
    fn moved(&self) -> Option<(usize, PathBuf)> {
        self.operations().into_iter().rev().find_map(|notice| match notice {
            OpNotice::Moved { count, dest, .. } => Some((count, dest)),
            _ => None,
        })
    }

    /// What was told to have failed, and why.
    fn failed(&self) -> Vec<(Failing, String)> {
        let failed = |notice| match notice {
            OpNotice::Failed { what, message } => Some((what, message)),
            _ => None,
        };
        self.operations().into_iter().filter_map(failed).collect()
    }
}

/// Nothing is left of what was done: `C:\pics` is as it was, with all that was in its folders, there is no step to undo,
/// and nothing says that it is still running.
fn assert_as_before(r: &Rig, cx: &TestAppContext) {
    assert_eq!(r.disk.names(PICS), BEFORE);
    assert_eq!(r.disk.names(PHOTOS), ["2024", "a.jpg", "b.ini"]);
    assert_eq!(r.disk.names("C:\\pics\\photos\\2024"), ["deep.jpg"]);
    assert_eq!(r.next_undo(cx), None);
    assert_eq!(r.read(cx, Explorer::busy_count), 0);
}

const MOVE_FAILED: Failing = Failing::CopyOrMove {
    kind: JobKind::Move,
    count: 2,
};

#[gpui_kit::test]
fn f7_puts_the_selection_in_a_new_folder_with_its_name_box_open_and_one_undo_takes_it_back(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.gather(cx, &["Holiday Rome 01.jpg", "Holiday Rome 02.jpg"]);
    assert_eq!(r.disk.names(PICS), ["Holiday Rome", "photos", "notes.txt"]);
    assert_eq!(r.disk.names(ROME), ["Holiday Rome 01.jpg", "Holiday Rome 02.jpg"]);
    assert_eq!(r.names(cx), ["Holiday Rome", "photos", "notes.txt"]);
    assert_eq!(r.selected(cx), ["Holiday Rome"]);
    assert_eq!(r.renaming(cx).as_deref(), Some(Path::new(ROME)));
    assert_eq!(r.next_undo(cx).map(|(_, what)| what), Some(UndoWhat::Move(2)));
    // The name box says it. The Undo of a notice would fail once the folder has another name.
    assert_eq!(r.operations(), []);

    r.undo(cx);
    assert_as_before(&r, cx);
    assert_eq!(r.disk.bin_names(), ["Holiday Rome"]);
    assert_eq!(r.names(cx), BEFORE);

    // Redo takes the folder out of the Recycle Bin again, and Undo is there for it.
    r.redo(cx);
    assert_eq!(r.disk.names(PICS), ["Holiday Rome", "photos", "notes.txt"]);
    assert_eq!(r.disk.names(ROME), ["Holiday Rome 01.jpg", "Holiday Rome 02.jpg"]);
    assert_eq!(r.disk.bin_names(), NONE);
    r.undo(cx);
    assert_as_before(&r, cx);
}

/// The name is what the items' own names say, and "New folder" where they say nothing.
#[gpui_kit::test]
fn the_new_folder_is_named_by_what_is_put_in_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    let named = [
        (vec!["Invoice March.pdf", "Invoice May.pdf"], "Invoice"),
        (vec!["تقرير 1.pdf", "تقرير 2.pdf"], "تقرير"),
        (vec!["IMG_0001.jpg", "IMG_0002.jpg"], "New folder"),
        (vec!["IMG_20240612_090312.jpg", "IMG_20240612_181507.jpg"], "2024-06-12"),
        (vec!["one.txt", "two.txt"], "New folder"),
        // One file alone gives its own name, as Windows can keep it: without the space before its extension.
        (vec!["Report final .pdf"], "Report final"),
        // Without one, the file has that name itself.
        (vec!["README"], "New folder"),
        (vec![".gitignore"], "New folder"),
        // The name is taken.
        (vec!["photos.zip"], "photos (2)"),
    ];
    for (names, wanted) in named {
        let files = names.iter().map(|name| file(PICS, name, 1, 1));
        r.disk.folder(PICS, files.chain([folder(PICS, "photos")]).collect());
        r.go(cx, PICS);
        r.gather(cx, &names);
        assert_eq!(r.disk.names(&format!("{PICS}\\{wanted}")), names, "{wanted}");
        assert_eq!(r.selected(cx), [wanted]);
        r.run(cx, Explorer::cancel_rename);
    }
    // A folder's own name isn't one for the folder around it.
    r.gather(cx, &["photos"]);
    assert_eq!(r.disk.names("C:\\pics\\New folder"), ["photos"]);
    assert!(r.disk.exists("C:\\pics\\New folder\\photos\\2024\\deep.jpg"));
}

#[gpui_kit::test]
fn a_folder_named_right_away_goes_with_the_second_undo(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.gather(cx, &["Holiday Rome 01.jpg", "notes.txt"]);
    assert_eq!(r.renaming(cx).as_deref(), Some(Path::new("C:\\pics\\New folder")));
    assert!(r.task(cx, |e, cx| e.commit_rename("Trip", cx)));
    assert_eq!(r.disk.names("C:\\pics\\Trip"), ["Holiday Rome 01.jpg", "notes.txt"]);
    r.undo(cx);
    assert_eq!(
        r.disk.names("C:\\pics\\New folder"),
        ["Holiday Rome 01.jpg", "notes.txt"]
    );
    r.undo(cx);
    assert_as_before(&r, cx);
}

/// A move that failed or was cancelled leaves no empty folder. A failure is told; the person knows what they cancelled.
#[gpui_kit::test]
fn nothing_put_in_leaves_no_folder(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.disk.cancel_next();
    r.gather(cx, &["Holiday Rome 01.jpg", "Holiday Rome 02.jpg"]);
    assert_as_before(&r, cx);
    assert_eq!(r.operations(), []);

    r.select(cx, &["Holiday Rome 01.jpg", "Holiday Rome 02.jpg"]);
    let gate = r.disk.hold_ops();
    let gathering = r.explorer.update(cx, |e, cx| e.put_in_new_folder(None, cx));
    cx.run_until_parked();
    assert!(r.disk.exists(ROME), "the folder is there first");
    r.disk.fail_next("In use");
    drop(gate);
    cx.foreground_executor().block_test(gathering);
    cx.run_until_parked();
    assert_as_before(&r, cx);
    assert_eq!(r.failed(), [(MOVE_FAILED, "In use".to_string())]);
    assert_eq!(r.moved(), None);
    assert_eq!(r.renaming(cx), None);

    // The folder itself can't be made.
    r.disk.fail_next("The disk is full");
    r.gather(cx, &["Holiday Rome 01.jpg", "Holiday Rome 02.jpg"]);
    assert_as_before(&r, cx);
    let made = (Failing::Create(NewItem::Folder), "The disk is full".to_string());
    assert_eq!(r.failed().last(), Some(&made));
}

#[gpui_kit::test]
fn what_went_in_before_a_failure_stays_in_and_can_be_undone(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.select(cx, &["Holiday Rome 01.jpg", "Holiday Rome 02.jpg"]);
    // The second one went meanwhile.
    let left = [folder(PICS, "photos"), file(PICS, "Holiday Rome 01.jpg", 1, 1)];
    r.disk.folder(PICS, left.to_vec());
    r.task(cx, |e, cx| e.put_in_new_folder(None, cx));
    assert_eq!(r.disk.names(ROME), ["Holiday Rome 01.jpg"]);
    assert!(matches!(&r.failed()[..], [(MOVE_FAILED, why)] if why.contains("02.jpg")));
    assert_eq!(r.renaming(cx).as_deref(), Some(Path::new(ROME)));
    assert_eq!(r.next_undo(cx).map(|(_, what)| what), Some(UndoWhat::Move(1)));
    r.undo(cx);
    assert_eq!(r.disk.names(PICS), ["photos", "Holiday Rome 01.jpg"]);
}

/// The second press finds the same items selected, on their way into the first one's folder.
#[gpui_kit::test]
fn f7_pressed_twice_makes_one_folder(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    let gate = r.disk.hold_ops();
    r.select(cx, &["Holiday Rome 01.jpg", "Holiday Rome 02.jpg"]);
    let pressed = [(); 2].map(|()| {
        let gathering = r.explorer.update(cx, |e, cx| e.put_in_new_folder(None, cx));
        cx.run_until_parked();
        gathering
    });
    drop(gate);
    for gathering in pressed {
        cx.foreground_executor().block_test(gathering);
    }
    cx.run_until_parked();
    assert_eq!(r.disk.names(PICS), ["Holiday Rome", "photos", "notes.txt"]);
    assert_eq!((r.failed(), r.disk.bin_names()), (vec![], vec![]));
    r.undo(cx);
    assert_as_before(&r, cx);
    // They can go into one again.
    r.gather(cx, &["Holiday Rome 01.jpg", "Holiday Rome 02.jpg"]);
    assert_eq!(r.disk.names(ROME).len(), 2);
}

/// Undo takes back only what was done: a file saved in the new folder since keeps its place, and so the folder does.
#[gpui_kit::test]
fn undo_leaves_the_new_folder_when_something_else_is_in_it_now(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.gather(cx, &["Holiday Rome 01.jpg", "Holiday Rome 02.jpg"]);
    let since = [
        file(ROME, "Holiday Rome 01.jpg", 1, 1),
        file(ROME, "Holiday Rome 02.jpg", 2, 2),
        hidden(ROME, "new.txt"),
    ];
    r.disk.folder(ROME, since.to_vec());
    r.undo(cx);
    assert_eq!(r.disk.names(ROME), ["new.txt"]);
    assert_eq!(r.disk.bin_names(), Vec::<String>::new());
    assert!(r.disk.exists("C:\\pics\\Holiday Rome 01.jpg"));
}

/// Both are done here with the copy queue on too: a job of it would be an Undo step of its own, and could leave the folder
/// empty for as long as it waits.
#[gpui_kit::test]
fn the_copy_queue_is_not_asked(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    cx.update(|cx| crate::state::update(cx, |s| s.file_ops.copy_queue = true));
    r.gather(cx, &["Holiday Rome 01.jpg", "Holiday Rome 02.jpg"]);
    assert_eq!(r.disk.names(ROME).len(), 2);
    r.take_out(cx, PICS, "photos");
    assert!(r.disk.exists("C:\\pics\\a.jpg"));
    assert_eq!(r.disk.queued().len(), 0);
    r.undo(cx);
    r.undo(cx);
    assert_as_before(&r, cx);
}

/// Settings say who moves the items, as for every move, and the Recycle Bin in the other pane shows the folders that went.
#[gpui_kit::test]
fn the_steps_go_as_settings_say_and_a_recycle_bin_on_screen_is_read_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    cx.update(|cx| crate::state::update(cx, |s| s.transfers.fast = false));
    r.run(cx, Explorer::toggle_dual);
    r.go(cx, glint_model::paths::RECYCLE_BIN);
    r.run(cx, |e, cx| e.focus_pane(0, cx));
    let in_bin = |cx: &TestAppContext| {
        r.read(cx, |e| {
            let rows = &e.pane_tab(1).expect("the other pane").rows;
            rows.iter().map(|row| row.name.clone()).collect::<Vec<_>>()
        })
    };
    r.disk.cancel_next();
    r.gather(cx, &["Holiday Rome 01.jpg", "Holiday Rome 02.jpg"]);
    assert_eq!(in_bin(cx), ["Holiday Rome"]);
    r.take_out(cx, PICS, "photos");
    assert_eq!(in_bin(cx), ["Holiday Rome", "photos"]);
    // Each moved the items, then recycled the folder.
    assert_eq!(r.disk.movers(), [Mover::Windows; 4]);
}

/// F7 where nothing can be made says what New folder says there, and in a search's results why it isn't for them.
#[gpui_kit::test]
fn where_items_cant_be_put_in_a_folder_f7_says_why(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    let zip = "C:\\pics\\a.zip";
    r.disk.archive_folder(zip, zip, vec![file(zip, "in.txt", 1, 1)]);
    r.disk
        .index_folder("C:\\closed", vec![file("C:\\closed", "kept.txt", 1, 1)]);
    r.disk.folder("\\\\nas", vec![folder("\\\\nas", "photos")]);
    let mut said = Vec::new();
    for (place, name) in [(zip, "in.txt"), ("C:\\closed", "kept.txt"), ("\\\\nas", "photos")] {
        r.go(cx, place);
        r.gather(cx, &[name]);
        r.take_out(cx, place, "photos");
        said.push(r.notices());
        r.events.borrow_mut().clear();
    }
    let by_nas = Notice::SharedBy { server: "nas".into() };
    assert_eq!(said[0], [Notice::ReadOnly, Notice::ReadOnly]);
    assert!(matches!(&said[1][..], [Notice::Closed { .. }, Notice::Closed { .. }]));
    assert_eq!(said[2], [by_nas.clone(), by_nas]);

    // The flat view is a search too.
    r.go(cx, PICS);
    r.task(cx, Explorer::toggle_flat_view);
    r.gather(cx, &["Holiday Rome 01.jpg", "a.jpg"]);
    let why = Notice::Message("Not while a search's results are shown".into());
    assert_eq!(r.notices(), [why]);
    // With nothing selected there is nothing to put in one.
    r.task(cx, Explorer::toggle_flat_view);
    r.gather(cx, &[]);
    assert_eq!((r.notices().len(), r.disk.ops()), (1, vec![]));
    assert_as_before(&r, cx);
}

/// The menu of a side column's row, or of the disk usage map's, is for items that the tab doesn't list.
#[gpui_kit::test]
fn items_of_another_folder_are_put_in_one_beside_them_and_the_tab_stays_as_it_is(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.select(cx, &["notes.txt"]);
    let other = file("C:\\other", "else.txt", 1, 1);
    r.task(cx, |e, cx| e.put_in_new_folder(Some(&[other]), cx));
    assert_eq!(r.disk.names("C:\\other\\else"), ["else.txt"]);
    assert_eq!(r.moved(), Some((1, "C:\\other\\else".into())));
    assert_eq!((r.selected(cx), r.renaming(cx)), (vec!["notes.txt".to_string()], None));
    // There is no one place beside items of two folders.
    let apart = [file(PICS, "notes.txt", 3, 3), file(PHOTOS, "a.jpg", 1, 1)];
    let before = r.disk.ops().len();
    r.task(cx, |e, cx| e.put_in_new_folder(Some(&apart), cx));
    assert_eq!(r.disk.ops().len(), before);
    // Everything out of a folder that the tab doesn't list leaves it where it is, too.
    r.take_out(cx, PHOTOS, "2024");
    assert_eq!(r.disk.names(PHOTOS), ["a.jpg", "b.ini", "deep.jpg"]);
    assert_eq!((r.path(cx), r.selected(cx)), (PICS.into(), vec!["notes.txt".into()]));
}

/// A person who went to another folder while the items moved keeps their place, and gets a notice in place of the name box.
#[gpui_kit::test]
fn a_person_who_moved_on_meanwhile_is_left_where_they_are(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    let gate = r.disk.hold_ops();
    r.select(cx, &["Holiday Rome 01.jpg", "Holiday Rome 02.jpg"]);
    let gathering = r.explorer.update(cx, |e, cx| e.put_in_new_folder(None, cx));
    cx.run_until_parked();
    r.go(cx, "C:\\other");
    r.select(cx, &["else.txt"]);
    drop(gate);
    cx.foreground_executor().block_test(gathering);
    cx.run_until_parked();
    assert_eq!(r.disk.names(ROME).len(), 2);
    assert_eq!((r.path(cx).as_str(), r.renaming(cx)), ("C:\\other", None));
    assert_eq!(r.selected(cx), ["else.txt"]);
    assert_eq!(r.moved(), Some((2, ROME.into())));
}

#[gpui_kit::test]
fn everything_comes_out_of_a_folder_the_empty_one_goes_and_one_undo_takes_it_back(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.run(cx, |e, cx| e.set_filter("photos", None, cx));
    r.take_out(cx, PICS, "photos");
    let after = [
        "2024",
        "a.jpg",
        "b.ini",
        "Holiday Rome 01.jpg",
        "Holiday Rome 02.jpg",
        "notes.txt",
    ];
    assert_eq!(r.disk.names(PICS), after);
    assert!(r.disk.exists("C:\\pics\\2024\\deep.jpg"));
    assert_eq!(r.disk.bin_names(), ["photos"]);
    // By itself: Windows would take a web page along with the folder of its files.
    let how = Deleting::ToRecycleBinAlone;
    assert!(matches!(r.disk.ops().last(), Some(FileOp::Delete { how: used, .. }) if *used == how));
    assert_eq!(r.moved(), Some((3, PICS.into())));
    // What came out is shown, also where a filter would have hidden it.
    assert!(r.names(cx).contains(&"a.jpg".to_string()));
    r.read(cx, |e| {
        assert_eq!(
            e.selected_paths(),
            ["C:\\pics\\2024", "C:\\pics\\a.jpg"].map(PathBuf::from)
        );
    });
    assert_eq!(r.next_undo(cx).map(|(_, what)| what), Some(UndoWhat::Move(3)));

    r.undo(cx);
    assert_as_before(&r, cx);
    assert_eq!(r.disk.bin_names(), NONE);

    r.redo(cx);
    assert_eq!(r.disk.names(PICS), after);
    assert_eq!(r.disk.bin_names(), ["photos"]);
    r.undo(cx);
    assert_as_before(&r, cx);
}

/// A folder that comes out beside one of its name goes into that one, item by item. Undo takes back only what went in.
#[gpui_kit::test]
fn what_goes_into_a_folder_that_was_there_comes_back_without_what_was_in_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    let above = "C:\\pics\\2024";
    r.disk.folder(PICS, vec![folder(PICS, "2024"), folder(PICS, "photos")]);
    r.disk.folder(above, vec![file(above, "old.jpg", 1, 1)]);
    r.take_out(cx, PICS, "photos");
    assert_eq!(r.disk.names(PICS), ["2024", "a.jpg", "b.ini"]);
    assert_eq!(r.disk.names(above), ["deep.jpg", "old.jpg"]);
    assert_eq!(r.moved(), Some((3, PICS.into())));
    assert_eq!(r.selected(cx)[..2], ["2024", "a.jpg"]);
    r.undo(cx);
    assert_eq!(r.disk.names(PICS), ["2024", "photos"]);
    assert_eq!(r.disk.names(above), ["old.jpg"]);
    assert_eq!(r.disk.names(PHOTOS), ["2024", "a.jpg", "b.ini"]);
    assert_eq!(r.disk.names("C:\\pics\\photos\\2024"), ["deep.jpg"]);
}

/// What an archive leaves behind: the folder in it has its own name, which goes to the one that comes out.
#[gpui_kit::test]
fn a_folder_in_one_of_the_same_name_takes_its_place(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    // In another case, and with the next two names taken: one beside it, one inside.
    let inner = "C:\\pics\\photos\\photos";
    r.disk
        .folder(PICS, vec![folder(PICS, "Photos"), folder(PICS, "photos (2)")]);
    let inside = [
        folder(PHOTOS, "photos"),
        folder(PHOTOS, "photos (3)"),
        file(PHOTOS, "a.jpg", 1, 1),
    ];
    r.disk.folder(PHOTOS, inside.to_vec());
    r.disk.folder(inner, vec![file(inner, "in.jpg", 1, 1)]);
    r.take_out(cx, PICS, "Photos");
    let after = ["photos", "photos (2)", "photos (3)", "a.jpg"];
    assert_eq!(r.disk.names(PICS), after);
    assert_eq!(r.disk.names(PHOTOS), ["in.jpg"], "it is the one that was inside");
    assert_eq!(r.moved(), Some((3, PICS.into())));
    assert!(matches!(&r.disk.ops()[0], FileOp::Rename { name, .. } if name == "Photos (4)"));
    r.undo(cx);
    assert_eq!(r.disk.names(PICS), ["Photos", "photos (2)"]);
    assert_eq!(r.disk.names(PHOTOS), ["photos", "photos (3)", "a.jpg"]);
    assert_eq!(r.disk.names(inner), ["in.jpg"]);
    assert_eq!((r.disk.bin_names().len(), r.next_undo(cx)), (0, None));
    r.redo(cx);
    assert_eq!(
        (r.disk.names(PICS), r.disk.names(PHOTOS)),
        (after.map(String::from).to_vec(), vec!["in.jpg".into()])
    );
    r.undo(cx);
    assert_eq!(r.disk.names(PICS), ["Photos", "photos (2)"]);

    // Nothing comes out: it has its name again, and there is nothing to undo.
    r.take_out_with(cx, "Photos", |disk| {
        assert!(disk.exists("C:\\pics\\Photos (4)"));
        disk.fail_next("In use");
    });
    assert_eq!(r.disk.names(PICS), ["Photos", "photos (2)"]);
    assert_eq!(r.disk.names(PHOTOS), ["photos", "photos (3)", "a.jpg"]);
    let (kind, count) = (JobKind::Move, 3);
    assert_eq!(
        r.failed(),
        [(Failing::CopyOrMove { kind, count }, "In use".to_string())]
    );
    assert_eq!(r.next_undo(cx), None);

    // The new name is refused, by Windows or by the person.
    r.disk.fail_next("Open in another program");
    r.take_out(cx, PICS, "Photos");
    r.disk.cancel_next();
    r.take_out(cx, PICS, "Photos");
    assert_eq!(r.disk.names(PICS), ["Photos", "photos (2)"]);
    assert_eq!(r.failed().len(), 2);
}

/// An item that stays, as its name is taken above and the person skips it, keeps its folder.
#[gpui_kit::test]
fn a_folder_with_something_left_in_it_stays(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    let taken = [folder(PICS, "photos"), file(PICS, "B.ini", 9, 9)];
    r.disk.folder(PICS, taken.to_vec());
    r.take_out(cx, PICS, "photos");
    assert_eq!(r.disk.names(PICS), ["2024", "photos", "a.jpg", "B.ini"]);
    assert_eq!(r.disk.names(PHOTOS), ["b.ini"], "a hidden file counts");
    assert_eq!(r.moved(), Some((2, PICS.into())));
    r.undo(cx);
    assert_eq!(r.disk.names(PICS), ["photos", "B.ini"]);
    assert_eq!(r.disk.names(PHOTOS), ["2024", "a.jpg", "b.ini"]);
}

/// A folder that stays after it made way for the one of its name has the name again, unless another has it by then.
#[gpui_kit::test]
fn a_folder_that_made_way_and_stays_has_its_name_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    let aside = "C:\\pics\\photos (2)";
    let inside = |dir: &str| [folder(dir, "2024"), file(dir, "photos", 1, 1), file(dir, "z.txt", 1, 1)];
    r.disk.folder(PICS, vec![folder(PICS, "photos")]);
    r.disk.folder(PHOTOS, inside(PHOTOS).to_vec());
    // The file of its name goes away meanwhile, and the move stops there.
    r.take_out_with(cx, "photos", |disk| {
        disk.folder(aside, vec![folder(aside, "2024"), file(aside, "z.txt", 1, 1)]);
    });
    assert_eq!(r.disk.names(PICS), ["2024", "photos"]);
    assert_eq!(r.disk.names(PHOTOS), ["z.txt"]);
    assert_eq!((r.moved(), r.failed().len()), (Some((1, PICS.into())), 1));
    r.undo(cx);
    assert_eq!(r.disk.names(PICS), ["photos"]);
    assert_eq!(r.disk.names(PHOTOS), ["2024", "z.txt"]);

    // Another file gets the name meanwhile, and the one inside is skipped.
    r.disk.folder(PHOTOS, inside(PHOTOS).to_vec());
    let taken = |disk: &FakeDisk| {
        disk.folder(PICS, vec![folder(PICS, "photos (2)"), file(PICS, "photos", 9, 9)]);
    };
    r.take_out_with(cx, "photos", taken);
    assert_eq!(r.disk.names(PICS), ["2024", "photos (2)", "photos", "z.txt"]);
    assert_eq!(r.disk.names(aside), ["photos"]);
    r.undo(cx);
    assert_eq!(r.disk.names(aside), ["2024", "photos", "z.txt"]);

    // The same, and nothing comes out: that it has another name now is told, and can be undone.
    r.disk.folder(PICS, vec![folder(PICS, "photos")]);
    r.disk.folder(PHOTOS, inside(PHOTOS).to_vec());
    r.take_out_with(cx, "photos", |disk| {
        taken(disk);
        disk.fail_next("In use");
    });
    assert!(matches!(r.operations().last(), Some(OpNotice::Renamed { to, .. }) if to == aside));
    assert_eq!(r.selected(cx), ["photos (2)"]);
    r.disk.folder(PICS, vec![folder(PICS, "photos (2)")]);
    r.undo(cx);
    assert_eq!(r.disk.names(PICS), ["photos"]);
    assert_eq!(r.disk.names(PHOTOS), ["2024", "photos", "z.txt"]);
}

/// The file with the marks of a folder's items, on a drive that can't keep them in the files, isn't one of them: each
/// item's marks go with it, and Windows doesn't ask about the one that is there above.
#[gpui_kit::test]
fn the_file_with_a_folders_marks_goes_where_the_folder_goes(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    let (marks, only) = (".glint-marks", hidden(PHOTOS, ".glint-marks"));
    r.disk.folder(PICS, vec![folder(PICS, "photos"), hidden(PICS, marks)]);
    r.disk.folder(PHOTOS, vec![only.clone(), file(PHOTOS, "a.jpg", 1, 1)]);
    r.take_out(cx, PICS, "photos");
    assert_eq!(r.disk.names(PICS), [marks, "a.jpg"]);
    assert_eq!(r.disk.bin_names(), ["photos"]);
    assert_eq!((r.moved(), r.failed()), (Some((1, PICS.into())), vec![]));
    r.undo(cx);
    assert_eq!(r.disk.names(PICS), ["photos", marks]);
    assert_eq!(r.disk.names(PHOTOS), [marks, "a.jpg"]);

    r.disk.folder(PHOTOS, vec![only]);
    let before = r.disk.ops().len();
    r.take_out(cx, PICS, "photos");
    assert_eq!(r.notices(), [Notice::Message("This folder is empty".into())]);
    assert_eq!(r.disk.ops().len(), before);
}

/// What gives a folder an icon of its own doesn't go up into the one it is in, which would get that icon, or be asked whether
/// it takes the place of its own.
#[gpui_kit::test]
fn what_says_how_a_folder_looks_goes_where_the_folder_goes(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    let (ini, icon) = ("desktop.ini", ".glint-folder-3b82f6-star.ico");
    r.disk.folder(PICS, vec![folder(PICS, "photos"), hidden(PICS, ini)]);
    let look = [hidden(PHOTOS, icon), hidden(PHOTOS, ini)];
    r.disk
        .folder(PHOTOS, [&look[..], &[file(PHOTOS, "a.jpg", 1, 1)]].concat());
    r.take_out(cx, PICS, "photos");
    assert_eq!(r.disk.names(PICS), ["a.jpg", ini]);
    assert_eq!(r.disk.bin_names(), ["photos"]);
    assert_eq!((r.moved(), r.failed()), (Some((1, PICS.into())), vec![]));
    r.undo(cx);
    assert_eq!(r.disk.names(PICS), ["photos", ini]);
    assert_eq!(r.disk.names(PHOTOS), [icon, "a.jpg", ini]);
}

/// Marks that a drive can't keep stay behind, as with every move, and the person is told.
#[gpui_kit::test]
fn marks_that_stay_behind_are_told(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.disk.leave_marks_next("C:\\pics\\photos\\a.jpg");
    r.take_out(cx, PICS, "photos");
    let said = r.notices();
    assert!(
        matches!(&said[..], [Notice::Message(said)] if said.starts_with("The marks of “a.jpg” didn't come along")),
        "{said:?}"
    );
}

/// The folder is open in another program, or the person says no when Windows asks: what came out stays out, and the empty
/// folder too. Undo puts it all back in.
#[gpui_kit::test]
fn an_empty_folder_that_cant_go_is_told_and_stays(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    let in_the_way: [fn(&FakeDisk); 2] = [|disk| disk.fail_next("In use"), FakeDisk::cancel_next];
    for in_the_way in in_the_way {
        r.take_out_with(cx, "photos", in_the_way);
        assert_eq!(r.failed(), [(Failing::Delete, "In use".to_string())]);
        assert_eq!(r.moved(), Some((3, PICS.into())));
        assert!(r.disk.exists(PHOTOS));
        assert_eq!(r.disk.names(PHOTOS), Vec::<String>::new());
        r.undo(cx);
        assert_as_before(&r, cx);
    }
}

/// Instant search's index may be behind, so a folder that only it can list stays, though it lists nothing in there.
#[gpui_kit::test]
fn a_folder_that_only_the_index_lists_stays(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    let gate = r.disk.hold(PHOTOS);
    let taking = r.explorer.update(cx, |e, cx| e.take_out(&folder(PICS, "photos"), cx));
    cx.run_until_parked();
    gate.try_send(()).expect("the first listing is let through");
    cx.run_until_parked();
    r.disk.index_folder(PHOTOS, vec![]);
    drop(gate);
    cx.foreground_executor().block_test(taking);
    assert_eq!(r.moved(), Some((3, PICS.into())));
    assert!(r.disk.exists(PHOTOS));
    assert_eq!(r.disk.bin_names(), Vec::<String>::new());
}

/// The empty folder isn't in the Recycle Bin when that was emptied since, or on a share, which has none. Undo makes it
/// again then.
#[gpui_kit::test]
fn undo_makes_the_folder_again_when_it_isnt_in_the_recycle_bin(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.take_out(cx, PICS, "photos");
    let paths = vec!["C:\\$Recycle.Bin\\$R1photos".into()];
    let purged = r.task(cx, |_, cx| Explorer::file_op(FileOp::Purge { paths }, cx));
    assert!(purged.is_ok());
    assert_eq!(r.disk.bin_names(), Vec::<String>::new());
    r.undo(cx);
    assert_as_before(&r, cx);

    r.disk.without_a_bin();
    r.take_out(cx, PICS, "photos");
    assert!(!r.disk.exists(PHOTOS));
    r.undo(cx);
    assert_as_before(&r, cx);
}

#[gpui_kit::test]
fn an_empty_folder_or_one_that_cant_be_read_stays_as_it_is_and_the_person_is_told(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.disk.folder(PHOTOS, vec![]);
    r.take_out(cx, PICS, "photos");
    r.disk.deny(PHOTOS);
    r.take_out(cx, PICS, "photos");
    let (path, message) = (PHOTOS.to_string(), "Access is denied".to_string());
    assert_eq!(
        r.notices(),
        [
            Notice::Message("This folder is empty".into()),
            Notice::CannotOpen { path, message }
        ]
    );
    assert_eq!(
        (r.disk.ops(), r.disk.names(PICS)),
        (vec![], BEFORE.map(String::from).to_vec())
    );
}

/// A folder is taken apart only where nothing else needs it: not a link, whose target would be emptied, not a known
/// folder nor one above it, not Windows' own, and not the one shown. In Recent none is.
#[gpui_kit::test]
fn links_and_the_folders_the_pc_needs_are_not_taken_apart(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.run(cx, |e, _| {
        e.known = vec![KnownFolder {
            id: KnownId::Documents,
            name: "Documents",
            path: "C:\\Users\\me\\Documents".into(),
        }]
        .into();
    });
    let with = |attrs: u32| {
        let mut entry = folder(PICS, "photos");
        entry.attrs |= attrs;
        entry
    };
    let windows = PathBuf::from(std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into()));
    let of_windows = |path: &Path| {
        let (dir, name) = (path.parent().unwrap(), path.file_name().unwrap());
        folder(dir.to_str().unwrap(), name.to_str().unwrap())
    };
    let can = |entry: &FileEntry| r.read(cx, |e| e.can_take_out(entry));
    for yes in [
        with(0),
        with(attr::HIDDEN),
        with(attr::CLOUD),
        folder("C:\\Users\\me\\Documents", "Old"),
    ] {
        assert!(can(&yes), "{yes:?}");
    }
    let no = [
        file(PICS, "notes.txt", 3, 3),
        with(attr::REPARSE_POINT),
        folder("C:\\Users\\me", "documents"),
        folder("C:\\Users", "me"),
        folder("C:\\", "Users"),
        folder("C:\\", "pics"),
        of_windows(&windows),
        of_windows(&windows.join("System32")),
    ];
    for no in no {
        assert!(!can(&no), "{no:?}");
    }
    r.task(cx, |e, cx| e.take_out(&with(attr::REPARSE_POINT), cx));
    r.disk.folder("shell:Recent", vec![with(0)]);
    r.go(cx, "shell:Recent");
    assert!(!r.read(cx, |e| e.can_take_out(&with(0))));
    r.task(cx, |e, cx| e.take_out(&with(0), cx));
    assert_eq!((r.disk.ops(), r.notices()), (vec![], vec![]));
}

/// The other pane shows a folder that comes out of the one it is in, and then goes into a new one.
#[gpui_kit::test]
fn a_tab_in_a_folder_that_comes_out_or_goes_in_goes_along(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.go(cx, "C:\\pics\\photos\\2024");
    r.run(cx, Explorer::toggle_dual);
    r.go(cx, PICS);
    let other = |cx: &TestAppContext| r.read(cx, |e| e.tabs[&e.pane_tab_id(0)].location.text().into_owned());
    r.take_out(cx, PICS, "photos");
    assert_eq!(other(cx), "C:\\pics\\2024");
    r.undo(cx);
    assert_eq!(other(cx), "C:\\pics\\photos\\2024");
    r.gather(cx, &["photos", "Holiday Rome 01.jpg", "Holiday Rome 02.jpg"]);
    let gathered = other(cx);
    let (folder, rest) = gathered.split_at(gathered.len() - "\\photos\\2024".len());
    assert_eq!(
        (rest, folder.starts_with("C:\\pics\\")),
        ("\\photos\\2024", true),
        "{gathered}"
    );
    r.undo(cx);
    assert_eq!(other(cx), "C:\\pics\\photos\\2024");
    assert_eq!(r.notices(), [], "nobody is told that a folder is gone");
}
