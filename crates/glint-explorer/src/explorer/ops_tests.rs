//! Headless tests of the file operations: copy, move, delete, drops, clipboard, rename, new items, the
//! Recycle Bin, Undo, the copy queue and the views' small asks. They run on the fake disk behind the same
//! `Source` the app uses for glint-core, which really moves entries about, so every test checks what ended up
//! on the "disk", what the tab shows and what the person is told.

use super::errors::FileOpError;
use super::fake::*;
use super::ops::{gone_along, placed, takes_back};
use super::*;
use crate::testing;
use glint_core::shell::Mover;
use glint_model::columns::ColumnId;
use glint_model::entries::{Sort, SortKey};
use glint_model::location::Location;
use glint_model::paths::into_text;
use gpui_kit::{Entity, TestAppContext};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

struct Harness {
    explorer: Entity<Explorer>,
    disk: FakeDisk,
    events: Rc<RefCell<Vec<ExplorerEvent>>>,
}

fn harness(cx: &mut TestAppContext) -> Harness {
    let (explorer, disk, events) = explorer_on_disk(cx);
    fixture(&disk);
    Harness { explorer, disk, events }
}

/// `C:\` with folders a, b and c. `a` has a subfolder, two files and an Arabic one.
fn fixture(disk: &FakeDisk) {
    disk.folder(
        "C:\\",
        vec![folder("C:\\", "a"), folder("C:\\", "b"), folder("C:\\", "c")],
    );
    disk.folder(
        "C:\\a",
        vec![
            folder("C:\\a", "sub"),
            file("C:\\a", "one.txt", 100, 10),
            file("C:\\a", "two.txt", 200, 20),
            file("C:\\a", "تقرير.pdf", 300, 30),
        ],
    );
    disk.folder("C:\\a\\sub", vec![file("C:\\a\\sub", "deep.txt", 1, 1)]);
    disk.folder("C:\\b", vec![file("C:\\b", "b1.txt", 1, 1)]);
    disk.folder("C:\\c", vec![]);
}

impl ExplorerRig for Harness {
    fn explorer(&self) -> &Entity<Explorer> {
        &self.explorer
    }
}

impl GoSettles for Harness {}

impl EventRig for Harness {
    fn event_log(&self) -> &Rc<RefCell<Vec<ExplorerEvent>>> {
        &self.events
    }
}

impl Harness {
    fn renaming(&self, cx: &TestAppContext) -> Option<PathBuf> {
        self.read(cx, |e| e.active_tab().and_then(|t| t.renaming.clone()))
    }

    /// What the file operations told the person, in order.
    fn said(&self) -> Vec<OpNotice> {
        self.operations()
    }

    /// The undo offered by the newest notice that offers one.
    fn last_undo(&self) -> Option<UndoId> {
        self.said().into_iter().rev().find_map(|n| match n {
            OpNotice::Copied { undo, .. } | OpNotice::Moved { undo, .. } => undo,
            OpNotice::Synced { undo, .. }
            | OpNotice::Renamed { undo, .. }
            | OpNotice::Recycled { undo, .. }
            | OpNotice::Restored { undo, .. } => Some(undo),
            _ => None,
        })
    }

    /// What was asked about items too big for the Recycle Bin, in order.
    fn too_big(&self) -> Vec<PurgeAsk> {
        let too_big = |event| match event {
            ExplorerEvent::Ask(Ask::TooBig(ask)) => Some(ask),
            _ => None,
        };
        self.events().into_iter().filter_map(too_big).collect()
    }

    /// The names in each question about names that are taken, in order.
    fn taken(&self) -> Vec<Vec<MoveItem>> {
        let taken = |event| match event {
            ExplorerEvent::Ask(Ask::Taken(items)) => Some(items),
            _ => None,
        };
        self.events().into_iter().filter_map(taken).collect()
    }

    /// Recycles `one.txt` and `two.txt` of `C:\a`, then saves a new `one.txt` there, 5 bytes big.
    fn with_a_new_one(&self, cx: &mut TestAppContext) {
        assert!(self.go(cx, "C:\\a"));
        self.task(cx, |e, cx| {
            let paths = vec!["C:\\a\\one.txt".into(), "C:\\a\\two.txt".into()];
            e.delete_paths(paths, Deleting::ToRecycleBin, None, cx)
        });
        self.disk.folder("C:\\a", vec![file("C:\\a", "one.txt", 5, 50)]);
    }

    /// How big each file in `C:\a` is.
    fn sizes(&self, cx: &mut TestAppContext) -> Vec<(String, u64)> {
        assert!(self.go(cx, "C:\\a"));
        self.read(cx, |e| {
            let entries = e.active_tab().expect("a tab is open").entries();
            entries.iter().map(|entry| (entry.name.clone(), entry.size)).collect()
        })
    }

    /// Reads a copy-queue event in and lets the explorer handle it.
    fn queue_says(cx: &mut TestAppContext, jobs: Vec<glint_core::queue::JobView>) {
        cx.update(|cx| crate::core_bridge::emit(cx, crate::core_bridge::CoreEvent::CopyQueue(jobs)));
        cx.run_until_parked();
    }
}

fn path_of(dir: &str, name: &str) -> String {
    format!("{dir}\\{name}")
}

#[gpui_kit::test]
fn pasting_copies_into_the_open_folder_selects_the_copies_and_offers_undo(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, "C:\\b"));
    h.disk
        .set_clipboard(&["C:\\a\\one.txt", "C:\\a\\sub"], ClipboardMode::Copy);
    h.task(cx, |e, cx| e.paste(None, cx));

    assert_eq!(h.disk.names("C:\\b"), ["sub", "b1.txt", "one.txt"]);
    assert!(
        h.disk.exists("C:\\b\\sub\\deep.txt"),
        "a folder is copied with what is in it"
    );
    assert!(h.disk.exists("C:\\a\\one.txt"), "a copy leaves the original");
    // The folder was read again, and the copies are selected (and flash).
    assert_eq!(h.names(cx), ["sub", "b1.txt", "one.txt"]);
    assert_eq!(h.selected(cx), ["one.txt", "sub"]);
    h.read(cx, |e| assert!(e.flashed().contains(Path::new("C:\\b\\one.txt"))));
    assert!(h.said().iter().any(|n| matches!(
        n,
        OpNotice::Copied { count: 2, dest, .. } if dest == "C:\\b"
    )));
    assert!(matches!(
        &h.disk.ops()[..],
        [FileOp::Copy { sources, dest }] if sources.len() == 2 && dest == "C:\\b"
    ));
    // A copy is not cut: the clipboard keeps its files.
    assert!(h.disk.clipboard().is_some());

    // Undo recycles the copies instead of deleting them for good.
    let (id, what) = h.next_undo(cx).expect("undo was remembered");
    assert_eq!(what, UndoWhat::Copy(2));
    assert_eq!(Some(id), h.last_undo());
    h.task(cx, |e, cx| e.undo(Some(id), cx));
    assert_eq!(h.disk.names("C:\\b"), ["b1.txt"]);
    assert_eq!(h.disk.bin_names(), ["sub", "one.txt"]);
    assert_eq!(h.names(cx), ["b1.txt"], "the folder on screen is read again");
    assert!(h.said().contains(&OpNotice::DismissUndo));
    assert!(h.said().contains(&OpNotice::Undid {
        what: UndoWhat::Copy(2)
    }));
    assert_eq!(h.next_undo(cx), None);
}

#[gpui_kit::test]
fn a_copy_pasted_beside_its_original_is_what_is_selected(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, "C:\\a"));
    let both = ["C:\\a\\sub", "C:\\a\\one.txt"];
    h.run(cx, |e, cx| e.select_only(Some(Path::new(both[1])), cx));
    h.disk.set_clipboard(&both, ClipboardMode::Copy);
    h.task(cx, |e, cx| e.paste(None, cx));
    assert_eq!(h.selected(cx), ["sub - Copy", "one - Copy.txt"]);

    // One that is stopped before it copied anything selects nothing else.
    h.run(cx, |e, cx| e.select_only(Some(Path::new("C:\\a\\two.txt")), cx));
    h.disk.cancel_next();
    h.task(cx, |e, cx| e.paste(None, cx));
    assert_eq!(h.selected(cx), ["two.txt"]);
}

#[test]
fn an_original_that_wasnt_copied_isnt_taken_for_its_copy() {
    let [one, two, copy] = ["C:\\a\\one.txt", "C:\\a\\two.txt", "C:\\a\\one - Copy.txt"].map(PathBuf::from);
    let stopped = Performed {
        completed: false,
        cancelled: false,
        items: vec![ItemResult {
            from: one.clone(),
            to: Some(copy.clone()),
        }],
        uncarried: Vec::new(),
    };
    let sources = [one, two];
    assert_eq!(placed(&stopped, &sources, Path::new("C:\\a")), [copy.as_path()]);
    // Elsewhere an item has its own name.
    assert_eq!(
        placed(&stopped, &sources, Path::new("C:\\b")),
        [copy, "C:\\b\\two.txt".into()]
    );
    // One that went in its folder isn't the item of its name that is there.
    let (sub, deep) = (PathBuf::from("C:\\a\\sub"), PathBuf::from("C:\\a\\sub\\deep.txt"));
    let moved = Performed {
        completed: true,
        cancelled: false,
        items: vec![ItemResult {
            from: sub.clone(),
            to: Some("C:\\b\\sub".into()),
        }],
        uncarried: Vec::new(),
    };
    let sources = [deep.clone(), sub];
    assert_eq!(placed(&moved, &sources, Path::new("C:\\b")), [Path::new("C:\\b\\sub")]);
    // Nothing goes along with a folder that can't go into itself.
    let sources = [PathBuf::from("C:\\a"), deep.clone()];
    let along = |dest: &str| gone_along(&sources, Path::new(dest))(&deep);
    assert_eq!(["C:\\b", "C:\\a", "C:\\a\\to"].map(along), [true, false, false]);
}

#[gpui_kit::test]
fn pasting_cut_files_moves_them_clears_the_clipboard_and_undo_moves_them_back(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, "C:\\a"));
    // Cut in the app: the items show dimmed until pasted.
    h.task(cx, |e, cx| {
        e.copy_to_clipboard(vec!["C:\\a\\تقرير.pdf".into()], ClipboardMode::Cut, cx)
    });
    h.read(cx, |e| assert!(e.cut_paths().contains(Path::new("C:\\a\\تقرير.pdf"))));
    assert_eq!(
        h.disk.clipboard(),
        Some(ClipboardFiles {
            paths: vec!["C:\\a\\تقرير.pdf".into()],
            mode: ClipboardMode::Cut
        })
    );
    assert!(h.go(cx, "C:\\c"));
    h.task(cx, |e, cx| e.paste(None, cx));

    assert_eq!(h.disk.names("C:\\c"), ["تقرير.pdf"]);
    assert!(!h.disk.exists("C:\\a\\تقرير.pdf"), "a move takes the original away");
    assert_eq!(h.disk.clipboard(), None, "a pasted cut empties the clipboard");
    h.read(cx, |e| assert!(e.cut_paths().is_empty()));
    assert_eq!(h.selected(cx), ["تقرير.pdf"]);
    assert!(h.said().iter().any(|n| matches!(
        n,
        OpNotice::Moved { count: 1, dest, .. } if dest == "C:\\c"
    )));

    let (_, what) = h.next_undo(cx).expect("undo");
    assert_eq!(what, UndoWhat::Move(1));
    h.task(cx, |e, cx| e.undo(None, cx));
    assert!(h.disk.exists("C:\\a\\تقرير.pdf"), "Undo puts it back where it was");
    assert!(!h.disk.exists("C:\\c\\تقرير.pdf"));
}

#[gpui_kit::test]
fn copying_to_the_clipboard_marks_cut_items_and_says_so(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, "C:\\a"));
    h.task(cx, |e, cx| {
        e.copy_to_clipboard(
            vec!["C:\\a\\one.txt".into(), "C:\\a\\two.txt".into()],
            ClipboardMode::Cut,
            cx,
        )
    });
    assert_eq!(h.read(cx, |e| e.cut_paths().len()), 2);
    assert!(h.events().contains(&ExplorerEvent::CutChanged));
    assert!(h.said().contains(&OpNotice::OnClipboard {
        count: 2,
        mode: ClipboardMode::Cut
    }));
    // Copying afterwards is not cutting: nothing shows dimmed any more.
    h.task(cx, |e, cx| {
        e.copy_to_clipboard(vec!["C:\\a\\one.txt".into()], ClipboardMode::Copy, cx)
    });
    h.read(cx, |e| assert!(e.cut_paths().is_empty()));
    assert!(h.said().contains(&OpNotice::OnClipboard {
        count: 1,
        mode: ClipboardMode::Copy
    }));
    // Nothing selected, nothing done.
    let before = h.said().len();
    h.task(cx, |e, cx| e.copy_to_clipboard(vec![], ClipboardMode::Copy, cx));
    assert_eq!(h.said().len(), before);
    // The clipboard being busy is told.
    h.disk.fail_clipboard("Another program is using the clipboard");
    h.task(cx, |e, cx| {
        e.copy_to_clipboard(vec!["C:\\a\\one.txt".into()], ClipboardMode::Copy, cx)
    });
    assert!(h.said().contains(&OpNotice::Failed {
        what: Failing::Clipboard,
        message: "Another program is using the clipboard".into()
    }));
}

#[gpui_kit::test]
fn a_name_with_an_unpaired_surrogate_goes_through_the_clipboard_as_it_is(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, "C:\\a"));
    let lone = path_with_unit("C:\\a\\x", 0xD800, "y.txt");
    h.task(cx, |e, cx| {
        e.copy_to_clipboard(vec![lone.clone()], ClipboardMode::Cut, cx)
    });
    assert!(h.read(cx, |e| e.cut_paths().contains(&lone)));
    assert_eq!(h.disk.clipboard().map(|c| c.paths), Some(vec![lone.clone()]));

    h.task(cx, |e, cx| e.paste(Some(Path::new("C:\\b")), cx));
    assert!(
        h.disk
            .ops()
            .iter()
            .any(|op| matches!(op, FileOp::Move { sources, dest } if *sources == [lone.clone()] && dest == "C:\\b")),
        "{:?}",
        h.disk.ops()
    );
}

#[gpui_kit::test]
fn the_recycle_bin_and_closed_folders_cant_be_cut_or_copied_from(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, glint_model::paths::RECYCLE_BIN));
    h.task(cx, |e, cx| {
        e.copy_to_clipboard(vec!["C:\\$Recycle.Bin\\$R1x".into()], ClipboardMode::Copy, cx)
    });
    assert_eq!(h.notices(), [Notice::InRecycleBin]);
    assert_eq!(h.disk.clipboard(), None);

    h.disk.folder("C:\\secret", vec![file("C:\\secret", "plans.txt", 5, 5)]);
    h.disk.deny("C:\\secret");
    assert!(h.go(cx, "C:\\secret"));
    h.task(cx, |e, cx| {
        e.copy_to_clipboard(vec!["C:\\secret\\plans.txt".into()], ClipboardMode::Cut, cx)
    });
    assert!(matches!(h.notices().last(), Some(Notice::Closed { path, .. }) if path == "C:\\secret"));
    assert_eq!(h.disk.clipboard(), None);
}

#[gpui_kit::test]
fn pasting_with_no_files_makes_a_file_of_the_picture_or_text_and_starts_renaming_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, "C:\\c"));
    // Nothing on the clipboard at all.
    h.task(cx, |e, cx| e.paste(None, cx));
    assert_eq!(h.said(), [OpNotice::NothingToPaste]);

    h.disk.set_paste_file(Some("Pasted text 2026-11-10.txt"));
    h.task(cx, |e, cx| e.paste(None, cx));
    assert_eq!(h.disk.names("C:\\c"), ["Pasted text 2026-11-10.txt"]);
    assert_eq!(h.selected(cx), ["Pasted text 2026-11-10.txt"]);
    assert_eq!(
        h.renaming(cx).as_deref(),
        Some(Path::new("C:\\c\\Pasted text 2026-11-10.txt"))
    );
    assert_eq!(
        h.next_undo(cx).map(|(_, what)| what),
        Some(UndoWhat::Paste("Pasted text 2026-11-10.txt".into()))
    );
    // Ctrl+Z takes the pasted file out again (it goes to the Recycle Bin).
    h.task(cx, |e, cx| e.undo(None, cx));
    assert_eq!(h.disk.names("C:\\c"), Vec::<String>::new());

    // Into a folder that isn't the one shown, it is said instead.
    h.disk.set_paste_file(Some("Pasted image.png"));
    h.task(cx, |e, cx| e.paste(Some(Path::new("C:\\b")), cx));
    assert!(h.disk.exists("C:\\b\\Pasted image.png"));
    assert!(h.said().contains(&OpNotice::PastedInto {
        made: "C:\\b\\Pasted image.png".into(),
        dest: "C:\\b".into()
    }));

    // A failing clipboard is told as "couldn't read".
    h.disk.fail_clipboard("The clipboard is locked");
    h.task(cx, |e, cx| e.paste(None, cx));
    assert!(h.said().contains(&OpNotice::Failed {
        what: Failing::ReadClipboard,
        message: "The clipboard is locked".into()
    }));
}

#[gpui_kit::test]
fn pasting_where_nothing_can_be_pasted_does_nothing(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    h.disk.set_clipboard(&["C:\\a\\one.txt"], ClipboardMode::Copy);
    // This PC and the Recycle Bin aren't folders to paste into.
    assert!(h.go(cx, ""));
    h.task(cx, |e, cx| e.paste(None, cx));
    assert!(h.go(cx, glint_model::paths::RECYCLE_BIN));
    h.task(cx, |e, cx| e.paste(None, cx));
    assert_eq!(h.disk.ops(), []);
    // A folder Windows keeps closed says so.
    h.disk.folder("C:\\secret", vec![]);
    h.disk.deny("C:\\secret");
    assert!(h.go(cx, "C:\\secret"));
    h.task(cx, |e, cx| e.paste(None, cx));
    assert!(matches!(h.notices().last(), Some(Notice::Closed { .. })));
    assert_eq!(h.disk.ops(), []);
}

#[gpui_kit::test]
fn a_failed_copy_is_told_and_changes_nothing(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, "C:\\b"));
    h.disk
        .set_clipboard(&["C:\\a\\one.txt", "C:\\a\\two.txt"], ClipboardMode::Copy);
    h.disk.fail_next("Access is denied");
    h.task(cx, |e, cx| e.paste(None, cx));
    assert!(h.said().contains(&OpNotice::Failed {
        what: Failing::Paste,
        message: "Access is denied".into()
    }));
    assert_eq!(h.disk.names("C:\\b"), ["b1.txt"]);
    assert_eq!(h.next_undo(cx), None);

    // The person cancelling in Windows' dialog is not an error: nothing is said, nothing is selected.
    h.disk.cancel_next();
    h.task(cx, |e, cx| e.paste(None, cx));
    assert_eq!(h.said().len(), 1);
    assert_eq!(h.selected(cx), Vec::<String>::new());
    assert_eq!(h.next_undo(cx), None);
}

#[gpui_kit::test]
fn the_basket_gathers_items_from_any_folder_once_and_leaves_out_what_cannot_be_moved(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.read(cx, |e| e.basket().is_empty()));
    h.run(cx, |e, cx| {
        e.add_to_basket(vec!["C:\\a\\one.txt".into(), "C:\\a\\two.txt".into()], cx);
    });
    assert!(h.said().contains(&OpNotice::Basketed { added: 2, total: 2 }));
    // The folder is left; what was gathered stays. The same item again, in other letters, is not added twice;
    // an archive's, a remote's and the Recycle Bin's items cannot be gathered.
    assert!(h.go(cx, "C:\\b"));
    h.run(cx, |e, cx| {
        e.add_to_basket(
            vec![
                "c:\\A\\ONE.txt".into(),
                "C:\\b\\b1.txt".into(),
                "C:\\x\\pack.zip\\in.txt".into(),
            ],
            cx,
        );
    });
    assert_eq!(
        h.read(cx, |e| e.basket().to_vec()),
        ["C:\\a\\one.txt", "C:\\a\\two.txt", "C:\\b\\b1.txt"]
    );
    assert_eq!(h.said().last(), Some(&OpNotice::Basketed { added: 1, total: 3 }));
    h.run(cx, |e, cx| e.add_to_basket(vec!["C:\\b\\b1.txt".into()], cx));
    assert_eq!(h.said().last(), Some(&OpNotice::Basketed { added: 0, total: 3 }));

    h.run(cx, |e, cx| e.remove_from_basket("C:\\a\\two.txt", cx));
    assert_eq!(h.read(cx, |e| e.basket().len()), 2);
    h.run(cx, Explorer::empty_basket);
    assert!(h.read(cx, |e| e.basket().is_empty()));
}

