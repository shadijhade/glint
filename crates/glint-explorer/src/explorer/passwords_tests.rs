//! Headless tests of `passwords.rs`: when Glint forgets the passwords of archives, and what its tabs show then.

use super::fake::*;
use super::passwords::LOOKS_EVERY;
use super::*;
use crate::testing;
use glint_model::entries::{FileEntry, attr, is_locked};
use glint_model::location::Location;
use gpui_kit::{Entity, TestAppContext};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

/// An archive with a name that shows whether upper and lower case are the same to what looks for it.
const PACK: &str = "C:\\a\\أرشيف Pack.7z";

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

impl GoSettles for Harness {}

impl EventRig for Harness {
    fn event_log(&self) -> &Rc<RefCell<Vec<ExplorerEvent>>> {
        &self.events
    }
}

/// The path of `name` in the archive.
fn inside(name: &str) -> String {
    format!("{PACK}\\{name}")
}

/// `C:\a` with the archive in it, which a password has opened: a file and a folder with another.
fn harness(cx: &mut TestAppContext) -> Harness {
    let (explorer, disk, events) = explorer_on_disk(cx);
    disk.folder("C:\\", vec![folder("C:\\", "a"), folder("C:\\", "b")]);
    disk.folder(
        "C:\\a",
        vec![file("C:\\a", "one.txt", 1, 1), file("C:\\a", "أرشيف Pack.7z", 2, 2)],
    );
    disk.folder("C:\\b", vec![file("C:\\b", "two.txt", 1, 1)]);
    fill(&disk, 0);
    explorer.update(cx, Explorer::password_given);
    Harness { explorer, disk, events }
}

/// The archive's folders, with `attrs` on each file in them.
fn fill(disk: &FakeDisk, attrs: u32) {
    let file = |folder: &str, name: &str| FileEntry {
        attrs,
        ..file(folder, name, 3, 3)
    };
    let docs = inside("docs");
    disk.archive_folder(PACK, PACK, vec![folder(PACK, "docs"), file(PACK, "plan.txt")]);
    disk.archive_folder(&docs, PACK, vec![file(&docs, "note.txt")]);
}

impl Harness {
    /// What it forgot is the archive's password.
    fn lock(&self, cx: &mut TestAppContext) {
        self.disk.forget_next(&[PACK], false);
        self.events.borrow_mut().clear();
        self.run(cx, Explorer::forget_passwords);
    }

    /// How many of the files that tab `id` lists are locked, and how many there are.
    fn locked(&self, cx: &TestAppContext, id: TabId) -> (usize, usize) {
        self.read(cx, |e| {
            let files = e.tab(id).unwrap().entries().iter().filter(|entry| !entry.dir);
            (files.clone().filter(|file| is_locked(file)).count(), files.count())
        })
    }
}

fn a_minute_passes(cx: &TestAppContext) {
    cx.executor().advance_clock(LOOKS_EVERY);
    cx.run_until_parked();
}

#[gpui_kit::test]
fn the_unused_ones_are_looked_for_each_minute_for_as_long_as_any_are_kept(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, &inside("docs")));
    // Another password while Glint keeps one already.
    h.run(cx, Explorer::password_given);
    h.disk.forget_next(&[], true);
    a_minute_passes(cx);
    let nobody_looks = || (Vec::new(), KEPT_FOR);
    assert_eq!(h.disk.forgettings(), [nobody_looks()], "Glint's window isn't in front");

    // Now it is, and somebody is at the PC.
    cx.add_empty_window().update(|window, _| window.activate_window());
    h.disk
        .set_idle(LOOKS_EVERY.checked_sub(Duration::from_secs(1)).unwrap());
    h.disk.forget_next(&[], true);
    a_minute_passes(cx);
    assert_eq!(h.disk.forgettings()[1..], [(vec![inside("docs")], KEPT_FOR)]);

    // The preview of an archive goes into it, and the tab doesn't.
    let preview = cx.new(|_| ()).entity_id();
    let previewed = Location::parse(&inside("photos"));
    h.explorer.update(cx, |e, _| e.set_previewed(preview, Some(previewed)));
    h.disk.forget_next(&[], true);
    a_minute_passes(cx);
    assert_eq!(
        h.disk.forgettings()[2..],
        [(vec![inside("docs"), inside("photos")], KEPT_FOR)]
    );
    h.explorer.update(cx, |e, _| e.set_previewed(preview, None));

    // They have left it.
    h.disk.set_idle(LOOKS_EVERY);
    a_minute_passes(cx);
    assert_eq!(h.disk.forgettings()[3..], [nobody_looks()]);

    // None were left, so nothing is looked for until there is another.
    a_minute_passes(cx);
    h.run(cx, Explorer::forget_passwords);
    assert_eq!(h.disk.forgettings().len(), 4);
    h.run(cx, Explorer::password_given);
    h.run(cx, Explorer::forget_passwords);
    assert_eq!(
        h.disk.forgettings()[4..],
        [(Vec::new(), Duration::ZERO)],
        "all of them at once"
    );
}

