//! Headless tests of Up (Alt+Up, Ctrl+Backspace): one folder a press, as far as This PC, also while the folders on the
//! way are still opening (a held key, a slow share).

use super::fake::*;
use super::*;
use crate::testing;
use glint_model::location::Location;
use gpui_kit::{Entity, Task, TestAppContext};
use std::cell::RefCell;
use std::rc::Rc;

const DEEP: &str = "C:\\a\\b\\c\\d";

struct Rig {
    explorer: Entity<Explorer>,
    disk: FakeDisk,
    events: Rc<RefCell<Vec<ExplorerEvent>>>,
}

/// `C:\` with the folders `a`, `b`, `c` and `d` in one another, and `other` beside `a`.
fn rig(cx: &mut TestAppContext) -> Rig {
    let (explorer, disk, events) = explorer_on_disk(cx);
    disk.folder("C:\\", vec![folder("C:\\", "a"), folder("C:\\", "other")]);
    disk.folder("C:\\a", vec![folder("C:\\a", "b"), file("C:\\a", "notes.txt", 1, 1)]);
    disk.folder("C:\\a\\b", vec![folder("C:\\a\\b", "c")]);
    disk.folder("C:\\a\\b\\c", vec![folder("C:\\a\\b\\c", "d")]);
    disk.folder(DEEP, vec![]);
    disk.folder("C:\\other", vec![]);
    Rig { explorer, disk, events }
}

impl ExplorerRig for Rig {
    fn explorer(&self) -> &Entity<Explorer> {
        &self.explorer
    }
}

impl EventRig for Rig {
    fn event_log(&self) -> &Rc<RefCell<Vec<ExplorerEvent>>> {
        &self.events
    }
}

impl GoAsserts for Rig {}

impl Rig {
    /// One press of Up, and no wait for the folder to open.
    fn press(&self, cx: &mut TestAppContext) -> Task<bool> {
        self.explorer.update(cx, Explorer::go_up)
    }

    /// One press of Up, and the folder shown then.
    fn up(&self, cx: &mut TestAppContext) -> bool {
        self.task(cx, Explorer::go_up)
    }

    /// The folders Back goes through, the nearest last.
    fn back(&self, cx: &TestAppContext) -> Vec<String> {
        self.read(cx, |e| {
            let tab = e.active_tab().expect("a tab");
            tab.back.iter().map(|v| v.location.text().into_owned()).collect()
        })
    }
}

#[gpui_kit::test]
fn every_press_is_one_folder_up_until_this_pc_with_the_folder_left_selected(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.go(cx, DEEP);
    for (above, left) in [("C:\\a\\b\\c", "d"), ("C:\\a\\b", "c"), ("C:\\a", "b"), ("C:\\", "a")] {
        assert!(r.up(cx));
        assert_eq!(r.path(cx), above);
        assert_eq!(r.selected(cx), [left]);
    }
    assert!(r.up(cx));
    assert_eq!(r.path(cx), "", "This PC");
    assert!(!r.up(cx), "nothing is above This PC");
    assert_eq!(r.path(cx), "");
    assert_eq!(
        r.back(cx),
        [DEEP, "C:\\a\\b\\c", "C:\\a\\b", "C:\\a", "C:\\"],
        "Back goes down the same way"
    );
}

#[gpui_kit::test]
fn presses_while_folders_are_slow_to_open_still_go_one_folder_up_each(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.go(cx, DEEP);
    // Neither folder on the way has opened when the key comes again.
    let gates = [r.disk.hold("C:\\a\\b\\c"), r.disk.hold("C:\\a\\b")];
    let overtaken = [r.press(cx), r.press(cx)];
    cx.run_until_parked();
    assert_eq!(r.path(cx), DEEP, "the folder shown stays until one opens");
    assert!(r.up(cx));
    assert_eq!(r.path(cx), "C:\\a", "three presses, three folders up");
    assert_eq!(r.selected(cx), ["b"], "the last folder come out of");
    assert_eq!(r.back(cx), [DEEP], "Back is the folder the key was first pressed in");

    // What comes late changes nothing, and no folder was read twice on the way.
    drop(gates);
    for task in overtaken {
        assert!(!cx.foreground_executor().block_test(task));
    }
    cx.run_until_parked();
    assert_eq!(r.path(cx), "C:\\a");
    assert_eq!(r.selected(cx), ["b"]);
    let mut listed = r.disk.listed();
    listed.sort();
    assert_eq!(listed, ["C:\\a", "C:\\a\\b", "C:\\a\\b\\c", DEEP]);
}