/// An archive, a document and a program are files like any other. The basket took each for something inside an archive,
/// by the extension of its own name, and left it out without a word.
#[gpui_kit::test]
fn the_basket_takes_archives_documents_and_programs_but_nothing_inside_one(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    let files = [
        "C:\\x\\pack.zip",
        "C:\\x\\Report.docx",
        "C:\\x\\setup.exe",
        "C:\\x\\disc.iso",
    ];
    let inside = ["C:\\x\\pack.zip\\in.txt", "C:\\x\\Report.docx\\word\\media\\image1.png"];
    h.run(cx, |e, cx| {
        e.add_to_basket(files.iter().chain(&inside).map(ToString::to_string).collect(), cx);
    });
    assert_eq!(h.read(cx, |e| e.basket().to_vec()), files);
    assert_eq!(h.said().last(), Some(&OpNotice::Basketed { added: 4, total: 4 }));
}

#[gpui_kit::test]
fn the_basket_drops_what_was_moved_or_deleted_meanwhile(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    h.run(cx, |e, cx| {
        e.add_to_basket(vec!["C:\\a\\one.txt".into(), "C:\\a\\gone.txt".into()], cx);
    });
    h.task(cx, Explorer::prune_basket);
    assert_eq!(h.read(cx, |e| e.basket().to_vec()), ["C:\\a\\one.txt"]);
}

/// A look into the basket on the train emptied it of all that was on the share at work.
#[gpui_kit::test]
fn the_basket_keeps_what_is_on_a_drive_that_is_away(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    let held = ["C:\\a\\one.txt", "C:\\b\\b1.txt"];
    h.run(cx, |e, cx| e.add_to_basket(held.map(String::from).into(), cx));
    h.disk.set_away(Some("C:\\b"));
    h.task(cx, Explorer::prune_basket);
    assert_eq!(h.read(cx, |e| e.basket().to_vec()), held);
}

/// Its own Batch rename emptied the basket.
#[gpui_kit::test]
fn the_basket_goes_along_with_what_is_renamed_and_comes_back_with_undo(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, "C:\\a"));
    let held = ["C:\\a\\one.txt", "C:\\a\\sub\\deep.txt"];
    h.run(cx, |e, cx| e.add_to_basket(held.map(String::from).into(), cx));
    for (item, name) in [("one.txt", "first.txt"), ("sub", "below")] {
        h.run(cx, |e, cx| e.begin_rename(Some(&Path::new("C:\\a").join(item)), cx));
        h.task(cx, |e, cx| e.commit_rename(name, cx));
    }
    let basket = |cx: &TestAppContext| h.read(cx, |e| e.basket().to_vec());
    assert_eq!(basket(cx), ["C:\\a\\first.txt", "C:\\a\\below\\deep.txt"]);
    h.task(cx, Explorer::prune_basket);
    assert_eq!(basket(cx).len(), 2);
    h.task(cx, |e, cx| e.undo(None, cx));
    h.task(cx, |e, cx| e.undo(None, cx));
    assert_eq!(basket(cx), held);
}

/// The step was thrown away when Ctrl+Z was pressed while the stick it was about was out.
#[gpui_kit::test]
fn a_step_on_a_drive_that_is_away_can_be_taken_back_once_it_is_there_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, "C:\\a"));
    let one = vec![PathBuf::from("C:\\a\\one.txt")];
    h.run(cx, |_, cx| {
        Explorer::drop_files(one, Path::new("C:\\b"), DropAction::Move, cx).detach();
    });
    let moved = h.next_undo(cx).expect("the move can be taken back");
    let is_here = |cx: &TestAppContext| h.names(cx).contains(&"one.txt".to_owned());
    h.disk.set_away(Some("C:\\b"));
    h.task(cx, |e, cx| e.undo(None, cx));
    let said = h.said();
    let last = said.last();
    assert!(
        matches!(last, Some(OpNotice::UndoFailed { again: Some(_), .. })),
        "{last:?}"
    );
    assert_eq!(h.next_undo(cx), Some(moved));
    h.disk.set_away(None);
    h.task(cx, |e, cx| e.undo(None, cx));
    assert!(is_here(cx));

    h.disk.set_away(Some("C:\\b"));
    h.task(cx, Explorer::redo);
    match h.said().last() {
        Some(OpNotice::RedoFailed { message, .. }) => assert!(message.contains("can't be reached"), "{message}"),
        said => panic!("{said:?}"),
    }
    assert!(is_here(cx));
    h.disk.set_away(None);
    h.task(cx, Explorer::redo);
    assert!(!is_here(cx));
}

#[gpui_kit::test]
fn move_here_and_copy_here_queue_the_basket_into_the_folder_shown(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    h.run(cx, |e, cx| {
        e.add_to_basket(
            vec!["C:\\a\\one.txt".into(), "C:\\a\\two.txt".into(), "C:\\b\\b1.txt".into()],
            cx,
        );
    });
    assert!(h.go(cx, "C:\\c"));
    h.task(cx, |e, cx| e.basket_to_here(JobKind::Copy, cx));
    assert_eq!(
        h.disk.queued(),
        [(
            JobKind::Copy,
            vec![
                PathBuf::from("C:\\a\\one.txt"),
                PathBuf::from("C:\\a\\two.txt"),
                PathBuf::from("C:\\b\\b1.txt")
            ],
            PathBuf::from("C:\\c"),
            true
        )]
    );
    assert_eq!(
        h.read(cx, |e| e.basket().len()),
        3,
        "a copy keeps the basket for the next folder"
    );

    // A copy beside its original is Windows' own, which gives it another name.
    assert!(h.go(cx, "C:\\b"));
    h.task(cx, |e, cx| e.basket_to_here(JobKind::Copy, cx));
    assert_eq!(h.disk.queued().len(), 1);
    assert_eq!(h.selected(cx), ["one.txt", "two.txt", "b1 - Copy.txt"]);

    // What is already there is not moved onto itself.
    h.task(cx, |e, cx| e.basket_to_here(JobKind::Move, cx));
    let queued = h.disk.queued();
    assert_eq!(queued.len(), 2);
    assert_eq!(queued[1].0, JobKind::Move);
    assert_eq!(queued[1].1, [Path::new("C:\\a\\one.txt"), Path::new("C:\\a\\two.txt")]);
    assert_eq!(queued[1].2, Path::new("C:\\b"));
    assert_eq!(
        h.read(cx, |e| e.basket().len()),
        3,
        "nothing leaves the basket before the queue says it arrived"
    );
}

/// A queued move takes each item out of the basket once the queue says it arrived, so one that failed, or that a
/// cancel left where it was, stays. Every item left as soon as the queue took the move.
#[gpui_kit::test]
fn a_moved_item_leaves_the_basket_once_the_queue_says_it_arrived(cx: &mut TestAppContext) {
    use glint_core::queue::{JobState, JobView, Made};
    let _guard = testing::lock();
    let h = harness(cx);
    let (one, two) = ("C:\\a\\one.txt", "C:\\a\\two.txt");
    h.run(cx, |e, cx| e.add_to_basket(vec![one.into(), two.into()], cx));
    assert!(h.go(cx, "C:\\c"));
    h.task(cx, |e, cx| e.basket_to_here(JobKind::Move, cx));
    assert_eq!(h.disk.queued().len(), 1);
    let job = |state: JobState, made: Vec<Made>| {
        vec![JobView {
            id: 1,
            kind: JobKind::Move,
            sources: [one.to_owned(), two.to_owned()].into(),
            dest: "C:\\c".into(),
            state,
            made,
            ..JobView::default()
        }]
    };

    Harness::queue_says(cx, job(JobState::Copying, Vec::new()));
    assert_eq!(h.read(cx, |e| e.basket().to_vec()), [one, two], "nothing arrived yet");
    // Cancelled once one.txt had arrived.
    let arrived = || Made {
        from: one.into(),
        to: "C:\\c\\one.txt".into(),
    };
    let mut on_the_way = job(JobState::Copying, Vec::new());
    on_the_way[0].went = vec![arrived()];
    Harness::queue_says(cx, on_the_way);
    assert_eq!(h.read(cx, |e| e.basket().to_vec()), [two]);
    Harness::queue_says(cx, job(JobState::Cancelled, vec![arrived()]));
    assert_eq!(h.read(cx, |e| e.basket().to_vec()), [two]);
    // The next move copies two.txt, whose original can't be deleted: it is still to be moved.
    let copied = Made {
        from: two.into(),
        to: "C:\\c\\two.txt".into(),
    };
    for (state, made) in [(JobState::Copying, Vec::new()), (JobState::Failed, vec![copied])] {
        let mut again = job(state, made);
        again[0].id = 2;
        Harness::queue_says(cx, again);
    }
    assert_eq!(h.read(cx, |e| e.basket().to_vec()), [two]);

    // What the basket holds of a folder goes with it. It is done with when the basket had the folder too.
    let (sub, deep) = ("C:\\a\\sub", "C:\\a\\sub\\deep.txt");
    for (id, held, left) in [
        (3, vec![deep, sub], vec![]),
        (4, vec![deep], vec!["C:\\c\\sub\\deep.txt"]),
    ] {
        h.run(cx, |e, cx| {
            e.empty_basket(cx);
            e.add_to_basket(held.into_iter().map(String::from).collect(), cx);
        });
        let mut went = job(JobState::Copying, Vec::new());
        went[0].id = id;
        went[0].went = vec![Made {
            from: sub.into(),
            to: "C:\\c\\sub".into(),
        }];
        Harness::queue_says(cx, went);
        assert_eq!(h.read(cx, |e| e.basket().to_vec()), left);
    }
}

/// The queue doesn't say what it skipped, so what it was given is looked for on disk.
#[gpui_kit::test]
fn a_searchs_results_lose_what_the_queue_moved(cx: &mut TestAppContext) {
    use glint_core::queue::{JobState, JobView};
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, "C:\\a"));
    h.task(cx, |e, cx| e.run_find("txt", &Wider::default(), cx));
    assert_eq!(h.names(cx), ["deep.txt", "one.txt", "two.txt"]);
    let job = |state: JobState| {
        vec![JobView {
            id: 1,
            kind: JobKind::Move,
            sources: ["sub", "one.txt", "two.txt"]
                .map(|name| format!("C:\\a\\{name}"))
                .into(),
            dest: "C:\\b".into(),
            state,
            ..JobView::default()
        }]
    };
    Harness::queue_says(cx, job(JobState::Copying));
    h.disk.folder("C:\\a", vec![file("C:\\a", "two.txt", 200, 20)]);
    h.disk.remove("C:\\a\\sub");
    Harness::queue_says(cx, job(JobState::Done));
    assert_eq!(h.names(cx), ["two.txt"], "it was skipped");
}

/// A move the queue won't take moves nothing: the basket keeps what it holds. It was emptied all the same.
#[gpui_kit::test]
fn a_move_the_queue_refuses_keeps_the_basket(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    h.run(cx, |e, cx| {
        e.add_to_basket(vec!["C:\\a\\one.txt".into(), "C:\\a\\two.txt".into()], cx);
    });
    assert!(h.go(cx, "C:\\c"));
    h.disk.fail_queue(glint_core::queue::Error::Protected("C:\\c".into()));
    h.task(cx, |e, cx| e.basket_to_here(JobKind::Move, cx));
    assert_eq!(h.disk.queued(), []);
    assert!(h.said().iter().any(|said| matches!(
        said,
        OpNotice::Failed {
            what: Failing::Queue(JobKind::Move),
            ..
        }
    )));
    assert_eq!(h.read(cx, |e| e.basket().len()), 2, "nothing moved, so both stay");
}

#[gpui_kit::test]
fn the_baskets_batch_rename_opens_with_what_it_holds_and_an_empty_basket_opens_nothing(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    h.task(cx, Explorer::basket_batch_rename);
    assert!(!h.events().iter().any(|e| matches!(e, ExplorerEvent::BatchRename(_))));
    h.run(cx, |e, cx| {
        e.add_to_basket(vec!["C:\\a\\one.txt".into(), "C:\\b\\b1.txt".into()], cx);
    });
    h.task(cx, Explorer::basket_batch_rename);
    assert!(h.events().contains(&ExplorerEvent::BatchRename(vec![
        "C:\\a\\one.txt".into(),
        "C:\\b\\b1.txt".into()
    ])));
}

/// Every file goes into every folder, but not into the one that it is in, nor a folder into itself.
#[gpui_kit::test]
fn a_paste_into_each_folder_copies_all_into_every_one_as_one_step(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, "C:\\a"));
    let folders = ["C:\\a\\sub", "C:\\c"].map(PathBuf::from);
    h.task(cx, |e, cx| e.paste_into_each(&folders, cx));
    assert_eq!(h.said(), [OpNotice::NoFilesOnClipboard]);

    let cut = ["C:\\a\\one.txt", "C:\\a\\sub\\deep.txt", "C:\\c"];
    h.disk.set_clipboard(&cut, ClipboardMode::Cut);
    let before = ["C:\\a\\sub", "C:\\c"].map(|folder| h.disk.names(folder));
    h.task(cx, |e, cx| e.paste_into_each(&folders, cx));
    let mut made = before.clone();
    made[0].extend(["one.txt", "c"].map(String::from));
    made[1].extend(["one.txt", "deep.txt"].map(String::from));
    let sorted = |mut names: Vec<String>| {
        names.sort();
        names
    };
    let there = || ["C:\\a\\sub", "C:\\c"].map(|folder| sorted(h.disk.names(folder)));
    assert_eq!(there(), made.map(sorted));
    assert!(cut.iter().all(|path| h.disk.exists(path)), "copies, though it was cut");
    assert!(h.disk.clipboard().is_some(), "it can still be moved somewhere");
    let Some((undo, UndoWhat::Copy(4))) = h.next_undo(cx) else {
        panic!("{:?}", h.next_undo(cx));
    };
    assert!(h.said().contains(&OpNotice::CopiedIntoEach {
        count: 4,
        undo: Some(undo)
    }));
    h.task(cx, |e, cx| e.undo(None, cx));
    assert_eq!(there(), before.map(sorted));
}

#[gpui_kit::test]
fn a_paste_into_each_folder_takes_files_that_have_no_path_and_lets_windows_say_why_not(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, "C:\\a"));
    let folders = ["C:\\a\\sub", "C:\\c"].map(PathBuf::from);
    h.disk.promise_files(&["mail.pdf"]);
    h.task(cx, |e, cx| e.paste_into_each(&folders, cx));
    assert!(h.disk.exists("C:\\a\\sub\\mail.pdf") && h.disk.exists("C:\\c\\mail.pdf"));
    assert_eq!(h.disk.unstaged().len(), 1, "what they were written to first is gone");

    // The folder that it is in can't go into one: Windows is asked all the same, as it says why.
    h.disk.set_clipboard(&["C:\\a"], ClipboardMode::Copy);
    h.disk
        .fail_next("The destination folder is a subfolder of the source folder");
    h.task(cx, |e, cx| e.paste_into_each(&["C:\\a\\sub".into()], cx));
    assert!(
        matches!(h.said().last(), Some(OpNotice::Failed { what: Failing::Paste, message })
        if message.contains("subfolder of the source"))
    );
}

#[gpui_kit::test]
fn paste_as_link_links_what_is_on_the_clipboard_and_each_link_is_its_own_undo_step(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    let runner = cx.update(FakeUndoRunner::install);
    assert!(h.go(cx, "C:\\b"));
    // Nothing on the clipboard.
    h.task(cx, |e, cx| e.paste_as_links(None, cx));
    assert_eq!(h.said(), [OpNotice::NoFilesOnClipboard]);
    assert_eq!(h.disk.linked(), []);

    h.disk
        .set_clipboard(&["C:\\a\\one.txt", "C:\\a\\two.txt"], ClipboardMode::Copy);
    h.task(cx, |e, cx| e.paste_as_links(None, cx));
    assert_eq!(
        h.disk.linked(),
        [(
            vec![PathBuf::from("C:\\a\\one.txt"), PathBuf::from("C:\\a\\two.txt")],
            PathBuf::from("C:\\b")
        )]
    );
    // Two links, no Undo button on the toast (it could only take one back), and the clipboard is as it was.
    assert!(h.said().iter().any(|n| matches!(
        n,
        OpNotice::Linked {
            count: 2,
            undo: None,
            ..
        }
    )));
    assert!(h.disk.clipboard().is_some());
    assert_eq!(h.selected(cx), ["one.txt", "two.txt"]);

    // Ctrl+Z takes the last link away, then the one before: the links only, through the links' own undo.
    assert_eq!(
        h.next_undo(cx).map(|(_, what)| what),
        Some(UndoWhat::Link("two.txt".into()))
    );
    h.task(cx, |e, cx| e.undo(None, cx));
    assert_eq!(runner.links_removed(), [vec![PathBuf::from("C:\\b\\two.txt")]]);
    assert_eq!(
        h.next_undo(cx).map(|(_, what)| what),
        Some(UndoWhat::Link("one.txt".into()))
    );
    h.task(cx, |e, cx| e.undo(None, cx));
    assert_eq!(runner.links_removed().len(), 2);
    assert_eq!(runner.links_removed()[1], [PathBuf::from("C:\\b\\one.txt")]);
    assert!(
        h.disk.ops().iter().all(|op| !matches!(op, FileOp::Delete { .. })),
        "nothing was recycled"
    );
    assert_eq!(h.next_undo(cx), None);
}

#[gpui_kit::test]
fn a_clone_pasted_as_link_goes_back_to_the_recycle_bin_on_undo(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    let runner = cx.update(FakeUndoRunner::install);
    assert!(h.go(cx, "C:\\b"));
    // A ReFS drive without hardlinks: the file is cloned, a copy of its own that may be changed after.
    h.disk.set_link_kind(glint_core::links::Kind::Clone);
    h.disk.set_clipboard(&["C:\\a\\one.txt"], ClipboardMode::Copy);
    h.task(cx, |e, cx| e.paste_as_links(None, cx));
    assert!(h.said().iter().any(|n| matches!(n, OpNotice::Linked { count: 1, .. })));
    h.task(cx, |e, cx| e.undo(None, cx));
    assert!(runner.links_removed().is_empty(), "a clone isn't removed as a link");
    assert!(
        matches!(&h.disk.ops()[..], [FileOp::Delete { .. }]),
        "it is recycled: {:?}",
        h.disk.ops()
    );
}

#[gpui_kit::test]
fn paste_as_link_into_a_place_that_cannot_hold_files_does_nothing(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    h.disk.set_clipboard(&["C:\\a\\one.txt"], ClipboardMode::Copy);
    h.task(cx, |e, cx| {
        e.paste_as_links(Some(Path::new(glint_model::paths::RECYCLE_BIN)), cx)
    });
    assert_eq!(h.disk.linked(), []);
}

#[gpui_kit::test]
fn a_failed_link_is_told_and_leaves_no_undo_step(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, "C:\\b"));
    h.disk.set_clipboard(&["C:\\a\\one.txt"], ClipboardMode::Copy);
    h.disk.fail_next("This drive can't hold a junction");
    h.task(cx, |e, cx| e.paste_as_links(None, cx));
    assert!(h.said().contains(&OpNotice::Failed {
        what: Failing::Link,
        message: "This drive can't hold a junction".into()
    }));
    assert_eq!(h.next_undo(cx), None);
}

