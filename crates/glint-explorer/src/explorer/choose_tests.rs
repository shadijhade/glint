//! The explorer of a window that answers a program's dialog: what it lists, what it hands over, and its one tab.

use super::actions_types::Request;
use super::archive_types::StagePurpose;
use super::choose::Choosing;
use super::fake::{EventRig, ExplorerRig, FakeDisk, GoSettles, explorer_on_disk, file, folder, hidden};
use super::model::Explorer;
use super::open::OPENED_UNASKED;
use super::types::{ExplorerEvent, LaunchTarget, ViewMode};
use crate::testing;
use glint_model::file_dialog::FileKind;
use glint_model::location::Location;
use glint_model::mosaic::{Side, Spot};
use gpui_kit::{Entity, TestAppContext};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

struct Harness {
    explorer: Entity<Explorer>,
    disk: FakeDisk,
    events: Rc<RefCell<Vec<ExplorerEvent>>>,
}

impl ExplorerRig for Harness {
    fn explorer(&self) -> &Entity<Explorer> {
        &self.explorer
    }
}

impl EventRig for Harness {
    fn event_log(&self) -> &Rc<RefCell<Vec<ExplorerEvent>>> {
        &self.events
    }
}

impl GoSettles for Harness {}

impl Harness {
    /// The files handed to the dialog so far.
    fn chosen(&self) -> Vec<Vec<PathBuf>> {
        let events = self.events.borrow();
        let files = events.iter().filter_map(|event| match event {
            ExplorerEvent::Request(Request::Choose { files }) => Some(files.clone()),
            _ => None,
        });
        files.collect()
    }
}

/// `C:\a` with a folder, files of three kinds and a hidden one, shown in a window that answers a dialog for `choosing`.
fn harness(cx: &mut TestAppContext, choosing: Choosing) -> Harness {
    let (explorer, disk, events) = explorer_on_disk(cx);
    disk.folder(
        "C:\\a",
        vec![
            folder("C:\\a", "sub.txt"),
            file("C:\\a", "notes.txt", 1, 1),
            file("C:\\a", "PHOTO.JPG", 1, 1),
            file("C:\\a", "photo.jpeg", 1, 1),
            file("C:\\a", "pack.zip", 1, 1),
            hidden("C:\\a", "secret.jpg"),
        ],
    );
    disk.folder("C:\\a\\sub.txt", vec![file("C:\\a\\sub.txt", "deep.txt", 1, 1)]);
    let h = Harness { explorer, disk, events };
    h.run(cx, |e, cx| e.set_choosing(choosing, cx));
    assert!(h.go(cx, "C:\\a"));
    h
}

/// Files that match `patterns`.
fn files(patterns: &str) -> Choosing {
    Choosing::Files(FileKind::typed(patterns).unwrap_or_default())
}

#[gpui_kit::test]
fn only_what_the_dialog_asks_for_is_listed_and_the_rest_counted(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx, files("*.jpg;*.jpeg"));
    // Folders stay, also one whose name has another extension: the way to a file goes through them.
    let mut names = h.names(cx);
    names.sort();
    assert_eq!(names, ["PHOTO.JPG", "photo.jpeg", "sub.txt"]);
    let left_out = |cx: &TestAppContext| {
        h.read(cx, |e| {
            e.active_tab().map(|tab| (tab.rows.other_kinds, tab.rows.hidden))
        })
    };
    assert_eq!(left_out(cx), Some((2, 1)));
    // Another kind, then every file.
    h.run(cx, |e, cx| e.set_choosing(files("*.zip"), cx));
    assert_eq!(h.names(cx), ["sub.txt", "pack.zip"]);
    h.run(cx, |e, cx| e.set_choosing(files("*.*"), cx));
    assert_eq!((h.names(cx).len(), left_out(cx)), (5, Some((0, 1))));
    h.run(cx, |e, cx| e.set_choosing(Choosing::Folder, cx));
    assert_eq!((h.names(cx), left_out(cx)), (vec!["sub.txt".to_owned()], Some((4, 1))));
}