#[gpui_kit::test]
fn every_tab_in_an_archive_that_is_locked_again_has_its_files_locked(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, &inside("docs")));
    let hidden = h.read(cx, Explorer::active_tab_id);
    h.run(cx, |e, cx| e.new_tab(Some(Location::parse(PACK)), cx));
    let shown = h.read(cx, Explorer::active_tab_id);
    h.run(cx, |e, cx| e.select_only(Some(Path::new(&inside("plan.txt"))), cx));
    assert_ne!(hidden, shown);
    assert_eq!((h.locked(cx, hidden), h.locked(cx, shown)), ((0, 1), (0, 1)));

    fill(&h.disk, attr::ENCRYPTED);
    let before = h.disk.listed().len();
    h.lock(cx);
    assert_eq!((h.locked(cx, hidden), h.locked(cx, shown)), ((1, 1), (1, 1)));
    assert_eq!(h.disk.listed().len(), before + 2, "each once");
    assert_eq!(
        (h.path(cx), h.selected(cx)),
        (PACK.to_string(), vec!["plan.txt".to_string()])
    );
    assert_eq!(h.notices(), [], "nobody asked for anything");
    let events = h.events();
    assert!(events.contains(&ExplorerEvent::Locked(vec![PACK.into()])) && events.contains(&ExplorerEvent::ListAgain));

    // A tab elsewhere isn't read again, and neither is one on its way out of the archive.
    assert!(h.go(cx, "C:\\b"));
    h.run(cx, Explorer::password_given);
    let before = h.disk.listed().len();
    h.lock(cx);
    assert_eq!(h.disk.listed()[before..], [inside("docs")]);
}

#[gpui_kit::test]
fn a_tab_goes_to_the_folder_of_an_archive_whose_list_of_files_is_locked_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, "C:\\b") && h.go(cx, &inside("docs")));
    h.task(cx, |e, cx| e.run_find("note", &Wider::default(), cx));
    assert_eq!(h.names(cx), ["note.txt"]);
    for folder in [PACK, &inside("docs")] {
        h.disk
            .fail_listing(folder, ListKind::Password, "It's password-protected");
    }
    h.lock(cx);
    assert_eq!(
        (h.path(cx), h.selected(cx)),
        ("C:\\a".to_string(), vec!["أرشيف Pack.7z".to_string()])
    );
    assert_eq!(h.notices(), [], "nobody asked for anything");
    h.read(cx, |e| {
        let back = &e.active_tab().unwrap().back;
        let search = back.last().and_then(|visit| visit.search.as_ref()).unwrap();
        assert!(search.run.is_none(), "names from the list are kept");
    });

    // Going back there is asking for it.
    h.task(cx, Explorer::go_back);
    assert_eq!(h.path(cx), "C:\\a");
    let asks = |notice: &Notice| matches!(notice, Notice::ArchivePassword { path, .. } if path.is_in(PACK));
    assert!(h.notices().iter().any(asks), "{:?}", h.notices());
}

#[gpui_kit::test]
fn what_was_found_in_an_archive_is_looked_for_again_once_it_is_locked(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, PACK));
    h.task(cx, |e, cx| e.run_find("note", &Wider::default(), cx));
    let left = h.read(cx, Explorer::active_tab_id);
    let results = |cx: &TestAppContext| {
        h.read(cx, |e| {
            let tab = e.tab(left).unwrap();
            let kept = tab
                .back
                .iter()
                .filter_map(|visit| visit.search.as_ref()?.run.as_ref())
                .count();
            (
                tab.find
                    .as_ref()
                    .map(|find| find.entries.iter().filter(|entry| is_locked(entry)).count()),
                kept,
            )
        })
    };
    assert_eq!(results(cx), (Some(0), 0));
    fill(&h.disk, attr::ENCRYPTED);
    h.lock(cx);
    assert_eq!(results(cx), (Some(1), 0), "the results on screen");

    assert!(h.go(cx, "C:\\b"));
    assert_eq!(results(cx), (None, 1), "kept for Back");
    h.run(cx, Explorer::password_given);
    h.lock(cx);
    assert_eq!(results(cx), (None, 0));
}

#[gpui_kit::test]
fn copies_made_for_a_drag_out_of_an_archive_are_deleted_once_it_is_locked(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, PACK));
    let paths = vec![inside("plan.txt")];
    let drag = |cx: &mut TestAppContext| {
        let copies = h.task(cx, |e, cx| e.drag_from_archive(paths.clone(), cx)).unwrap();
        h.run(cx, |e, cx| e.drag_released(&paths, copies.clone(), cx));
        copies.iter().map(PathBuf::from).collect::<Vec<_>>()
    };
    let copies = drag(cx);
    h.disk.forget_next(&["C:\\b\\other.zip"], true);
    h.run(cx, Explorer::forget_passwords);
    assert_eq!(h.disk.unstaged(), [""; 0].map(PathBuf::from), "another archive's");
    h.lock(cx);
    assert_eq!(h.disk.unstaged(), copies);
}