#[gpui_kit::test]
fn paste_queued_adds_the_clipboard_to_the_copy_queue_and_a_cut_empties_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, "C:\\b"));
    // Nothing on the clipboard.
    h.task(cx, |e, cx| e.paste_queued(None, cx));
    assert_eq!(h.said(), [OpNotice::NoFilesOnClipboard]);

    h.disk.set_clipboard(&["C:\\a\\one.txt"], ClipboardMode::Copy);
    h.task(cx, |e, cx| e.paste_queued(None, cx));
    assert_eq!(
        h.disk.queued(),
        [(
            JobKind::Copy,
            vec![PathBuf::from("C:\\a\\one.txt")],
            PathBuf::from("C:\\b"),
            true
        )]
    );
    assert!(h.events().contains(&ExplorerEvent::QueueOpened));
    assert!(h.disk.ops().is_empty(), "the queue does it, not Windows' dialog");
    assert!(h.disk.clipboard().is_some(), "a copy leaves the clipboard");

    h.disk.set_clipboard(&["C:\\a\\two.txt"], ClipboardMode::Cut);
    h.task(cx, |e, cx| e.paste_queued(Some(Path::new("C:\\c")), cx));
    assert_eq!(h.disk.queued()[1].0, JobKind::Move);
    assert_eq!(h.disk.queued()[1].2, Path::new("C:\\c"));
    assert_eq!(h.disk.clipboard(), None);

    // A copy beside its original is Windows' own, which gives it another name.
    h.disk.set_clipboard(&["C:\\b\\b1.txt"], ClipboardMode::Copy);
    h.task(cx, |e, cx| e.paste_queued(None, cx));
    assert_eq!(h.disk.queued().len(), 2);
    assert_eq!(h.selected(cx), ["b1 - Copy.txt"]);

    // Bug: a cut one went to the queue all the same, which deleted an empty folder there.
    h.disk.set_clipboard(&["C:\\b\\b1.txt"], ClipboardMode::Cut);
    h.task(cx, |e, cx| e.paste_queued(None, cx));
    assert_eq!(h.disk.queued().len(), 2);
    assert!(h.disk.exists("C:\\b\\b1.txt"));

    // Settings → verify copies is passed on.
    cx.update(|cx| crate::state::update(cx, |s| s.file_ops.verify_copies = false));
    h.disk.set_clipboard(&["C:\\a\\one.txt"], ClipboardMode::Copy);
    h.task(cx, |e, cx| e.paste_queued(None, cx));
    assert!(!h.disk.queued()[2].3);

    // A queue that refuses is told.
    h.disk.fail_queue(glint_core::queue::Error::IntoItself("C:\\a".into()));
    h.task(cx, |e, cx| e.paste_queued(None, cx));
    assert!(h.said().contains(&OpNotice::Failed {
        what: Failing::Queue(JobKind::Copy),
        message: "“C:\\a” can't go into itself".into()
    }));

    // A cut the queue won't take moved nothing: it stays on the clipboard, for a paste somewhere else. It was
    // forgotten all the same.
    h.disk.set_clipboard(&["C:\\a\\two.txt"], ClipboardMode::Cut);
    h.disk.fail_queue(glint_core::queue::Error::Protected("C:\\c".into()));
    h.task(cx, |e, cx| e.paste_queued(Some(Path::new("C:\\c")), cx));
    assert!(h.said().iter().any(|said| matches!(
        said,
        OpNotice::Failed {
            what: Failing::Queue(JobKind::Move),
            ..
        }
    )));
    assert!(
        h.disk.clipboard().is_some_and(|files| files.mode == ClipboardMode::Cut),
        "the cut is still on the clipboard"
    );
}

#[gpui_kit::test]
fn settings_say_who_moves_items_and_moves_them_back(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    let moved_and_back = |cx: &mut TestAppContext| {
        h.task(cx, |_, cx| {
            Explorer::drop_files(vec!["C:\\a\\two.txt".into()], Path::new("C:\\b"), DropAction::Move, cx)
        });
        h.task(cx, |e, cx| e.undo(None, cx));
    };
    moved_and_back(cx);
    cx.update(|cx| crate::state::update(cx, |s| s.transfers.fast = false));
    moved_and_back(cx);
    assert!(matches!(
        &h.disk.ops()[..],
        [
            FileOp::Move { .. },
            FileOp::MoveBack { .. },
            FileOp::Move { .. },
            FileOp::MoveBack { .. }
        ]
    ));
    assert_eq!(
        h.disk.movers(),
        [Mover::Glint, Mover::Glint, Mover::Windows, Mover::Windows]
    );
}

#[gpui_kit::test]
fn with_the_copy_queue_on_settings_send_pastes_and_drops_to_the_queue(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    cx.update(|cx| crate::state::update(cx, |s| s.file_ops.copy_queue = true));
    assert!(h.go(cx, "C:\\b"));
    h.run(cx, |e, cx| e.select_only(Some(Path::new("C:\\b\\b1.txt")), cx));
    h.disk.set_clipboard(&["C:\\a\\one.txt"], ClipboardMode::Cut);
    h.task(cx, |e, cx| e.paste(None, cx));
    assert_eq!(h.selected(cx), ["b1.txt"], "nothing has arrived yet");
    assert_eq!(h.disk.queued().len(), 1);
    assert_eq!(h.disk.queued()[0].0, JobKind::Move);
    assert_eq!(h.disk.ops(), []);
    assert!(h.disk.exists("C:\\a\\one.txt"), "the queue hasn't run");
    assert_eq!(
        h.disk.clipboard(),
        None,
        "a cut paste forgets the clipboard once queued"
    );

    h.task(cx, |_, cx| {
        Explorer::drop_files(vec!["C:\\a\\two.txt".into()], Path::new("C:\\b"), DropAction::Copy, cx)
    });
    assert_eq!(h.disk.queued().len(), 2);
    assert_eq!(h.disk.queued()[1].0, JobKind::Copy);

    // Renames and deletes never go to the queue.
    h.task(cx, |e, cx| {
        e.delete_paths(vec!["C:\\b\\b1.txt".into()], Deleting::ToRecycleBin, None, cx)
    });
    assert_eq!(h.disk.queued().len(), 2);
    assert!(matches!(&h.disk.ops()[..], [FileOp::Delete { .. }]));
}

#[gpui_kit::test]
fn with_the_copy_queue_on_windows_still_does_what_the_queue_doesnt(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    cx.update(|cx| crate::state::update(cx, |s| s.file_ops.copy_queue = true));

    // A copy pasted into the folder it's in: Windows makes the "… - Copy".
    assert!(h.go(cx, "C:\\a"));
    h.disk.set_clipboard(&["C:\\a\\one.txt"], ClipboardMode::Copy);
    h.task(cx, |e, cx| e.paste(None, cx));
    assert!(matches!(&h.disk.ops()[..], [FileOp::Copy { dest, .. }] if dest == "C:\\a"));
    // A cut pasted where it is, with one from elsewhere: nothing for the queue to ask about.
    h.disk
        .set_clipboard(&["C:\\b\\b1.txt", "C:\\A\\two.txt"], ClipboardMode::Cut);
    h.task(cx, |e, cx| e.paste(Some(Path::new("C:\\a\\")), cx));
    assert!(matches!(&h.disk.ops()[..], [_, FileOp::Move { .. }]));
    assert_eq!(h.disk.queued(), []);
    assert!(!h.events().contains(&ExplorerEvent::QueueOpened));

    // What the queue won't take (a folder that needs an administrator's rights) is Windows' to do, with its own
    // prompt: no failure is said, and the queue's panel doesn't open.
    assert!(h.go(cx, "C:\\c"));
    let before = h.disk.ops().len();
    h.disk.fail_queue(glint_core::queue::Error::Protected("C:\\c".into()));
    h.disk.set_clipboard(&["C:\\a\\two.txt"], ClipboardMode::Cut);
    h.task(cx, |e, cx| e.paste(None, cx));
    assert_eq!(h.disk.queued(), []);
    assert!(matches!(&h.disk.ops()[before..], [FileOp::Move { dest, .. }] if dest == "C:\\c"));
    assert!(h.disk.exists("C:\\c\\two.txt"), "moved by Windows' own");
    assert!(!h.said().iter().any(|said| matches!(said, OpNotice::Failed { .. })));
    assert!(!h.events().contains(&ExplorerEvent::QueueOpened));
    // The next one goes to the queue again.
    h.disk.set_clipboard(&["C:\\a\\one.txt"], ClipboardMode::Copy);
    h.task(cx, |e, cx| e.paste(None, cx));
    assert_eq!(h.disk.queued().len(), 1);
}

/// A moved item whose marks stayed behind is counted apart from the items that didn't move, and those come first.
#[gpui_kit::test]
fn a_finished_queue_job_counts_items_that_left_their_marks_apart(cx: &mut TestAppContext) {
    use glint_core::queue::{Failure, FailureKind, JobState, JobView};
    let _guard = testing::lock();
    let h = harness(cx);
    let failure = |name: &str, kind, error: &str| Failure {
        path: format!("C:\\a\\{name}"),
        kind,
        error: error.into(),
    };
    let job = |id: u64, state: JobState, errors: Vec<Failure>| {
        vec![JobView {
            id,
            kind: JobKind::Move,
            sources: ["C:\\a\\one.txt".to_owned(), "C:\\a\\two.txt".to_owned()].into(),
            dest: "C:\\b".into(),
            state,
            errors,
            ..JobView::default()
        }]
    };
    let left = || {
        failure(
            "one.txt",
            FailureKind::MarksLeft,
            "Moved, but its marks didn't come along",
        )
    };
    Harness::queue_says(cx, job(1, JobState::Copying, Vec::new()));
    Harness::queue_says(cx, job(1, JobState::Done, vec![left()]));
    assert!(h.said().contains(&OpNotice::QueueErrors {
        kind: JobKind::Move,
        not_done: 0,
        marks_left: 1,
        detail: "one.txt: Moved, but its marks didn't come along".into()
    }));
    let errors = vec![
        left(),
        failure(
            "three.txt",
            FailureKind::MarksLeft,
            "Moved, but its marks didn't come along",
        ),
        failure(
            "four.txt",
            FailureKind::MarksLeft,
            "Moved, but its marks didn't come along",
        ),
        failure("two.txt", FailureKind::NotDone, "Access is denied"),
    ];
    Harness::queue_says(cx, job(2, JobState::Copying, Vec::new()));
    Harness::queue_says(cx, job(2, JobState::Done, errors));
    assert!(
        h.said().contains(&OpNotice::QueueErrors {
            kind: JobKind::Move,
            not_done: 1,
            marks_left: 3,
            detail:
                "two.txt: Access is denied\none.txt: Moved, but its marks didn't come along\nthree.txt: Moved, but \
                 its marks didn't come along"
                    .into()
        })
    );
}

#[gpui_kit::test]
fn a_finished_queue_job_offers_undo_reports_errors_and_reads_the_folder_again(cx: &mut TestAppContext) {
    use glint_core::queue::{Failure, FailureKind, JobState, JobView, Made};
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, "C:\\b"));
    let job = |state: JobState| {
        vec![JobView {
            id: 7,
            kind: JobKind::Copy,
            sources: ["C:\\a\\one.txt".to_owned(), "C:\\a\\two.txt".to_owned()].into(),
            dest: "C:\\b".into(),
            state,
            errors: vec![Failure {
                path: "C:\\a\\two.txt".into(),
                kind: FailureKind::NotDone,
                error: "Access is denied".into(),
            }],
            left_out: 1,
            made: vec![Made {
                from: "C:\\a\\one.txt".into(),
                to: "C:\\b\\one.txt".into(),
            }],
            ..JobView::default()
        }]
    };
    let moving = |state: JobState, made: Vec<Made>| {
        vec![JobView {
            id: 8,
            kind: JobKind::Move,
            sources: ["C:\\a\\two.txt".to_owned()].into(),
            dest: "C:\\b".into(),
            state,
            made,
            ..JobView::default()
        }]
    };
    // A job that's done when it's first told was never seen running: nothing is said about it.
    let first_told_done = JobView {
        id: 9,
        ..job(JobState::Done).remove(0)
    };
    Harness::queue_says(cx, vec![first_told_done]);
    assert_eq!(h.said(), []);
    // Running: nothing yet.
    Harness::queue_says(cx, job(JobState::Copying));
    assert_eq!(h.said(), []);
    // It makes its copy, and finishes.
    h.disk.folder(
        "C:\\b",
        vec![file("C:\\b", "b1.txt", 1, 1), file("C:\\b", "one.txt", 100, 10)],
    );
    Harness::queue_says(cx, job(JobState::Done));
    assert!(h.said().iter().any(|n| matches!(
        n,
        OpNotice::Partly { did: (JobKind::Copy, 1), of: 2, dest, .. } if dest == "C:\\b"
    )));
    assert!(h.said().contains(&OpNotice::QueueErrors {
        kind: JobKind::Copy,
        not_done: 1,
        marks_left: 0,
        detail: "two.txt: Access is denied".into()
    }));
    assert_eq!(
        h.names(cx),
        ["b1.txt", "one.txt"],
        "the folder it went into is read again"
    );
    assert_eq!(h.selected(cx), ["one.txt"], "nothing else was selected");
    assert_eq!(h.next_undo(cx).map(|(_, what)| what), Some(UndoWhat::Copy(1)));

    // Told again (the queue repeats every job in each event): nothing new happens.
    let before = h.said().len();
    Harness::queue_says(cx, job(JobState::Done));
    assert_eq!(h.said().len(), before);

    // Undo recycles the copy.
    h.task(cx, |e, cx| e.undo(None, cx));
    assert_eq!(h.disk.bin_names(), ["one.txt"]);
    assert_eq!(h.names(cx), ["b1.txt"]);

    // A finished move can be taken back.
    h.run(cx, |e, cx| e.select_only(Some(Path::new("C:\\b\\b1.txt")), cx));
    Harness::queue_says(cx, moving(JobState::Copying, Vec::new()));
    h.disk.folder(
        "C:\\b",
        vec![file("C:\\b", "b1.txt", 1, 1), file("C:\\b", "two.txt", 200, 20)],
    );
    h.disk
        .folder("C:\\a", vec![folder("C:\\a", "sub"), file("C:\\a", "one.txt", 100, 10)]);
    Harness::queue_says(
        cx,
        moving(
            JobState::Done,
            vec![Made {
                from: "C:\\a\\two.txt".into(),
                to: "C:\\b\\two.txt".into(),
            }],
        ),
    );
    assert!(h.said().iter().any(|n| matches!(n, OpNotice::Moved { count: 1, .. })));
    assert_eq!(h.next_undo(cx).map(|(_, what)| what), Some(UndoWhat::Move(1)));
    assert_eq!(h.selected(cx), ["b1.txt"], "what was selected meanwhile stays so");
    h.task(cx, |e, cx| e.undo(None, cx));
    assert!(matches!(h.disk.ops().last(), Some(FileOp::MoveBack { items })
        if items.len() == 1 && items[0].folder == Path::new("C:\\a") && items[0].name == "two.txt"));
}

#[gpui_kit::test]
fn deleting_recycles_selects_the_next_item_and_undo_restores(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, "C:\\a"));
    h.run(cx, |e, cx| e.select_only(Some(Path::new("C:\\a\\one.txt")), cx));
    h.task(cx, |e, cx| {
        e.delete_paths(
            vec!["C:\\a\\one.txt".into()],
            Deleting::ToRecycleBin,
            Some("C:\\a\\two.txt".into()),
            cx,
        )
    });
    assert!(!h.disk.exists("C:\\a\\one.txt"));
    assert_eq!(h.disk.bin_names(), ["one.txt"]);
    assert_eq!(h.names(cx), ["sub", "two.txt", "تقرير.pdf"]);
    assert_eq!(h.selected(cx), ["two.txt"], "the next item is selected, like Explorer");
    assert!(matches!(
        &h.disk.ops()[..],
        [FileOp::Delete {
            how: Deleting::ToRecycleBin,
            confirm: Confirmation::Skip,
            ..
        }]
    ));
    assert!(
        h.said()
            .iter()
            .any(|n| matches!(n, OpNotice::Recycled { count: 1, .. }))
    );
    assert_eq!(h.next_undo(cx).map(|(_, what)| what), Some(UndoWhat::Delete(1)));

    h.task(cx, |e, cx| e.undo(None, cx));
    assert!(h.disk.exists("C:\\a\\one.txt"));
    assert_eq!(h.disk.bin_names(), Vec::<String>::new());
    assert_eq!(h.names(cx), ["sub", "one.txt", "two.txt", "تقرير.pdf"]);
}

#[gpui_kit::test]
fn a_delete_that_ends_while_another_folder_opens_leaves_the_tab_there(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, "C:\\a"));
    let ops = h.disk.hold_ops();
    let deleting = h.explorer.update(cx, |e, cx| {
        e.delete_paths(
            vec!["C:\\a\\one.txt".into()],
            Deleting::ToRecycleBin,
            Some("C:\\a\\two.txt".into()),
            cx,
        )
    });
    cx.run_until_parked();
    // The folder the person opens is held, so the delete ends while it is on its way.
    let listing = h.disk.hold("C:\\b");
    let going = h.explorer.update(cx, |e, cx| {
        e.navigate_task(Location::parse("C:\\b"), NavOptions::default(), cx)
    });
    cx.run_until_parked();
    ops.close();
    cx.foreground_executor().block_test(deleting);
    listing.close();
    assert!(
        cx.foreground_executor().block_test(going),
        "the person's navigation is not superseded"
    );
    cx.run_until_parked();
    assert_eq!(h.path(cx), "C:\\b", "the tab stays where the person went");
}

#[gpui_kit::test]
fn deleting_for_good_asks_and_offers_no_undo(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, "C:\\a"));
    h.run(cx, |e, cx| e.select_only(Some(Path::new("C:\\a\\two.txt")), cx));
    h.task(cx, |e, cx| {
        e.delete_paths(vec!["C:\\a\\two.txt".into()], Deleting::ForGood, None, cx)
    });
    assert!(!h.disk.exists("C:\\a\\two.txt"));
    assert_eq!(h.disk.bin_names(), Vec::<String>::new());
    assert!(matches!(
        &h.disk.ops()[..],
        [FileOp::Delete {
            how: Deleting::ForGood,
            confirm: Confirmation::Ask,
            ..
        }]
    ));
    assert_eq!(
        h.selected(cx),
        Vec::<String>::new(),
        "nothing is selected when there is no next item"
    );
    assert_eq!(h.next_undo(cx), None);
    assert!(!h.said().iter().any(|n| matches!(n, OpNotice::Recycled { .. })));
}

#[gpui_kit::test]
fn each_way_to_delete_asks_as_its_own_setting_says(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, "C:\\a"));
    // The question that Glint asked, and what Windows was told to do if it was told anything.
    let asked = |cx: &mut TestAppContext, path: &str, how| {
        h.events.borrow_mut().clear();
        let told = h.disk.ops().len();
        h.run(cx, |e, cx| e.delete_paths(vec![path.into()], how, None, cx).detach());
        let question = h.events().into_iter().find_map(|event| match event {
            ExplorerEvent::Ask(Ask::Recycle(going)) => Some(going),
            _ => None,
        });
        let confirm = h.disk.ops().get(told).map(|op| match op {
            FileOp::Delete { confirm, .. } => *confirm,
            other => panic!("{other:?}"),
        });
        (question, confirm)
    };
    cx.update(|cx| {
        crate::state::update(cx, |s| {
            s.file_ops.confirm_delete = true;
            s.for_good.confirm = false;
        });
    });
    assert_eq!(
        asked(cx, "C:\\a\\one.txt", Deleting::ForGood),
        (None, Some(Confirmation::Skip))
    );
    // The answer is no: what asked is dropped with it.
    let (question, told) = asked(cx, "C:\\a\\two.txt", Deleting::ToRecycleBin);
    let question = question.expect("Glint asks");
    assert_eq!((question.name.as_str(), question.count, told), ("two.txt", 1, None));
    drop(question);
    h.events.borrow_mut().clear();
    cx.run_until_parked();
    assert!(h.disk.exists("C:\\a\\two.txt"));
    assert_eq!(h.said(), []);
    // The answer is yes: Windows doesn't ask once more.
    let (question, _) = asked(cx, "C:\\a\\two.txt", Deleting::ToRecycleBin);
    question.expect("Glint asks again").yes.say();
    cx.run_until_parked();
    assert!(!h.disk.exists("C:\\a\\two.txt"));
    assert!(matches!(
        h.disk.ops().last(),
        Some(FileOp::Delete {
            confirm: Confirmation::Skip,
            ..
        })
    ));
    // A share has no Recycle Bin: Windows asks about deleting for good, and Glint doesn't.
    h.disk.folder("\\\\nas\\a", vec![file("\\\\nas\\a", "one.txt", 1, 0)]);
    assert_eq!(
        asked(cx, "\\\\nas\\a\\one.txt", Deleting::ToRecycleBin),
        (None, Some(Confirmation::Ask))
    );
}