#[gpui_kit::test]
fn a_press_with_this_pc_already_on_its_way_goes_nowhere(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.go(cx, "C:\\a");
    let _gate = r.disk.hold("C:\\");
    let drive = r.press(cx);
    let this_pc = r.press(cx);
    let nowhere = r.press(cx);
    assert!(!cx.foreground_executor().block_test(nowhere));
    assert!(cx.foreground_executor().block_test(this_pc), "and it lets This PC open");
    assert_eq!(r.path(cx), "");
    drop(drive);
}

#[gpui_kit::test]
fn opening_a_folder_on_the_way_up_starts_the_next_press_from_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.go(cx, DEEP);
    let gate = r.disk.hold("C:\\a\\b\\c");
    let overtaken = r.press(cx);
    r.go(cx, "C:\\other");
    drop(gate);
    assert!(!cx.foreground_executor().block_test(overtaken));
    assert_eq!(r.path(cx), "C:\\other");
    assert!(r.up(cx));
    assert_eq!((r.path(cx), r.selected(cx)), ("C:\\".into(), vec!["other".into()]));
}

#[gpui_kit::test]
fn back_on_the_way_up_is_the_place_before_the_folder_shown(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.go(cx, "C:\\other");
    r.go(cx, DEEP);
    let gate = r.disk.hold("C:\\a\\b\\c");
    let overtaken = r.press(cx);
    assert!(r.task(cx, Explorer::go_back));
    drop(gate);
    assert!(!cx.foreground_executor().block_test(overtaken));
    cx.run_until_parked();
    assert_eq!(r.path(cx), "C:\\other");
    assert!(r.task(cx, Explorer::go_forward));
    assert_eq!(r.path(cx), DEEP);
}

#[gpui_kit::test]
fn a_folder_that_does_not_open_leaves_the_next_press_where_the_tab_is(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.go(cx, DEEP);
    r.disk
        .fail_listing("C:\\a\\b\\c", ListKind::Other, "The device is not ready");
    assert!(!r.up(cx));
    assert_eq!(r.path(cx), DEEP);
    assert!(matches!(r.notices().as_slice(), [Notice::CannotOpen { path, .. }] if path == "C:\\a\\b\\c"));
    // It answers again: the same press goes there, not past it.
    r.disk.folder("C:\\a\\b\\c", vec![folder("C:\\a\\b\\c", "d")]);
    assert!(r.up(cx));
    assert_eq!((r.path(cx), r.selected(cx)), ("C:\\a\\b\\c".into(), vec!["d".into()]));
}

#[gpui_kit::test]
fn up_out_of_an_archive_selects_it_also_when_its_top_never_opened(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    let (zip, inside) = ("C:\\other\\pack.zip", "C:\\other\\pack.zip\\docs");
    r.disk.folder("C:\\other", vec![file("C:\\other", "pack.zip", 9, 1)]);
    r.disk.archive_folder(zip, zip, vec![folder(zip, "docs")]);
    r.disk
        .archive_folder(inside, zip, vec![file(inside, "read me.txt", 1, 1)]);
    r.go(cx, inside);
    assert!(r.up(cx));
    assert_eq!((r.path(cx), r.selected(cx)), (zip.into(), vec!["docs".into()]));
    assert!(r.up(cx));
    assert_eq!(
        (r.path(cx), r.selected(cx)),
        ("C:\\other".into(), vec!["pack.zip".into()])
    );
    // The same two presses, the second before the archive's top has opened.
    r.go(cx, inside);
    let _gate = r.disk.hold(zip);
    let overtaken = r.press(cx);
    assert!(r.up(cx));
    assert_eq!(
        (r.path(cx), r.selected(cx)),
        ("C:\\other".into(), vec!["pack.zip".into()])
    );
    drop(overtaken);
}

#[gpui_kit::test]
fn up_in_a_tab_that_is_still_opening_goes_up_from_the_folder_it_opens(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.go(cx, "C:\\other");
    let _gate = r.disk.hold(DEEP);
    r.run(cx, |e, cx| e.new_tab(Some(Location::parse(DEEP)), cx));
    assert!(r.up(cx));
    assert_eq!((r.path(cx), r.selected(cx)), ("C:\\a\\b\\c".into(), vec!["d".into()]));
}