#[gpui_kit::test]
fn a_file_is_handed_over_where_another_window_opens_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx, files("*.*"));
    let select = |cx: &mut TestAppContext, names: &[&str]| {
        let paths: Vec<String> = names.iter().map(|name| format!("C:\\a\\{name}")).collect();
        h.run(cx, |e, cx| {
            e.set_selection(&paths, None, None, cx);
            e.open_selection(0, cx);
        });
    };
    // An archive too, which opens as a folder elsewhere.
    select(cx, &["pack.zip"]);
    assert_eq!(
        (h.chosen(), h.path(cx)),
        (vec![vec![PathBuf::from("C:\\a\\pack.zip")]], "C:\\a".to_owned())
    );
    // Several at once, without the folder among them.
    select(cx, &["sub.txt", "notes.txt", "pack.zip"]);
    assert_eq!(
        h.chosen().last(),
        Some(&vec!["C:\\a\\notes.txt".into(), "C:\\a\\pack.zip".into()]),
        "in the rows' order"
    );
    assert_eq!(h.read(cx, Explorer::chosen_files).len(), 2);
    // A folder is gone into.
    select(cx, &["sub.txt"]);
    assert_eq!((h.chosen().len(), h.path(cx)), (2, "C:\\a\\sub.txt".to_owned()));
}

/// Selects every row and opens them.
fn open_all(h: &Harness, cx: &mut TestAppContext) {
    h.run(cx, |e, cx| {
        let rows = e.active_tab().map(|tab| {
            let paths = tab.rows.iter().map(|row| row.path.clone());
            paths.collect::<Vec<_>>()
        });
        e.set_selection(rows.unwrap_or_default(), None, None, cx);
        e.open_selection(0, cx);
    });
}

#[gpui_kit::test]
fn of_files_in_an_archive_copies_are_handed_over_that_stay(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx, files("*.*"));
    let inside = |name: &str| file("C:\\a\\pack.zip", name, 1, 1);
    h.disk.archive_folder(
        "C:\\a\\pack.zip",
        "C:\\a\\pack.zip",
        vec![inside("b.txt"), inside("a.txt")],
    );
    assert!(h.go(cx, "C:\\a\\pack.zip"));
    open_all(&h, cx);
    // Both at once, for a program, in the order of their rows.
    let stages = h.disk.stages();
    let asked: Vec<_> = stages.iter().map(|stage| (stage.purpose, &stage.paths)).collect();
    let paths = ["C:\\a\\pack.zip\\a.txt", "C:\\a\\pack.zip\\b.txt"].map(str::to_owned);
    assert_eq!(asked, [(StagePurpose::Program, &paths.to_vec())]);
    let chosen = h.chosen();
    let copies = chosen.first().expect("the copies");
    assert!(copies.iter().all(|copy| !copy.starts_with("C:\\a")), "{copies:?}");
    let names: Vec<_> = copies.iter().filter_map(|copy| copy.file_name()).collect();
    assert_eq!(names, ["a.txt", "b.txt"]);
    // With one that can't be read nothing is handed over, and that is said. Nor is anything when none can be.
    h.disk.skip_in_archive("C:\\a\\pack.zip\\b.txt", "It has a password");
    open_all(&h, cx);
    h.disk.fail_archive_next("The archive is damaged");
    open_all(&h, cx);
    assert_eq!((h.chosen().len(), h.disk.stages().len()), (1, 3));
}

#[gpui_kit::test]
fn of_a_previous_version_a_copy_is_handed_over(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx, files("*.*"));
    let (version, now) = (
        "\\\\?\\GLOBALROOT\\Device\\HarddiskVolumeShadowCopy3\\a",
        "C:\\a\\notes.txt",
    );
    let old = file(version, "notes.txt", 1, 1);
    h.disk.folder(version, vec![old.clone()]);
    assert!(h.go(cx, version));
    open_all(&h, cx);
    assert_eq!(h.disk.version_copies(), [old.path]);
    let chosen = h.chosen();
    let copy = chosen.first().and_then(|files| files.first()).expect("a copy");
    assert!(copy.ends_with("notes.txt") && !copy.starts_with(version) && copy != &PathBuf::from(now));
    h.disk.fail_archive_next("Couldn't copy it out");
    open_all(&h, cx);
    assert_eq!((h.chosen().len(), h.notices().len()), (1, 1));
}