#[gpui_kit::test]
fn a_cancelled_or_failed_delete_leaves_the_selection_and_says_what_it_must(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, "C:\\a"));
    h.run(cx, |e, cx| e.select_only(Some(Path::new("C:\\a\\one.txt")), cx));
    // The person said no in Windows' own question.
    h.disk.cancel_next();
    h.task(cx, |e, cx| {
        e.delete_paths(
            vec!["C:\\a\\one.txt".into()],
            Deleting::ToRecycleBin,
            Some("C:\\a\\two.txt".into()),
            cx,
        )
    });
    assert!(h.disk.exists("C:\\a\\one.txt"));
    assert_eq!(h.selected(cx), ["one.txt"]);
    assert_eq!(h.said(), []);
    // A failure.
    h.disk.fail_next("The file is in use");
    h.task(cx, |e, cx| {
        e.delete_paths(vec!["C:\\a\\one.txt".into()], Deleting::ToRecycleBin, None, cx)
    });
    assert!(h.said().contains(&OpNotice::Failed {
        what: Failing::Delete,
        message: "The file is in use".into()
    }));
    // Nothing to delete is nothing done.
    h.task(cx, |e, cx| e.delete_paths(vec![], Deleting::ToRecycleBin, None, cx));
    assert_eq!(h.disk.ops().len(), 2);
}

#[gpui_kit::test]
fn what_is_too_big_for_the_recycle_bin_is_asked_about_once_the_rest_went(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    h.disk.set_bin_limit(150);
    assert!(h.go(cx, "C:\\a"));
    h.run(cx, |e, cx| e.select_only(Some(Path::new("C:\\a\\two.txt")), cx));
    h.task(cx, |e, cx| {
        e.delete_paths(
            vec!["C:\\a\\one.txt".into(), "C:\\a\\two.txt".into()],
            Deleting::ToRecycleBin,
            Some("C:\\a\\sub".into()),
            cx,
        )
    });
    assert_eq!(h.disk.bin_names(), ["one.txt"]);
    assert!(matches!(h.said()[..], [OpNotice::Recycled { count: 1, .. }]));
    assert_eq!(h.selected(cx), ["two.txt"], "it stays selected until the answer");
    let ask = h.too_big().pop().expect("the question was asked");
    assert_eq!((&ask.names[..], ask.paths.len()), (&["two.txt".to_string()][..], 1));

    h.task(cx, |e, cx| e.confirm_purge(ask, cx));
    assert_eq!(h.names(cx), ["sub", "تقرير.pdf"]);
    assert_eq!(h.disk.bin_names(), ["one.txt"], "it went for good");
    assert_eq!(h.selected(cx), ["sub"], "the next item is selected, like Explorer");
    // Undo brings the rest back.
    h.task(cx, |e, cx| e.undo(None, cx));
    assert_eq!(h.names(cx), ["sub", "one.txt", "تقرير.pdf"]);
    assert_eq!(h.too_big().len(), 1);
}

#[gpui_kit::test]
fn a_searchs_results_lose_what_went_and_keep_what_was_too_big_for_the_recycle_bin(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    h.disk.set_bin_limit(150);
    assert!(h.go(cx, "C:\\a"));
    h.task(cx, |e, cx| e.run_find("t", &Wider::default(), cx));
    assert_eq!(h.names(cx), ["deep.txt", "one.txt", "two.txt"]);
    h.run(cx, |e, cx| {
        e.select_only(Some(Path::new("C:\\a\\one.txt")), cx);
        e.toggle_selected(Path::new("C:\\a\\two.txt"), cx);
    });
    h.task(cx, |e, cx| {
        e.delete_paths(
            vec!["C:\\a\\one.txt".into(), "C:\\a\\two.txt".into()],
            Deleting::ToRecycleBin,
            Some("C:\\a\\sub\\deep.txt".into()),
            cx,
        )
    });
    assert_eq!(h.names(cx), ["deep.txt", "two.txt"]);
    assert_eq!(h.selected(cx), ["two.txt"]);
    let ask = h.too_big().pop().expect("the question was asked");
    h.task(cx, |e, cx| e.confirm_purge(ask, cx));
    assert_eq!(
        (h.names(cx), h.selected(cx)),
        (vec!["deep.txt".to_string()], vec!["deep.txt".to_string()])
    );
}

#[gpui_kit::test]
fn a_drop_on_the_recycle_bin_and_an_undo_ask_about_what_is_too_big_for_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    h.disk.set_bin_limit(150);
    assert!(h.go(cx, "C:\\b"));
    h.run(cx, |e, cx| e.select_only(Some(Path::new("C:\\b\\b1.txt")), cx));
    h.task(cx, |_, cx| {
        Explorer::drop_files(
            vec!["C:\\a\\two.txt".into()],
            Path::new(glint_model::paths::RECYCLE_BIN),
            DropAction::Copy,
            cx,
        )
    });
    h.task(cx, |_, cx| {
        Explorer::drop_files(vec!["C:\\a\\two.txt".into()], Path::new("C:\\c"), DropAction::Copy, cx)
    });
    h.task(cx, |e, cx| e.undo(None, cx));
    let asked = h.too_big();
    let paths: Vec<&Path> = asked.iter().flat_map(|ask| &ask.paths).map(PathBuf::as_path).collect();
    assert_eq!(paths, ["C:\\a\\two.txt", "C:\\c\\two.txt"].map(Path::new));
    for ask in asked {
        h.task(cx, |e, cx| e.confirm_purge(ask, cx));
    }
    assert!(!h.disk.exists("C:\\a\\two.txt") && !h.disk.exists("C:\\c\\two.txt"));
    assert_eq!(
        h.selected(cx),
        ["b1.txt"],
        "the folder on screen has nothing to do with it"
    );
    let failed = |n: &OpNotice| matches!(n, OpNotice::Failed { .. } | OpNotice::UndoFailed { .. });
    assert!(!h.said().iter().any(failed), "{:?}", h.said());
}

#[gpui_kit::test]
fn a_closed_folder_cant_be_changed(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    h.disk.folder("C:\\secret", vec![file("C:\\secret", "plans.txt", 5, 5)]);
    h.disk.deny("C:\\secret");
    assert!(h.go(cx, "C:\\secret"));
    h.task(cx, |e, cx| {
        e.delete_paths(vec!["C:\\secret\\plans.txt".into()], Deleting::ToRecycleBin, None, cx)
    });
    assert!(matches!(h.notices().last(), Some(Notice::Closed { .. })));
    h.task(cx, |e, cx| e.new_item(NewItem::Folder, cx));
    h.run(cx, |e, cx| e.begin_rename(Some(Path::new("C:\\secret\\plans.txt")), cx));
    assert_eq!(h.notices().len(), 3);
    assert_eq!(h.disk.ops(), []);
    assert_eq!(h.renaming(cx), None);
}

#[gpui_kit::test]
fn what_a_server_shares_is_changed_on_the_server_itself(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    let (nas, photos) = (Path::new("\\\\nas"), "\\\\nas\\photos");
    h.disk
        .folder("\\\\nas", vec![folder("\\\\nas", "music"), folder("\\\\nas", "photos")]);
    h.disk.folder(photos, vec![file(photos, "beach.jpg", 1, 1)]);
    h.disk.set_clipboard(&["C:\\a\\one.txt"], ClipboardMode::Copy);
    assert!(h.go(cx, "\\\\nas"));
    h.task(cx, |e, cx| {
        e.delete_paths(vec![photos.into()], Deleting::ToRecycleBin, None, cx)
    });
    h.task(cx, |e, cx| {
        e.copy_to_clipboard(vec![photos.into()], ClipboardMode::Cut, cx)
    });
    h.task(cx, |e, cx| e.new_item(NewItem::Folder, cx));
    h.task(cx, |e, cx| e.paste(None, cx));
    h.task(cx, |e, cx| e.paste_queued(None, cx));
    h.run(cx, |e, cx| e.begin_rename(Some(Path::new(photos)), cx));
    h.run(cx, Explorer::batch_rename_folder);
    let said = Notice::SharedBy { server: "nas".into() };
    assert_eq!(h.notices(), vec![said; 7]);
    assert_eq!((h.disk.ops(), h.disk.queued().len()), (vec![], 0));
    assert_eq!(h.renaming(cx), None);
    // A drop there does nothing, as in the folder it comes from.
    h.task(cx, |_, cx| {
        Explorer::drop_files(vec!["C:\\a\\one.txt".into()], nas, DropAction::Copy, cx)
    });
    assert_eq!(h.disk.ops(), []);

    // A share is copied, and what is in one changes, as anywhere else.
    h.task(cx, |e, cx| {
        e.copy_to_clipboard(vec![photos.into()], ClipboardMode::Copy, cx)
    });
    let copied = h.disk.clipboard().expect("the share is on the clipboard");
    assert_eq!(copied.paths, [PathBuf::from(photos)]);
    assert!(h.go(cx, photos));
    h.task(cx, |e, cx| {
        e.delete_paths(
            vec![format!("{photos}\\beach.jpg").into()],
            Deleting::ToRecycleBin,
            None,
            cx,
        )
    });
    assert!(!h.disk.exists("\\\\nas\\photos\\beach.jpg"));
}

/// A whole share is copied under its own name, though its path has no file name, and the copy is selected like any other.
#[gpui_kit::test]
fn a_share_is_copied_and_its_copy_is_selected(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    two_panes(&h, cx);
    let share = "\\\\nas\\photos";
    h.disk.folder("\\\\nas", vec![folder("\\\\nas", "photos")]);
    h.disk.folder(share, vec![file(share, "beach.jpg", 10, 50)]);
    h.task(cx, |e, cx| {
        e.copy_to_other_pane(JobKind::Copy, Some(vec![share.into()]), cx)
    });
    assert!(h.disk.exists("C:\\b\\photos\\beach.jpg"));
    h.read(cx, |e| {
        let other = e.pane_tab(1).expect("right pane");
        assert!(other.selection.contains(Path::new("C:\\b\\photos")));
    });
    h.disk.set_clipboard(&[share], ClipboardMode::Copy);
    h.task(cx, |e, cx| e.paste(None, cx));
    assert!(h.disk.exists("C:\\a\\photos\\beach.jpg"));
    assert_eq!(h.selected(cx), ["photos"]);
    assert!(h.go(cx, "C:\\a\\sub"));
    h.task(cx, |_, cx| {
        Explorer::drop_files(vec![share.into()], Path::new("C:\\a\\sub"), DropAction::Copy, cx)
    });
    assert!(h.disk.exists("C:\\a\\sub\\photos\\beach.jpg"));
    assert_eq!(h.selected(cx), ["photos"]);
}

#[gpui_kit::test]
fn dropping_files_on_the_open_folder_copies_or_moves_and_selects_them(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, "C:\\b"));
    h.task(cx, |_, cx| {
        Explorer::drop_files(vec!["C:\\a\\one.txt".into()], Path::new("C:\\b"), DropAction::Copy, cx)
    });
    assert!(h.disk.exists("C:\\b\\one.txt") && h.disk.exists("C:\\a\\one.txt"));
    assert_eq!(h.selected(cx), ["one.txt"]);
    assert_eq!(h.names(cx), ["b1.txt", "one.txt"]);

    h.task(cx, |_, cx| {
        Explorer::drop_files(
            vec!["C:\\a\\تقرير.pdf".into()],
            Path::new("C:\\b"),
            DropAction::Move,
            cx,
        )
    });
    assert!(h.disk.exists("C:\\b\\تقرير.pdf") && !h.disk.exists("C:\\a\\تقرير.pdf"));
    assert!(h.said().iter().any(|n| matches!(n, OpNotice::Moved { count: 1, .. })));
    assert_eq!(h.selected(cx), ["تقرير.pdf"]);
}

#[gpui_kit::test]
fn a_drop_that_would_do_nothing_does_nothing(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, "C:\\a"));
    // Into the folder they are already in, onto themselves, into themselves.
    h.task(cx, |_, cx| {
        Explorer::drop_files(vec!["C:\\a\\one.txt".into()], Path::new("C:\\a"), DropAction::Copy, cx)
    });
    h.task(cx, |_, cx| {
        Explorer::drop_files(vec!["C:\\a".into()], Path::new("C:\\a"), DropAction::Move, cx)
    });
    h.task(cx, |_, cx| {
        Explorer::drop_files(vec!["C:\\a".into()], Path::new("C:\\a\\sub"), DropAction::Move, cx)
    });
    h.task(cx, |_, cx| {
        Explorer::drop_files(vec!["C:\\a".into()], Path::new("C:\\a\\sub"), DropAction::Link, cx)
    });
    assert_eq!(h.disk.ops(), []);
    assert_eq!(h.disk.linked(), []);
    assert_eq!(h.said(), []);
}

/// Bug: an Alt or Ctrl+Shift drop showed the link cursor but copied the files.
#[gpui_kit::test]
fn a_link_drop_makes_links_not_copies(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    let runner = cx.update(FakeUndoRunner::install);
    assert!(h.go(cx, "C:\\b"));
    h.task(cx, |_, cx| {
        Explorer::drop_files(vec!["C:\\a\\one.txt".into()], Path::new("C:\\b"), DropAction::Link, cx)
    });
    assert_eq!(
        h.disk.linked(),
        [(vec![PathBuf::from("C:\\a\\one.txt")], PathBuf::from("C:\\b"))]
    );
    assert_eq!(h.disk.ops(), [], "nothing was copied");
    // As Paste as link says it: one link, with its Undo on the notice, selected where it was made.
    assert!(h.said().iter().any(|n| matches!(
        n,
        OpNotice::Linked {
            count: 1,
            undo: Some(_),
            ..
        }
    )));
    assert_eq!(h.selected(cx), ["one.txt"]);
    // Ctrl+Z takes the link away and nothing else.
    h.task(cx, |e, cx| e.undo(None, cx));
    assert_eq!(runner.links_removed(), [vec![PathBuf::from("C:\\b\\one.txt")]]);
    assert_eq!(h.next_undo(cx), None);
}

#[gpui_kit::test]
fn a_link_drop_that_fails_is_told_by_its_count_and_leaves_no_undo_step(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, "C:\\b"));
    h.disk.fail_next("This drive can't hold a junction");
    h.task(cx, |_, cx| {
        Explorer::drop_files(
            vec!["C:\\a\\one.txt".into(), "C:\\a\\sub".into()],
            Path::new("C:\\b"),
            DropAction::Link,
            cx,
        )
    });
    assert!(h.said().contains(&OpNotice::Failed {
        what: Failing::LinkItems { count: 2 },
        message: "This drive can't hold a junction\nThis drive can't hold a junction".into()
    }));
    assert_eq!(h.disk.ops(), []);
    assert_eq!(h.next_undo(cx), None);
}

#[gpui_kit::test]
fn a_link_drop_on_the_recycle_bin_recycles(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    h.task(cx, |_, cx| {
        Explorer::drop_files(
            vec!["C:\\a\\two.txt".into()],
            Path::new(glint_model::paths::RECYCLE_BIN),
            DropAction::Link,
            cx,
        )
    });
    assert_eq!(h.disk.linked(), []);
    assert_eq!(h.disk.bin_names(), ["two.txt"]);
}

#[test]
fn a_drop_does_something_only_outside_the_items_folder_and_above_its_destination() {
    let drops = |path: &str, dest: &str| droppable(Path::new(path), Path::new(dest));
    assert!(drops("C:\\b\\y.txt", "C:\\a"));
    assert!(!drops("C:\\a\\x.txt", "C:\\a"));
    assert!(
        !drops("C:\\A\\X.txt", "c:\\a\\"),
        "case and a trailing separator don't matter"
    );
    assert!(!drops("C:\\a", "C:\\a"));
    assert!(!drops("C:\\a", "C:\\a\\sub"));
    assert!(drops("C:\\ab", "C:\\a\\sub"));
    assert!(drops("D:\\photos", "C:\\"));
    // The top of a drive, and what is further down in the destination.
    assert!(!drops("C:\\x.txt", "C:\\"));
    assert!(drops("C:\\a\\sub\\x.txt", "C:\\a") && drops("C:\\a\\sub\\x.txt", "C:\\"));
    // Into a share, and not in among them.
    assert!(drops("C:\\a\\x.txt", "\\\\nas\\photos") && !drops("C:\\a\\x.txt", "\\\\nas"));
    // A name with an unpaired surrogate is compared unit for unit.
    let lone = path_with_unit("C:\\a\\d", 0xDC00, "");
    assert!(!droppable(&lone, &lone.join("sub")));
    assert!(!droppable(&lone.join("x.txt"), &lone));
    assert!(droppable(&lone, Path::new("C:\\b")));
}

#[gpui_kit::test]
fn a_drop_on_another_folder_says_once_that_it_copied_and_a_drop_on_the_recycle_bin_recycles(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, "C:\\b"));
    let copied = |h: &Harness| {
        let said = h.said().into_iter();
        said.filter(|n| matches!(n, OpNotice::Copied { dest, .. } if dest == "C:\\c"))
            .count()
    };
    // The folder isn't on screen: it can only be said.
    h.task(cx, |_, cx| {
        Explorer::drop_files(vec!["C:\\a\\one.txt".into()], Path::new("C:\\c"), DropAction::Copy, cx)
    });
    assert!(h.disk.exists("C:\\c\\one.txt"));
    assert_eq!(copied(&h), 1);
    assert_eq!(h.names(cx), ["b1.txt"], "this tab isn't showing it");
    // The copy queue says it once it has copied, not when it is asked to.
    cx.update(|cx| crate::state::update(cx, |s| s.file_ops.copy_queue = true));
    h.task(cx, |_, cx| {
        Explorer::drop_files(vec!["C:\\a\\two.txt".into()], Path::new("C:\\c"), DropAction::Copy, cx)
    });
    assert_eq!((h.disk.queued().len(), copied(&h)), (1, 1));

    // On the Recycle Bin: recycled, with Windows asking where Settings say.
    h.task(cx, |_, cx| {
        Explorer::drop_files(
            vec!["C:\\a\\two.txt".into()],
            Path::new(glint_model::paths::RECYCLE_BIN),
            DropAction::Copy,
            cx,
        )
    });
    assert!(!h.disk.exists("C:\\a\\two.txt"));
    assert_eq!(h.disk.bin_names(), ["two.txt"]);
    assert!(
        h.said()
            .iter()
            .any(|n| matches!(n, OpNotice::Recycled { count: 1, .. }))
    );
    // A failure there is told by its count.
    h.disk.fail_next("Access is denied");
    h.task(cx, |_, cx| {
        Explorer::drop_files(
            vec!["C:\\a\\sub".into()],
            Path::new(glint_model::paths::RECYCLE_BIN),
            DropAction::Copy,
            cx,
        )
    });
    assert!(h.said().contains(&OpNotice::Failed {
        what: Failing::DeleteItems { count: 1 },
        message: "Access is denied".into()
    }));
}

/// Two panes: the left on `C:\a`, the right on `C:\b`, the keyboard in the left.
fn two_panes(h: &Harness, cx: &mut TestAppContext) {
    assert!(h.go(cx, "C:\\a"));
    h.run(cx, Explorer::toggle_dual);
    assert!(h.go(cx, "C:\\b"));
    h.run(cx, |e, cx| e.focus_pane(0, cx));
}

/// Going through a folder and moving some of it away is one key after the other: the next arrow goes on from there.
#[gpui_kit::test]
fn the_keyboard_stays_where_what_was_moved_away_was(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    two_panes(&h, cx);
    let at = |cx: &TestAppContext| {
        let focus = h.read(cx, |e| Some(e.active_tab()?.selection.focus()?.to_path_buf()));
        focus.map(|path| into_text(path.file_name().unwrap()))
    };
    assert_eq!(h.names(cx), ["sub", "one.txt", "two.txt", "تقرير.pdf"]);
    for (moved, next) in [("one.txt", "two.txt"), ("تقرير.pdf", "two.txt"), ("two.txt", "sub")] {
        h.run(cx, |e, cx| e.select_only(Some(&Path::new("C:\\a").join(moved)), cx));
        h.task(cx, |e, cx| e.copy_to_other_pane(JobKind::Move, None, cx));
        assert!(!h.names(cx).contains(&moved.into()));
        assert_eq!((at(cx).as_deref(), h.selected(cx)), (Some(next), vec![]), "{moved}");
        // Also once the folder was read again for something else.
        changed_on_disk(cx, "C:\\a");
        assert_eq!((at(cx).as_deref(), h.selected(cx)), (Some(next), vec![]), "{moved}");
    }
}

#[gpui_kit::test]
fn copying_to_the_other_pane_copies_the_selection_and_shows_it_there(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    two_panes(&h, cx);
    h.run(cx, |e, cx| e.select_only(Some(Path::new("C:\\a\\one.txt")), cx));
    h.task(cx, |e, cx| e.copy_to_other_pane(JobKind::Copy, None, cx));
    assert!(h.disk.exists("C:\\b\\one.txt") && h.disk.exists("C:\\a\\one.txt"));
    h.read(cx, |e| {
        let other = e.pane_tab(1).expect("right pane");
        assert!(other.rows.iter().any(|r| r.name == "one.txt"));
        assert!(other.selection.contains(Path::new("C:\\b\\one.txt")));
        assert_eq!(e.active_pane(), 0, "the keyboard stays where it was");
    });

    // Moving takes the item out of the folder on the left.
    h.task(cx, |e, cx| {
        e.copy_to_other_pane(JobKind::Move, Some(vec!["C:\\a\\two.txt".into()]), cx)
    });
    assert!(h.disk.exists("C:\\b\\two.txt") && !h.disk.exists("C:\\a\\two.txt"));
    assert_eq!(h.names(cx), ["sub", "one.txt", "تقرير.pdf"]);
    // An item already in that folder isn't copied onto itself, which is said.
    let before = h.disk.ops().len();
    h.task(cx, |e, cx| {
        e.copy_to_other_pane(JobKind::Copy, Some(vec!["C:\\b\\b1.txt".into()]), cx)
    });
    assert_eq!(h.disk.ops().len(), before);
    assert_eq!(h.said().last(), Some(&OpNotice::OtherPane(OtherPane::Same)));
    // The folder that is open there isn't in itself.
    h.task(cx, |e, cx| {
        e.copy_to_other_pane(JobKind::Copy, Some(vec!["C:\\b".into()]), cx)
    });
    assert_eq!(h.disk.ops().len(), before);
    let said = OpNotice::Failed {
        what: Failing::CopyOrMove {
            kind: JobKind::Copy,
            count: 1,
        },
        message: "“C:\\b” can't go into itself".into(),
    };
    assert_eq!(h.said().last(), Some(&said));
}

#[gpui_kit::test]
fn a_selected_item_that_the_filter_hides_is_neither_moved_nor_renamed(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    two_panes(&h, cx);
    let [one, two] = ["C:\\a\\one.txt", "C:\\a\\two.txt"].map(Path::new);
    h.run(cx, |e, cx| {
        e.select_only(Some(one), cx);
        e.toggle_selected(two, cx);
        e.set_filter("one", None, cx);
    });
    h.run(cx, |e, cx| e.begin_rename(None, cx));
    assert_eq!(h.renaming(cx).as_deref(), Some(one));
    h.run(cx, |e, cx| {
        e.cancel_rename(cx);
        e.toggle_selected(two, cx);
    });
    h.task(cx, |e, cx| e.copy_to_other_pane(JobKind::Move, None, cx));
    assert!(h.disk.exists("C:\\b\\one.txt") && h.disk.exists("C:\\a\\two.txt"));
}

#[gpui_kit::test]
fn a_copy_that_ends_leaves_the_other_pane_in_the_folder_it_went_on_to(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    two_panes(&h, cx);
    let ops = h.disk.hold_ops();
    let one = Some(vec!["C:\\a\\one.txt".into()]);
    let copying = h
        .explorer
        .update(cx, |e, cx| e.copy_to_other_pane(JobKind::Copy, one, cx));
    cx.run_until_parked();
    h.run(cx, |e, cx| e.focus_pane(1, cx));
    assert!(h.go(cx, "C:\\c"));
    ops.close();
    cx.foreground_executor().block_test(copying);
    cx.run_until_parked();
    assert!(h.disk.exists("C:\\b\\one.txt"));
    assert_eq!(h.path(cx), "C:\\c");
}

#[gpui_kit::test]
fn copying_to_the_other_pane_says_why_when_there_is_no_folder_there(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    // One pane.
    assert!(h.go(cx, "C:\\a"));
    h.run(cx, |e, cx| e.select_only(Some(Path::new("C:\\a\\one.txt")), cx));
    h.task(cx, |e, cx| e.copy_to_other_pane(JobKind::Copy, None, cx));
    assert_eq!(h.said(), [OpNotice::OtherPane(OtherPane::NoFolder)]);

    // The other pane is on This PC, which has no folder to copy into either.
    h.run(cx, Explorer::toggle_dual);
    assert!(h.go(cx, ""));
    h.run(cx, |e, cx| e.focus_pane(0, cx));
    h.task(cx, |e, cx| {
        e.copy_to_other_pane(JobKind::Copy, Some(vec!["C:\\a\\one.txt".into()]), cx)
    });
    assert_eq!(h.said().len(), 2);

    // A folder Windows keeps closed.
    h.disk.folder("C:\\secret", vec![]);
    h.disk.deny("C:\\secret");
    h.run(cx, |e, cx| e.focus_pane(1, cx));
    assert!(h.go(cx, "C:\\secret"));
    h.run(cx, |e, cx| e.focus_pane(0, cx));
    h.task(cx, |e, cx| {
        e.copy_to_other_pane(JobKind::Copy, Some(vec!["C:\\a\\one.txt".into()]), cx)
    });
    assert_eq!(h.said().last(), Some(&OpNotice::OtherPane(OtherPane::Closed)));

    // A server's list of shares.
    h.disk.folder("\\\\nas", vec![folder("\\\\nas", "photos")]);
    h.run(cx, |e, cx| e.focus_pane(1, cx));
    assert!(h.go(cx, "\\\\nas"));
    h.run(cx, |e, cx| e.focus_pane(0, cx));
    h.task(cx, |e, cx| {
        e.copy_to_other_pane(JobKind::Copy, Some(vec!["C:\\a\\one.txt".into()]), cx)
    });
    assert_eq!(h.notices().last(), Some(&Notice::SharedBy { server: "nas".into() }));
    assert_eq!(h.disk.ops(), []);
}

#[gpui_kit::test]
fn copying_from_the_recycle_bin_to_the_other_pane_says_to_restore_first(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    two_panes(&h, cx);
    assert!(h.go(cx, glint_model::paths::RECYCLE_BIN));
    h.task(cx, |e, cx| {
        e.copy_to_other_pane(JobKind::Copy, Some(vec!["C:\\$Recycle.Bin\\$R1x".into()]), cx)
    });
    assert_eq!(h.notices(), [Notice::InRecycleBin]);
    assert_eq!(h.disk.ops(), []);
}

#[gpui_kit::test]
fn f2_renames_the_focused_item_and_enter_commits_the_new_name(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(true);
    let h = harness(cx);
    assert!(h.go(cx, "C:\\a"));
    h.run(cx, |e, cx| e.select_only(Some(Path::new("C:\\a\\تقرير.pdf")), cx));
    h.run(cx, |e, cx| e.begin_rename(None, cx));
    assert_eq!(h.renaming(cx).as_deref(), Some(Path::new("C:\\a\\تقرير.pdf")));

    let renamed = h.task(cx, |e, cx| e.commit_rename("تقرير نهائي.pdf. ", cx));
    assert!(renamed);
    assert_eq!(h.renaming(cx), None);
    assert!(
        h.disk.exists("C:\\a\\تقرير نهائي.pdf"),
        "trailing dots and spaces are dropped"
    );
    assert!(!h.disk.exists("C:\\a\\تقرير.pdf"));
    assert_eq!(h.selected(cx), ["تقرير نهائي.pdf"]);
    h.read(cx, |e| {
        let tab = e.active_tab().expect("tab");
        assert_eq!(tab.selection.focus(), Some(Path::new("C:\\a\\تقرير نهائي.pdf")));
    });
    assert!(h.said().iter().any(|n| matches!(
        n,
        OpNotice::Renamed { to, .. } if to == "C:\\a\\تقرير نهائي.pdf"
    )));
    assert_eq!(
        h.next_undo(cx).map(|(_, what)| what),
        Some(UndoWhat::Rename("تقرير نهائي.pdf".into()))
    );

    // Undo gives the old name back.
    h.task(cx, |e, cx| e.undo(None, cx));
    assert!(h.disk.exists("C:\\a\\تقرير.pdf"));
    assert!(matches!(h.disk.ops().last(), Some(FileOp::Rename { name, .. }) if name == "تقرير.pdf"));
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn a_better_name_comes_of_what_the_file_says_unless_it_is_taken_or_only_online(cx: &mut TestAppContext) {
    use glint_model::better_names::{Origin, Told};
    use glint_model::entries::attr;
    let _guard = testing::lock();
    let h = harness(cx);
    let names = ["scan0001.pdf", "scan0002.pdf", "The plan.pdf"];
    let mut online = file("C:\\x", "scan0003.pdf", 5, 0);
    online.attrs |= attr::RECALL_ON_DATA_ACCESS;
    let files = names.map(|name| file("C:\\x", name, 5, 0));
    let others = [online, folder("C:\\x", "my%20things")];
    h.disk.folder("C:\\x", files.into_iter().chain(others).collect());
    let says = |name: &str, title: &str| {
        let names = vec![(title.to_owned(), Origin::Text)];
        h.disk.on_told(format!("C:\\x\\{name}"), Told { names, taken: None });
    };
    says("scan0001.pdf", "Minutes: May");
    says("scan0002.pdf", "the plan");
    says("scan0003.pdf", "Not here");
    assert!(h.go(cx, "C:\\x"));
    let mut better = |name: &str| {
        let path = Path::new("C:\\x").join(name);
        let ideas = h.task(cx, |e, cx| e.better_names(e.active_tab_id(), &path, cx));
        Vec::from_iter(ideas.into_iter().map(|idea| idea.name))
    };
    assert_eq!(better("scan0001.pdf"), ["Minutes - May.pdf"]);
    assert_eq!(better("scan0002.pdf"), [""; 0], "another file is called that");
    assert_eq!(better("scan0003.pdf"), [""; 0], "it would have to be downloaded");
    assert_eq!(better("my%20things"), ["my things"]);
    assert_eq!(better("gone.pdf"), [""; 0]);
}

#[gpui_kit::test]
fn renaming_to_nothing_the_same_name_or_a_bad_one_renames_nothing(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, "C:\\a"));
    for typed in ["", "  ", "one.txt", "one.txt . ", "a/b", "what?"] {
        h.run(cx, |e, cx| e.begin_rename(Some(Path::new("C:\\a\\one.txt")), cx));
        assert_eq!(h.renaming(cx).as_deref(), Some(Path::new("C:\\a\\one.txt")));
        let closed = h.task(cx, |e, cx| e.commit_rename(typed, cx));
        assert_eq!(closed, h.renaming(cx).is_none(), "{typed:?}");
        assert_eq!(
            closed,
            !typed.contains(['/', '?']),
            "a bad name stays in the box: {typed:?}"
        );
    }
    assert_eq!(h.said(), [OpNotice::InvalidName, OpNotice::InvalidName]);
    assert_eq!(h.disk.ops(), []);
    // A name that's taken is the engine's to refuse, and is told. The box stays for another one.
    h.run(cx, |e, cx| e.begin_rename(Some(Path::new("C:\\a\\one.txt")), cx));
    assert!(!h.task(cx, |e, cx| e.commit_rename("two.txt", cx)));
    assert_eq!(h.renaming(cx).as_deref(), Some(Path::new("C:\\a\\one.txt")));
    assert!(h.said().iter().any(|n| matches!(
        n,
        OpNotice::Failed { what: Failing::Rename { name }, .. } if name == "one.txt"
    )));
    assert!(h.disk.exists("C:\\a\\one.txt"));
    // Leaving the box closes it, with a bad name in it as well.
    for typed in ["two.txt", "a/b"] {
        h.run(cx, |e, cx| e.begin_rename(Some(Path::new("C:\\a\\one.txt")), cx));
        assert!(!h.task(cx, |e, cx| e.leave_rename_in(e.active_tab_id(), typed, cx)));
        assert_eq!(h.renaming(cx), None);
    }
    // With no box open there is nothing to commit.
    assert!(!h.task(cx, |e, cx| e.commit_rename("x.txt", cx)));
}

/// A name that ends in a space or a dot is left alone by Enter, and is changed by another name.
#[gpui_kit::test]
fn a_folder_whose_name_ends_in_a_space_or_a_dot_is_renamed_only_to_another_name(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    h.disk
        .folder("C:\\b", vec![folder("C:\\b", "foo "), folder("C:\\b", "foo.")]);
    assert!(h.go(cx, "C:\\b"));
    for (name, new) in [("foo ", "space"), ("foo.", "dot")] {
        let path = Path::new("C:\\b").join(name);
        h.run(cx, |e, cx| e.begin_rename(Some(&path), cx));
        assert!(h.task(cx, |e, cx| e.commit_rename(name, cx)));
        assert_eq!(h.renaming(cx), None);
        assert_eq!(h.disk.ops().len(), usize::from(name == "foo."), "nothing to rename");
        h.run(cx, |e, cx| e.begin_rename(Some(&path), cx));
        assert!(h.task(cx, |e, cx| e.commit_rename(new, cx)));
        assert!(
            matches!(h.disk.ops().last(), Some(FileOp::Rename { path: from, name }) if *from == path && name == new)
        );
    }
}

#[gpui_kit::test]
fn escape_cancels_renaming_and_f2_on_several_items_opens_the_batch_rename(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, "C:\\a"));
    h.run(cx, |e, cx| e.select_only(Some(Path::new("C:\\a\\one.txt")), cx));
    h.run(cx, |e, cx| e.begin_rename(None, cx));
    assert!(h.renaming(cx).is_some());
    h.run(cx, Explorer::cancel_rename);
    assert_eq!(h.renaming(cx), None);
    assert_eq!(h.disk.ops(), []);

    // Several selected: the batch rename, not a box.
    h.run(cx, |e, cx| e.toggle_selected(Path::new("C:\\a\\two.txt"), cx));
    h.run(cx, |e, cx| e.begin_rename(None, cx));
    assert_eq!(h.renaming(cx), None);
    assert!(h.events().contains(&ExplorerEvent::BatchRename(vec![
        "C:\\a\\one.txt".into(),
        "C:\\a\\two.txt".into()
    ])));
    // Naming the item asks for that one only, and selects only it.
    h.run(cx, |e, cx| e.begin_rename(Some(Path::new("C:\\a\\two.txt")), cx));
    assert_eq!(h.renaming(cx).as_deref(), Some(Path::new("C:\\a\\two.txt")));
    assert_eq!(h.selected(cx), ["two.txt"]);
}

/// Ctrl+Shift+R and the palette's row did nothing with nothing selected, and gave one selected item its rename box,
/// where the item menu, the palette and the README all say "the items in this folder".
#[gpui_kit::test]
fn ctrl_shift_r_renames_the_items_selected_when_several_are_and_the_folders_otherwise(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, "C:\\a"));
    let folder: Vec<String> = h.names(cx).iter().map(|name| format!("C:\\a\\{name}")).collect();
    let opened = |h: &Harness| -> Vec<Vec<String>> {
        let opened = h.events().into_iter().filter_map(|event| match event {
            ExplorerEvent::BatchRename(paths) => Some(paths),
            _ => None,
        });
        opened.collect()
    };

    // Nothing selected, then one item: every item of the folder, and no rename box.
    h.run(cx, Explorer::batch_rename);
    assert_eq!(opened(&h), std::slice::from_ref(&folder));
    h.run(cx, |e, cx| e.select_only(Some(Path::new("C:\\a\\one.txt")), cx));
    h.run(cx, Explorer::batch_rename);
    assert_eq!(opened(&h), [folder.clone(), folder.clone()]);
    assert_eq!(h.renaming(cx), None);

    // Several: those.
    h.run(cx, |e, cx| e.toggle_selected(Path::new("C:\\a\\two.txt"), cx));
    h.run(cx, Explorer::batch_rename);
    let two = vec!["C:\\a\\one.txt".to_string(), "C:\\a\\two.txt".to_string()];
    assert_eq!(opened(&h), [folder.clone(), folder, two]);

    // A search's results aren't a folder: one of them selected gets its rename box, as with F2.
    h.task(cx, |e, cx| e.run_find("one", &Wider::default(), cx));
    h.run(cx, |e, cx| e.select_only(Some(Path::new("C:\\a\\one.txt")), cx));
    h.run(cx, Explorer::batch_rename);
    assert_eq!(opened(&h).len(), 3);
    assert_eq!(h.renaming(cx).as_deref(), Some(Path::new("C:\\a\\one.txt")));
}

/// Tab (or Shift+Tab) in the rename box of `renaming` with `typed` in it.
fn step(h: &Harness, cx: &mut TestAppContext, typed: &str, step: RenameStep) -> bool {
    h.task(cx, |e, cx| {
        let tab = e.active_tab_id();
        e.step_rename_in(tab, typed, step, cx)
    })
}

#[gpui_kit::test]
fn tab_renames_and_opens_the_box_on_the_next_item_and_shift_tab_on_the_previous(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, "C:\\a"));
    h.run(cx, |e, cx| e.begin_rename(Some(Path::new("C:\\a\\one.txt")), cx));
    assert!(step(&h, cx, "uno.txt", RenameStep::Next));
    assert!(h.disk.exists("C:\\a\\uno.txt") && !h.disk.exists("C:\\a\\one.txt"));
    // The next item is the one that followed it before the rename moved it down the list.
    assert_eq!(h.renaming(cx).as_deref(), Some(Path::new("C:\\a\\two.txt")));
    assert_eq!(h.selected(cx), ["two.txt"]);
    assert!(!h.read(cx, |e| e.rename_busy(e.active_tab_id())));

    // Shift+Tab with the name as it was: nothing to rename, and the box goes to the item before.
    let ops = h.disk.ops().len();
    assert!(step(&h, cx, "two.txt", RenameStep::Previous));
    assert_eq!(h.disk.ops().len(), ops);
    assert_eq!(h.renaming(cx).as_deref(), Some(Path::new("C:\\a\\sub")));
    // At the first item Shift+Tab closes the box; at the last, Tab does.
    assert!(step(&h, cx, "sub", RenameStep::Previous));
    assert_eq!(h.renaming(cx), None);
    h.run(cx, |e, cx| e.begin_rename(Some(Path::new("C:\\a\\تقرير.pdf")), cx));
    assert!(step(&h, cx, "تقرير.pdf", RenameStep::Next));
    assert_eq!(h.renaming(cx), None);
}

#[gpui_kit::test]
fn tab_goes_by_the_order_the_list_shows_sorted_and_filtered(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, "C:\\a"));
    h.run(cx, |e, cx| e.begin_rename(Some(Path::new("C:\\a\\two.txt")), cx));
    // Sorted by name the file after two.txt is the Arabic one; sorted the other way it is one.txt.
    h.run(cx, |e, cx| {
        e.set_sort(
            Sort {
                key: SortKey::Name,
                desc: true,
            },
            cx,
        );
    });
    assert!(step(&h, cx, "two.txt", RenameStep::Next));
    assert_eq!(h.renaming(cx).as_deref(), Some(Path::new("C:\\a\\one.txt")));
    h.run(cx, |e, cx| {
        e.set_sort(
            Sort {
                key: SortKey::Name,
                desc: false,
            },
            cx,
        );
    });
    // Filtered to the names with an x, the Arabic one is not shown: two.txt is the last.
    h.run(cx, |e, cx| e.set_filter("x", None, cx));
    h.run(cx, |e, cx| e.begin_rename(Some(Path::new("C:\\a\\one.txt")), cx));
    assert!(step(&h, cx, "one.txt", RenameStep::Next));
    assert_eq!(h.renaming(cx).as_deref(), Some(Path::new("C:\\a\\two.txt")));
    assert!(step(&h, cx, "two.txt", RenameStep::Next));
    assert_eq!(h.renaming(cx), None);
}