#[gpui_kit::test]
fn many_files_are_handed_over_without_a_question(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx, files("*.*"));
    let many: Vec<_> = (0..=OPENED_UNASKED)
        .map(|n| file("C:\\many", &format!("{n:02}.txt"), 1, 1))
        .collect();
    h.disk.folder("C:\\many", many);
    assert!(h.go(cx, "C:\\many"));
    open_all(&h, cx);
    let chosen: Vec<usize> = h.chosen().iter().map(Vec::len).collect();
    assert_eq!(chosen, [OPENED_UNASKED + 1]);
    let asked = |event: &ExplorerEvent| matches!(event, ExplorerEvent::Request(Request::OpenMany { .. }));
    assert!(!h.events.borrow().iter().any(asked));
}

#[gpui_kit::test]
fn of_many_folders_the_first_opens_in_the_one_tab_without_a_question(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx, files("*.*"));
    let many: Vec<_> = (0..=OPENED_UNASKED)
        .map(|n| folder("C:\\many", &format!("{n:02}")))
        .collect();
    h.disk.folder("C:\\many", many);
    h.disk.folder("C:\\many\\00", vec![]);
    assert!(h.go(cx, "C:\\many"));
    let rows = h.read(cx, |e| e.active_tab().map(|tab| tab.rows.clone()).unwrap_or_default());
    h.run(cx, |e, cx| {
        e.select_all(&rows, cx);
        e.open_selection_in_tabs(0, cx);
    });
    assert_eq!(
        (h.path(cx), h.read(cx, |e| e.tabs().count())),
        ("C:\\many\\00".to_owned(), 1)
    );
    let asked = |event: &ExplorerEvent| matches!(event, ExplorerEvent::Request(Request::OpenTabs { .. }));
    assert!(!h.events.borrow().iter().any(asked));
}

/// A way to open a folder somewhere else than in the tab shown.
type Open = fn(&mut Explorer, Location, &mut gpui_kit::Context<Explorer>);

#[gpui_kit::test]
fn everything_opens_in_the_one_tab(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx, files("*.txt"));
    let sub = Location::from_path("C:\\a\\sub.txt");
    let tabs = |cx: &TestAppContext| h.read(cx, |e| (e.tabs().count(), e.on_screen().len()));
    let ways: [(&str, Open); 8] = [
        ("a new tab", |e, to, cx| e.new_tab(Some(to), cx)),
        ("tiled", |e, to, cx| e.tile_folder(to, &Spot::Edge(Side::End), cx)),
        ("a tab behind", |e, to, cx| e.open_in_new_tab(to, cx)),
        ("a tab in front", |e, to, cx| e.show_in_new_tab(to, cx)),
        ("the other pane", |e, to, cx| {
            e.open_in_other_pane(to, None, cx).detach();
        }),
        ("a new window", |e, to, cx| e.open_in_new_window(Some(&to), cx)),
        ("from outside", |e, path, cx| {
            let select = Some(PathBuf::from("C:\\a\\sub.txt\\deep.txt"));
            assert!(e.open_requested(&[LaunchTarget { path, select }], cx));
        }),
        ("an older version", |e, to, cx| {
            e.compare_with_version(to.clone(), to, cx).detach();
        }),
    ];
    for (way, open) in ways {
        assert!(h.go(cx, "C:\\a"));
        h.run(cx, |e, cx| open(e, sub.clone(), cx));
        assert_eq!((h.path(cx), tabs(cx)), ("C:\\a\\sub.txt".to_owned(), (1, 1)), "{way}");
    }
    // What has no folder to open does nothing.
    h.run(cx, |e, cx| {
        let tab = e.active_tab_id();
        e.new_tab(None, cx);
        e.duplicate_tab(tab, cx);
        e.reopen_closed_tab(cx);
        e.tile_tab(tab, &Spot::Edge(Side::End), cx);
        e.toggle_dual(cx);
        e.show_in_other_pane(cx).detach();
        e.toggle_compare_panes(cx);
        e.open_in_new_window(None, cx);
        // Columns list folders beside the one shown, with every file in them.
        e.set_view(ViewMode::Columns, None, cx);
    });
    assert_eq!((h.path(cx), tabs(cx)), ("C:\\a\\sub.txt".to_owned(), (1, 1)));
    h.read(cx, |e| {
        assert_eq!(e.active_tab().map(|tab| tab.view), Some(ViewMode::List));
    });
    assert_eq!(h.chosen(), [] as [Vec<PathBuf>; 0]);
}