#[gpui_kit::test]
fn a_tab_rename_that_fails_stays_in_place_and_does_not_move_on(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, "C:\\a"));
    h.run(cx, |e, cx| e.begin_rename(Some(Path::new("C:\\a\\one.txt")), cx));
    // A name that is taken, and one Windows can't have.
    assert!(!step(&h, cx, "two.txt", RenameStep::Next));
    assert!(h.said().iter().any(|n| matches!(
        n,
        OpNotice::Failed { what: Failing::Rename { name }, .. } if name == "one.txt"
    )));
    assert_eq!(h.renaming(cx).as_deref(), Some(Path::new("C:\\a\\one.txt")));
    assert!(
        !h.read(cx, |e| e.rename_busy(e.active_tab_id())),
        "it can be tried again"
    );
    assert!(!step(&h, cx, "a/b", RenameStep::Next));
    assert!(h.said().contains(&OpNotice::InvalidName));
    assert_eq!(h.renaming(cx).as_deref(), Some(Path::new("C:\\a\\one.txt")));
    assert!(h.disk.exists("C:\\a\\one.txt"));
    // Fixed, it goes through and moves on.
    assert!(step(&h, cx, "uno.txt", RenameStep::Next));
    assert_eq!(h.renaming(cx).as_deref(), Some(Path::new("C:\\a\\two.txt")));
}

/// The folder is read again under the new name before the box goes on to the next item. What is typed while the box is
/// closed would go to the list.
#[gpui_kit::test]
fn the_box_stays_open_until_a_tab_rename_goes_on_to_the_next_item(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, "C:\\a"));
    h.run(cx, |e, cx| e.begin_rename(Some(Path::new("C:\\a\\one.txt")), cx));
    let open = Rc::new(RefCell::new(Vec::new()));
    let _watching = cx.update(|cx| {
        let open = open.clone();
        cx.observe(&h.explorer, move |e, cx| {
            let tab = e.read(cx).active_tab().expect("a tab");
            open.borrow_mut().push(tab.renaming.is_some());
        })
    });
    assert!(step(&h, cx, "uno.txt", RenameStep::Next));
    assert_eq!(h.renaming(cx).as_deref(), Some(Path::new("C:\\a\\two.txt")));
    let open = open.borrow();
    assert!(!open.is_empty() && !open.contains(&false), "{open:?}");
}

#[gpui_kit::test]
fn escape_while_a_tab_rename_runs_leaves_the_box_closed(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, "C:\\a"));
    h.run(cx, |e, cx| e.begin_rename(Some(Path::new("C:\\a\\one.txt")), cx));
    let task = h.explorer.update(cx, |e, cx| {
        let tab = e.active_tab_id();
        e.step_rename_in(tab, "uno.txt", RenameStep::Next, cx)
    });
    // Enter or Tab again while it runs does nothing.
    assert!(h.read(cx, |e| e.rename_busy(e.active_tab_id())));
    assert!(!h.task(cx, |e, cx| e.commit_rename("other.txt", cx)));
    h.explorer.update(cx, Explorer::cancel_rename);
    cx.foreground_executor().block_test(task);
    cx.run_until_parked();
    assert!(h.disk.exists("C:\\a\\uno.txt"));
    assert_eq!(h.renaming(cx), None);
}

/// The item can go while its box is open: another program deletes it, or an older notice's Undo takes it back. A box with
/// no item would have the keyboard still, and nobody would see it.
#[gpui_kit::test]
fn the_box_closes_once_its_item_is_gone_from_the_folder(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, "C:\\a"));
    h.run(cx, |e, cx| e.begin_rename(Some(Path::new("C:\\a\\one.txt")), cx));
    assert!(h.task(cx, |e, cx| e.commit_rename("uno.txt", cx)));
    let renamed = Some(PathBuf::from("C:\\a\\uno.txt"));
    h.run(cx, |e, cx| e.begin_rename(renamed.as_deref(), cx));
    h.task(cx, |e, cx| e.reload(None, cx));
    assert_eq!(h.renaming(cx), renamed, "it is there when the folder is read again");
    let undo = h.last_undo();
    h.task(cx, |e, cx| e.undo(undo, cx));
    assert!(h.disk.exists("C:\\a\\one.txt"));
    assert_eq!(h.renaming(cx), None);

    // The folder's listing says nothing of an item deeper down, which the disk usage map shows.
    let deep = Some(PathBuf::from("C:\\a\\sub\\deep.txt"));
    h.run(cx, |e, cx| e.begin_rename(deep.as_deref(), cx));
    h.task(cx, |e, cx| e.reload(None, cx));
    assert_eq!(h.renaming(cx), deep);
}

#[gpui_kit::test]
fn a_rename_that_ends_leaves_a_box_opened_since_as_it_is(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, "C:\\a"));
    let two = Path::new("C:\\a\\two.txt");
    // One that works, and one whose name is taken.
    for (from, to) in [("one.txt", "uno.txt"), ("uno.txt", "sub")] {
        let from = Path::new("C:\\a").join(from);
        h.run(cx, |e, cx| e.begin_rename(Some(&from), cx));
        let running = h.explorer.update(cx, |e, cx| e.commit_rename(to, cx));
        h.explorer.update(cx, |e, cx| e.begin_rename(Some(two), cx));
        assert!(!h.read(cx, |e| e.rename_busy(e.active_tab_id())));
        cx.foreground_executor().block_test(running);
        cx.run_until_parked();
        assert_eq!(h.renaming(cx).as_deref(), Some(two), "after {to}");
        h.run(cx, Explorer::cancel_rename);
    }
    assert!(h.disk.exists("C:\\a\\uno.txt"));
}

#[gpui_kit::test]
fn the_recycle_bin_cant_be_renamed_in(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, "C:\\a"));
    h.task(cx, |e, cx| {
        e.delete_paths(vec!["C:\\a\\one.txt".into()], Deleting::ToRecycleBin, None, cx)
    });
    assert!(h.go(cx, glint_model::paths::RECYCLE_BIN));
    let bin_path = h.read(cx, |e| e.active_tab().expect("tab").entries()[0].path.clone());
    h.run(cx, |e, cx| e.begin_rename(Some(&bin_path), cx));
    assert_eq!(h.renaming(cx), None);
    assert!(h.notices().contains(&Notice::InRecycleBin));
}

#[gpui_kit::test]
fn a_second_click_renames_the_only_item_selected_and_is_silent_where_nothing_can_be(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    let one = Path::new("C:\\a\\one.txt");
    let clicked = |cx: &mut TestAppContext, path: &Path| {
        h.run(cx, |e, cx| e.rename_clicked(0, path, cx));
        h.renaming(cx)
    };
    assert!(h.go(cx, "C:\\a"));
    assert_eq!(clicked(cx, one), None, "it isn't selected");
    h.run(cx, |e, cx| e.select_only(Some(one), cx));
    assert_eq!(clicked(cx, one).as_deref(), Some(one));
    h.run(cx, Explorer::cancel_rename);
    h.run(cx, |e, cx| e.toggle_selected(Path::new("C:\\a\\two.txt"), cx));
    assert_eq!(clicked(cx, one), None, "another one is selected too");

    let (nas, pack) = ("\\\\nas", "C:\\a\\pack.zip");
    h.disk.folder(nas, vec![folder(nas, "photos")]);
    h.disk.archive_folder(pack, pack, vec![file(pack, "readme.txt", 1, 1)]);
    h.task(cx, |e, cx| {
        e.delete_paths(vec!["C:\\a\\one.txt".into()], Deleting::ToRecycleBin, None, cx)
    });
    for place in [nas, pack, glint_model::paths::RECYCLE_BIN] {
        assert!(h.go(cx, place));
        let item = h.read(cx, |e| e.active_tab().expect("tab").entries()[0].path.clone());
        h.run(cx, |e, cx| e.select_only(Some(&item), cx));
        assert_eq!(clicked(cx, &item), None, "{place}");
    }
    assert_eq!(h.notices(), []);
}

#[gpui_kit::test]
fn a_new_folder_is_made_selected_and_named_in_place(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, "C:\\c"));
    h.task(cx, |e, cx| e.new_item(NewItem::Folder, cx));
    assert_eq!(h.disk.names("C:\\c"), ["New folder"]);
    assert_eq!(h.selected(cx), ["New folder"]);
    assert_eq!(h.renaming(cx).as_deref(), Some(Path::new("C:\\c\\New folder")));
    assert_eq!(
        h.next_undo(cx).map(|(_, what)| what),
        Some(UndoWhat::NewFolder("New folder".into()))
    );
    // Another one is numbered like Explorer does.
    h.run(cx, Explorer::cancel_rename);
    h.task(cx, |e, cx| e.new_item(NewItem::Folder, cx));
    assert_eq!(h.disk.names("C:\\c"), ["New folder", "New folder (2)"]);
    assert_eq!(h.renaming(cx).as_deref(), Some(Path::new("C:\\c\\New folder (2)")));
    // And a text file.
    h.task(cx, |e, cx| e.new_item(NewItem::File, cx));
    assert!(h.disk.exists("C:\\c\\New Text Document.txt"));
    assert_eq!(
        h.next_undo(cx).map(|(_, what)| what),
        Some(UndoWhat::NewFile("New Text Document.txt".into()))
    );
    // Undo recycles the newest.
    h.task(cx, |e, cx| e.undo(None, cx));
    assert!(!h.disk.exists("C:\\c\\New Text Document.txt"));
    assert_eq!(h.disk.bin_names(), ["New Text Document.txt"]);
}

#[gpui_kit::test]
fn a_folder_made_over_results_leaves_them_to_whoever_went_on_in_them(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, "C:\\a"));
    h.task(cx, |e, cx| e.run_find("t", &Wider::default(), cx));
    let making = h.explorer.update(cx, |e, cx| e.new_item(NewItem::Folder, cx));
    h.explorer
        .update(cx, |e, cx| e.select_only(Some(Path::new("C:\\a\\sub\\deep.txt")), cx));
    cx.foreground_executor().block_test(making);
    cx.run_until_parked();
    assert!(h.disk.exists("C:\\a\\New folder"));
    assert!(h.read(cx, |e| e.active_tab().is_some_and(|tab| tab.find.is_some())));
    assert_eq!(h.selected(cx), ["deep.txt"]);
}

#[gpui_kit::test]
fn a_new_folder_named_with_others_in_it_gets_them(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, "C:\\c"));
    h.task(cx, |e, cx| e.new_item(NewItem::Folder, cx));
    assert!(h.task(cx, |e, cx| e.commit_rename("2024\\Q3\\drafts", cx)));
    assert_eq!(h.disk.names("C:\\c"), ["2024"]);
    assert_eq!(h.disk.names("C:\\c\\2024"), ["Q3"]);
    assert_eq!(h.disk.names("C:\\c\\2024\\Q3"), ["drafts"]);
    assert_eq!(h.selected(cx), ["2024"]);
    assert!(matches!(&h.said()[..], [OpNotice::Renamed { to, .. }] if to == "C:\\c\\2024"));
    // One that has its name already is given another, and no path.
    h.run(cx, |e, cx| e.begin_rename(None, cx));
    assert!(!h.task(cx, |e, cx| e.commit_rename("2025\\Q3", cx)));
    assert_eq!(h.said().last(), Some(&OpNotice::InvalidName));
    h.run(cx, Explorer::cancel_rename);
    // Undo takes its name back, and then all of it.
    h.task(cx, |e, cx| e.undo(None, cx));
    assert_eq!(h.disk.names("C:\\c"), ["New folder"]);
    h.task(cx, |e, cx| e.undo(None, cx));
    assert_eq!(h.disk.names("C:\\c"), Vec::<String>::new());
    assert_eq!(h.disk.bin_names(), ["New folder"]);
    // One that keeps the name it was made with.
    h.task(cx, |e, cx| e.new_item(NewItem::Folder, cx));
    assert!(h.task(cx, |e, cx| e.commit_rename("New folder\\Q3", cx)));
    assert_eq!(h.disk.names("C:\\c\\New folder"), ["Q3"]);
    assert_eq!((h.selected(cx), h.renaming(cx)), (vec!["New folder".to_owned()], None));
}

/// Something a person does in the open folder, which is read again after it.
type Operation = fn(&mut Explorer, &mut gpui_kit::Context<Explorer>) -> gpui_kit::Task<()>;

/// A change in `folder` on disk, as core's watcher tells of it.
fn changed_on_disk(cx: &mut TestAppContext, folder: &str) {
    cx.update(|cx| crate::core_bridge::emit(cx, crate::core_bridge::CoreEvent::DirChanged(folder.into())));
    cx.run_until_parked();
}

/// An operation changes the folder itself, and the watcher tells of it while the folder is read again to select what
/// the operation did. The read for that change comes after: at once, it would take the place of the one that selects,
/// and a new folder would get no rename box.
#[gpui_kit::test]
fn a_change_on_disk_waits_for_the_read_that_selects_what_an_operation_did(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, "C:\\a"));
    let changed_meanwhile = |cx: &mut TestAppContext, operation: Operation| {
        let gate = h.disk.hold("C:\\a");
        let operating = h.explorer.update(cx, operation);
        cx.run_until_parked();
        changed_on_disk(cx, "C:\\a");
        let reads = h.disk.listed().len();
        drop(gate);
        cx.foreground_executor().block_test(operating);
        cx.run_until_parked();
        assert_eq!(h.disk.listed().len(), reads + 2, "the change is read after it");
    };
    changed_meanwhile(cx, |e, cx| e.new_item(NewItem::Folder, cx));
    assert_eq!(h.selected(cx), ["New folder"]);
    assert_eq!(h.renaming(cx).as_deref(), Some(Path::new("C:\\a\\New folder")));
    h.run(cx, Explorer::cancel_rename);

    h.disk.set_clipboard(&["C:\\b\\b1.txt"], ClipboardMode::Copy);
    changed_meanwhile(cx, |e, cx| e.paste(None, cx));
    assert_eq!(h.selected(cx), ["b1.txt"]);

    h.run(cx, |e, cx| e.select_only(Some(Path::new("C:\\a\\one.txt")), cx));
    changed_meanwhile(cx, |e, cx| {
        let paths = vec!["C:\\a\\one.txt".into()];
        e.delete_paths(paths, Deleting::ToRecycleBin, Some("C:\\a\\two.txt".into()), cx)
    });
    assert_eq!(h.selected(cx), ["two.txt"], "the next item");
}

#[gpui_kit::test]
fn a_change_on_disk_that_waited_is_read_when_the_read_after_an_operation_fails(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, "C:\\c"));
    let gate = h.disk.hold("C:\\c");
    let making = h.explorer.update(cx, |e, cx| e.new_item(NewItem::Folder, cx));
    cx.run_until_parked();
    changed_on_disk(cx, "C:\\c");
    h.disk.fail_listing("C:\\c", ListKind::Other, "The device is not ready");
    // One read goes on, and fails. The next one waits here.
    gate.try_send(()).unwrap();
    cx.foreground_executor().block_test(making);
    cx.run_until_parked();
    assert_eq!((h.names(cx).len(), h.renaming(cx)), (0, None));
    h.disk.folder("C:\\c", vec![file("C:\\c", "new.txt", 1, 1)]);
    drop(gate);
    cx.run_until_parked();
    assert_eq!(h.names(cx), ["new.txt"]);
}

/// A place that shows at once overtakes the read that selects: a change on disk doesn't go on waiting for that read.
#[gpui_kit::test]
fn a_change_on_disk_waits_no_more_once_the_person_went_back_to_a_search(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, "C:\\a"));
    h.task(cx, |e, cx| e.run_find("one", &Wider::default(), cx));
    h.run(cx, |e, cx| e.go_back(cx).detach());
    let gate = h.disk.hold("C:\\a");
    let making = h.run(cx, |e, cx| e.new_item(NewItem::Folder, cx));
    h.run(cx, |e, cx| e.go_forward(cx).detach());
    assert_eq!(h.names(cx), ["one.txt"]);
    h.run(cx, |e, cx| e.go_back(cx).detach());
    drop(gate);
    cx.foreground_executor().block_test(making);
    cx.run_until_parked();
    let read = h.disk.listed().len();
    changed_on_disk(cx, "C:\\a");
    assert_eq!(h.disk.listed().len(), read + 1);
}

/// The folder is read again before a new item is named in place. A person who moved on meanwhile gets no rename box on
/// what they turned to: not for a new folder, a file pasted from the clipboard, or an archive made.
#[gpui_kit::test]
fn a_person_who_moved_on_while_the_folder_was_read_gets_no_rename_box(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    h.disk.set_paste_file(Some("Pasted text 2026-11-10.txt"));
    let makes: [Operation; 3] = [
        |e, cx| e.new_item(NewItem::Folder, cx),
        |e, cx| e.paste(None, cx),
        |e, cx| e.compress(vec!["C:\\c\\New folder".into()], CompressFormat::Zip, None, cx),
    ];
    for make in makes {
        assert!(h.go(cx, "C:\\c"));
        let gate = h.disk.hold("C:\\c");
        let making = h.explorer.update(cx, make);
        cx.run_until_parked();
        // While C:\c is read again and changes once more, the person opens C:\b and picks its file.
        changed_on_disk(cx, "C:\\c");
        assert!(h.go(cx, "C:\\b"));
        h.run(cx, |e, cx| e.select_only(Some(Path::new("C:\\b\\b1.txt")), cx));
        drop(gate);
        cx.foreground_executor().block_test(making);
        cx.run_until_parked();
        assert_eq!(h.renaming(cx), None, "not b1.txt");
        assert_eq!(h.selected(cx), ["b1.txt"]);
    }
    assert_eq!(
        h.disk.names("C:\\c"),
        ["New folder", "New folder.zip", "Pasted text 2026-11-10.txt"]
    );
}

/// Work that takes a while ends in a folder where somebody has gone on to another item since, and is naming it.
#[gpui_kit::test]
fn what_an_operation_made_takes_nobody_from_the_item_they_went_on_to(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    h.disk.set_paste_file(Some("Pasted.png"));
    let (one, two) = (Path::new("C:\\a\\one.txt"), Path::new("C:\\a\\two.txt"));
    assert!(h.go(cx, "C:\\a"));
    let pdf = vec![PathBuf::from("C:\\a\\تقرير.pdf")];
    h.task(cx, |e, cx| e.delete_paths(pdf, Deleting::ToRecycleBin, None, cx));
    let works: [(Operation, &str); 4] = [
        (|e, cx| e.undo(None, cx), "تقرير.pdf"),
        (
            |_, cx| Explorer::drop_files(vec!["C:\\b\\b1.txt".into()], Path::new("C:\\a"), DropAction::Copy, cx),
            "b1.txt",
        ),
        (|e, cx| e.paste(None, cx), "Pasted.png"),
        (
            |e, cx| e.compress(vec!["C:\\a\\one.txt".into()], CompressFormat::Zip, None, cx),
            "one.zip",
        ),
    ];
    for (work, made) in works {
        h.run(cx, |e, cx| e.select_only(Some(one), cx));
        let gate = h.disk.hold("C:\\a");
        let working = h.explorer.update(cx, work);
        cx.run_until_parked();
        h.run(cx, |e, cx| e.begin_rename(Some(two), cx));
        drop(gate);
        cx.foreground_executor().block_test(working);
        cx.run_until_parked();
        assert!(h.names(cx).iter().any(|name| name == made), "{made}");
        assert_eq!(h.selected(cx), ["two.txt"], "{made}");
        assert_eq!(h.renaming(cx).as_deref(), Some(two), "{made}");
        h.run(cx, Explorer::cancel_rename);
    }
    let pasted = OpNotice::PastedInto {
        made: "C:\\a\\Pasted.png".into(),
        dest: "C:\\a".into(),
    };
    assert!(h.said().contains(&pasted), "it is told instead");
}

/// A click on another file ends a rename: that file stays selected, in a folder and among a search's results.
#[gpui_kit::test]
fn a_rename_that_was_left_for_another_item_leaves_that_selected(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    let (one, two) = (Path::new("C:\\a\\one.txt"), Path::new("C:\\a\\two.txt"));
    for searched in [false, true] {
        assert!(h.go(cx, "C:\\a"));
        if searched {
            h.task(cx, |e, cx| e.run_find("txt", &Wider::default(), cx));
        }
        h.run(cx, |e, cx| e.begin_rename(Some(one), cx));
        h.run(cx, |e, cx| e.select_only(Some(two), cx));
        assert!(h.task(cx, |e, cx| e.leave_rename_in(e.active_tab_id(), "1.txt", cx)));
        assert_eq!(h.selected(cx), ["two.txt"], "searched: {searched}");
        assert!(h.names(cx).contains(&"1.txt".into()));
        // Enter leaves the keyboard on the renamed file.
        h.run(cx, |e, cx| e.begin_rename(Some(Path::new("C:\\a\\1.txt")), cx));
        assert!(h.task(cx, |e, cx| e.commit_rename("one.txt", cx)));
        assert_eq!(h.selected(cx), ["one.txt"], "searched: {searched}");
    }
}

/// A name box opens on a row, so the filter that hides that row ends, as for a new folder. One that somebody typed meanwhile
/// stays.
#[gpui_kit::test]
fn what_is_named_in_place_ends_the_filter_that_would_hide_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    h.disk.set_paste_file(Some("Pasted.png"));
    let filter = |cx: &TestAppContext| h.read(cx, |e| e.active_tab().unwrap().filter.clone());
    assert!(h.go(cx, "C:\\a"));
    let makes: [(Operation, &str); 2] = [
        (|e, cx| e.paste(None, cx), "Pasted.png"),
        (
            |e, cx| e.compress(vec!["C:\\a\\one.txt".into()], CompressFormat::Zip, None, cx),
            "one.zip",
        ),
    ];
    for (make, made) in makes {
        h.run(cx, |e, cx| e.set_filter("two", None, cx));
        assert_eq!(h.names(cx), ["two.txt"]);
        h.task(cx, make);
        assert_eq!(filter(cx), "");
        assert_eq!(h.renaming(cx), Some(Path::new("C:\\a").join(made)));
        h.run(cx, Explorer::cancel_rename);
    }
    let gate = h.disk.hold_stages();
    let making = h.explorer.update(cx, |e, cx| {
        e.compress(vec!["C:\\a\\two.txt".into()], CompressFormat::Zip, None, cx)
    });
    cx.run_until_parked();
    h.run(cx, |e, cx| e.set_filter("sub", None, cx));
    drop(gate);
    cx.foreground_executor().block_test(making);
    cx.run_until_parked();
    assert!(h.disk.exists("C:\\a\\two.zip"));
    assert_eq!((filter(cx).as_str(), h.renaming(cx)), ("sub", None));
    assert_eq!(h.names(cx), ["sub"]);
}

/// New folder and New file are named in the language shown, as Windows names them there, and a new text file stays
/// a `.txt`. They were named in English in every language.
#[gpui_kit::test]
fn a_new_folder_and_a_new_file_are_named_in_the_language_shown(cx: &mut TestAppContext) {
    use glint_model::i18n::{Language, speaking};
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, "C:\\c"));
    speaking(Language::De, || {
        h.task(cx, |e, cx| e.new_item(NewItem::Folder, cx));
        h.run(cx, Explorer::cancel_rename);
        h.task(cx, |e, cx| e.new_item(NewItem::Folder, cx));
        h.run(cx, Explorer::cancel_rename);
    });
    assert_eq!(h.disk.names("C:\\c"), ["Neuer Ordner", "Neuer Ordner (2)"]);
    // Every word goes through the catalog: the pseudo-language marks each one it gives.
    speaking(Language::Pseudo, || h.task(cx, |e, cx| e.new_item(NewItem::File, cx)));
    let file = format!(
        "{}.txt",
        glint_model::i18n::translate(Language::Pseudo, "New Text Document")
    );
    assert!(h.disk.names("C:\\c").contains(&file), "{file}");
}

/// One of New's quick folders (#15): it has its name already.
#[gpui_kit::test]
fn a_folder_made_by_a_name_is_selected_as_it_is_and_numbered_when_the_name_is_taken(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, "C:\\c"));
    h.task(cx, |e, cx| e.new_folder_named("2026-12-05", cx));
    assert_eq!(h.disk.names("C:\\c"), ["2026-12-05"]);
    assert_eq!(h.selected(cx), ["2026-12-05"]);
    assert_eq!(h.renaming(cx), None, "no name to ask for");
    assert_eq!(
        h.next_undo(cx).map(|(_, what)| what),
        Some(UndoWhat::NewFolder("2026-12-05".into()))
    );
    // The same name again, later that day.
    h.task(cx, |e, cx| e.new_folder_named("2026-12-05", cx));
    assert_eq!(h.disk.names("C:\\c"), ["2026-12-05", "2026-12-05 (2)"]);
    assert_eq!(h.selected(cx), ["2026-12-05 (2)"]);
    assert_eq!(h.renaming(cx), None);
    // Undo recycles the newest.
    h.task(cx, |e, cx| e.undo(None, cx));
    assert_eq!(h.disk.names("C:\\c"), ["2026-12-05"]);
}

#[gpui_kit::test]
fn a_new_item_ends_a_search_shown_in_the_tab_and_a_failure_is_told(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, "C:\\c"));
    h.run(cx, |e, cx| e.set_filter("zzz", None, cx));
    h.task(cx, |e, cx| e.new_item(NewItem::Folder, cx));
    h.read(cx, |e| assert_eq!(e.active_tab().expect("tab").filter, ""));
    assert_eq!(h.names(cx), ["New folder"]);

    h.disk.fail_next("The disk is full");
    h.task(cx, |e, cx| e.new_item(NewItem::File, cx));
    assert!(h.said().contains(&OpNotice::Failed {
        what: Failing::Create(NewItem::File),
        message: "The disk is full".into()
    }));
    // This PC isn't a folder to make things in.
    assert!(h.go(cx, ""));
    let before = h.said().len();
    h.task(cx, |e, cx| e.new_item(NewItem::Folder, cx));
    assert_eq!(h.said().len(), before);
}

fn word() -> NewKind {
    NewKind {
        ext: ".docx".into(),
        name: "Microsoft Word Document".into(),
        icon: None,
        by_app: false,
    }
}

#[gpui_kit::test]
fn the_new_menu_makes_files_of_its_kinds_and_an_apps_own_file_is_not_renamed_at_once(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    h.disk.set_new_kinds(vec![
        word(),
        NewKind {
            ext: ".gdoc".into(),
            name: "Google Docs".into(),
            icon: None,
            by_app: true,
        },
    ]);
    assert!(h.go(cx, "C:\\c"));
    h.task(cx, |e, cx| e.new_of_kind(word(), cx));
    assert_eq!(h.disk.names("C:\\c"), ["New Microsoft Word Document.docx"]);
    assert_eq!(
        h.renaming(cx).as_deref(),
        Some(Path::new("C:\\c\\New Microsoft Word Document.docx"))
    );
    assert_eq!(
        h.next_undo(cx).map(|(_, what)| what),
        Some(UndoWhat::NewFile("New Microsoft Word Document.docx".into()))
    );

    // A kind whose app makes it: selected, not renamed.
    h.run(cx, Explorer::cancel_rename);
    let app_kind = NewKind {
        ext: ".gdoc".into(),
        name: "Google Docs".into(),
        icon: None,
        by_app: true,
    };
    h.task(cx, |e, cx| e.new_of_kind(app_kind.clone(), cx));
    assert!(h.disk.exists("C:\\c\\New Google Docs.gdoc"));
    assert_eq!(h.renaming(cx), None);

    // Its app hasn't made it yet: told so, and nothing to undo or select.
    h.disk.set_new_pending(true);
    let undo_before = h.next_undo(cx);
    h.task(cx, |e, cx| e.new_of_kind(word(), cx));
    assert!(h.said().contains(&OpNotice::AppIsMakingIt {
        kind: "Microsoft Word Document".into()
    }));
    assert_eq!(h.next_undo(cx), undo_before);

    // A failure names the kind.
    h.disk.fail_next("nope");
    h.disk.set_new_pending(false);
    h.disk.set_new_kinds(vec![]);
    h.task(cx, |e, cx| e.new_of_kind(word(), cx));
    assert!(h.said().iter().any(|n| matches!(
        n,
        OpNotice::Failed { what: Failing::MakeNew { kind }, .. } if kind == "Microsoft Word Document"
    )));
}

#[gpui_kit::test]
fn the_new_menus_kinds_are_read_in_the_background_and_not_asked_again_for_30_seconds(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    h.disk.set_new_kinds(vec![word()]);
    // The first look gets nothing yet and starts the read.
    let first = h.run(cx, Explorer::new_kinds);
    assert!(first.is_empty());
    let second = h.run(cx, Explorer::new_kinds);
    assert_eq!(&second[..], &[word()]);
    assert!(h.events().contains(&ExplorerEvent::NewKindsChanged));
    // A new app is installed; a look within 30 s doesn't see it.
    h.disk.set_new_kinds(vec![]);
    let third = h.run(cx, Explorer::new_kinds);
    assert_eq!(&third[..], &[word()]);
}

#[gpui_kit::test]
fn restore_puts_items_back_where_they_were_even_into_a_folder_made_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, "C:\\a"));
    h.task(cx, |e, cx| {
        e.delete_paths(
            vec!["C:\\a\\one.txt".into(), "C:\\a\\sub".into()],
            Deleting::ToRecycleBin,
            None,
            cx,
        )
    });
    assert_eq!(h.disk.bin_names(), ["sub", "one.txt"]);
    // The folder they came from is gone too.
    h.disk.remove("C:\\a");
    assert!(h.go(cx, glint_model::paths::RECYCLE_BIN));
    let entries = h.read(cx, |e| e.active_tab().expect("tab").entries().to_vec());
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].origin.as_deref(), Some(Path::new("C:\\a")));
    h.task(cx, |_, cx| Explorer::restore_recycled(&entries, cx));
    assert!(h.disk.exists("C:\\a\\one.txt"));
    assert!(h.disk.exists("C:\\a\\sub\\deep.txt"));
    assert_eq!(h.disk.bin_names(), Vec::<String>::new());
    assert_eq!(h.names(cx), Vec::<String>::new(), "the bin on screen is read again");
    assert!(
        h.said()
            .iter()
            .any(|n| matches!(n, OpNotice::Restored { count: 2, .. }))
    );
    // Taking the restore back recycles them again.
    assert_eq!(h.next_undo(cx).map(|(_, what)| what), Some(UndoWhat::Restore(2)));
    h.task(cx, |e, cx| e.undo(None, cx));
    assert!(!h.disk.exists("C:\\a\\one.txt"));
    assert_eq!(h.disk.bin_names(), ["sub", "one.txt"]);
    assert_eq!(h.names(cx).len(), 2);

    // Anything that isn't in the bin, or is without its origin, is left alone.
    let before = h.disk.ops().len();
    h.task(cx, |_, cx| Explorer::restore_recycled(&[folder("C:\\", "a")], cx));
    assert_eq!(h.disk.ops().len(), before);
}

/// Glint asks, as Windows' question names the deleted item by its name in the Recycle Bin.
#[gpui_kit::test]
fn restoring_asks_about_a_taken_name_once_the_rest_is_back(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    h.with_a_new_one(cx);
    assert!(h.go(cx, glint_model::paths::RECYCLE_BIN));
    let entries = h.read(cx, |e| e.active_tab().expect("tab").entries().to_vec());
    h.task(cx, |_, cx| Explorer::restore_recycled(&entries, cx));
    assert!(matches!(h.said().last(), Some(OpNotice::Restored { count: 1, .. })));
    assert_eq!(h.names(cx), ["one.txt"], "it waits in the bin");
    assert_eq!(h.sizes(cx), [("one.txt".into(), 5), ("two.txt".into(), 200)]);
    let items = h.taken().pop().expect("the question was asked");
    assert_eq!((items.len(), &items[0].name), (1, &"one.txt".into()));

    // Replace it: the one there goes to the bin, and the one Ctrl+Z brings it back.
    h.task(cx, |_, cx| Explorer::restore_items(items.clone(), Taken::Replace, cx));
    assert_eq!(h.sizes(cx), [("one.txt".into(), 100), ("two.txt".into(), 200)]);
    assert_eq!(h.disk.bin_names(), ["one.txt"]);
    assert_eq!(h.next_undo(cx).map(|(_, what)| what), Some(UndoWhat::Restore(1)));
    h.task(cx, |e, cx| e.undo(None, cx));
    assert_eq!(h.sizes(cx), [("one.txt".into(), 5), ("two.txt".into(), 200)]);
    assert_eq!(h.disk.bin_names(), ["one.txt"]);
    assert_eq!(h.taken().len(), 1, "no other question");
}

#[gpui_kit::test]
fn undoing_a_deletion_asks_about_a_taken_name_too(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    h.with_a_new_one(cx);
    h.task(cx, |e, cx| e.undo(None, cx));
    assert_eq!(h.sizes(cx), [("one.txt".into(), 5), ("two.txt".into(), 200)]);
    let told = |n: &OpNotice| matches!(n, OpNotice::Undid { .. } | OpNotice::UndoFailed { .. });
    assert!(!h.said().iter().any(told), "the answer ends it: {:?}", h.said());
    let items = h.taken().pop().expect("the question was asked");
    h.task(cx, |_, cx| Explorer::restore_items(items, Taken::KeepBoth, cx));
    let both = [("one (2).txt", 100), ("one.txt", 5), ("two.txt", 200)];
    assert_eq!(h.sizes(cx), both.map(|(name, size)| (name.to_string(), size)));
    assert_eq!(h.disk.bin_names(), Vec::<String>::new());
    assert!(matches!(h.said().last(), Some(OpNotice::Restored { count: 1, .. })));
}

#[gpui_kit::test]
fn deleting_for_good_in_the_recycle_bin_asks_first_then_selects_the_next_item(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, "C:\\a"));
    h.task(cx, |e, cx| {
        e.delete_paths(
            vec!["C:\\a\\one.txt".into(), "C:\\a\\two.txt".into()],
            Deleting::ToRecycleBin,
            None,
            cx,
        )
    });
    assert!(h.go(cx, glint_model::paths::RECYCLE_BIN));
    let entries = h.read(cx, |e| e.active_tab().expect("tab").entries().to_vec());
    let (first, second) = (entries[0].clone(), entries[1].clone());

    // Asking changes nothing; the dialog's yes does the work.
    h.run(cx, |e, cx| {
        e.purge_recycled(std::slice::from_ref(&first), Some(&second.path), cx);
    });
    assert_eq!(h.disk.bin_names().len(), 2);
    let ask = h
        .events()
        .into_iter()
        .find_map(|e| match e {
            ExplorerEvent::Ask(Ask::Purge(ask)) => Some(ask),
            _ => None,
        })
        .expect("the question was asked");
    assert_eq!(ask.names, ["one.txt"]);
    assert_eq!(ask.next.as_deref(), Some(second.path.as_path()));
    h.task(cx, |e, cx| e.confirm_purge(ask, cx));
    assert_eq!(h.disk.bin_names(), ["two.txt"]);
    assert_eq!(h.selected(cx).len(), 1);
    assert_eq!(h.names(cx), ["two.txt"]);
    assert!(matches!(h.disk.ops().last(), Some(FileOp::Purge { paths }) if paths == std::slice::from_ref(&first.path)));
    // Purging offers no Undo.
    assert_eq!(h.next_undo(cx).map(|(_, what)| what), Some(UndoWhat::Delete(2)));

    // Things that aren't in the bin aren't asked about.
    let asks = h.events().len();
    h.run(cx, |e, cx| e.purge_recycled(&[folder("C:\\", "a")], None, cx));
    assert_eq!(h.events().len(), asks);
}

#[gpui_kit::test]
fn emptying_the_recycle_bin_says_so_only_when_windows_emptied_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, "C:\\a"));
    h.task(cx, |e, cx| {
        e.delete_paths(vec!["C:\\a\\one.txt".into()], Deleting::ToRecycleBin, None, cx)
    });
    assert!(h.go(cx, glint_model::paths::RECYCLE_BIN));
    assert_eq!(h.names(cx), ["one.txt"]);

    // Cancelled while Windows emptied it.
    h.disk.cancel_next();
    h.task(cx, Explorer::empty_recycle_bin);
    assert!(!h.said().contains(&OpNotice::EmptiedBin));
    assert_eq!(h.disk.bin_names(), ["one.txt"]);

    h.task(cx, Explorer::empty_recycle_bin);
    assert!(h.said().contains(&OpNotice::EmptiedBin));
    assert_eq!(h.disk.bin_names(), Vec::<String>::new());
    assert_eq!(h.names(cx), Vec::<String>::new(), "the bin on screen is read again");

    h.disk.fail_next("The Recycle Bin is in use");
    h.task(cx, Explorer::empty_recycle_bin);
    assert!(h.said().contains(&OpNotice::Failed {
        what: Failing::EmptyBin,
        message: "The Recycle Bin is in use".into()
    }));
}

#[gpui_kit::test]
fn undo_with_nothing_to_undo_says_so_and_a_step_can_be_undone_once(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, "C:\\c"));
    h.task(cx, |e, cx| e.undo(None, cx));
    assert_eq!(h.said(), [OpNotice::NothingToUndo]);

    h.task(cx, |e, cx| e.new_item(NewItem::Folder, cx));
    let id = h
        .last_undo()
        .or_else(|| h.next_undo(cx).map(|(id, _)| id))
        .expect("a step");
    h.task(cx, |e, cx| e.undo(Some(id), cx));
    assert_eq!(h.disk.names("C:\\c"), Vec::<String>::new());
    // The same step again: it's gone.
    h.task(cx, |e, cx| e.undo(Some(id), cx));
    assert_eq!(h.said().last(), Some(&OpNotice::NothingToUndo));
    assert!(h.events().contains(&ExplorerEvent::UndoChanged));
}

#[gpui_kit::test]
fn undo_takes_back_the_newest_step_first_and_remembers_only_the_newest_fifty(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    let ids: Vec<UndoId> = (0..53)
        .map(|n| {
            h.run(cx, |e, cx| {
                e.remember_undo(UndoWhat::Copy(n), UndoAction::Recycle(vec![]), cx)
            })
        })
        .collect();
    assert_eq!(h.next_undo(cx), Some((ids[52], UndoWhat::Copy(52))));
    // The first three fell off.
    h.task(cx, |e, cx| e.undo(Some(ids[0]), cx));
    assert_eq!(h.said().last(), Some(&OpNotice::NothingToUndo));
    h.task(cx, |e, cx| e.undo(Some(ids[3]), cx));
    assert_eq!(
        h.said().last(),
        Some(&OpNotice::Undid {
            what: UndoWhat::Copy(3)
        })
    );
    // Default: the newest.
    h.task(cx, |e, cx| e.undo(None, cx));
    assert_eq!(
        h.said().last(),
        Some(&OpNotice::Undid {
            what: UndoWhat::Copy(52)
        })
    );
    assert_eq!(h.next_undo(cx), Some((ids[51], UndoWhat::Copy(51))));
}

#[gpui_kit::test]
fn a_failed_undo_is_told_and_can_be_tried_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, "C:\\b"));
    h.disk.set_clipboard(&["C:\\a\\one.txt"], ClipboardMode::Copy);
    h.task(cx, |e, cx| e.paste(None, cx));
    h.disk.fail_next("The file is in use");
    h.task(cx, |e, cx| e.undo(None, cx));
    let step = h.next_undo(cx).map(|(id, _)| id);
    assert!(step.is_some());
    assert!(h.said().contains(&OpNotice::UndoFailed {
        what: UndoWhat::Copy(1),
        message: "The file is in use".into(),
        again: step,
    }));
    assert!(h.disk.exists("C:\\b\\one.txt"));
    h.task(cx, |e, cx| e.undo(step, cx));
    assert_eq!(h.next_undo(cx), None);
    assert!(!h.disk.exists("C:\\b\\one.txt"));
}

#[gpui_kit::test]
fn slow_work_shows_its_toast_after_half_a_second_and_takes_it_away(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, "C:\\b"));
    let gate = h.disk.hold_ops();
    h.disk
        .set_clipboard(&["C:\\a\\one.txt", "C:\\a\\two.txt"], ClipboardMode::Copy);
    let pasting = h.explorer.update(cx, |e, cx| e.paste(None, cx));
    cx.run_until_parked();
    assert_eq!(h.read(cx, Explorer::busy_count), 1);
    // A quick one would be done by now; this one is not.
    let busy = |h: &Harness| -> Vec<BusyEvent> {
        h.events()
            .into_iter()
            .filter_map(|e| match e {
                ExplorerEvent::Busy(b) => Some(b),
                _ => None,
            })
            .collect()
    };
    assert_eq!(busy(&h), []);
    cx.executor().advance_clock(Duration::from_millis(600));
    cx.run_until_parked();
    assert!(matches!(
        &busy(&h)[..],
        [BusyEvent::Shown {
            what: Working::Copying(2),
            ..
        }]
    ));
    gate.close();
    cx.foreground_executor().block_test(pasting);
    cx.run_until_parked();
    assert_eq!(h.read(cx, Explorer::busy_count), 0);
    assert!(matches!(
        &busy(&h)[..],
        [
            BusyEvent::Shown { .. },
            BusyEvent::Ended {
                was_shown: true,
                idle: true,
                ..
            }
        ]
    ));
}

#[gpui_kit::test]
fn quick_work_never_shows_a_toast(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, "C:\\a"));
    h.task(cx, |e, cx| {
        e.delete_paths(vec!["C:\\a\\one.txt".into()], Deleting::ToRecycleBin, None, cx)
    });
    cx.executor().advance_clock(Duration::from_millis(900));
    cx.run_until_parked();
    let events = h.events();
    assert!(
        !events
            .iter()
            .any(|e| matches!(e, ExplorerEvent::Busy(BusyEvent::Shown { .. })))
    );
    assert!(events.iter().any(|e| matches!(
        e,
        ExplorerEvent::Busy(BusyEvent::Ended {
            was_shown: false,
            idle: true,
            ..
        })
    )));
}

/// Bug: deleting a file while the copy queue ran took the queue's bar off the taskbar button, and with a paused copy it never
/// came back.
#[gpui_kit::test]
fn work_that_ends_beside_the_copy_queue_leaves_it_the_taskbar_button(cx: &mut TestAppContext) {
    use glint_core::queue::{JobState, JobView};
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, "C:\\a"));
    for (state, path, is_idle) in [
        (JobState::Paused, "C:\\a\\one.txt", false),
        (JobState::Done, "C:\\a\\two.txt", true),
    ] {
        let job = JobView {
            id: 7,
            state,
            ..JobView::default()
        };
        Harness::queue_says(cx, vec![job]);
        cx.run_until_parked();
        h.task(cx, |e, cx| {
            e.delete_paths(vec![path.into()], Deleting::ToRecycleBin, None, cx)
        });
        cx.run_until_parked();
        let ended = h.events().into_iter().rev().find_map(|event| match event {
            ExplorerEvent::Busy(BusyEvent::Ended { idle, .. }) => Some(idle),
            _ => None,
        });
        assert_eq!(ended, Some(is_idle), "{state:?}");
    }
}

#[gpui_kit::test]
fn the_focus_moves_without_touching_the_selection(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, "C:\\a"));
    h.run(cx, |e, cx| e.select_only(Some(Path::new("C:\\a\\one.txt")), cx));
    h.run(cx, |e, cx| e.toggle_selected(Path::new("C:\\a\\two.txt"), cx));
    // Ctrl+arrow: focus only, the anchor stays.
    h.run(cx, |e, cx| e.set_focus(Some(Path::new("C:\\a\\تقرير.pdf")), None, cx));
    h.read(cx, |e| {
        let sel = &e.active_tab().expect("tab").selection;
        assert_eq!(sel.len(), 2, "the selection is kept");
        assert_eq!(sel.focus(), Some(Path::new("C:\\a\\تقرير.pdf")));
        assert_eq!(sel.anchor(), Some(Path::new("C:\\a\\two.txt")));
    });
    // A press on one item of a multi-selection: focus and anchor there, the others stay selected.
    h.run(cx, |e, cx| {
        e.set_focus(Some(Path::new("C:\\a\\one.txt")), Some(Path::new("C:\\a\\one.txt")), cx);
    });
    h.read(cx, |e| {
        let sel = &e.active_tab().expect("tab").selection;
        assert_eq!(
            (sel.focus(), sel.anchor(), sel.len()),
            (Some(Path::new("C:\\a\\one.txt")), Some(Path::new("C:\\a\\one.txt")), 2)
        );
    });
    // Nothing changed, nothing raised.
    let events = h.events().len();
    h.run(cx, |e, cx| e.set_focus(Some(Path::new("C:\\a\\one.txt")), None, cx));
    assert_eq!(h.events().len(), events);
}

#[gpui_kit::test]
fn the_marquee_selects_exactly_what_it_covers(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, "C:\\a"));
    h.run(cx, |e, cx| {
        e.set_selection(
            ["C:\\a\\one.txt", "C:\\a\\two.txt"],
            Some(Path::new("C:\\a\\one.txt")),
            Some(Path::new("C:\\a\\two.txt")),
            cx,
        );
    });
    assert_eq!(h.selected(cx), ["one.txt", "two.txt"]);
    h.read(cx, |e| {
        let sel = &e.active_tab().expect("tab").selection;
        assert_eq!(
            (sel.anchor(), sel.focus()),
            (Some(Path::new("C:\\a\\one.txt")), Some(Path::new("C:\\a\\two.txt")))
        );
    });
    // The same rectangle on the next pointer move raises nothing.
    let events = h.events().len();
    h.run(cx, |e, cx| {
        e.set_selection(
            vec!["C:\\a\\two.txt".to_string(), "C:\\a\\one.txt".to_string()],
            Some(Path::new("C:\\a\\one.txt")),
            Some(Path::new("C:\\a\\two.txt")),
            cx,
        );
    });
    assert_eq!(h.events().len(), events);
    // Shrinking it, and clearing it.
    h.run(cx, |e, cx| {
        e.set_selection(
            ["C:\\a\\one.txt"],
            Some(Path::new("C:\\a\\one.txt")),
            Some(Path::new("C:\\a\\one.txt")),
            cx,
        );
    });
    assert_eq!(h.selected(cx), ["one.txt"]);
    h.run(cx, |e, cx| e.set_selection(Vec::<String>::new(), None, None, cx));
    assert_eq!(h.selected(cx), Vec::<String>::new());
    assert!(
        h.events()
            .iter()
            .any(|e| matches!(e, ExplorerEvent::SelectionChanged(_)))
    );
}

#[gpui_kit::test]
fn columns_are_a_folders_own_with_per_folder_views_and_everyones_without(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, "C:\\a"));
    let columns = vec![ColumnId::Size];
    h.run(cx, |e, cx| e.set_columns(columns.clone(), cx));
    h.read(cx, |e| {
        assert_eq!(e.active_tab().expect("tab").columns, columns);
        assert!(
            e.memory()
                .folder_view(&Location::parse("C:\\a"))
                .is_some_and(|v| v.columns.is_some())
        );
    });
    assert!(h.events().contains(&ExplorerEvent::MemoryChanged));
    // Another folder keeps the others' columns.
    assert!(h.go(cx, "C:\\b"));
    h.read(cx, |e| assert_ne!(e.active_tab().expect("tab").columns, columns));
    // Back to "like other folders".
    assert!(h.go(cx, "C:\\a"));
    h.run(cx, |e, cx| e.reset_folder_view(&Location::parse("C:\\a"), cx));
    h.read(cx, |e| {
        assert!(e.memory().folder_view(&Location::parse("C:\\a")).is_none());
        assert_ne!(e.active_tab().expect("tab").columns, columns);
    });

    // Without per-folder views the choice is Settings'.
    cx.update(|cx| crate::state::update(cx, |s| s.folder.per_folder_views = false));
    h.run(cx, |e, cx| e.set_columns(columns.clone(), cx));
    assert_eq!(cx.update(|cx| crate::state::settings(cx).list_columns.clone()), columns);
    assert!(h.go(cx, "C:\\b"));
    h.read(cx, |e| assert_eq!(e.active_tab().expect("tab").columns, columns));
    assert!(h.read(cx, |e| e.memory().folder_view(&Location::parse("C:\\b")).is_none()));
}

#[gpui_kit::test]
fn the_address_bar_tells_the_explorer_when_it_is_being_typed_in_and_a_folder_change_ends_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, "C:\\a"));
    h.run(cx, |e, cx| e.set_editing_address(true, cx));
    assert!(h.read(cx, |e| e.editing_address));
    assert!(h.go(cx, "C:\\b"));
    assert!(!h.read(cx, |e| e.editing_address), "opening another folder ends it");
    h.run(cx, |e, cx| e.set_editing_address(true, cx));
    h.run(cx, |e, cx| e.set_editing_address(false, cx));
    assert!(!h.read(cx, |e| e.editing_address));
}

#[gpui_kit::test]
fn ejecting_goes_to_the_source_and_reports_how_it_went(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    let result = h.task(cx, |e, cx| e.eject("E:\\", cx));
    assert!(result.is_ok(), "{result:?}");
    assert_eq!(h.disk.ejected(), ["E:\\"]);
}

#[gpui_kit::test]
fn a_file_operation_called_directly_does_what_the_operations_above_do(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, "C:\\b"));
    // Sync's copies, as compare panes ask for them.
    let done = h.task(cx, |_, cx| {
        Explorer::file_op(
            FileOp::CopyInto {
                items: vec![MoveItem {
                    path: path_of("C:\\a", "one.txt").into(),
                    folder: "C:\\b".into(),
                    name: "synced.txt".into(),
                }],
                by: CopyingInto::Sync,
            },
            cx,
        )
    });
    assert!(matches!(done, Ok(true)));
    assert!(h.disk.exists("C:\\b\\synced.txt") && h.disk.exists("C:\\a\\one.txt"));
    assert!(h.said().iter().any(|n| matches!(n, OpNotice::Synced { count: 1, .. })));
    assert_eq!(h.next_undo(cx).map(|(_, what)| what), Some(UndoWhat::Sync(1)));
    // A failure comes back to the caller.
    h.disk.fail_next("Nope");
    let failed = h.task(cx, |_, cx| Explorer::file_op(FileOp::Purge { paths: vec![] }, cx));
    let error = failed.expect_err("the failure comes back");
    assert!(matches!(error, FileOpError::Shell(_)));
    assert_eq!(error.to_string(), "Nope");
}

/// A copy that fails partway still says what it copied, with Undo for it, and then gives the error.
#[gpui_kit::test]
fn a_copy_that_fails_partway_says_what_it_copied_and_offers_undo(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, "C:\\b"));
    let failed = h.task(cx, |_, cx| {
        Explorer::file_op(
            FileOp::Copy {
                sources: vec![path_of("C:\\a", "one.txt").into(), "C:\\a\\missing.txt".into()],
                dest: "C:\\b".into(),
            },
            cx,
        )
    });
    let error = failed.expect_err("the failure comes back");
    assert!(error.to_string().contains("missing.txt"), "{error}");
    assert!(h.disk.exists("C:\\b\\one.txt"), "the first item was copied");
    assert!(
        h.said()
            .iter()
            .any(|n| matches!(n, OpNotice::Copied { count: 1, dest, .. } if dest == "C:\\b")),
        "{:?}",
        h.said()
    );
    assert_eq!(h.next_undo(cx).map(|(_, what)| what), Some(UndoWhat::Copy(1)));
}

/// Bug: "Copied 1 item to “b”" was said of a folder whose copy was cancelled half way.
#[gpui_kit::test]
fn a_copy_or_a_move_that_is_cancelled_says_that_it_stopped_and_offers_undo(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    let ended = |cancelled| Performed {
        completed: false,
        cancelled,
        items: vec![ItemResult {
            from: "C:\\a\\sub".into(),
            to: Some("C:\\b\\sub".into()),
        }],
        uncarried: Vec::new(),
    };
    let sources: Vec<PathBuf> = vec!["C:\\a\\sub".into(), "C:\\a\\one.txt".into()];
    let dest = PathBuf::from("C:\\b");
    let copy = FileOp::Copy {
        sources: sources.clone(),
        dest: dest.clone(),
    };
    let moves = FileOp::Move { sources, dest };
    for (op, kind, what) in [
        (&copy, JobKind::Copy, UndoWhat::Copy(1)),
        (&moves, JobKind::Move, UndoWhat::Move(1)),
    ] {
        h.run(cx, |e, cx| e.after_file_op(op, &ended(true), cx));
        let said = h.said().last().cloned();
        let Some(OpNotice::Stopped {
            kind: stopped,
            count: 2,
            dest,
            undo: Some(undo),
        }) = said
        else {
            panic!("{said:?}");
        };
        assert_eq!((stopped, dest.as_path()), (kind, Path::new("C:\\b")));
        assert_eq!(h.next_undo(cx), Some((undo, what)));
        // One that went on after an item was skipped did what it could.
        h.run(cx, |e, cx| e.after_file_op(op, &ended(false), cx));
        let said = h.said().last().cloned();
        let did = matches!(
            said,
            Some(OpNotice::Copied { count: 1, .. } | OpNotice::Moved { count: 1, .. })
        );
        assert!(did, "{said:?}");
    }
}

/// What takes back an operation is told from what it did: an item that was skipped has nothing to go back.
#[test]
fn every_operation_that_left_its_items_somewhere_can_be_taken_back() {
    let ended = |items: &[(&str, Option<&str>)]| Performed {
        completed: true,
        cancelled: false,
        items: items
            .iter()
            .map(|(from, to)| ItemResult {
                from: from.into(),
                to: to.map(PathBuf::from),
            })
            .collect(),
        uncarried: vec![],
    };
    let item = |path: &str, folder: &str, name: &str| MoveItem {
        path: path.into(),
        folder: folder.into(),
        name: name.into(),
    };
    let paths = |paths: &[&str]| paths.iter().map(PathBuf::from).collect::<Vec<_>>();

    let (here, there) = ("C:\\a\\صورة.png", "D:\\b\\صورة.png");
    let went = ended(&[(here, Some(there)), ("C:\\a\\skipped", None)]);
    let back = vec![item(there, "C:\\a", "صورة.png")];
    let (sources, dest) = (paths(&[here, "C:\\a\\skipped"]), PathBuf::from("D:\\b"));
    let copied = FileOp::Copy {
        sources: sources.clone(),
        dest: dest.clone(),
    };
    assert_eq!(takes_back(&copied, &went), Some(UndoAction::Recycle(paths(&[there]))));
    let moved = FileOp::Move { sources, dest };
    assert_eq!(takes_back(&moved, &went), Some(UndoAction::MoveBack(back)));
    // Bug: of two folders of one name the first one went back with what had come into it from the second.
    let (first, second) = (
        ("C:\\a\\sub", "D:\\b\\sub"),
        ("C:\\c\\sub\\one.txt", "D:\\b\\sub\\one.txt"),
    );
    let back = vec![item(second.1, "C:\\c\\sub", "one.txt"), item(first.1, "C:\\a", "sub")];
    assert_eq!(
        takes_back(&moved, &ended(&[(first.0, Some(first.1)), (second.0, Some(second.1))])),
        Some(UndoAction::MoveBack(back))
    );
    // What an undo moved back goes there again: a folder before what came into it after it.
    let inner = ("D:\\b\\sub\\one.txt", "C:\\c\\sub\\one.txt");
    let sub = ("D:\\b\\sub", "C:\\a\\sub");
    let moved_back = FileOp::MoveBack {
        items: vec![item(inner.0, "C:\\c\\sub", "one.txt"), item(sub.0, "C:\\a", "sub")],
    };
    let again = vec![item(sub.1, "D:\\b", "sub"), item(inner.1, "D:\\b\\sub", "one.txt")];
    assert_eq!(
        takes_back(&moved_back, &ended(&[(inner.0, Some(inner.1)), (sub.0, Some(sub.1))])),
        Some(UndoAction::MoveBack(again))
    );

    // What was restored is recycled again, and what it took the place of comes back after that.
    let restored = FileOp::Restore {
        items: vec![item("C:\\bin\\$R1.txt", "C:\\a", "one.txt")],
        taken: Taken::Replace,
    };
    let (came, made_room) = (
        ("C:\\bin\\$R1.txt", Some("C:\\a\\one.txt")),
        ("C:\\a\\one.txt", Some("C:\\bin\\$R2.txt")),
    );
    let recycled = UndoAction::Recycle(paths(&["C:\\a\\one.txt"]));
    let replaced = UndoAction::Restore(vec![item("C:\\bin\\$R2.txt", "C:\\a", "one.txt")]);
    assert_eq!(takes_back(&restored, &ended(&[came])), Some(recycled.clone()));
    assert_eq!(takes_back(&restored, &ended(&[made_room])), Some(replaced.clone()));
    assert_eq!(
        takes_back(&restored, &ended(&[came, made_room])),
        Some(UndoAction::Sequence(vec![replaced, recycled]))
    );

    // Nothing was done, or nothing can bring it back.
    let purged = FileOp::Purge { paths: paths(&[here]) };
    assert_eq!(takes_back(&purged, &ended(&[(here, None)])), None);
    assert_eq!(takes_back(&moved, &ended(&[(here, None)])), None);
    assert_eq!(takes_back(&moved, &ended(&[])), None);
}

/// Marks that didn't come along with what Windows' engine moved are told with why, naming the one item, counting
/// several that share why, and naming the first when they don't. They stayed behind without a word.
#[gpui_kit::test]
fn marks_that_didnt_come_along_with_a_move_are_told_with_why(cx: &mut TestAppContext) {
    use glint_core::marks::carry::{NotCarried, Uncarried};
    let _guard = testing::lock();
    let h = harness(cx);
    let unread = |message: &str| NotCarried::Unread {
        kind: std::io::ErrorKind::PermissionDenied,
        message: message.into(),
    };
    let left = |name: &str, why: NotCarried| Uncarried {
        source: path_of("C:\\a", name),
        destination: path_of("C:\\c", name),
        why,
    };
    let op = FileOp::Move {
        sources: vec![path_of("C:\\a", "one.txt").into(), path_of("C:\\a", "two.txt").into()],
        dest: "C:\\c".into(),
    };
    let told = |uncarried: Vec<Uncarried>, cx: &mut TestAppContext| {
        let performed = Performed {
            completed: true,
            cancelled: false,
            items: Vec::new(),
            uncarried,
        };
        h.explorer.update(cx, |e, cx| e.after_file_op(&op, &performed, cx));
        h.notices().pop()
    };
    let why = "The marks file beside the original couldn't be read: Access is denied.";
    assert_eq!(
        told(vec![left("one.txt", unread("Access is denied."))], cx),
        Some(Notice::Message(format!(
            "The marks of “one.txt” didn't come along: {why}"
        )))
    );
    let same = vec![
        left("one.txt", unread("Access is denied.")),
        left("two.txt", unread("Access is denied.")),
    ];
    assert_eq!(
        told(same, cx),
        Some(Notice::Message(format!(
            "The marks of 2 items didn't come along: {why}"
        )))
    );
    let apart = vec![
        left("one.txt", unread("Access is denied.")),
        left("two.txt", unread("The device is not ready.")),
    ];
    assert_eq!(
        told(apart, cx),
        Some(Notice::Message(format!(
            "The marks of 2 items didn't come along. The first is “one.txt”: {why}"
        )))
    );
    let before = h.notices().len();
    told(Vec::new(), cx);
    assert_eq!(
        h.notices().len(),
        before,
        "nothing to tell when every item's marks came along"
    );
}

#[gpui_kit::test]
fn items_are_sent_to_the_folder_that_was_typed_and_to_nothing_else(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    h.disk.on_resolve("~", "C:\\b", true);
    h.disk.on_resolve("C:\\a\\one.txt", "C:\\a\\one.txt", false);
    for typed in ["C:\\a\\one.txt", "C:\\nowhere"] {
        let to = Destination::Typed(typed.into());
        h.task(cx, |e, cx| {
            e.send_to(vec!["C:\\a\\two.txt".into()], to, JobKind::Move, cx)
        });
    }
    assert_eq!(h.disk.ops(), []);
    let said = h.events().into_iter().filter_map(|event| match event {
        ExplorerEvent::Notice(Notice::Message(message)) => Some(message),
        _ => None,
    });
    let said: Vec<_> = said.collect();
    assert_eq!(said.len(), 2);
    assert_eq!(said[0], "“C:\\a\\one.txt” isn't a folder");
    let to = Destination::Typed("~".into());
    h.task(cx, |e, cx| {
        e.send_to(vec!["C:\\a\\two.txt".into()], to, JobKind::Move, cx)
    });
    assert!(h.disk.exists("C:\\b\\two.txt") && !h.disk.exists("C:\\a\\two.txt"));
}
