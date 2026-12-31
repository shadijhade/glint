//! Headless tests of the explorer model: a fake disk behind the same `Source` the app uses, and one test that
//! lists a real temporary folder through glint-core. No window is opened.

use super::fake::*;
use super::tab::Rereading;
use super::*;
use crate::{aware, testing};
use glint_model::aware::Clip;
use glint_model::entries::{FoldersAt, Sort, SortKey, attr};
use glint_model::grid::TileSize;
use glint_model::groups::GroupBy;
use glint_model::location::{Location, Place};
use glint_model::mosaic::{Side, Spot};
use glint_model::store::{NewTabAt, Session, SessionPane, StartFolder};
use gpui_kit::{AppContext as _, Entity, TestAppContext};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

/// An explorer on a fake disk, and every event it raised.
struct Harness {
    explorer: Entity<Explorer>,
    disk: FakeDisk,
    events: Rc<RefCell<Vec<ExplorerEvent>>>,
}

fn harness(cx: &mut TestAppContext) -> Harness {
    let (explorer, disk, events) = explorer_on_disk(cx);
    Harness { explorer, disk, events }
}

/// `C:\` with folders `a`, `b` and `c`, each with a few files; `C:\a` also has a subfolder.
fn standard_disk(disk: &FakeDisk) {
    disk.folder(
        "C:\\",
        vec![folder("C:\\", "a"), folder("C:\\", "b"), folder("C:\\", "c")],
    );
    disk.folder(
        "C:\\a",
        vec![
            folder("C:\\a", "sub"),
            file("C:\\a", "file10.txt", 100, 10),
            file("C:\\a", "file2.txt", 300, 30),
            file("C:\\a", "notes.md", 200, 20),
            hidden("C:\\a", ".secret"),
        ],
    );
    disk.folder("C:\\a\\sub", vec![file("C:\\a\\sub", "deep.txt", 1, 1)]);
    disk.folder(
        "C:\\b",
        vec![file("C:\\b", "b1.txt", 1, 1), file("C:\\b", "b2.txt", 2, 2)],
    );
    disk.folder("C:\\c", vec![]);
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

impl Harness {
    fn go(&self, cx: &mut TestAppContext, path: &str) -> bool {
        self.go_with(cx, path, NavOptions::default())
    }

    fn go_with(&self, cx: &mut TestAppContext, path: &str, options: NavOptions) -> bool {
        let task = self
            .explorer
            .update(cx, |e, cx| e.navigate_task(Location::parse(path), options, cx));
        cx.foreground_executor().block_test(task)
    }

    /// Back and Forward: each place by its folder ("search:" and its words for a search's results).
    fn history(&self, cx: &TestAppContext) -> (Vec<String>, Vec<String>) {
        self.read(cx, |e| {
            let named = |list: &[Visit]| -> Vec<String> {
                list.iter()
                    .map(|v| match v.search_query() {
                        Some(query) => format!("search:{query}"),
                        None => v.location.text().into_owned(),
                    })
                    .collect()
            };
            let tab = e.active_tab();
            (
                tab.map(|t| named(&t.back)).unwrap_or_default(),
                tab.map(|t| named(&t.forward)).unwrap_or_default(),
            )
        })
    }

    fn tab_paths(&self, cx: &TestAppContext, pane: usize) -> Vec<String> {
        self.read(cx, |e| {
            e.panes()
                .get(pane)
                .map(|p| {
                    p.tabs
                        .iter()
                        .map(|id| e.tab(*id).map(|t| t.location.text().into_owned()).unwrap_or_default())
                        .collect()
                })
                .unwrap_or_default()
        })
    }
}

fn sort_by(key: SortKey, desc: bool) -> Sort {
    Sort { key, desc }
}

#[gpui_kit::test]
fn navigating_lists_the_folder_and_the_first_folder_is_not_in_history(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    standard_disk(&h.disk);
    assert!(h.go(cx, "C:\\a"));
    assert_eq!(h.path(cx), "C:\\a");
    // The first folder a tab opens doesn't go into Back history.
    assert_eq!(h.history(cx), (vec![], vec![]));
    // Folders first, natural order ("file2" before "file10"), hidden items left out.
    assert_eq!(h.names(cx), ["sub", "file2.txt", "file10.txt", "notes.md"]);
    h.read(cx, |e| {
        let tab = e.active_tab().expect("a tab");
        assert!(tab.ready && !tab.loading);
        assert_eq!(
            tab.load,
            LoadState::Ready(Loaded {
                read_ms: 1.5,
                engine: Engine::Disk
            })
        );
        assert_eq!(tab.rows.hidden, 1);
        assert_eq!(tab.entries().len(), 5, "the listing itself keeps every entry");
    });
}

#[gpui_kit::test]
fn back_forward_and_up_walk_the_history(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    standard_disk(&h.disk);
    assert!(h.go(cx, "C:\\"));
    assert!(h.go(cx, "C:\\a"));
    assert!(h.go(cx, "C:\\a\\sub"));
    assert_eq!(h.history(cx), (vec!["C:\\".into(), "C:\\a".into()], vec![]));

    let back = h.explorer.update(cx, Explorer::go_back);
    assert!(cx.foreground_executor().block_test(back));
    assert_eq!(h.path(cx), "C:\\a");
    assert_eq!(h.history(cx), (vec!["C:\\".into()], vec!["C:\\a\\sub".into()]));

    let back = h.explorer.update(cx, Explorer::go_back);
    assert!(cx.foreground_executor().block_test(back));
    assert_eq!(h.path(cx), "C:\\");
    assert_eq!(h.history(cx), (vec![], vec!["C:\\a".into(), "C:\\a\\sub".into()]));
    // Nothing further back.
    let back = h.explorer.update(cx, Explorer::go_back);
    assert!(!cx.foreground_executor().block_test(back));

    let forward = h.explorer.update(cx, Explorer::go_forward);
    assert!(cx.foreground_executor().block_test(forward));
    assert_eq!(h.path(cx), "C:\\a");
    assert_eq!(h.history(cx), (vec!["C:\\".into()], vec!["C:\\a\\sub".into()]));

    // A new navigation forgets the forward list.
    assert!(h.go(cx, "C:\\b"));
    assert_eq!(h.history(cx), (vec!["C:\\".into(), "C:\\a".into()], vec![]));
}

#[gpui_kit::test]
fn a_folder_whose_name_is_not_valid_unicode_keeps_every_unit_through_back_and_forward(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    standard_disk(&h.disk);
    let odd = path_with_unit("C:\\a\\dir", 0xDC00, "x");
    let kept = odd.join("kept.txt");
    // The fake files a folder under its text, where U+FFFD stands for the unpaired surrogate.
    h.disk.folder("C:\\a\\dir\u{FFFD}x", vec![file_at(&kept, 1, 1)]);
    let inside = Location::from_path(&odd);
    let shown = |h: &Harness, cx: &TestAppContext| {
        h.read(cx, |e| {
            let tab = e.active_tab().expect("a tab");
            let files: Vec<PathBuf> = tab.entries().iter().map(|entry| entry.path.clone()).collect();
            (tab.location.clone(), files)
        })
    };

    assert!(h.go(cx, "C:\\a"));
    assert!(h.task(cx, |e, cx| e.navigate_task(inside.clone(), NavOptions::default(), cx)));
    assert_eq!(shown(&h, cx), (inside.clone(), vec![kept.clone()]));

    assert!(h.task(cx, Explorer::go_back));
    assert_eq!(h.path(cx), "C:\\a");
    assert!(h.task(cx, Explorer::go_forward));
    assert_eq!(
        shown(&h, cx),
        (inside, vec![kept]),
        "Forward goes into the folder by its exact path again"
    );
}

#[gpui_kit::test]
fn going_up_selects_the_folder_we_came_from_and_stops_at_this_pc(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    standard_disk(&h.disk);
    assert!(h.go(cx, "C:\\a"));
    let up = h.explorer.update(cx, Explorer::go_up);
    assert!(cx.foreground_executor().block_test(up));
    assert_eq!(h.path(cx), "C:\\");
    assert_eq!(h.selected(cx), ["a"]);
    h.read(cx, |e| {
        let tab = e.active_tab().expect("a tab");
        assert_eq!(tab.selection.focus(), Some(Path::new("C:\\a")));
        assert_eq!(tab.selection.anchor(), Some(Path::new("C:\\a")));
    });
    // The drive's parent is This PC; there is nothing above that.
    let up = h.explorer.update(cx, Explorer::go_up);
    assert!(cx.foreground_executor().block_test(up));
    assert_eq!(h.path(cx), "");
    h.read(cx, |e| {
        let tab = e.active_tab().expect("a tab");
        assert!(tab.listing.is_none());
        assert_eq!(
            tab.load,
            LoadState::Ready(Loaded {
                read_ms: 0.0,
                engine: Engine::Page
            })
        );
    });
    let up = h.explorer.update(cx, Explorer::go_up);
    assert!(!cx.foreground_executor().block_test(up));
}

#[gpui_kit::test]
fn navigating_with_select_selects_and_flashes_it_then_the_flash_fades(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    standard_disk(&h.disk);
    // The path is matched ignoring case, and the listing's own spelling is kept.
    assert!(h.go_with(cx, "C:\\a", NavOptions::default().selecting("c:\\A\\NOTES.md")));
    assert_eq!(h.selected(cx), ["notes.md"]);
    h.read(cx, |e| assert!(e.flashed().contains(Path::new("C:\\a\\notes.md"))));
    cx.executor().advance_clock(Duration::from_millis(1300));
    cx.run_until_parked();
    h.read(cx, |e| assert!(e.flashed().is_empty()));
    assert!(h.events.borrow().contains(&ExplorerEvent::FlashChanged));
}

#[gpui_kit::test]
fn a_superseded_navigation_is_dropped(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    standard_disk(&h.disk);
    assert!(h.go(cx, "C:\\"));
    // `a` takes its time; the person clicks `b` meanwhile.
    let gate = h.disk.hold("C:\\a");
    let slow = h.explorer.update(cx, |e, cx| {
        e.navigate_task(Location::from_path("C:\\a"), NavOptions::default(), cx)
    });
    h.read(cx, |e| assert!(e.active_tab().expect("a tab").loading));
    assert!(h.go(cx, "C:\\b"));
    assert_eq!(h.path(cx), "C:\\b");
    // Now `a` arrives: it must change nothing, and its task says it lost.
    gate.close();
    assert!(!cx.foreground_executor().block_test(slow));
    assert_eq!(h.path(cx), "C:\\b");
    assert_eq!(h.names(cx), ["b1.txt", "b2.txt"]);
    assert_eq!(
        h.history(cx),
        (vec!["C:\\".into()], vec![]),
        "only the folder that opened is in history"
    );
    h.read(cx, |e| assert!(!e.active_tab().expect("a tab").loading));
}

/// Bug: a tab whose first read was stopped (Stop on the notice of an archive being read) showed "Can't open this
/// folder" with "cancelled" as the reason, in English. A stop isn't a failure, so the tab is left as never listed.
#[gpui_kit::test]
fn a_first_read_that_was_stopped_leaves_the_tab_unlisted_and_says_nothing(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    standard_disk(&h.disk);
    h.disk.fail_listing("C:\\a", ListKind::Cancelled, "cancelled");
    assert!(!h.go(cx, "C:\\a"));
    h.read(cx, |e| {
        let tab = e.active_tab().expect("a tab");
        assert_eq!(tab.load, LoadState::Idle);
        assert!(!tab.loading && !tab.ready);
    });
    assert!(h.notices().is_empty(), "{:?}", h.notices());
}

#[gpui_kit::test]
fn a_failed_navigation_leaves_the_tab_alone_and_says_why_unless_silent(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    standard_disk(&h.disk);
    // A tab that never opened a folder shows the failure itself.
    assert!(!h.go(cx, "C:\\nowhere"));
    h.read(cx, |e| {
        let tab = e.active_tab().expect("a tab");
        assert!(matches!(tab.load, LoadState::Failed(_)));
        assert!(!tab.loading);
    });
    assert!(matches!(h.notices().as_slice(), [Notice::CannotOpen { path, .. }] if path == "C:\\nowhere"));
    assert!(h.go(cx, "C:\\a"));
    // One that shows a folder keeps it.
    assert!(!h.go(cx, "C:\\gone"));
    assert_eq!(h.path(cx), "C:\\a");
    h.read(cx, |e| {
        assert!(matches!(e.active_tab().expect("a tab").load, LoadState::Ready(_)));
    });
    assert_eq!(h.notices().len(), 2);
    // Silent: the caller handles it.
    assert!(!h.go_with(
        cx,
        "C:\\gone",
        NavOptions {
            silent: true,
            ..Default::default()
        }
    ));
    assert_eq!(h.notices().len(), 2);
}

#[gpui_kit::test]
fn a_folder_windows_keeps_closed_opens_with_its_reason_and_get_access_opens_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    standard_disk(&h.disk);
    h.disk.folder("C:\\secret", vec![file("C:\\secret", "plans.txt", 5, 5)]);
    h.disk.deny("C:\\secret");
    assert!(h.go(cx, "C:\\a"));
    assert!(h.go(cx, "C:\\secret"));
    h.read(cx, |e| {
        let tab = e.active_tab().expect("a tab");
        assert_eq!(tab.location, Location::parse("C:\\secret"));
        assert!(tab.listing.is_none());
        assert_eq!(tab.no_access(), Some(&NoAccess::default()));
        assert!(e.closed_of(None));
    });
    assert_eq!(h.history(cx).0, ["C:\\a"], "a closed folder is still a place you went");
    // Get access: Windows says yes, and the folder opens in place (not into history).
    let access = h.explorer.update(cx, |e, cx| e.get_access(None, cx));
    cx.foreground_executor().block_test(access);
    cx.run_until_parked();
    h.read(cx, |e| {
        let tab = e.active_tab().expect("a tab");
        assert!(tab.no_access().is_none());
    });
    assert_eq!(h.history(cx).0, ["C:\\a"]);
}

#[gpui_kit::test]
fn a_closed_folder_whose_name_is_not_valid_unicode_keeps_every_unit(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    standard_disk(&h.disk);
    // The fake files its folders by their paths as text, and refuses this one by its text.
    h.disk.deny("C:\\secret\u{FFFD}");
    let odd = Location::from_path(path_with_unit("C:\\secret", 0xD800, ""));
    let opening = h
        .explorer
        .update(cx, |e, cx| e.navigate_task(odd.clone(), NavOptions::default(), cx));
    assert!(cx.foreground_executor().block_test(opening));
    cx.run_until_parked();
    h.read(cx, |e| {
        let tab = e.active_tab().expect("a tab");
        assert_eq!(tab.location, odd, "Get access and Properties act on the folder itself");
        assert_eq!(tab.no_access(), Some(&NoAccess::default()));
    });
}

#[gpui_kit::test]
fn reloading_keeps_the_selection_and_a_vanished_folder_opens_its_parent(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    standard_disk(&h.disk);
    assert!(h.go(cx, "C:\\a"));
    h.run(cx, |e, cx| e.select_only(Some(Path::new("C:\\a\\notes.md")), cx));
    // A file arrives on disk; the folder is read again in place.
    h.disk.folder(
        "C:\\a",
        vec![
            folder("C:\\a", "sub"),
            file("C:\\a", "file2.txt", 300, 30),
            file("C:\\a", "notes.md", 200, 20),
            file("C:\\a", "new.txt", 7, 7),
        ],
    );
    let reload = h.explorer.update(cx, |e, cx| e.reload(None, cx));
    cx.foreground_executor().block_test(reload);
    assert_eq!(h.names(cx), ["sub", "file2.txt", "new.txt", "notes.md"]);
    assert_eq!(h.selected(cx), ["notes.md"]);
    assert!(
        h.events
            .borrow()
            .iter()
            .any(|e| matches!(e, ExplorerEvent::ListingChanged { same: true, .. }))
    );
    assert_eq!(h.history(cx).0, Vec::<String>::new(), "a re-read is not a visit");

    // The folder is deleted: its parent opens, and the person is told.
    h.disk.remove("C:\\a");
    let reload = h.explorer.update(cx, |e, cx| e.reload(None, cx));
    cx.foreground_executor().block_test(reload);
    cx.run_until_parked();
    assert_eq!(h.path(cx), "C:\\");
    assert!(
        h.notices()
            .contains(&Notice::NoLongerAvailable { path: "C:\\a".into() })
    );
}

/// The folder above can be gone as well, as every folder is with its drive.
#[gpui_kit::test]
fn a_vanished_folder_opens_the_nearest_one_above_it_that_is_still_there(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    standard_disk(&h.disk);
    h.disk.folder("E:\\", vec![folder("E:\\", "photos")]);
    h.disk.folder("E:\\photos", vec![]);
    for (vanished, above, opens) in [("C:\\a\\sub", "C:\\a", "C:\\"), ("E:\\photos", "E:\\", "")] {
        assert!(h.go(cx, vanished));
        h.events.borrow_mut().clear();
        h.disk.remove(vanished);
        h.disk.remove(above);
        h.task(cx, |e, cx| e.reload(None, cx));
        assert_eq!(h.path(cx), opens);
        assert_eq!(h.notices(), [Notice::NoLongerAvailable { path: vanished.into() }]);
    }
}

#[gpui_kit::test]
fn a_reread_that_fails_for_a_reason_other_than_a_gone_folder_stays_and_says_what_it_calls_for(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    standard_disk(&h.disk);
    assert!(h.go(cx, "C:\\a"));
    h.run(cx, |e, cx| e.select_only(Some(Path::new("C:\\a\\notes.md")), cx));
    let reread = |cx: &mut TestAppContext| {
        let reload = h.explorer.update(cx, |e, cx| e.reload(None, cx));
        cx.foreground_executor().block_test(reload);
        cx.run_until_parked();
    };

    // An archive that now wants its password asks for it, here.
    h.disk
        .fail_listing("C:\\a", ListKind::Password, "This archive is password-protected.");
    reread(cx);
    assert_eq!(h.path(cx), "C:\\a");
    assert_eq!(h.selected(cx), ["notes.md"]);
    let notices = h.notices();
    assert!(
        notices.iter().any(|n| matches!(n, Notice::ArchivePassword { .. })),
        "{notices:?}"
    );
    assert!(
        !notices.iter().any(|n| matches!(n, Notice::NoLongerAvailable { .. })),
        "{notices:?}"
    );

    // A read that was stopped says nothing more.
    h.disk.fail_listing("C:\\a", ListKind::Cancelled, "cancelled");
    reread(cx);
    assert_eq!(h.path(cx), "C:\\a");
    assert_eq!(h.selected(cx), ["notes.md"]);
    assert_eq!(h.notices().len(), notices.len());

    // A failure core has no kind of its own for says so, here.
    h.disk
        .fail_listing("C:\\a", ListKind::Other, "The device is not ready.");
    reread(cx);
    assert_eq!(h.path(cx), "C:\\a");
    assert_eq!(h.selected(cx), ["notes.md"]);
    let notices = h.notices();
    assert!(
        notices.iter().any(|n| matches!(n, Notice::CannotOpen { .. })),
        "{notices:?}"
    );
    assert!(
        !notices.iter().any(|n| matches!(n, Notice::NoLongerAvailable { .. })),
        "{notices:?}"
    );
}

#[gpui_kit::test]
fn core_dir_changed_rereads_the_tabs_showing_that_folder(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    standard_disk(&h.disk);
    assert!(h.go(cx, "C:\\b"));
    assert_eq!(h.names(cx).len(), 2);
    h.disk.folder("C:\\b", vec![file("C:\\b", "b1.txt", 1, 1)]);
    // The event comes from core's watchers, with the folder's path (any case).
    cx.update(|cx| crate::core_bridge::emit(cx, crate::core_bridge::CoreEvent::DirChanged("c:\\B".into())));
    cx.run_until_parked();
    assert_eq!(h.names(cx), ["b1.txt"]);
    h.disk.folder("C:\\b", vec![file("C:\\b", "b2.txt", 1, 1)]);
    cx.update(|cx| crate::core_bridge::emit(cx, crate::core_bridge::CoreEvent::DirStale("C:\\b".into())));
    cx.run_until_parked();
    assert_eq!(h.names(cx), ["b2.txt"], "it may have changed unheard");
    // Another folder's change is none of this tab's business.
    let before = h.disk.listed().len();
    cx.update(|cx| crate::core_bridge::emit(cx, crate::core_bridge::CoreEvent::DirChanged("C:\\a".into())));
    cx.run_until_parked();
    assert_eq!(h.disk.listed().len(), before);
}

#[gpui_kit::test]
fn a_folder_slow_to_read_waits_before_it_is_read_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    standard_disk(&h.disk);
    assert!(h.go(cx, "C:\\b"));
    let reads = |h: &Harness| {
        h.disk
            .listed()
            .iter()
            .filter(|p| p.eq_ignore_ascii_case("C:\\b"))
            .count()
    };
    let changed = |cx: &mut TestAppContext| {
        cx.update(|cx| crate::core_bridge::emit(cx, crate::core_bridge::CoreEvent::DirChanged("C:\\b".into())));
    };
    let before = reads(&h);
    // A change: the folder is read again, and the read takes a while (held back).
    let gate = h.disk.hold("C:\\b");
    changed(cx);
    cx.run_until_parked();
    assert!(h.read(cx, |e| {
        e.active_tab()
            .is_some_and(|tab| !matches!(tab.rereading, Rereading::Idle))
    }));
    // It changes again while it's read, and the read takes as long as a slow one.
    changed(cx);
    cx.run_until_parked();
    assert!(h.read(cx, |e| {
        e.active_tab()
            .is_some_and(|tab| matches!(tab.rereading, Rereading::Changed(_)))
    }));
    cx.executor().advance_clock(nav::REREAD_SLOW);
    gate.try_send(()).unwrap();
    drop(gate);
    cx.run_until_parked();
    assert_eq!(reads(&h), before + 1, "read once; the next read waits");
    cx.executor().advance_clock(Duration::from_secs(2));
    cx.run_until_parked();
    assert_eq!(reads(&h), before + 2, "then it's read again, once, for both changes");
}

/// Lets a "dir-changed" reach a tab that is on its way somewhere, and checks that its read waits.
fn wait_for_a_read_to_wait(h: &Harness, cx: &mut TestAppContext) {
    cx.run_until_parked();
    assert!(
        h.read(cx, |e| e.active_tab().is_some_and(|tab| tab.nav.reload_waiting)),
        "the change on disk never reached the tab"
    );
}

#[gpui_kit::test]
fn a_change_on_disk_does_not_take_the_tab_back_from_a_folder_being_opened(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    standard_disk(&h.disk);
    assert!(h.go(cx, "C:\\"));
    // Enter on a folder: its listing is on its way.
    let gate = h.disk.hold("C:\\a");
    let opening = h.explorer.update(cx, |e, cx| {
        e.navigate_task(Location::from_path("C:\\a"), NavOptions::default(), cx)
    });
    cx.run_until_parked();
    // The folder being left changes meanwhile. Reading it again then would be the tab's newer navigation, and
    // the folder asked for would never open.
    cx.update(|cx| crate::core_bridge::emit(cx, crate::core_bridge::CoreEvent::DirChanged("C:\\".into())));
    wait_for_a_read_to_wait(&h, cx);
    gate.close();
    assert!(
        cx.foreground_executor().block_test(opening),
        "the folder asked for opens"
    );
    cx.run_until_parked();
    assert_eq!(h.path(cx), "C:\\a");
    assert_eq!(h.history(cx).0, ["C:\\"]);
    h.read(cx, |e| {
        assert!(
            !e.active_tab().expect("a tab").nav.reload_waiting,
            "the folder left behind is not read again"
        );
    });
    let read = h.disk.listed().len();
    cx.run_until_parked();
    assert_eq!(h.disk.listed().len(), read);

    // A folder that cannot be opened leaves the tab where it was: what changed there meanwhile is read then.
    let gate = h.disk.hold("C:\\gone");
    let opening = h.explorer.update(cx, |e, cx| {
        e.navigate_task(Location::from_path("C:\\gone"), NavOptions::default(), cx)
    });
    cx.run_until_parked();
    h.disk.folder("C:\\a", vec![file("C:\\a", "new.txt", 7, 7)]);
    cx.update(|cx| crate::core_bridge::emit(cx, crate::core_bridge::CoreEvent::DirChanged("C:\\a".into())));
    wait_for_a_read_to_wait(&h, cx);
    gate.close();
    assert!(!cx.foreground_executor().block_test(opening), "there is no such folder");
    cx.run_until_parked();
    assert_eq!(h.path(cx), "C:\\a");
    assert_eq!(h.names(cx), ["new.txt"]);
}

/// A folder that is still being read can be given up. The tab then stays, and reads what changed there meanwhile.
#[gpui_kit::test]
fn a_folder_on_its_way_can_be_stopped_but_not_one_that_took_its_place(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    standard_disk(&h.disk);
    assert!(h.go(cx, "C:\\a"));
    let start = |cx: &mut TestAppContext, path: &str| {
        h.explorer.update(cx, |e, cx| {
            let task = e.navigate_task(Location::parse(path), NavOptions::default(), cx);
            (task, e.opening(e.active_tab_id()).expect("on its way"))
        })
    };
    let gate = h.disk.hold("C:\\b");
    let (task, opening) = start(cx, "C:\\b");
    h.disk.folder("C:\\a", vec![file("C:\\a", "new.txt", 7, 7)]);
    cx.update(|cx| crate::core_bridge::emit(cx, crate::core_bridge::CoreEvent::DirChanged("C:\\a".into())));
    wait_for_a_read_to_wait(&h, cx);
    assert!(h.run(cx, |e, cx| e.stop_opening(opening, cx)));
    h.read(cx, |e| assert!(!e.active_tab().expect("a tab").loading));
    gate.close();
    assert!(!cx.foreground_executor().block_test(task));
    cx.run_until_parked();
    assert_eq!((h.path(cx), h.names(cx)), ("C:\\a".into(), vec!["new.txt".into()]));

    // The tab is on its way elsewhere since, or there already.
    let (_, before) = start(cx, "C:\\b");
    let (task, now) = start(cx, "C:\\");
    assert!(!h.run(cx, |e, cx| e.stop_opening(before, cx)));
    assert!(cx.foreground_executor().block_test(task));
    assert!(!h.run(cx, |e, cx| e.stop_opening(now, cx)));
    assert_eq!(h.path(cx), "C:\\");
}

#[gpui_kit::test]
fn a_folder_read_ahead_opens_without_reading_again_unless_it_changed(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    standard_disk(&h.disk);
    assert!(h.go(cx, "C:\\"));
    // Read ahead, then opened: one read in all.
    h.run(cx, |e, cx| e.prefetch_folder("C:\\a", cx));
    assert_eq!(h.disk.listed(), ["C:\\", "C:\\a"]);
    assert!(h.go(cx, "C:\\a"));
    assert_eq!(h.disk.listed(), ["C:\\", "C:\\a"], "the read-ahead listing was used");
    assert_eq!(h.names(cx).len(), 4);
    // It is used once.
    assert!(h.go(cx, "C:\\a"));
    assert_eq!(h.disk.listed().len(), 3);
    // The folder changed after it was read ahead: its date differs, so it is read again.
    h.run(cx, |e, cx| e.prefetch_folder("C:\\b", cx));
    h.disk.touch("C:\\b");
    assert!(h.go(cx, "C:\\b"));
    assert_eq!(h.disk.listed().iter().filter(|p| *p == "C:\\b").count(), 2);
    // Archives and places aren't read ahead.
    h.run(cx, |e, cx| e.prefetch_folder("C:\\x.zip\\inside", cx));
    h.run(cx, |e, cx| e.prefetch_folder("shell:Recent", cx));
    assert_eq!(
        h.disk
            .listed()
            .iter()
            .filter(|p| p.contains("zip") || p.contains("Recent"))
            .count(),
        0
    );
}

#[gpui_kit::test]
fn history_keeps_the_last_hundred_folders(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    for i in 0..105 {
        h.disk.folder(&format!("C:\\f{i}"), vec![]);
    }
    for i in 0..105 {
        assert!(h.go(cx, &format!("C:\\f{i}")));
    }
    let (back, _) = h.history(cx);
    assert_eq!(back.len(), 100);
    assert_eq!(back.first().map(String::as_str), Some("C:\\f4"));
    assert_eq!(back.last().map(String::as_str), Some("C:\\f103"));
}

#[gpui_kit::test]
fn new_tabs_open_beside_the_current_one_and_closing_picks_a_neighbour(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    standard_disk(&h.disk);
    assert!(h.go(cx, "C:\\a"));
    let first = h.read(cx, Explorer::active_tab_id);
    h.run(cx, |e, cx| e.new_tab(None, cx));
    let second = h.read(cx, Explorer::active_tab_id);
    assert_ne!(first, second);
    assert_eq!(h.path(cx), "C:\\a", "a new tab opens on the open folder");
    assert!(h.go(cx, "C:\\b"));
    h.run(cx, |e, cx| e.new_tab(Some(Location::parse("C:\\c")), cx));
    let third = h.read(cx, Explorer::active_tab_id);
    assert_eq!(h.tab_paths(cx, 0), ["C:\\a", "C:\\b", "C:\\c"]);

    // Closing the active tab shows the one that takes its place; the last of three shows the one before.
    h.run(cx, |e, cx| e.activate_tab(second, cx));
    h.run(cx, |e, cx| e.close_tab(None, cx));
    assert_eq!(h.read(cx, Explorer::active_tab_id), third);
    h.run(cx, |e, cx| e.close_tab(None, cx));
    assert_eq!(h.read(cx, Explorer::active_tab_id), first);
    // The last tab of all stays.
    h.run(cx, |e, cx| e.close_tab(None, cx));
    assert_eq!(h.read(cx, |e| e.panes()[0].tabs.len()), 1);
    assert!(h.read(cx, |e| e.tab(second).is_none()), "a closed tab's state is gone");
}

#[gpui_kit::test]
fn ctrl_shift_t_brings_back_closed_tabs_where_they_were_newest_first(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    standard_disk(&h.disk);
    assert!(h.go(cx, "C:\\a"));
    for path in ["C:\\b", "C:\\c"] {
        h.run(cx, |e, cx| e.new_tab(Some(Location::parse(path)), cx));
    }
    assert!(!h.read(cx, Explorer::can_reopen_tab));
    let ids: Vec<TabId> = h.read(cx, |e| e.panes()[0].tabs.clone());
    h.run(cx, |e, cx| e.close_tab(Some(ids[1]), cx)); // b
    h.run(cx, |e, cx| e.close_tab(Some(ids[0]), cx)); // a
    assert_eq!(h.tab_paths(cx, 0), ["C:\\c"]);
    assert!(h.read(cx, Explorer::can_reopen_tab));
    h.run(cx, Explorer::reopen_closed_tab);
    // `a` was first; it comes back first, and shows.
    assert_eq!(h.tab_paths(cx, 0), ["C:\\a", "C:\\c"]);
    assert_eq!(h.path(cx), "C:\\a");
    h.run(cx, Explorer::reopen_closed_tab);
    assert_eq!(h.tab_paths(cx, 0), ["C:\\a", "C:\\b", "C:\\c"]);
    assert!(!h.read(cx, Explorer::can_reopen_tab));
}

#[gpui_kit::test]
fn ctrl_shift_t_brings_back_tabs_closed_before_a_restart(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let start = |session: Option<Session>, cx: &mut TestAppContext| {
        let h = harness(cx);
        standard_disk(&h.disk);
        let task = h.explorer.update(cx, |e, cx| {
            let app = glint_model::store::AppState {
                session,
                ..Default::default()
            };
            e.set_memory(Memory::from_app_state(app), cx);
            e.init_explorer(Vec::new(), cx)
        });
        cx.foreground_executor().block_test(task);
        cx.run_until_parked();
        h
    };
    let h = start(None, cx);
    assert!(h.go(cx, "C:\\a"));
    for path in ["C:\\b", "C:\\c"] {
        h.run(cx, |e, cx| e.new_tab(Some(Location::parse(path)), cx));
    }
    let ids: Vec<TabId> = h.read(cx, |e| e.panes()[0].tabs.clone());
    h.run(cx, |e, cx| e.close_tab(Some(ids[1]), cx)); // b
    h.run(cx, |e, cx| e.close_tab(Some(ids[0]), cx)); // a
    let session = |h: &Harness, cx: &TestAppContext| h.read(cx, |e| e.memory.session().cloned());

    let h = start(session(&h, cx), cx);
    assert_eq!(h.tab_paths(cx, 0), ["C:\\c"]);
    // One that is closed now comes back before them.
    h.run(cx, |e, cx| e.new_tab(Some(Location::parse("C:\\a\\sub")), cx));
    h.run(cx, |e, cx| e.close_tab(None, cx));
    h.run(cx, Explorer::reopen_closed_tab);
    assert_eq!(h.tab_paths(cx, 0), ["C:\\c", "C:\\a\\sub"]);
    h.run(cx, Explorer::reopen_closed_tab);
    h.run(cx, Explorer::reopen_closed_tab);
    assert_eq!(h.tab_paths(cx, 0), ["C:\\a", "C:\\b", "C:\\c", "C:\\a\\sub"]);
    assert_eq!(h.path(cx), "C:\\b");
    assert!(!h.read(cx, Explorer::can_reopen_tab));
    assert_eq!(session(&h, cx).map(|session| session.closed.len()), Some(0));

    // Forgotten, they are gone from the session too, until that is taken back.
    h.run(cx, |e, cx| e.close_tab(None, cx));
    let closed = h.explorer.update(cx, Explorer::forget_closed_tabs);
    assert!(!h.read(cx, Explorer::can_reopen_tab));
    assert_eq!(session(&h, cx).map(|session| session.closed.len()), Some(0));
    h.run(cx, |e, cx| e.remember_closed_tabs(&closed, cx));
    h.run(cx, Explorer::reopen_closed_tab);
    assert_eq!(h.tab_paths(cx, 0), ["C:\\a", "C:\\b", "C:\\c", "C:\\a\\sub"]);
}

#[gpui_kit::test]
fn cycling_and_numbered_tab_keys_stay_inside_the_active_pane(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    standard_disk(&h.disk);
    assert!(h.go(cx, "C:\\a"));
    h.run(cx, |e, cx| e.new_tab(Some(Location::parse("C:\\b")), cx));
    h.run(cx, |e, cx| e.new_tab(Some(Location::parse("C:\\c")), cx));
    let ids: Vec<TabId> = h.read(cx, |e| e.panes()[0].tabs.clone());
    assert_eq!(h.read(cx, Explorer::active_tab_id), ids[2]);
    h.run(cx, |e, cx| e.cycle_tab(1, cx));
    assert_eq!(h.read(cx, Explorer::active_tab_id), ids[0], "wraps around");
    h.run(cx, |e, cx| e.cycle_tab(-1, cx));
    assert_eq!(h.read(cx, Explorer::active_tab_id), ids[2]);
    h.run(cx, |e, cx| e.select_tab(2, cx));
    assert_eq!(h.read(cx, Explorer::active_tab_id), ids[1]);
    h.run(cx, |e, cx| e.select_tab(9, cx));
    assert_eq!(h.read(cx, Explorer::active_tab_id), ids[2], "Ctrl+9 is the last tab");
    h.run(cx, |e, cx| e.select_tab(5, cx));
    assert_eq!(
        h.read(cx, Explorer::active_tab_id),
        ids[2],
        "no fifth tab: nothing happens"
    );
}

/// Ctrl+T and a duplicate show the folder the tab they come from has, before it is read again: a tab that
/// began empty would show nothing for as long as the read takes.
#[gpui_kit::test]
fn a_new_tab_on_the_open_folder_has_its_files_before_the_folder_is_read_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    standard_disk(&h.disk);
    assert!(h.go(cx, "C:\\a"));
    let first = h.read(cx, Explorer::active_tab_id);
    let names = |h: &Harness, cx: &TestAppContext| {
        h.read(cx, |e| {
            let tab = e.active_tab().expect("a tab");
            let names: Vec<String> = tab.rows.iter().map(|row| row.name.clone()).collect();
            (tab.ready, tab.loading, names)
        })
    };
    let (_, _, there) = names(&h, cx);
    assert_eq!(there.len(), 4);
    // The disk does not answer: whatever the new tabs show, they had from the first.
    let gate = h.disk.hold("C:\\a");
    h.run(cx, |e, cx| e.new_tab(None, cx));
    let second = h.read(cx, Explorer::active_tab_id);
    assert_ne!(second, first);
    assert_eq!(names(&h, cx), (true, false, there.clone()));
    h.run(cx, |e, cx| e.duplicate_tab(first, cx));
    assert_ne!(h.read(cx, Explorer::active_tab_id), second);
    assert_eq!(names(&h, cx), (true, false, there.clone()));
    // A tab on another folder has nothing of this one's to show, and waits for its own.
    let waits = h.disk.hold("C:\\b");
    h.run(cx, |e, cx| e.new_tab(Some(Location::parse("C:\\b")), cx));
    assert!(!names(&h, cx).0);
    drop(waits);
    cx.run_until_parked();
    assert!(names(&h, cx).0);
    // The folder is read again once the disk answers: a file that came meanwhile is in both new tabs.
    h.disk.folder("C:\\a", vec![file("C:\\a", "new.txt", 1, 1)]);
    drop(gate);
    cx.run_until_parked();
    h.run(cx, |e, cx| e.activate_tab(second, cx));
    cx.run_until_parked();
    assert_eq!(names(&h, cx).2, ["new.txt"]);
}

#[gpui_kit::test]
fn duplicating_and_opening_in_new_tabs_place_tabs_like_a_browser(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    standard_disk(&h.disk);
    assert!(h.go(cx, "C:\\a"));
    h.run(cx, |e, cx| e.set_view(ViewMode::Grid, None, cx));
    let first = h.read(cx, Explorer::active_tab_id);
    h.run(cx, |e, cx| e.duplicate_tab(first, cx));
    h.read(cx, |e| {
        assert_eq!(e.panes()[0].tabs.len(), 2);
        assert_eq!(
            e.active_tab().map(|t| (t.location.clone(), t.view)),
            Some((Location::parse("C:\\a"), ViewMode::Grid))
        );
    });
    // Middle-clicks: background tabs go after each other, and the active tab stays.
    h.run(cx, |e, cx| e.activate_tab(first, cx));
    h.run(cx, |e, cx| e.open_in_new_tab(Location::from_path("C:\\b"), cx));
    h.run(cx, |e, cx| e.open_in_new_tab(Location::from_path("C:\\c"), cx));
    assert_eq!(h.tab_paths(cx, 0), ["C:\\a", "C:\\b", "C:\\c", "C:\\a"]);
    assert_eq!(h.read(cx, Explorer::active_tab_id), first);
    // One from the sidebar's tree goes after them, and is shown.
    h.run(cx, |e, cx| e.show_in_new_tab(Location::from_path("C:\\b"), cx));
    assert_eq!(h.tab_paths(cx, 0), ["C:\\a", "C:\\b", "C:\\c", "C:\\b", "C:\\a"]);
    assert_eq!(h.path(cx), "C:\\b");
}

/// Issue #154.
#[gpui_kit::test]
fn a_new_tab_opens_what_settings_say(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    standard_disk(&h.disk);
    h.disk.folder("shell:Recent", vec![]);
    assert!(h.go(cx, "C:\\a"));
    let new_tab = |cx: &mut TestAppContext, at: NewTabAt| {
        cx.update(|cx| crate::state::update(cx, |s| s.tabs.opens_at = at));
        h.run(cx, |e, cx| e.new_tab(None, cx));
        h.read(cx, |e| e.current_location().clone())
    };
    assert_eq!(new_tab(cx, NewTabAt::Here), Location::from_path("C:\\a"));
    // No folder was picked yet.
    assert_eq!(new_tab(cx, NewTabAt::Picked), Location::from_path("C:\\a"));
    cx.update(|cx| crate::state::update(cx, |s| s.tabs.folder = PathBuf::from("C:\\b")));
    assert_eq!(new_tab(cx, NewTabAt::Picked), Location::from_path("C:\\b"));
    assert_eq!(new_tab(cx, NewTabAt::ThisPc), Location::Place(Place::ThisPc));
    assert_eq!(new_tab(cx, NewTabAt::Recent), Location::Place(Place::Recent));
    let home = h.read(cx, Explorer::home_folder);
    assert_eq!(new_tab(cx, NewTabAt::Home), home);
    // What is opened for a folder has that one, whatever Settings say.
    h.run(cx, |e, cx| e.new_tab(Some(Location::from_path("C:\\c")), cx));
    assert_eq!(h.path(cx), "C:\\c");
    assert_eq!(h.read(cx, |e| e.panes()[0].tabs.len()), 8);
}

/// Issue #145.
#[gpui_kit::test]
fn a_new_tab_is_shown_at_once_where_settings_say_so(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    standard_disk(&h.disk);
    assert!(h.go(cx, "C:\\a"));
    cx.update(|cx| crate::state::update(cx, |s| s.tabs.new_in_front = true));
    h.run(cx, |e, cx| e.open_in_new_tab(Location::from_path("C:\\b"), cx));
    assert_eq!(h.tab_paths(cx, 0), ["C:\\a", "C:\\b"]);
    assert_eq!(h.path(cx), "C:\\b");
    // Of several the first is shown, and the others wait after it.
    let several = ["C:\\c", "C:\\a"].map(Location::from_path).to_vec();
    h.run(cx, |e, cx| e.open_in_tabs(several, cx));
    assert_eq!(h.tab_paths(cx, 0), ["C:\\a", "C:\\b", "C:\\c", "C:\\a"]);
    assert_eq!(h.path(cx), "C:\\c");
}

#[gpui_kit::test]
fn dual_pane_view_keeps_the_right_panes_tabs_while_hidden(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    standard_disk(&h.disk);
    assert!(h.go(cx, "C:\\a"));
    h.run(cx, Explorer::toggle_dual);
    h.read(cx, |e| {
        assert!(e.is_dual());
        assert_eq!(e.active_pane(), 1);
        assert_eq!(e.visible_tabs().len(), 2);
    });
    assert_eq!(
        h.tab_paths(cx, 1),
        ["C:\\a"],
        "the new pane starts on the folder you're in"
    );
    assert!(h.go(cx, "C:\\b"));
    h.run(cx, |e, cx| e.focus_pane(0, cx));
    assert_eq!(h.path(cx), "C:\\a");
    h.run(cx, Explorer::switch_pane);
    assert_eq!(h.path(cx), "C:\\b");
    // Off, and on again: the right pane still has its folder.
    h.run(cx, Explorer::toggle_dual);
    h.read(cx, |e| {
        assert!(!e.is_dual());
        assert_eq!(e.active_pane(), 0);
        assert_eq!(e.visible_tabs().len(), 1);
        assert_eq!(e.panes().len(), 2);
    });
    h.run(cx, Explorer::toggle_dual);
    assert_eq!(h.path(cx), "C:\\b");
    // The panes trade places; each keeps its number, and the keyboard stays with its folder.
    h.run(cx, Explorer::swap_panes);
    assert_eq!(h.read(cx, |e| e.mosaic().panes()), [1, 0]);
    assert_eq!(h.path(cx), "C:\\b");
    // Closing a pane's only tab closes the pane.
    h.run(cx, |e, cx| e.close_tab(None, cx));
    h.read(cx, |e| {
        assert!(!e.is_dual());
        assert_eq!(e.panes().len(), 1);
    });
    assert_eq!(h.path(cx), "C:\\a");
}

#[gpui_kit::test]
fn tabs_move_between_panes_but_never_a_panes_only_tab(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    standard_disk(&h.disk);
    assert!(h.go(cx, "C:\\a"));
    h.run(cx, Explorer::toggle_dual);
    assert!(h.go(cx, "C:\\b"));
    h.run(cx, |e, cx| e.focus_pane(0, cx));
    h.run(cx, |e, cx| e.new_tab(Some(Location::parse("C:\\c")), cx));
    let left: Vec<TabId> = h.read(cx, |e| e.panes()[0].tabs.clone());
    let right_only = h.read(cx, |e| e.panes()[1].tabs[0]);
    // The right pane's only tab can't leave.
    h.run(cx, |e, cx| e.move_tab_to_other_pane(right_only, cx));
    assert_eq!(h.tab_paths(cx, 1), ["C:\\b"]);
    // The left pane has two: `c` crosses over and becomes active there.
    h.run(cx, |e, cx| e.move_tab_to_other_pane(left[1], cx));
    assert_eq!(h.tab_paths(cx, 0), ["C:\\a"]);
    assert_eq!(h.tab_paths(cx, 1), ["C:\\b", "C:\\c"]);
    assert_eq!(h.read(cx, Explorer::active_tab_id), left[1]);
    assert_eq!(h.read(cx, Explorer::active_pane), 1);
    // Reordering inside a pane: drag `c` before `b`.
    h.run(cx, |e, cx| e.place_tab(left[1], 1, 0, cx));
    assert_eq!(h.tab_paths(cx, 1), ["C:\\c", "C:\\b"]);
    // And back among the left pane's tabs.
    h.run(cx, |e, cx| e.place_tab(left[1], 0, 1, cx));
    assert_eq!(h.tab_paths(cx, 0), ["C:\\a", "C:\\c"]);
    assert_eq!(h.tab_paths(cx, 1), ["C:\\b"]);
}

#[gpui_kit::test]
fn opening_in_the_other_pane_keeps_the_keyboard_where_it_was(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    standard_disk(&h.disk);
    assert!(h.go(cx, "C:\\a"));
    let open = |h: &Harness, cx: &mut TestAppContext, folder: &str| {
        let folder = Location::from_path(folder);
        let task = h.explorer.update(cx, |e, cx| e.open_in_other_pane(folder, None, cx));
        assert!(cx.foreground_executor().block_test(task));
        cx.run_until_parked();
        assert_eq!(h.read(cx, Explorer::active_pane), 0, "the keyboard stays");
    };
    // Beside the only pane there is, in the same tab.
    open(&h, cx, "C:\\b");
    assert!(h.read(cx, |e| e.is_split() && !e.is_dual()));
    assert_eq!(
        (h.tab_paths(cx, 0), h.tab_paths(cx, 1)),
        (vec!["C:\\a".into()], vec!["C:\\b".into()])
    );
    // From then on in the other pane, and so in dual-pane view.
    open(&h, cx, "C:\\c");
    assert_eq!(h.tab_paths(cx, 1), ["C:\\c"]);
    h.run(cx, |e, cx| e.close_pane(1, cx));
    h.run(cx, Explorer::toggle_dual);
    h.run(cx, |e, cx| e.focus_pane(0, cx));
    open(&h, cx, "C:\\b");
    assert!(h.read(cx, Explorer::is_dual));
    assert_eq!(h.tab_paths(cx, 1), ["C:\\b"]);
}

/// Ctrl+Shift+O and its way back ([#174](https://github.com/shadijhade/glint/issues/174)).
#[gpui_kit::test]
fn the_folder_shown_goes_to_the_other_pane_and_the_other_ones_comes_here(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    standard_disk(&h.disk);
    assert!(h.go(cx, "C:\\a"));
    let to_the_other = |h: &Harness, cx: &mut TestAppContext| {
        let task = h.explorer.update(cx, Explorer::show_in_other_pane);
        let done = cx.foreground_executor().block_test(task);
        cx.run_until_parked();
        done
    };
    let from_the_other = |h: &Harness, cx: &mut TestAppContext, pane: usize| {
        let task = h.explorer.update(cx, |e, cx| e.show_the_others_in(pane, cx));
        let done = cx.foreground_executor().block_test(task);
        cx.run_until_parked();
        done
    };
    let shown = |h: &Harness, cx: &TestAppContext| {
        h.read(cx, |e| {
            let place = |pane: usize| e.pane_tab(pane).map(|tab| tab.location.text().into_owned());
            let mut panes = e.on_screen();
            panes.sort_unstable();
            panes.into_iter().filter_map(place).collect::<Vec<_>>()
        })
    };
    assert!(!from_the_other(&h, cx, 0), "there is no other pane");
    assert_eq!(shown(&h, cx), ["C:\\a"]);

    // Beside the only pane there is; from then on in the other one.
    assert!(to_the_other(&h, cx));
    assert_eq!(shown(&h, cx), ["C:\\a", "C:\\a"]);
    assert!(h.go(cx, "C:\\b"));
    assert!(to_the_other(&h, cx));
    assert_eq!(shown(&h, cx), ["C:\\b", "C:\\b"]);
    // A place that is no folder goes there too.
    h.run(cx, |e, cx| e.navigate(Location::default(), NavOptions::default(), cx));
    assert!(to_the_other(&h, cx));
    assert_eq!(shown(&h, cx), ["", ""]);
    assert_eq!(h.read(cx, Explorer::active_pane), 0, "the keyboard stays");

    // Of three panes the other one is where the keyboard was last.
    h.run(cx, |e, cx| {
        e.tile_folder(Location::from_path("C:\\c"), &Spot::Edge(Side::End), cx);
        e.focus_pane(0, cx);
    });
    assert!(h.go(cx, "C:\\a"));
    assert!(
        from_the_other(&h, cx, 1),
        "the pane in use is the other one for each of the others"
    );
    assert_eq!(shown(&h, cx), ["C:\\a", "C:\\a", "C:\\c"]);
    assert!(from_the_other(&h, cx, 0));
    assert_eq!(shown(&h, cx), ["C:\\c", "C:\\a", "C:\\c"]);
    assert_eq!(h.read(cx, Explorer::active_pane), 0, "the keyboard stays");
}

#[gpui_kit::test]
fn closing_other_tabs_shows_the_kept_one_first(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    standard_disk(&h.disk);
    assert!(h.go(cx, "C:\\a"));
    h.run(cx, |e, cx| e.new_tab(Some(Location::parse("C:\\b")), cx));
    h.run(cx, |e, cx| e.new_tab(Some(Location::parse("C:\\c")), cx));
    let keep = h.read(cx, |e| e.panes()[0].tabs[1]);
    h.run(cx, |e, cx| e.close_other_tabs(keep, cx));
    assert_eq!(h.tab_paths(cx, 0), ["C:\\b"]);
    assert_eq!(h.read(cx, Explorer::active_tab_id), keep);
    // The other two can be reopened.
    h.run(cx, Explorer::reopen_closed_tab);
    assert_eq!(h.tab_paths(cx, 0).len(), 2);
}

#[gpui_kit::test]
fn a_group_is_selected_joins_the_selection_and_leaves_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    let names = ["a.png", "b.png", "c.txt"];
    h.disk
        .folder("C:\\g", names.map(|name| file("C:\\g", name, 1, 1)).to_vec());
    assert!(h.go(cx, "C:\\g"));
    h.run(cx, |e, cx| e.set_group(GroupBy::Kind, cx));
    let rows = h.read(cx, |e| e.active_tab().map(|t| t.rows.clone()).unwrap_or_default());
    let text = PathBuf::from("C:\\g\\c.txt");
    let picture = rows.position_of(Path::new("C:\\g\\b.png")).expect("a row");
    h.run(cx, |e, cx| e.select_only(Some(&text), cx));
    h.run(cx, |e, cx| e.select_group(&rows, picture, true, cx));
    assert_eq!(h.selected(cx), ["c.txt", "a.png", "b.png"]);
    h.run(cx, |e, cx| e.select_group(&rows, picture, true, cx));
    assert_eq!(h.selected(cx), ["c.txt"]);
    h.run(cx, |e, cx| e.select_group(&rows, picture, false, cx));
    assert_eq!(h.selected(cx), ["a.png", "b.png"]);
    let focus = h.read(cx, |e| {
        let tab = e.active_tab().expect("a tab");
        tab.selection.focus().map(Path::to_path_buf)
    });
    assert_eq!(focus, Some(text), "the focus stays, and so the list doesn't scroll");
    h.run(cx, Explorer::select_focused_group);
    assert_eq!(h.selected(cx), ["c.txt"]);
}

#[gpui_kit::test]
fn selection_select_only_toggle_range_all_and_invert(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    standard_disk(&h.disk);
    assert!(h.go(cx, "C:\\a"));
    // rows: sub, file2.txt, file10.txt, notes.md
    let r = h.read(cx, |e| e.active_tab().map(|t| t.rows.clone()).unwrap_or_default());
    let p = |name: &str| PathBuf::from(format!("C:\\a\\{name}"));

    h.run(cx, |e, cx| e.select_only(Some(p("file2.txt").as_path()), cx));
    assert_eq!(h.selected(cx), ["file2.txt"]);
    h.read(cx, |e| {
        let s = &e.active_tab().expect("a tab").selection;
        assert_eq!(
            (s.anchor(), s.focus()),
            (Some(p("file2.txt").as_path()), Some(p("file2.txt").as_path()))
        );
    });

    // Ctrl-click adds, and again removes; the anchor moves to the clicked item.
    h.run(cx, |e, cx| e.toggle_selected(&p("notes.md"), cx));
    assert_eq!(h.selected(cx), ["file2.txt", "notes.md"]);
    h.run(cx, |e, cx| e.toggle_selected(&p("file2.txt"), cx));
    assert_eq!(h.selected(cx), ["notes.md"]);
    h.read(cx, |e| {
        assert_eq!(
            e.active_tab().expect("a tab").selection.anchor(),
            Some(p("file2.txt").as_path())
        );
    });

    // Shift-click from the anchor (file2.txt, row 1) to row 3 replaces the selection.
    h.run(cx, |e, cx| e.select_range(&r, 3, false, cx));
    assert_eq!(h.selected(cx), ["file2.txt", "file10.txt", "notes.md"]);
    h.read(cx, |e| {
        let s = &e.active_tab().expect("a tab").selection;
        assert_eq!(s.anchor(), Some(p("file2.txt").as_path()), "the anchor stays");
        assert_eq!(s.focus(), Some(p("notes.md").as_path()));
    });
    // Shift-click backwards, still from the anchor.
    h.run(cx, |e, cx| e.select_range(&r, 0, false, cx));
    assert_eq!(h.selected(cx), ["sub", "file2.txt"]);
    // Ctrl+Shift adds to what was there.
    h.run(cx, |e, cx| e.select_only(Some(p("notes.md").as_path()), cx));
    h.run(cx, |e, cx| e.select_range(&r, 0, true, cx));
    // Anchor was notes.md (row 3): rows 0..=3, in that order of insertion after the notes.md already there.
    assert_eq!(h.selected(cx).len(), 4);
    // Without an anchor in the rows, the range is the one row.
    h.run(cx, |e, cx| e.select_only(None, cx));
    h.run(cx, |e, cx| e.select_range(&r, 2, false, cx));
    assert_eq!(h.selected(cx), ["file10.txt"]);
    // Out of range: nothing happens.
    h.run(cx, |e, cx| e.select_range(&r, 99, false, cx));
    assert_eq!(h.selected(cx), ["file10.txt"]);

    h.run(cx, |e, cx| e.select_all(&r, cx));
    assert_eq!(h.selected(cx).len(), 4, "hidden items aren't rows, so aren't selected");
    h.run(cx, |e, cx| e.select_only(Some(p("sub").as_path()), cx));
    h.run(cx, |e, cx| e.invert_selection(&r, cx));
    assert_eq!(h.selected(cx), ["file2.txt", "file10.txt", "notes.md"]);
    h.run(cx, |e, cx| e.select_only(None, cx));
    assert_eq!(h.selected(cx), Vec::<String>::new());
}

#[gpui_kit::test]
fn the_newest_item_is_selected_and_pressed_again_the_ones_before_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    let entries = vec![
        folder("C:\\a", "sub"),
        file("C:\\a", "first.txt", 1, 30),
        file("C:\\a", "second.txt", 1, 50),
        file("C:\\a", "third.txt", 1, 50),
    ];
    h.disk.folder("C:\\a", entries);
    assert!(h.go(cx, "C:\\a"));
    // Two with the same date in the order they are in, then the oldest, where it stays.
    for name in ["second.txt", "third.txt", "first.txt", "sub", "sub"] {
        h.run(cx, Explorer::select_newest);
        assert_eq!(h.selected(cx), [name]);
    }
    // After anything else was selected it begins with the newest.
    h.run(cx, |e, cx| e.select_only(Some(&in_a("third.txt")), cx));
    h.run(cx, Explorer::select_newest);
    assert_eq!(h.selected(cx), ["second.txt"]);
    // Among the rows that a filter leaves.
    h.run(cx, |e, cx| e.set_filter("ir", None, cx));
    h.run(cx, Explorer::select_newest);
    assert_eq!(h.selected(cx), ["third.txt"]);
}

/// The files [`picked`] selects one by one.
const PICKED: [&str; 3] = ["notes.md", "file2.txt", "file10.txt"];

/// `C:\a` (sub, file2.txt, file10.txt, notes.md) with three files picked with Ctrl.
fn picked(cx: &mut TestAppContext) -> Harness {
    let h = harness(cx);
    standard_disk(&h.disk);
    assert!(h.go(cx, "C:\\a"));
    for name in PICKED {
        h.run(cx, |e, cx| e.toggle_selected(&in_a(name), cx));
    }
    h
}

fn in_a(name: &str) -> PathBuf {
    Path::new("C:\\a").join(name)
}

/// How many items the menu and the palette offer to select again.
fn offered(h: &Harness, cx: &TestAppContext) -> Option<usize> {
    h.read(cx, |e| e.active_tab().and_then(Tab::can_reselect))
}

#[gpui_kit::test]
fn a_selection_that_a_click_or_a_key_dropped_comes_back(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = picked(cx);
    assert_eq!(offered(&h, cx), None, "nothing was dropped");
    // A click on another item, and the arrows after it.
    for name in ["sub", "file2.txt", "file10.txt"] {
        h.run(cx, |e, cx| e.select_only(Some(&in_a(name)), cx));
    }
    assert_eq!(offered(&h, cx), Some(3));
    h.run(cx, Explorer::reselect);
    assert_eq!(h.selected(cx), PICKED);
    // Once more goes back to the one selected just before.
    assert_eq!(offered(&h, cx), None);
    h.run(cx, Explorer::reselect);
    assert_eq!(h.selected(cx), ["file10.txt"]);
    assert_eq!(offered(&h, cx), Some(3));
    h.run(cx, Explorer::reselect);

    // Escape, or a click beside the files.
    h.run(cx, |e, cx| e.select_only(None, cx));
    h.run(cx, Explorer::reselect);
    assert_eq!(h.selected(cx), PICKED);
    h.run(cx, Explorer::reselect);
    assert_eq!(h.selected(cx), Vec::<String>::new());
    h.run(cx, Explorer::reselect);

    // Shift+click: from file10.txt, the last one picked, to the row clicked.
    let rows = h.read(cx, |e| e.active_tab().map(|t| t.rows.clone()).unwrap_or_default());
    h.run(cx, |e, cx| e.select_range(&rows, 2, false, cx));
    assert_eq!(h.selected(cx), ["file10.txt"]);
    // With everything selected nothing is missing, but the three alone can still be had.
    h.run(cx, |e, cx| e.select_all(&rows, cx));
    assert_eq!(offered(&h, cx), None);
    h.run(cx, Explorer::reselect);
    assert_eq!(h.selected(cx), PICKED);

    // A folder made here is selected in their place.
    assert!(h.go_with(cx, "C:\\a", NavOptions::default().selecting("C:\\a\\sub")));
    assert_eq!(h.selected(cx), ["sub"]);
    h.run(cx, Explorer::reselect);
    assert_eq!(h.selected(cx), PICKED);
}

#[gpui_kit::test]
fn one_item_dropped_or_a_step_of_the_marquee_is_no_lost_selection(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = picked(cx);
    // Ctrl+click takes them off one by one.
    for name in PICKED {
        h.run(cx, |e, cx| e.toggle_selected(&in_a(name), cx));
    }
    h.run(cx, |e, cx| e.select_only(Some(&in_a("sub")), cx));
    h.run(cx, |e, cx| e.select_only(None, cx));
    h.run(cx, Explorer::reselect);
    assert_eq!(h.selected(cx), Vec::<String>::new(), "nothing to bring back");
    // A marquee over all four, and back until it covers one.
    for covered in [&["sub", "file2.txt", "file10.txt", "notes.md"][..], &["sub"]] {
        let paths: Vec<PathBuf> = covered.iter().map(|name| in_a(name)).collect();
        h.run(cx, |e, cx| e.set_selection(paths, None, None, cx));
    }
    assert_eq!(offered(&h, cx), None);
    let rows = h.read(cx, |e| e.active_tab().map(|t| t.rows.clone()).unwrap_or_default());
    for last in [3, 0] {
        h.run(cx, |e, cx| e.select_rows(&rows, 0, last, cx));
    }
    assert_eq!(offered(&h, cx), None);
}

#[gpui_kit::test]
fn a_marquee_over_rows_selects_exactly_them_as_it_grows_and_shrinks(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = picked(cx);
    let rows = h.read(cx, |e| e.active_tab().map(|t| t.rows.clone()).unwrap_or_default());
    let all = ["sub", "file2.txt", "file10.txt", "notes.md"];
    // Down from the second row, back, up past where it began, and to a row that wasn't covered.
    for (first, last) in [(1, 1), (1, 2), (1, 3), (1, 2), (0, 2), (0, 1), (3, 3)] {
        h.run(cx, |e, cx| e.select_rows(&rows, first, last, cx));
        assert_eq!(h.selected(cx), all[first..=last]);
        h.read(cx, |e| {
            let selection = &e.active_tab().expect("a tab").selection;
            assert_eq!(selection.anchor(), Some(in_a(all[first]).as_path()));
            assert_eq!(selection.focus(), Some(in_a(all[last]).as_path()));
        });
        // The same rows once more raise nothing.
        let events = h.events().len();
        h.run(cx, |e, cx| e.select_rows(&rows, first, last, cx));
        assert_eq!(h.events().len(), events);
    }
}

#[gpui_kit::test]
fn a_lost_selection_comes_back_without_what_is_gone(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = picked(cx);
    h.run(cx, |e, cx| e.select_only(Some(&in_a("sub")), cx));
    let now_holds = |cx: &mut TestAppContext, names: &[&str]| {
        let files = names.iter().map(|name| file("C:\\a", name, 1, 1));
        h.disk
            .folder("C:\\a", [folder("C:\\a", "sub")].into_iter().chain(files).collect());
        h.task(cx, |e, cx| e.reload(None, cx));
    };
    now_holds(cx, &["file10.txt", "notes.md"]);
    assert_eq!(offered(&h, cx), Some(2));
    h.run(cx, Explorer::reselect);
    assert_eq!(h.selected(cx), ["notes.md", "file10.txt"]);
    h.run(cx, Explorer::reselect);
    // With all of them gone, what is selected stays.
    now_holds(cx, &[]);
    assert_eq!(offered(&h, cx), None);
    h.run(cx, Explorer::reselect);
    assert_eq!(h.selected(cx), ["sub"]);
}

#[gpui_kit::test]
fn what_is_deleted_takes_the_place_of_no_lost_selection_but_can_come_back_after_undo(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let delete = |h: &Harness, cx: &mut TestAppContext, names: &[&str], next: &str| {
        let paths = names.iter().map(|name| in_a(name)).collect();
        h.task(cx, |e, cx| {
            e.delete_paths(paths, Deleting::ToRecycleBin, Some(in_a(next)), cx)
        });
        assert_eq!(h.selected(cx), [next]);
    };
    let h = picked(cx);
    h.run(cx, |e, cx| e.select_only(Some(&in_a("sub")), cx));
    h.run(cx, |e, cx| e.toggle_selected(&in_a("file2.txt"), cx));
    delete(&h, cx, &["sub", "file2.txt"], "file10.txt");
    assert_eq!(offered(&h, cx), Some(2));
    h.run(cx, Explorer::reselect);
    assert_eq!(h.selected(cx), ["notes.md", "file10.txt"]);

    let h = picked(cx);
    delete(&h, cx, &PICKED, "sub");
    assert_eq!(offered(&h, cx), None);
    h.task(cx, |e, cx| e.undo(None, cx));
    // Undo selects what it brings back.
    let mut back = h.selected(cx);
    back.sort();
    assert_eq!(back, ["file10.txt", "file2.txt", "notes.md"]);
    assert_eq!(offered(&h, cx), None);
    h.run(cx, |e, cx| e.select_only(Some(&in_a("sub")), cx));
    assert_eq!(offered(&h, cx), Some(3));
}

#[gpui_kit::test]
fn a_lost_selection_waits_out_a_filter_that_hides_it_and_is_forgotten_in_another_folder(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = picked(cx);
    h.run(cx, |e, cx| e.set_filter("sub", None, cx));
    h.run(cx, |e, cx| e.select_only(Some(&in_a("sub")), cx));
    assert_eq!(offered(&h, cx), None);
    h.run(cx, Explorer::reselect);
    assert_eq!(h.selected(cx), ["sub"], "what is on screen stays selected");
    h.run(cx, |e, cx| e.set_filter("", None, cx));
    assert_eq!(offered(&h, cx), Some(3));

    assert!(h.go(cx, "C:\\b"));
    assert!(h.go(cx, "C:\\a"));
    assert_eq!(offered(&h, cx), None);
    h.run(cx, Explorer::reselect);
    assert_eq!(h.selected(cx), Vec::<String>::new());
}

#[gpui_kit::test]
fn a_held_shift_selects_what_one_press_from_the_anchor_would(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    let files = (0..300)
        .map(|i| file("C:\\many", &format!("f{i:03}.txt"), i, 1))
        .collect();
    h.disk.folder("C:\\many", files);
    assert!(h.go(cx, "C:\\many"));
    let rows_now = |cx: &TestAppContext| h.read(cx, |e| e.active_tab().map(|t| t.rows.clone()).unwrap_or_default());
    // The rows from `from` to `to`, either way round, in the order shown.
    let between = |rows: &Rows, from: usize, to: usize| -> Vec<PathBuf> {
        (from.min(to)..=from.max(to))
            .filter_map(|i| rows.get(i))
            .map(|e| e.path.clone())
            .collect()
    };
    let rows = rows_now(cx);
    let anchor = rows.get(150).expect("a row").path.clone();
    h.run(cx, |e, cx| e.select_only(Some(&anchor), cx));
    // Down and back past the anchor, up and back, a page at a time, to both ends and back to the anchor.
    for to in [
        151, 152, 180, 179, 160, 150, 149, 120, 121, 149, 151, 299, 298, 0, 1, 150,
    ] {
        h.run(cx, |e, cx| e.select_range(&rows, to, false, cx));
        h.read(cx, |e| {
            let tab = e.active_tab().expect("a tab");
            let selected: Vec<PathBuf> = tab.selection.iter().map(Path::to_path_buf).collect();
            assert_eq!(selected, between(&rows, 150, to), "to row {to}");
            assert_eq!(tab.selection.anchor(), Some(anchor.as_path()), "the anchor stays");
            assert_eq!(tab.selection.focus(), rows.get(to).map(|e| e.path.as_path()));
            let chosen: Vec<PathBuf> = tab.rows.chosen(&tab.selection).iter().map(|e| e.path.clone()).collect();
            assert_eq!(
                chosen,
                between(&rows, 150, to),
                "the rows of the selection, to row {to}"
            );
        });
    }
    // Select all, then Shift from the anchor: the anchor's range, not all of them.
    h.run(cx, |e, cx| e.select_all(&rows, cx));
    assert_eq!(h.selected(cx).len(), 300);
    h.run(cx, |e, cx| e.select_range(&rows, 160, false, cx));
    let selected = h.read(cx, |e| e.active_tab().map(|t| t.selection.to_vec()).unwrap_or_default());
    assert_eq!(selected, between(&rows, 150, 160));
    // Sorted the other way, the rows are others: the range is of the rows shown now.
    h.run(cx, |e, cx| {
        e.set_sort(
            Sort {
                key: SortKey::Name,
                desc: true,
            },
            cx,
        );
    });
    let sorted = rows_now(cx);
    assert_eq!(sorted.get(0).map(|e| e.name.as_str()), Some("f299.txt"));
    let at = sorted.position_of(&anchor).expect("the anchor's row");
    h.run(cx, |e, cx| e.select_range(&sorted, at + 3, false, cx));
    let selected = h.read(cx, |e| e.active_tab().map(|t| t.selection.to_vec()).unwrap_or_default());
    assert_eq!(selected, between(&sorted, at, at + 3));
}

#[gpui_kit::test]
fn a_folder_read_again_keeps_what_is_left_of_a_big_selection(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    // The files f000.txt to f299.txt, but for `gone`, and with `upper` spelled in capitals.
    let listing = |gone: &[usize], upper: Option<usize>| -> Vec<glint_model::entries::FileEntry> {
        (0..300_usize)
            .filter(|i| !gone.contains(i))
            .map(|i| {
                let name = format!("f{i:03}.txt");
                let name = if upper == Some(i) { name.to_uppercase() } else { name };
                file("C:\\many", &name, 1, 1)
            })
            .collect()
    };
    let read_again = |cx: &mut TestAppContext| {
        let reload = h.explorer.update(cx, |e, cx| e.reload(None, cx));
        cx.foreground_executor().block_test(reload);
    };
    let selection =
        |cx: &TestAppContext| h.read(cx, |e| e.active_tab().map(|t| t.selection.clone()).unwrap_or_default());
    h.disk.folder("C:\\many", listing(&[], None));
    assert!(h.go(cx, "C:\\many"));
    let rows = h.read(cx, |e| e.active_tab().map(|t| t.rows.clone()).unwrap_or_default());
    let on = PathBuf::from("C:\\many\\f150.txt");
    h.run(cx, |e, cx| e.select_only(Some(&on), cx));
    h.run(cx, |e, cx| e.select_all(&rows, cx));
    let was = selection(cx);

    // Read again as it was: the same selection, shared, not made again.
    read_again(cx);
    let now = selection(cx);
    assert!(Arc::ptr_eq(&now.paths, &was.paths));
    assert_eq!(now.focus(), Some(on.as_path()));

    // f010.txt is deleted and f020.txt is spelled F020.TXT now: the rest stays selected in its order, F020.TXT as it is
    // spelled now, and the keyboard stays where it was.
    h.disk.folder("C:\\many", listing(&[10], Some(20)));
    read_again(cx);
    let names = h.selected(cx);
    assert_eq!(names.len(), 299);
    assert_eq!(names.get(10).map(String::as_str), Some("f011.txt"));
    assert_eq!(names.get(19).map(String::as_str), Some("F020.TXT"));
    let now = selection(cx);
    assert_eq!((now.focus(), now.anchor()), (Some(on.as_path()), Some(on.as_path())));

    // The item the keyboard was on goes too: the keyboard moves to the last one selected.
    h.disk.folder("C:\\many", listing(&[10, 150], Some(20)));
    read_again(cx);
    assert_eq!(h.selected(cx).len(), 298);
    let now = selection(cx);
    assert_eq!(now.focus(), Some(Path::new("C:\\many\\f299.txt")));
    assert_eq!(now.anchor(), now.focus());
}

#[gpui_kit::test]
fn selection_changes_raise_events_and_a_view_holding_the_old_one_sees_no_change(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    standard_disk(&h.disk);
    assert!(h.go(cx, "C:\\a"));
    h.run(cx, |e, cx| e.select_only(Some(Path::new("C:\\a\\notes.md")), cx));
    let before = h.read(cx, |e| e.active_tab().expect("a tab").selection.clone());
    let marker = h.events.borrow().len();
    h.run(cx, |e, cx| e.toggle_selected(Path::new("C:\\a\\sub"), cx));
    assert_eq!(before.len(), 1, "copy on write");
    assert!(
        h.events.borrow()[marker..]
            .iter()
            .any(|e| matches!(e, ExplorerEvent::SelectionChanged(_)))
    );
}

#[gpui_kit::test]
fn the_sort_in_settings_orders_the_rows_and_follows_changes(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    standard_disk(&h.disk);
    // Every folder sorts alike (no folders' own views).
    cx.update(|cx| crate::state::update(cx, |s| s.folder.per_folder_views = false));
    assert!(h.go(cx, "C:\\a"));
    assert_eq!(h.names(cx), ["sub", "file2.txt", "file10.txt", "notes.md"]);
    cx.update(|cx| crate::state::update(cx, |s| s.sort = sort_by(SortKey::Size, true)));
    cx.run_until_parked();
    assert_eq!(h.names(cx), ["sub", "file2.txt", "notes.md", "file10.txt"]);
    h.read(cx, |e| {
        assert_eq!(e.active_tab().expect("a tab").sort, sort_by(SortKey::Size, true));
    });
    // Mixed: the folder is sorted among the files (size 0, last when descending).
    cx.update(|cx| crate::state::update(cx, |s| s.folders_at = FoldersAt::Among));
    cx.run_until_parked();
    assert_eq!(h.names(cx), ["file2.txt", "notes.md", "file10.txt", "sub"]);
    // Show hidden items: the hidden file joins the rows (size 0).
    cx.update(|cx| crate::state::update(cx, |s| s.show_hidden = true));
    cx.run_until_parked();
    assert_eq!(h.names(cx).len(), 5);
    assert!(h.names(cx).contains(&".secret".to_string()));
    h.read(cx, |e| assert_eq!(e.active_tab().expect("a tab").rows.hidden, 0));
}

/// Issue 137: the files at the top of the list, whatever it is sorted by.
#[gpui_kit::test]
fn a_folder_keeps_the_place_chosen_for_its_folders(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    standard_disk(&h.disk);
    h.disk
        .folder("C:\\b", vec![folder("C:\\b", "sub"), file("C:\\b", "b1.txt", 1, 1)]);
    let shared = |cx: &mut TestAppContext| cx.update(|cx| crate::state::settings(cx).folders_at);
    assert!(h.go(cx, "C:\\a"));
    h.run(cx, |e, cx| e.set_folders_at(FoldersAt::Last, cx));
    assert_eq!(h.names(cx), ["file2.txt", "file10.txt", "notes.md", "sub"]);
    h.run(cx, |e, cx| e.set_sort(sort_by(SortKey::Size, true), cx));
    assert_eq!(h.names(cx), ["file2.txt", "notes.md", "file10.txt", "sub"]);
    assert_eq!(shared(cx), FoldersAt::First, "it is this folder's own");
    assert!(h.go(cx, "C:\\b"));
    assert_eq!(h.names(cx), ["sub", "b1.txt"]);
    // Settings' is for the folders that have none of their own.
    cx.update(|cx| crate::state::update(cx, |s| s.folders_at = FoldersAt::Among));
    cx.run_until_parked();
    assert_eq!(h.names(cx), ["b1.txt", "sub"]);
    let at = |h: &Harness, cx: &mut TestAppContext, path: &str| {
        let place = Location::parse(path);
        cx.update(|cx| h.explorer.read(cx).folders_at(&place, cx))
    };
    assert_eq!(at(&h, cx, "C:\\b"), FoldersAt::Among);
    assert_eq!(at(&h, cx, "c:\\A"), FoldersAt::Last);
    assert!(h.go(cx, "C:\\a"));
    assert_eq!(h.names(cx), ["file2.txt", "notes.md", "file10.txt", "sub"]);
    h.run(cx, |e, cx| e.reset_folder_view(&Location::parse("C:\\a"), cx));
    assert_eq!(
        h.names(cx),
        ["file2.txt", "file10.txt", "notes.md", "sub"],
        "by name again"
    );
    h.read(cx, |e| {
        assert_eq!(e.active_tab().expect("a tab").folders_at, FoldersAt::Among);
    });
    // With one view for every folder, a choice in one is every folder's.
    cx.update(|cx| crate::state::update(cx, |s| s.folder.per_folder_views = false));
    cx.run_until_parked();
    h.run(cx, |e, cx| e.set_folders_at(FoldersAt::First, cx));
    assert_eq!(shared(cx), FoldersAt::First);
    assert_eq!(h.names(cx), ["sub", "file2.txt", "file10.txt", "notes.md"]);
}

#[gpui_kit::test]
fn opening_a_folder_tells_of_the_memory_once(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    standard_disk(&h.disk);
    assert!(h.go(cx, "C:\\a"));
    h.events.borrow_mut().clear();
    assert!(h.go(cx, "C:\\b"));
    let told = h
        .events
        .borrow()
        .iter()
        .filter(|e| **e == ExplorerEvent::MemoryChanged)
        .count();
    assert_eq!(told, 1, "the last folder and the visit in one event");
    h.read(cx, |e| {
        assert_eq!(e.memory().app().last_folder, Some(Location::parse("C:\\b")));
    });
}

#[gpui_kit::test]
fn a_folders_own_view_beats_its_kinds_which_beats_settings(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    standard_disk(&h.disk);
    // Downloads sorts newest first until it has its own view.
    h.run(cx, |e, _| {
        e.known = vec![KnownFolder {
            id: KnownId::Downloads,
            name: "Downloads",
            path: "C:\\b".into(),
        }]
        .into();
    });
    assert!(h.go(cx, "C:\\b"));
    h.read(cx, |e| {
        let tab = e.active_tab().expect("a tab");
        assert_eq!(tab.kind, glint_model::columns::FolderKind::Downloads);
        assert_eq!(tab.sort, sort_by(SortKey::Modified, true));
    });
    assert_eq!(h.names(cx), ["b2.txt", "b1.txt"]);
    // Clicking a header sorts by it and the folder keeps it: other folders keep Settings' sort.
    h.run(cx, |e, cx| e.set_sort(sort_by(SortKey::Name, false), cx));
    assert_eq!(h.names(cx), ["b1.txt", "b2.txt"]);
    assert!(h.events.borrow().contains(&ExplorerEvent::MemoryChanged));
    h.read(cx, |e| {
        assert_eq!(
            e.memory().folder_view(&Location::parse("C:\\B")).and_then(|v| v.sort),
            Some(sort_by(SortKey::Name, false))
        );
    });
    assert!(h.go(cx, "C:\\a"));
    h.read(cx, |e| {
        assert_eq!(e.active_tab().expect("a tab").sort, sort_by(SortKey::Name, false));
    });
    // With per-folder views off, a header click changes the one sort everyone shares.
    cx.update(|cx| crate::state::update(cx, |s| s.folder.per_folder_views = false));
    h.run(cx, |e, cx| e.set_sort(sort_by(SortKey::Size, false), cx));
    assert_eq!(h.names(cx), ["sub", "file10.txt", "notes.md", "file2.txt"]);
    h.read(cx, |e| {
        assert_eq!(e.active_tab().expect("a tab").sort, sort_by(SortKey::Size, false));
    });
}

/// A header click redraws what watches the explorer as a whole, such as a bar that says the order, when the folder
/// keeps the order as when every folder shares it. Only the second did.
#[gpui_kit::test]
fn a_sort_the_folder_keeps_redraws_what_watches_the_explorer(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    standard_disk(&h.disk);
    assert!(h.go(cx, "C:\\a"));
    let notified = Rc::new(std::cell::Cell::new(0));
    let _watching = cx.update(|cx| {
        let notified = notified.clone();
        cx.observe(&h.explorer, move |_, _| notified.set(notified.get() + 1))
    });
    h.run(cx, |e, cx| e.set_sort(sort_by(SortKey::Size, false), cx));
    h.read(cx, |e| {
        assert!(
            e.memory().folder_view(&Location::parse("C:\\a")).is_some(),
            "the folder keeps it"
        );
    });
    assert!(notified.get() > 0, "a sort the folder keeps");
    cx.update(|cx| crate::state::update(cx, |s| s.folder.per_folder_views = false));
    notified.set(0);
    h.run(cx, |e, cx| e.set_sort(sort_by(SortKey::Name, false), cx));
    assert!(notified.get() > 0, "a sort every folder shares");
}

/// Columns the folder keeps, and the folder's own view let go of, redraw what watches the explorer as a whole, such
/// as the other pane on the same folder, as a sort the folder keeps does. Neither did.
#[gpui_kit::test]
fn columns_the_folder_keeps_and_its_view_let_go_of_redraw_what_watches_the_explorer(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    standard_disk(&h.disk);
    assert!(h.go(cx, "C:\\a"));
    let notified = Rc::new(std::cell::Cell::new(0));
    let _watching = cx.update(|cx| {
        let notified = notified.clone();
        cx.observe(&h.explorer, move |_, _| notified.set(notified.get() + 1))
    });
    let folder = Location::parse("C:\\a");
    h.run(cx, |e, cx| {
        e.set_columns(vec![glint_model::columns::ColumnId::Size], cx);
    });
    assert!(
        h.read(cx, |e| e.memory().folder_view(&folder).is_some()),
        "the folder keeps them"
    );
    assert!(notified.get() > 0, "columns the folder keeps");
    notified.set(0);
    h.run(cx, |e, cx| e.reset_folder_view(&folder, cx));
    assert!(h.read(cx, |e| e.memory().folder_view(&folder).is_none()));
    assert!(notified.get() > 0, "the folder's own view let go of");
}

#[gpui_kit::test]
fn grouping_gives_every_view_headers(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    standard_disk(&h.disk);
    assert!(h.go(cx, "C:\\a"));
    h.run(cx, |e, cx| e.set_group(GroupBy::Kind, cx));
    h.read(cx, |e| {
        let tab = e.active_tab().expect("a tab");
        assert_eq!(tab.group, GroupBy::Kind);
        let groups = tab.rows.groups().expect("a grouped list has headers");
        assert!(groups.headers.len() >= 2);
        assert_eq!(tab.rows.len(), 4);
    });
    for view in [ViewMode::Grid, ViewMode::Photos, ViewMode::Columns, ViewMode::List] {
        h.run(cx, |e, cx| e.set_view(view, None, cx));
        h.read(cx, |e| {
            assert!(e.active_tab().expect("a tab").rows.groups().is_some(), "{view:?}");
        });
    }
}

#[gpui_kit::test]
fn the_filter_narrows_the_rows_and_a_new_folder_clears_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    standard_disk(&h.disk);
    assert!(h.go(cx, "C:\\a"));
    h.run(cx, |e, cx| e.set_filter("file", None, cx));
    assert_eq!(h.names(cx), ["file2.txt", "file10.txt"]);
    // A re-read keeps the filter; going elsewhere clears it.
    let reload = h.explorer.update(cx, |e, cx| e.reload(None, cx));
    cx.foreground_executor().block_test(reload);
    assert_eq!(h.names(cx), ["file2.txt", "file10.txt"]);
    assert!(h.go(cx, "C:\\b"));
    h.read(cx, |e| assert_eq!(e.active_tab().expect("a tab").filter, ""));
    assert_eq!(h.names(cx).len(), 2);
}

#[gpui_kit::test]
fn a_huge_folder_that_needs_sorting_is_sorted_in_the_background(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    cx.update(|cx| crate::state::update(cx, |s| s.folder.per_folder_views = false));
    let big: Vec<_> = (0..25_000)
        .map(|i| {
            file(
                "C:\\big",
                &format!("f{i:05}.txt"),
                u64::try_from(i % 1000).unwrap_or(0),
                i64::from(i),
            )
        })
        .collect();
    h.disk.folder("C:\\big", big);
    assert!(h.go(cx, "C:\\big"));
    // Name order is the engine's: the listing is the rows, no order built.
    h.read(cx, |e| {
        let tab = e.active_tab().expect("a tab");
        assert!(tab.rows.is_identity());
        assert_eq!(tab.rows.len(), 25_000);
    });
    cx.update(|cx| crate::state::update(cx, |s| s.sort = sort_by(SortKey::Modified, true)));
    cx.run_until_parked();
    h.read(cx, |e| {
        let tab = e.active_tab().expect("a tab");
        assert_eq!(tab.rows.get(0).map(|r| r.name.as_str()), Some("f24999.txt"));
        assert_eq!(tab.rows.get(24_999).map(|r| r.name.as_str()), Some("f00000.txt"));
    });
}

/// A file saved into a big folder: its rows stay as they are until the new listing is in order. They were the listing
/// as it came for a frame or two, by name and with the hidden items, whatever the order in force.
#[gpui_kit::test]
fn a_huge_folder_keeps_its_order_while_a_change_in_it_is_taken_in(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    cx.update(|cx| {
        crate::state::update(cx, |s| {
            s.folder.per_folder_views = false;
            s.sort = sort_by(SortKey::Modified, true);
        });
    });
    let listing = |files: i32, folder: &str| -> Vec<_> {
        (0..files)
            .map(|i| file(folder, &format!("f{i:05}.txt"), 1, i64::from(i)))
            .chain([hidden(folder, "secret.txt")])
            .collect()
    };
    h.disk.folder("C:\\big", listing(6_000, "C:\\big"));
    assert!(h.go(cx, "C:\\big"));
    let drawn = rows_drawn(&h.explorer, cx);
    h.disk.folder("C:\\big", listing(6_001, "C:\\big"));
    h.task(cx, |e, cx| e.reload(None, cx));
    for names in drawn.borrow().iter() {
        assert!(names.is_sorted_by(|a, b| a > b), "the newest first, all the way");
        assert!(
            !names.iter().any(|name| name == "secret.txt"),
            "no hidden item among them"
        );
    }
    assert_eq!(drawn.borrow().last().map(Vec::len), Some(6_001));

    // Another folder's rows don't stay: its own show as it opens, all that came, and are put in order then.
    h.disk.folder("C:\\less", listing(5_500, "C:\\less"));
    let opening = h.explorer.update(cx, |e, cx| {
        e.navigate_task(Location::parse("C:\\less"), NavOptions::default(), cx)
    });
    while h.path(cx) != "C:\\less" {
        assert!(cx.executor().tick(), "the folder opens");
    }
    assert_eq!(h.names(cx).len(), 5_501);
    assert!(cx.foreground_executor().block_test(opening));
    cx.run_until_parked();
    assert_eq!(h.names(cx).len(), 5_500);
}

#[gpui_kit::test]
fn opening_entries_follows_what_they_are(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    standard_disk(&h.disk);
    assert!(h.go(cx, "C:\\a"));
    let entries: Vec<_> = h.read(cx, |e| {
        e.active_tab()
            .map(|t| t.rows.iter().cloned().collect())
            .unwrap_or_default()
    });
    let by_name = |name: &str| entries.iter().find(|e| e.name == name).cloned().expect("an entry");

    // A folder opens as a folder.
    let sub = by_name("sub");
    let task = h.explorer.update(cx, |e, cx| e.open_entry(&sub, cx));
    assert!(cx.foreground_executor().block_test(task));
    assert_eq!(h.path(cx), "C:\\a\\sub");

    // A file goes to Windows; a shortcut to a folder comes back as that folder.
    assert!(h.go(cx, "C:\\a"));
    h.disk.on_open("C:\\a\\notes.md", None);
    let notes = by_name("notes.md");
    let task = h.explorer.update(cx, |e, cx| e.open_entry(&notes, cx));
    assert!(cx.foreground_executor().block_test(task));
    assert_eq!(h.path(cx), "C:\\a", "opening a file doesn't navigate");
    h.disk.on_open("C:\\a\\file2.txt", Some("C:\\b"));
    let link = by_name("file2.txt");
    let task = h.explorer.update(cx, |e, cx| e.open_entry(&link, cx));
    assert!(cx.foreground_executor().block_test(task));
    assert_eq!(h.path(cx), "C:\\b");
    // A file nothing opens says so.
    let missing = file("C:\\b", "mystery.bin", 1, 1);
    let task = h.explorer.update(cx, |e, cx| e.open_entry(&missing, cx));
    assert!(!cx.foreground_executor().block_test(task));
    assert!(matches!(h.notices().last(), Some(Notice::CouldNotOpenFile { path, .. }) if path == "C:\\b\\mystery.bin"));
}

/// The files that something tried to open: the fake disk has an app for none of them, so each is named in a notice.
fn tried_to_open(h: &Harness) -> Vec<String> {
    h.notices()
        .into_iter()
        .filter_map(|notice| match notice {
            Notice::CouldNotOpenFile { path, .. } => Some(path),
            _ => None,
        })
        .collect()
}

#[gpui_kit::test]
fn a_selection_opens_its_one_item_or_the_files_among_several(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    standard_disk(&h.disk);
    let open = |cx: &mut TestAppContext, folder: &str, chosen: &[&str]| {
        assert!(h.go(cx, folder));
        h.run(cx, |e, cx| {
            e.set_selection(chosen, None, None, cx);
            e.open_selection(0, cx);
        });
        (h.path(cx), tried_to_open(&h).len())
    };
    // Nothing is selected: nothing opens.
    assert_eq!(open(cx, "C:\\a", &[]), ("C:\\a".into(), 0));
    // One folder opens; of several folders the first does.
    assert_eq!(open(cx, "C:\\a", &["C:\\a\\sub"]), ("C:\\a\\sub".into(), 0));
    assert_eq!(open(cx, "C:\\", &["C:\\c", "C:\\b"]), ("C:\\b".into(), 0));
    // Files and a folder: the files, and the folder stays as it is.
    let mixed = ["C:\\a\\sub", "C:\\a\\notes.md", "C:\\a\\file2.txt"];
    assert_eq!(open(cx, "C:\\a", &mixed), ("C:\\a".into(), 2));
    assert_eq!(
        tried_to_open(&h),
        ["C:\\a\\file2.txt", "C:\\a\\notes.md"],
        "in the rows' order"
    );
}

#[gpui_kit::test]
fn more_files_than_open_unasked_are_asked_about(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    let files: Vec<_> = (0..=OPENED_UNASKED)
        .map(|i| file("C:\\m", &format!("f{i:02}.txt"), 1, 0))
        .collect();
    h.disk.folder("C:\\m", files.clone());
    assert!(h.go(cx, "C:\\m"));
    let open = |cx: &mut TestAppContext, count: usize| {
        h.run(cx, |e, cx| {
            e.set_selection(files.iter().take(count).map(|file| &file.path), None, None, cx);
            e.open_selection(0, cx);
        });
    };
    open(cx, OPENED_UNASKED + 1);
    assert_eq!(tried_to_open(&h), [""; 0], "asked first");
    let asked = h.events.borrow().iter().find_map(|event| match event {
        ExplorerEvent::Request(Request::OpenMany { files }) => Some(files.clone()),
        _ => None,
    });
    assert_eq!(asked.map(|files| files.len()), Some(OPENED_UNASKED + 1));
    open(cx, OPENED_UNASKED);
    assert_eq!(tried_to_open(&h).len(), OPENED_UNASKED);
}

#[gpui_kit::test]
fn more_folders_than_open_unasked_are_asked_about_before_they_open_in_tabs(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    let folders: Vec<_> = (0..=OPENED_UNASKED)
        .map(|i| folder("C:\\m", &format!("d{i:02}")))
        .collect();
    h.disk.folder("C:\\m", folders.clone());
    assert!(h.go(cx, "C:\\m"));
    let tabs = |cx: &TestAppContext| h.read(cx, |e| e.tabs().count());
    let open = |cx: &mut TestAppContext, count: usize| {
        h.run(cx, |e, cx| {
            e.set_selection(folders.iter().take(count).map(|folder| &folder.path), None, None, cx);
            e.open_selection_in_tabs(0, cx);
        });
    };
    open(cx, OPENED_UNASKED + 1);
    assert_eq!(tabs(cx), 1, "asked first");
    let asked = h.events.borrow().iter().find_map(|event| match event {
        ExplorerEvent::Request(Request::OpenTabs { folders }) => Some(folders.len()),
        _ => None,
    });
    assert_eq!(asked, Some(OPENED_UNASKED + 1));
    open(cx, OPENED_UNASKED);
    assert_eq!(tabs(cx), 1 + OPENED_UNASKED);
}

#[gpui_kit::test]
fn special_entries_are_looked_at_refused_or_handed_to_their_part(cx: &mut TestAppContext) {
    use glint_model::entries::{RawEntry, attr, with_details};
    let _guard = testing::lock();
    let h = harness(cx);
    standard_disk(&h.disk);
    assert!(h.go(cx, "C:\\a"));
    let special = |name: &str, attrs: u32| {
        with_details(
            RawEntry {
                name: name.into(),
                attrs,
                ..Default::default()
            },
            "C:\\a",
        )
    };
    // In the Recycle Bin: looked at (Quick Look), focus on it, not opened.
    let recycled = special("old.txt", attr::RECYCLED);
    let task = h.explorer.update(cx, |e, cx| e.open_entry(&recycled, cx));
    assert!(cx.foreground_executor().block_test(task));
    h.read(cx, |e| {
        assert!(e.quick_look());
        assert_eq!(
            e.active_tab().and_then(|t| t.selection.focus()),
            Some(Path::new("C:\\a\\old.txt"))
        );
    });
    // A file listed from the index in a closed folder can't be opened.
    let closed = special("shut.txt", attr::CLOSED);
    let task = h.explorer.update(cx, |e, cx| e.open_entry(&closed, cx));
    assert!(!cx.foreground_executor().block_test(task));
    assert!(matches!(
        h.notices().last(),
        Some(Notice::Closed {
            can_get_access: false,
            ..
        })
    ));
    // Disk images, previous versions and files inside archives are handed over.
    let image = special("setup.iso", 0);
    h.run(cx, |e, cx| e.open_entry(&image, cx).detach());
    let inside = special("inner.txt", attr::IN_ARCHIVE);
    h.run(cx, |e, cx| e.open_entry(&inside, cx).detach());
    let events = h.events.borrow();
    assert!(events.contains(&ExplorerEvent::Handoff(Handoff::DiskImage("C:\\a\\setup.iso".into()))));
    assert!(
        events
            .iter()
            .any(|e| matches!(e, ExplorerEvent::Handoff(Handoff::ArchivedFile(f)) if f.name == "inner.txt"))
    );
}

#[gpui_kit::test]
fn typed_locations_open_places_folders_and_files(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    standard_disk(&h.disk);
    h.disk.folder("shell:RecycleBinFolder", vec![]);
    h.disk.on_resolve("c:\\a", "C:\\a", true);
    h.disk.on_resolve("C:\\a\\notes.md", "C:\\a\\notes.md", false);
    let go_to = |h: &Harness, cx: &mut TestAppContext, text: &str| {
        let task = h.explorer.update(cx, |e, cx| e.go_to(text, cx));
        cx.foreground_executor().block_test(task)
    };
    assert!(go_to(&h, cx, "c:\\a"));
    assert_eq!(h.path(cx), "C:\\a");
    // A file opens its folder with it selected.
    assert!(go_to(&h, cx, "  C:\\a\\notes.md "));
    assert_eq!(h.path(cx), "C:\\a");
    assert_eq!(h.selected(cx), ["notes.md"]);
    // A name that ends in a space is asked for as it is.
    h.disk.folder("C:\\foo ", vec![]);
    h.disk.on_resolve("C:\\foo ", "C:\\foo ", true);
    assert!(go_to(&h, cx, "C:\\foo "));
    assert_eq!(h.path(cx), "C:\\foo ");
    assert!(go_to(&h, cx, "This PC"));
    assert_eq!(h.path(cx), "");
    assert!(go_to(&h, cx, "recycle bin"));
    assert_eq!(h.path(cx), "shell:RecycleBinFolder");
    assert!(h.read(cx, |e| e.recycle_bin_of(None)));
    assert!(go_to(&h, cx, ""));
    assert_eq!(h.path(cx), "");
    // Something that isn't there says so.
    assert!(!go_to(&h, cx, "Z:\\nope"));
    assert!(matches!(h.notices().last(), Some(Notice::Message(m)) if m.contains("Z:\\nope")));
    // On This PC a name leads nowhere.
    assert!(!go_to(&h, cx, "Acme"));
    assert!(matches!(h.notices().last(), Some(Notice::Message(m)) if m.contains("“Acme”")));
    // A drive does, without its backslash too.
    h.disk.folder("D:\\", vec![]);
    h.disk.on_resolve("D:", "D:\\", true);
    assert!(go_to(&h, cx, "D:"));
    assert_eq!(h.path(cx), "D:\\");
}

#[gpui_kit::test]
fn the_copied_path_opens_as_if_it_were_typed_and_anything_else_copied_does_nothing(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    standard_disk(&h.disk);
    h.disk.on_resolve("C:\\b", "C:\\b", true);
    h.disk.on_resolve("C:\\a\\notes.md", "C:\\a\\notes.md", false);
    let board = testing::Board::default();
    cx.update(|cx| aware::init_with(cx, board.sources()));
    let go_to_copied = |cx: &mut TestAppContext, clip: Clip| {
        board.put(clip);
        let task = h.explorer.update(cx, |_, cx| Explorer::go_to_copied(cx));
        cx.foreground_executor().block_test(task)
    };
    assert!(go_to_copied(cx, Clip::Path("C:\\b".into())));
    assert_eq!(h.path(cx), "C:\\b");
    assert!(go_to_copied(cx, Clip::Path("C:\\a\\notes.md".into())));
    assert_eq!(h.path(cx), "C:\\a");
    assert_eq!(h.selected(cx), ["notes.md"]);
    for other in [Clip::Empty, Clip::Picture, Clip::Text(None)] {
        assert!(!go_to_copied(cx, other));
    }
    assert_eq!(h.path(cx), "C:\\a");
    assert!(h.notices().is_empty(), "{:?}", h.notices());
}

#[gpui_kit::test]
fn starting_opens_the_start_folder_and_saves_the_session_only_once_restored(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    standard_disk(&h.disk);
    h.disk.set_known(vec![KnownFolder {
        id: KnownId::Home,
        name: "Home",
        path: "C:\\a".into(),
    }]);
    h.disk.set_drives(vec![Drive {
        path: "C:\\".into(),
        label: String::new(),
        kind: DriveKind::Fixed,
        fs: "NTFS".into(),
        total: 100,
        free: 50,
    }]);
    // Before start-up the session is not saved over.
    h.run(cx, |e, cx| e.new_tab(Some(Location::parse("C:\\b")), cx));
    assert!(h.read(cx, |e| e.memory().session().is_none()));
    h.run(cx, |e, cx| e.close_tab(None, cx));

    let task = h.explorer.update(cx, |e, cx| e.init_explorer(Vec::new(), cx));
    cx.foreground_executor().block_test(task);
    cx.run_until_parked();
    assert_eq!(h.path(cx), "C:\\a", "Home is the default start folder");
    h.read(cx, |e| {
        assert_eq!(e.known_path(KnownId::Home), Some(Path::new("C:\\a")));
        assert_eq!(e.drives().len(), 1);
        assert_eq!(e.tab_name(&Location::parse("C:\\")), "Local Disk (C:)");
        let session = e.memory().session().expect("saved once restored");
        assert_eq!(session.panes[0].paths, [Location::parse("C:\\a")]);
        assert_eq!(e.memory().last_folder(), Some(Location::parse("C:\\a")));
        let visit = e
            .memory()
            .visits()
            .find(|(folder, _)| *folder == Location::parse("C:\\a"));
        assert_eq!(visit.map(|(_, v)| v.count), Some(1));
    });
    assert!(h.events.borrow().contains(&ExplorerEvent::DrivesChanged));
    assert!(h.events.borrow().contains(&ExplorerEvent::KnownFoldersChanged));
}

#[gpui_kit::test]
fn the_files_that_changed_since_a_folder_was_last_open_are_told_of_until_they_are_selected(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    let (now, hour) = (glint_model::format::now_ms(), 60 * 60 * 1000);
    let mut hidden = file("C:\\in", "hidden.txt", 1, now - hour);
    hidden.attrs |= attr::HIDDEN;
    let files = [
        file("C:\\in", "a new one.txt", 1, now - hour),
        hidden,
        file("C:\\in", "newer.txt", 1, now - 1),
        file("C:\\in", "old.txt", 1, now - 3 * hour),
    ];
    h.disk.folder("C:\\in", files.to_vec());
    h.disk.folder("C:\\out", vec![]);
    let place = Location::parse("C:\\in");
    h.run(cx, |e, cx| {
        let mut app = glint_model::store::AppState::default();
        app.record_visit(&place, now - 2 * hour);
        e.set_memory(Memory::from_app_state(app), cx);
    });
    let told = |cx: &mut TestAppContext| {
        h.read(cx, |e| {
            let changed = e.active_tab().and_then(Tab::changed_since);
            changed.map(|changed| (changed.last, changed.files.len()))
        })
    };
    h.go(cx, "C:\\in");
    assert_eq!(told(cx), Some((now - 2 * hour, 2)));
    h.run(cx, Explorer::select_changed);
    assert_eq!(h.selected(cx), ["a new one.txt", "newer.txt"]);
    assert_eq!(told(cx), None, "they were pointed at");

    // It was open until it was left, a moment ago.
    h.go(cx, "C:\\out");
    let visits = |e: &Explorer| {
        let mut visits = e.memory().visits();
        visits.find(|(folder, _)| *folder == place).map(|(_, visit)| *visit)
    };
    let visit = h.read(cx, visits).expect("it was visited");
    assert!(visit.count == 2 && visit.last >= now, "{visit:?}");
    h.go(cx, "C:\\in");
    assert_eq!(told(cx), None);
}

#[gpui_kit::test]
fn the_last_folder_start_setting_falls_back_to_home_quietly(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    standard_disk(&h.disk);
    h.disk.set_known(vec![KnownFolder {
        id: KnownId::Home,
        name: "Home",
        path: "C:\\a".into(),
    }]);
    h.disk.folder("shell:Recent", vec![]);
    cx.update(|cx| crate::state::update(cx, |s| s.start_folder = StartFolder::Last));
    // "Last folder" with a last folder that is gone falls back to Home, quietly.
    h.explorer.update(cx, |e, cx| {
        let app = glint_model::store::AppState {
            last_folder: Some(Location::from_path("C:\\vanished")),
            ..Default::default()
        };
        e.set_memory(Memory::from_app_state(app), cx);
    });
    let task = h.explorer.update(cx, |e, cx| e.init_explorer(Vec::new(), cx));
    cx.foreground_executor().block_test(task);
    assert_eq!(h.path(cx), "C:\\a");
    assert!(h.notices().is_empty(), "the start folder failing is not reported");
}

#[gpui_kit::test]
fn the_gallery_is_given_pictures_videos_and_the_added_folders(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    standard_disk(&h.disk);
    let known = |id, name: &'static str, path: &str| KnownFolder {
        id,
        name,
        path: path.into(),
    };
    h.disk.set_known(vec![
        known(KnownId::Home, "Home", "C:\\a"),
        known(KnownId::Pictures, "Pictures", "C:\\a\\Pictures"),
        known(KnownId::Music, "Music", "C:\\a\\Music"),
        known(KnownId::Videos, "Videos", "C:\\a\\Videos"),
    ]);
    // One added folder is Pictures again (any case): it is given once.
    cx.update(|cx| {
        crate::state::update(cx, |s| {
            s.gallery_folders = vec!["c:\\A\\pictures".into(), "D:\\Photos".into()];
        });
    });
    let task = h.explorer.update(cx, |e, cx| e.init_explorer(Vec::new(), cx));
    cx.foreground_executor().block_test(task);
    cx.run_until_parked();
    let sent = |h: &Harness, cx: &mut TestAppContext| h.read(cx, |e| e.gallery_sent.clone());
    assert_eq!(
        sent(&h, cx).as_deref(),
        Some(
            &[
                "C:\\a\\Pictures".to_string(),
                "C:\\a\\Videos".into(),
                "D:\\Photos".into()
            ][..]
        )
    );
    // A folder added in Settings (or from the Gallery's own button) is given too.
    cx.update(|cx| crate::state::update(cx, |s| s.gallery_folders.push("E:\\Camera".into())));
    cx.run_until_parked();
    assert_eq!(sent(&h, cx).map(|f| f.len()), Some(4));
}

#[gpui_kit::test]
fn the_recent_start_folder_opens_recent(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    standard_disk(&h.disk);
    cx.update(|cx| crate::state::update(cx, |s| s.start_folder = StartFolder::Recent));
    h.disk.folder("shell:Recent", vec![]);
    let task = h.explorer.update(cx, |e, cx| e.init_explorer(Vec::new(), cx));
    cx.foreground_executor().block_test(task);
    assert_eq!(h.path(cx), "shell:Recent");
}

/// Issue #188.
#[gpui_kit::test]
fn a_start_folder_of_ones_own_opens_and_one_that_is_gone_is_told_about(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for (picked, opens, tells) in [
        ("", "C:\\a", false),
        ("C:\\b", "C:\\b", false),
        ("Z:\\gone", "C:\\a", true),
    ] {
        let h = harness(cx);
        standard_disk(&h.disk);
        h.disk.set_known(vec![KnownFolder {
            id: KnownId::Home,
            name: "Home",
            path: "C:\\a".into(),
        }]);
        cx.update(|cx| {
            crate::state::update(cx, |s| {
                (s.start_folder, s.picked_start_folder) = (StartFolder::Picked, picked.into());
            });
        });
        let task = h.explorer.update(cx, |e, cx| e.init_explorer(Vec::new(), cx));
        cx.foreground_executor().block_test(task);
        assert_eq!(h.path(cx), opens, "{picked:?}");
        assert_eq!(!h.notices().is_empty(), tells, "{picked:?}");
    }
}

#[gpui_kit::test]
fn start_restores_last_times_tabs_and_panes_and_opens_the_shown_ones(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    standard_disk(&h.disk);
    let session = Session {
        dual: true,
        active_pane: 1,
        mosaic: None,
        panes: vec![
            SessionPane {
                paths: vec![
                    Location::from_path("C:\\a"),
                    Location::from_path("C:\\b"),
                    Location::from_path("C:\\gone\\deeper"),
                ],
                active: 1,
                views: Some(vec![ViewMode::List, ViewMode::Grid, ViewMode::Columns]),
                tiles: Some(vec![None, Some(TileSize::Huge)]),
                sets: None,
            },
            SessionPane {
                paths: vec![Location::from_path("C:\\c")],
                active: 7,
                views: None,
                tiles: None,
                sets: None,
            },
        ],
        closed: Vec::new(),
    };
    h.explorer.update(cx, |e, cx| {
        let app = glint_model::store::AppState {
            session: Some(session),
            ..Default::default()
        };
        e.set_memory(Memory::from_app_state(app), cx);
    });
    let task = h.explorer.update(cx, |e, cx| e.init_explorer(Vec::new(), cx));
    cx.foreground_executor().block_test(task);
    cx.run_until_parked();
    // The window has given the left pane the keyboard by then. It isn't drawn before the session is back, so it doesn't
    // see by itself that the keyboard is nowhere now.
    assert!(h.events().contains(&ExplorerEvent::PaneFocused));
    h.read(cx, |e| {
        assert!(e.is_dual());
        assert_eq!(e.active_pane(), 1);
        assert_eq!(e.panes().len(), 2);
        assert_eq!(e.panes()[0].tabs.len(), 3);
        // Only the tabs on screen opened: b (active in the left pane) and c.
        let left = e.pane_tab(0).expect("left");
        assert_eq!(
            (&left.location, left.view, left.tiles, left.ready),
            (&Location::parse("C:\\b"), ViewMode::Grid, Some(TileSize::Huge), true)
        );
        let right = e.pane_tab(1).expect("right");
        assert_eq!((&right.location, right.ready), (&Location::parse("C:\\c"), true));
        let hidden = e.tab(e.panes()[0].tabs[0]).expect("tab a");
        assert!(!hidden.ready, "tabs out of sight open when first shown");
        assert_eq!(e.tab(e.panes()[0].tabs[2]).map(|t| t.view), Some(ViewMode::Columns));
    });
    assert!(!h.disk.listed().contains(&"C:\\a".to_string()));
    // Showing the hidden tab opens its folder; one whose folder is gone opens the nearest parent that's there.
    let a = h.read(cx, |e| e.panes()[0].tabs[0]);
    h.run(cx, |e, cx| e.activate_tab(a, cx));
    assert_eq!(h.path(cx), "C:\\a");
    let deep = h.read(cx, |e| e.panes()[0].tabs[2]);
    h.run(cx, |e, cx| e.activate_tab(deep, cx));
    assert_eq!(
        h.path(cx),
        "C:\\",
        "C:\\gone\\deeper and C:\\gone are gone; C:\\ is there"
    );
    // The saved session follows what's on screen.
    h.read(cx, |e| {
        let saved = e.memory().session().expect("session");
        assert_eq!(saved.panes[0].paths, ["C:\\a", "C:\\b", "C:\\"].map(Location::parse));
        assert_eq!(saved.panes[0].active, 2);
        assert_eq!(saved.panes[0].views.as_ref().map(Vec::len), Some(3));
    });
}

#[gpui_kit::test]
fn start_with_launch_targets_opens_the_first_instead_of_the_start_folder(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    standard_disk(&h.disk);
    let targets = vec![
        LaunchTarget {
            path: Location::from_path("C:\\a"),
            select: Some("C:\\a\\notes.md".into()),
        },
        LaunchTarget {
            path: Location::from_path("C:\\b"),
            select: None,
        },
        LaunchTarget {
            path: Location::from_path("C:\\c"),
            select: None,
        },
    ];
    let task = h.explorer.update(cx, |e, cx| e.init_explorer(targets, cx));
    cx.foreground_executor().block_test(task);
    cx.run_until_parked();
    assert_eq!(h.tab_paths(cx, 0), ["C:\\a", "C:\\b", "C:\\c"]);
    // The last one handed over is the one shown, and the first selects its item.
    assert_eq!(h.path(cx), "C:\\c");
    let first = h.read(cx, |e| e.panes()[0].tabs[0]);
    h.run(cx, |e, cx| e.activate_tab(first, cx));
    assert_eq!(h.selected(cx), ["notes.md"]);
}

/// A folder that another program opens.
fn opened(path: &str) -> LaunchTarget {
    LaunchTarget {
        path: Location::parse(path),
        select: None,
    }
}

/// An item that another program asks for in its folder.
fn asked_for(path: &str, item: &str) -> LaunchTarget {
    LaunchTarget {
        select: Some(item.into()),
        ..opened(path)
    }
}

/// Starts an explorer that opens on `C:\a`, with "Reopen my tabs" on or off.
fn started(cx: &mut TestAppContext, restore_tabs: bool) -> Harness {
    let h = harness(cx);
    standard_disk(&h.disk);
    h.disk.set_known(vec![KnownFolder {
        id: KnownId::Home,
        name: "Home",
        path: "C:\\a".into(),
    }]);
    cx.update(|cx| crate::state::update(cx, |s| s.startup.restore_tabs = restore_tabs));
    let task = h.explorer.update(cx, |e, cx| e.init_explorer(Vec::new(), cx));
    cx.foreground_executor().block_test(task);
    cx.run_until_parked();
    assert_eq!(h.tab_paths(cx, 0), ["C:\\a"]);
    h
}

/// #172: Glint goes on in the tray when its window is closed, and the window came back with the tabs it was closed with,
/// though Settings had them not reopened.
#[gpui_kit::test]
fn closed_to_the_tray_the_window_comes_back_as_it_starts(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = started(cx, false);
    let open_some = |cx: &mut TestAppContext| {
        h.run(cx, |e, cx| {
            e.open_in_new_tab(Location::parse("C:\\b"), cx);
            e.new_tab(Some(Location::parse("C:\\c")), cx);
            e.toggle_dual(cx);
        });
    };
    open_some(cx);
    let closed = |cx: &mut TestAppContext| -> Vec<String> {
        let texts = |e: &Explorer| {
            let tabs = e.closed_tabs().flat_map(|(_, folders)| folders);
            tabs.map(|folder| folder.text().into_owned()).collect()
        };
        h.read(cx, texts)
    };
    h.run(cx, Explorer::start_over);
    assert!(!h.read(cx, Explorer::is_dual));
    assert_eq!(h.tab_paths(cx, 0), ["C:\\a"]);
    let ready = h.read(cx, |e| {
        e.active_tab().is_some_and(|tab| tab.ready && tab.back.is_empty())
    });
    assert!(ready, "it is open by the time the window shows, and new");
    // They come back one by one, the one that was in front first. The start folder's isn't among them.
    let kept = closed(cx);
    assert_eq!(kept.len(), 3, "{kept:?}");
    assert!(!kept.contains(&"C:\\a".to_string()));
    h.run(cx, Explorer::reopen_closed_tab);
    assert_eq!(h.path(cx), "C:\\c");

    // Closed time after time on the start folder, it fills that list with nothing.
    h.run(cx, |e, cx| e.close_tab(None, cx));
    let kept = closed(cx);
    h.run(cx, Explorer::start_over);
    h.run(cx, Explorer::start_over);
    assert_eq!(closed(cx), kept);

    // With the tabs reopened, all stay.
    cx.update(|cx| crate::state::update(cx, |s| s.startup.restore_tabs = true));
    h.run(cx, |e, cx| e.new_tab(Some(Location::parse("C:\\b")), cx));
    h.run(cx, Explorer::start_over);
    assert_eq!(h.tab_paths(cx, 0), ["C:\\a", "C:\\b"]);
}

/// A folder that is opened with the window in the tray takes the place of the start folder, as at a start.
#[gpui_kit::test]
fn a_folder_opened_from_the_tray_is_opened_instead_of_the_start_folder(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = started(cx, false);
    // With the window open, it is one more.
    h.run(cx, |e, cx| e.open_requested(&[opened("C:\\b")], cx));
    assert_eq!(h.tab_paths(cx, 0), ["C:\\a", "C:\\b"]);
    h.run(cx, |e, cx| e.open_from_tray(&[opened("C:\\c")], cx));
    assert_eq!(
        h.tab_paths(cx, 0),
        ["C:\\a", "C:\\b", "C:\\c"],
        "so are tabs that stayed"
    );

    h.run(cx, Explorer::start_over);
    h.run(cx, |e, cx| e.open_from_tray(&[opened("C:\\a")], cx));
    assert_eq!(h.tab_paths(cx, 0), ["C:\\a"], "asked for, it stays");
    let kept = h.read(cx, |e| e.closed_tabs().count());
    h.run(cx, |e, cx| e.open_from_tray(&[opened("C:\\b"), opened("C:\\c")], cx));
    assert_eq!(h.tab_paths(cx, 0), ["C:\\b", "C:\\c"]);
    assert_eq!(h.path(cx), "C:\\c");
    assert_eq!(h.read(cx, |e| e.closed_tabs().count()), kept, "nobody opened it");

    // One that somebody went on from is theirs.
    h.run(cx, Explorer::start_over);
    assert!(h.go(cx, "C:\\b"));
    assert!(h.go(cx, "C:\\a"));
    h.run(cx, |e, cx| e.open_from_tray(&[opened("C:\\c")], cx));
    assert_eq!(h.tab_paths(cx, 0), ["C:\\a", "C:\\c"]);
}

/// #76: a folder that is opened from the desktop time after time has one tab, in whichever pane that is.
#[gpui_kit::test]
fn a_folder_opened_from_outside_goes_to_the_tab_that_shows_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    standard_disk(&h.disk);
    assert!(h.go(cx, "C:\\"));
    h.run(cx, |e, cx| e.open_requested(&[opened("C:\\a"), opened("C:\\b")], cx));
    assert_eq!(h.path(cx), "C:\\b");
    h.run(cx, |e, cx| e.open_requested(&[opened("c:\\A\\")], cx));
    assert_eq!(h.tab_paths(cx, 0), ["C:\\", "C:\\a", "C:\\b"]);
    assert_eq!(h.path(cx), "C:\\a");
    // In front already, it is read again: the folder may not have opened the last time.
    let reads = || h.disk.listed().iter().filter(|folder| *folder == "C:\\a").count();
    let before = reads();
    // Bug: Quick Look stayed over it, which a tab of its own had closed.
    h.run(cx, |e, cx| e.set_quick_look(true, cx));
    h.run(cx, |e, cx| e.open_requested(&[opened("C:\\a")], cx));
    assert_eq!(reads(), before + 1);
    assert!(!h.read(cx, Explorer::quick_look));

    // In the other pane, which gets the keyboard.
    h.run(cx, Explorer::toggle_dual);
    assert!(h.go(cx, "C:\\c"));
    h.run(cx, |e, cx| e.focus_pane(0, cx));
    h.run(cx, |e, cx| e.open_requested(&[opened("C:\\c")], cx));
    assert_eq!(h.read(cx, Explorer::active_pane), 1);
    assert_eq!(h.tab_paths(cx, 1), ["C:\\c"]);
    // A pane that was put away doesn't come back for one of its tabs.
    h.run(cx, Explorer::toggle_dual);
    h.run(cx, |e, cx| e.open_requested(&[opened("C:\\c")], cx));
    assert!(!h.read(cx, Explorer::is_dual));
    assert_eq!(h.tab_paths(cx, 0), ["C:\\", "C:\\a", "C:\\b", "C:\\c"]);

    assert!(!h.run(cx, |e, cx| e.open_requested(&[], cx)), "nothing to open");
}

/// Bug: a tab that hadn't shown its folder yet and was on its way to another one was taken for the folder's own, and the
/// folder never opened.
#[gpui_kit::test]
fn a_folder_opened_from_outside_does_not_go_to_a_tab_that_is_leaving_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    standard_disk(&h.disk);
    assert!(h.go(cx, "C:\\"));
    let gates = ["C:\\a", "C:\\b"].map(|folder| h.disk.hold(folder));
    h.run(cx, |e, cx| e.open_requested(&[opened("C:\\a")], cx));
    // It is on its way there: asked for again, it needs no other tab.
    h.run(cx, |e, cx| e.open_requested(&[opened("C:\\a")], cx));
    assert_eq!(h.tab_paths(cx, 0), ["C:\\", "C:\\a"]);
    h.run(cx, |e, cx| {
        e.navigate(Location::parse("C:\\b"), NavOptions::default(), cx);
    });
    h.run(cx, |e, cx| e.open_requested(&[opened("C:\\a")], cx));
    drop(gates);
    cx.run_until_parked();
    assert_eq!(h.tab_paths(cx, 0), ["C:\\", "C:\\b", "C:\\a"]);
    assert_eq!(h.path(cx), "C:\\a");
}

#[gpui_kit::test]
fn a_tab_that_does_not_show_all_of_the_folder_stays_as_it_is(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    standard_disk(&h.disk);
    assert!(h.go(cx, "C:\\a"));
    // Words in the search box.
    h.run(cx, |e, cx| e.set_filter("file", None, cx));
    h.run(cx, |e, cx| e.open_requested(&[opened("C:\\a")], cx));
    assert_eq!(h.tab_paths(cx, 0), ["C:\\a", "C:\\a"]);
    assert_eq!(h.names(cx), ["sub", "file2.txt", "file10.txt", "notes.md"]);
    let filters = |e: &Explorer| e.tabs().map(|tab| tab.filter.clone()).collect::<Vec<_>>();
    assert!(h.read(cx, filters).contains(&"file".to_string()));
    // On its way to another folder.
    let gate = h.disk.hold("C:\\b");
    h.run(cx, |e, cx| {
        e.navigate(Location::parse("C:\\b"), NavOptions::default(), cx);
    });
    h.run(cx, |e, cx| e.open_requested(&[opened("C:\\a")], cx));
    gate.close();
    cx.run_until_parked();
    assert_eq!(h.tab_paths(cx, 0), ["C:\\a", "C:\\b", "C:\\a"]);
}

#[gpui_kit::test]
fn all_that_is_asked_for_in_a_folder_is_selected_in_its_tab(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    standard_disk(&h.disk);
    let two = |one: &str, other: &str| {
        let [one, other] = [one, other].map(|name| asked_for("C:\\a", &format!("C:\\a\\{name}")));
        [one, opened("C:\\b"), other]
    };
    // The app starts with them, and nothing to restore.
    let task = h
        .explorer
        .update(cx, |e, cx| e.init_explorer(two("notes.md", "file2.txt").into(), cx));
    cx.foreground_executor().block_test(task);
    cx.run_until_parked();
    assert_eq!(h.tab_paths(cx, 0), ["C:\\a", "C:\\b"]);
    assert_eq!(
        (h.path(cx), h.selected(cx)),
        ("C:\\a".into(), vec!["notes.md".into(), "file2.txt".into()])
    );
    // The tab shows the folder by now.
    h.run(cx, |e, cx| e.open_requested(&two("sub", "file10.txt"), cx));
    assert_eq!(h.tab_paths(cx, 0), ["C:\\a", "C:\\b"]);
    assert_eq!(
        (h.path(cx), h.selected(cx)),
        ("C:\\a".into(), vec!["sub".into(), "file10.txt".into()])
    );
}

/// An update restarts the app with the folders it was first started with.
#[gpui_kit::test]
fn an_item_asked_for_at_start_is_selected_in_the_tab_of_last_time(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    standard_disk(&h.disk);
    let session = Session {
        panes: vec![SessionPane {
            paths: ["C:\\a", "C:\\b"].map(Location::parse).into(),
            active: 1,
            views: None,
            tiles: None,
            sets: None,
        }],
        ..Default::default()
    };
    h.explorer.update(cx, |e, cx| {
        let app = glint_model::store::AppState {
            session: Some(session),
            ..Default::default()
        };
        e.set_memory(Memory::from_app_state(app), cx);
    });
    let targets = vec![asked_for("C:\\a", "C:\\a\\notes.md")];
    let task = h.explorer.update(cx, |e, cx| e.init_explorer(targets, cx));
    cx.foreground_executor().block_test(task);
    cx.run_until_parked();
    assert_eq!(h.tab_paths(cx, 0), ["C:\\a", "C:\\b"]);
    assert_eq!((h.path(cx), h.selected(cx)), ("C:\\a".into(), vec!["notes.md".into()]));
}

/// #13: a launch hands over a folder, and a moment later the item an app's "Show in folder" asked for in it arrives.
/// It is selected in the tab the launch opened, whether its folder was read by then or not, and no tab is added; a
/// folder no tab shows any more opens in a tab of its own with the item selected.
#[gpui_kit::test]
fn an_item_asked_for_after_its_folder_is_selected_in_the_folders_tab(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    standard_disk(&h.disk);
    assert!(h.go(cx, "C:\\"));

    // The folder was read by the time the item came.
    h.run(cx, |e, cx| e.open_requested(&[opened("C:\\a")], cx));
    assert!(h.run(cx, |e, cx| {
        e.open_requested(&[asked_for("C:\\a", "C:\\a\\notes.md")], cx)
    }));
    assert_eq!(h.tab_paths(cx, 0), ["C:\\", "C:\\a"]);
    assert_eq!(h.path(cx), "C:\\a");
    assert_eq!(h.selected(cx), ["notes.md"]);

    // Still being read: selected once it is.
    let gate = h.disk.hold("C:\\b");
    h.run(cx, |e, cx| e.open_requested(&[opened("C:\\b")], cx));
    h.read(cx, |e| assert!(!e.active_tab().expect("a tab").ready));
    h.run(cx, |e, cx| e.open_requested(&[asked_for("C:\\b", "C:\\b\\b2.txt")], cx));
    gate.close();
    cx.run_until_parked();
    assert_eq!(h.tab_paths(cx, 0), ["C:\\", "C:\\a", "C:\\b"]);
    assert_eq!(h.path(cx), "C:\\b");
    assert_eq!(h.selected(cx), ["b2.txt"]);

    // Another tab on screen meanwhile: the folder's tab comes back with the item.
    let start = h.read(cx, |e| e.panes()[0].tabs[0]);
    h.run(cx, |e, cx| e.activate_tab(start, cx));
    h.run(cx, |e, cx| {
        e.open_requested(&[asked_for("c:\\A\\", "C:\\a\\file2.txt")], cx)
    });
    assert_eq!(h.tab_paths(cx, 0), ["C:\\", "C:\\a", "C:\\b"]);
    assert_eq!(h.path(cx), "C:\\a");
    assert_eq!(h.selected(cx), ["file2.txt"]);

    // No tab shows the folder: one of its own, with the item.
    h.run(cx, |e, cx| {
        e.open_requested(&[asked_for("C:\\a\\sub", "C:\\a\\sub\\deep.txt")], cx)
    });
    assert_eq!(h.tab_paths(cx, 0), ["C:\\", "C:\\a", "C:\\b", "C:\\a\\sub"]);
    assert_eq!(h.path(cx), "C:\\a\\sub");
    assert_eq!(h.selected(cx), ["deep.txt"]);
}

#[gpui_kit::test]
fn only_the_folders_on_screen_are_watched_and_a_missing_window_is_retried(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    standard_disk(&h.disk);
    h.disk.set_window(false);
    assert!(h.go(cx, "C:\\a"));
    assert_eq!(h.disk.watch_calls(), 0, "no window to watch for yet");
    h.disk.set_window(true);
    assert!(h.go(cx, "C:\\b"));
    assert_eq!(
        h.disk.watched(),
        [Path::new("C:\\b")],
        "asked again at the next change, with what is on screen now"
    );
    // A second pane is watched too; a tab out of sight isn't.
    h.run(cx, Explorer::toggle_dual);
    cx.run_until_parked();
    let mut watched = h.disk.watched();
    watched.sort();
    assert_eq!(watched, [Path::new("C:\\b")], "both panes show C:\\b: one watcher");
    assert!(h.go(cx, "C:\\a"));
    let mut watched = h.disk.watched();
    watched.sort();
    assert_eq!(watched, [Path::new("C:\\a"), Path::new("C:\\b")]);
    let calls = h.disk.watch_calls();
    h.run(cx, |e, cx| e.select_only(Some(Path::new("C:\\a\\notes.md")), cx));
    assert_eq!(h.disk.watch_calls(), calls, "nothing changed: nothing re-asked");
    // Windows tells no changes of the folders a server shares.
    h.disk.folder("\\\\nas", vec![folder("\\\\nas", "photos")]);
    assert!(h.go(cx, "\\\\nas"));
    assert_eq!(h.disk.watched(), [Path::new("C:\\b")]);
}

/// Other programs open files while Glint is behind them, and nothing tells of Recent.
#[gpui_kit::test]
fn recent_is_read_again_when_someone_is_back(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    standard_disk(&h.disk);
    h.disk.folder("shell:Recent", vec![]);
    assert!(h.go(cx, "shell:Recent"));
    h.run(cx, |e, cx| e.open_in_new_tab(Location::parse("C:\\b"), cx));
    let read = h.disk.listed().len();
    h.run(cx, Explorer::look_again);
    assert_eq!(
        h.disk.listed()[read..],
        ["shell:Recent"],
        "once, and only where it is on screen"
    );
    // In a tab out of sight it waits until it is shown.
    h.run(cx, |e, cx| e.select_tab(2, cx));
    assert_eq!(h.path(cx), "C:\\b");
    let read = h.disk.listed().len();
    h.run(cx, Explorer::look_again);
    assert_eq!(h.disk.listed()[read..], [] as [&str; 0]);
}

/// Bug: a folder Windows had stopped telling of, and the Recycle Bin, stayed as they were until F5.
#[gpui_kit::test]
fn what_is_on_screen_is_looked_at_again_when_someone_is_back(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    standard_disk(&h.disk);
    assert!(h.go(cx, "C:\\a"));
    h.run(cx, |e, cx| e.open_in_new_tab(Location::parse("C:\\b"), cx));
    h.run(cx, Explorer::toggle_dual);
    assert!(h.go(cx, "shell:RecycleBinFolder"));
    let (read, looks) = (h.disk.listed().len(), h.disk.looks());
    h.run(cx, Explorer::look_again);
    assert_eq!(h.disk.looks(), looks + 1);
    assert_eq!(h.disk.watched(), [Path::new("C:\\a")], "a tab out of sight can wait");
    assert_eq!(
        h.disk.listed()[read..],
        ["shell:RecycleBinFolder"],
        "nothing watches it"
    );
}

#[gpui_kit::test]
fn the_folder_shown_is_told_to_the_outside_world(cx: &mut TestAppContext) {
    use super::source::Effect;
    let _guard = testing::lock();
    let h = harness(cx);
    standard_disk(&h.disk);
    assert!(h.go(cx, "C:\\a"));
    let effects = h.disk.effects();
    assert!(effects.contains(&Effect::ReportFolder("C:\\a".into())));
    // The hint for the next start comes a moment after the folders stop changing.
    assert!(!effects.iter().any(|e| matches!(e, Effect::StartupHint(_))));
    cx.executor().advance_clock(Duration::from_millis(1600));
    cx.run_until_parked();
    let hints = |h: &Harness| {
        let effects = h.disk.effects();
        effects.iter().filter(|e| matches!(e, Effect::StartupHint(_))).count()
    };
    assert!(h.disk.effects().contains(&Effect::StartupHint(vec!["C:\\a".into()])));
    assert_eq!(hints(&h), 1);
    // Another window's folders aren't what the next start opens.
    {
        use crate::platform::secondary::{as_secondary, window_on};
        let _mode = as_secondary(window_on("C:\\b"));
        assert!(h.go(cx, "C:\\b"));
        cx.executor().advance_clock(Duration::from_millis(1600));
        cx.run_until_parked();
        assert_eq!(hints(&h), 1);
    }
    // The bench mark is written once.
    h.run(cx, |e, _| {
        e.first_folder_painted();
        e.first_folder_painted();
    });
    assert_eq!(
        h.disk
            .effects()
            .iter()
            .filter(|e| **e == Effect::BenchFirstFolder)
            .count(),
        1
    );
}

#[gpui_kit::test]
fn views_remember_scroll_per_folder_and_time_the_navigation(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    standard_disk(&h.disk);
    assert!(h.go(cx, "C:\\a"));
    let tab = h.read(cx, Explorer::active_tab_id);
    let key = h.read(cx, |e| e.view_key(None));
    assert_eq!(key, "dir:C:\\a");
    h.explorer.update(cx, |e, _| e.save_scroll(tab, &key, 120.5));
    h.read(cx, |e| {
        assert_eq!(e.saved_scroll(tab, "dir:C:\\a"), 120.5);
        assert_eq!(
            e.saved_scroll(tab, "dir:C:\\b"),
            0.0,
            "another folder starts at the top"
        );
    });
    h.read(cx, |e| assert_eq!(e.active_tab().expect("a tab").shown_in, 0.0));
    h.run(cx, |e, cx| e.mark_shown(tab, cx));
    h.read(cx, |e| {
        assert!(
            e.active_tab().expect("a tab").shown_in > 0.0,
            "timed from the click to the paint"
        );
    });
}

#[gpui_kit::test]
fn a_real_temporary_folder_lists_through_glint_core(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let root = std::env::temp_dir().join(format!("glint-explorer-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("zeta")).expect("a folder");
    std::fs::write(root.join("a10.txt"), b"ten").expect("a file");
    std::fs::write(root.join("a2.txt"), b"two!").expect("a file");
    std::fs::write(root.join("Читать.md"), b"x").expect("a file");

    cx.update(testing::init);
    cx.executor().allow_parking();
    let app = cx.update(|cx| cx.global::<Core>().app.clone());
    let source: Rc<dyn Source> = Rc::new(CoreSource::new(app));
    let explorer = cx.update(|cx| cx.new(|cx| Explorer::new(source, cx)));
    let location = Location::from_path(root.clone());
    let task = explorer.update(cx, |e, cx| e.navigate_task(location, NavOptions::default(), cx));
    let mut listed = false;
    for _ in 0..400 {
        cx.run_until_parked();
        listed = explorer.read_with(cx, |e, _| e.active_tab().is_some_and(|t| !t.loading));
        if listed {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(listed, "the folder never listed");
    drop(task);
    explorer.read_with(cx, |e, _| {
        let tab = e.active_tab().expect("a tab");
        assert_eq!(
            tab.load,
            LoadState::Ready(Loaded {
                read_ms: tab.listing.as_ref().map_or(0.0, |l| l.elapsed),
                engine: Engine::Disk
            })
        );
        let names: Vec<&str> = tab.rows.iter().map(|r| r.name.as_str()).collect();
        // Folders first, then natural order: a2 before a10; the Cyrillic name after the Latin ones.
        assert_eq!(names, ["zeta", "a2.txt", "a10.txt", "Читать.md"]);
        let sizes: Vec<u64> = tab.rows.iter().map(|r| r.size).collect();
        assert_eq!(sizes, [0, 4, 3, 1]);
        assert!(tab.rows.iter().all(|r| r.path.ends_with(&r.name)));
    });
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn how_tabs_are_named() {
    let drives = vec![
        Drive {
            path: "C:\\".into(),
            label: String::new(),
            kind: DriveKind::Fixed,
            fs: "NTFS".into(),
            total: 0,
            free: 0,
        },
        Drive {
            path: "D:\\".into(),
            label: "Data".into(),
            kind: DriveKind::Removable,
            fs: "exFAT".into(),
            total: 0,
            free: 0,
        },
        Drive {
            path: "\\\\wsl.localhost\\Ubuntu".into(),
            label: "Ubuntu".into(),
            kind: DriveKind::Wsl,
            fs: "WSL".into(),
            total: 0,
            free: 0,
        },
    ];
    let name = |path: &str| tab_name(&Location::parse(path), &drives);
    assert_eq!(name(""), "This PC");
    assert_eq!(name("shell:RecycleBinFolder"), "Recycle Bin");
    assert_eq!(name("shell:recent"), "Recent");
    assert_eq!(name("shell:Gallery"), "Gallery");
    assert_eq!(name("C:\\Users\\me\\Documents"), "Documents");
    assert_eq!(name("C:\\"), "Local Disk (C:)");
    assert_eq!(name("D:\\"), "Data (D:)");
    assert_eq!(name("E:\\"), "E:\\", "a drive that isn't known is its path");
    assert_eq!(name("\\\\wsl.localhost\\Ubuntu"), "Ubuntu (WSL)");
    assert_eq!(
        drive_name(&Drive {
            path: "F:\\".into(),
            label: String::new(),
            kind: DriveKind::Cdrom,
            fs: String::new(),
            total: 0,
            free: 0
        }),
        "DVD Drive (F:)"
    );
    assert_eq!(
        drive_name(&Drive {
            path: "\\\\wsl.localhost\\X".into(),
            label: String::new(),
            kind: DriveKind::Wsl,
            fs: String::new(),
            total: 0,
            free: 0
        }),
        "Linux (WSL)"
    );
    // Bug: only This PC and the tabs had it in the interface's language, not the sidebar, the address bar or Ctrl+K.
    let in_german = glint_model::i18n::speaking(glint_model::i18n::Language::De, || name("C:\\"));
    assert_eq!(in_german, "Lokaler Datenträger (C:)");
    assert_eq!(TabId(7).to_string(), "tab7");
}

#[test]
fn the_partitions_of_a_usb_disk_are_ejected_as_one() {
    let drive = |letter: char, label: &str, kind| Drive {
        path: format!("{letter}:\\"),
        label: label.into(),
        kind,
        fs: "NTFS".into(),
        total: 0,
        free: 0,
    };
    let drives = [
        drive('C', "", DriveKind::Fixed),
        drive('E', "Photos", DriveKind::External(2)),
        drive('F', "", DriveKind::External(2)),
        drive('G', "Films", DriveKind::External(3)),
        drive('H', "", DriveKind::Removable),
        drive('I', "", DriveKind::Removable),
    ];
    let names = drives.each_ref().map(|drive| eject_name(drive, &drives));
    assert_eq!(names[1], "Photos (E:) and USB Drive (F:)");
    assert_eq!(names[2], "USB Drive (F:) and Photos (E:)");
    assert_eq!(names[3], "Films (G:)", "a disk of its own");
    assert_eq!(names[4], "USB Drive (H:)", "a stick goes alone");
}

#[gpui_kit::test]
fn start_runs_once_and_removing_a_share_sends_its_tabs_to_this_pc(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    standard_disk(&h.disk);
    h.disk
        .folder("\\\\nas\\films", vec![file("\\\\nas\\films", "movie.mkv", 5, 5)]);
    h.disk.set_known(vec![KnownFolder {
        id: KnownId::Home,
        name: "Home",
        path: "C:\\a".into(),
    }]);
    let task = h.explorer.update(cx, |e, cx| e.init_explorer(Vec::new(), cx));
    cx.foreground_executor().block_test(task);
    // A second start has nothing to do.
    let again = h.explorer.update(cx, |e, cx| e.init_explorer(Vec::new(), cx));
    cx.foreground_executor().block_test(again);
    let reads = h.disk.listed().len();
    assert!(h.go(cx, "\\\\nas\\films"));
    h.run(cx, |e, cx| e.leave_place("\\\\NAS\\Films", cx));
    assert_eq!(h.path(cx), "");
    assert!(h.disk.listed().len() > reads);
}

/// Reads the drives again, and finds those at `paths`.
fn plug_in(h: &Harness, cx: &mut TestAppContext, paths: &[&str]) {
    h.disk.set_drives(drives_at(paths));
    h.run(cx, |e, cx| e.refresh_drives(cx).detach());
}

fn drives_at(paths: &[&str]) -> Vec<Drive> {
    let drive = |path: &&str| Drive {
        path: (*path).to_string(),
        label: String::new(),
        kind: if path.starts_with("\\\\wsl") {
            DriveKind::Wsl
        } else {
            DriveKind::Removable
        },
        fs: "exFAT".into(),
        total: 100,
        free: 50,
    };
    paths.iter().map(drive).collect()
}

/// Bug: a tab went on showing the files of a USB stick that was pulled out.
#[gpui_kit::test]
fn a_tab_on_screen_leaves_a_drive_that_went_and_back_leads_to_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    standard_disk(&h.disk);
    h.disk.folder("E:\\", vec![folder("E:\\", "photos")]);
    h.disk.folder("E:\\photos", vec![]);
    plug_in(&h, cx, &["C:\\", "E:\\"]);
    assert!(h.go(cx, "E:\\photos"));
    h.run(cx, |e, cx| e.open_in_new_tab(Location::parse("E:\\"), cx));
    h.run(cx, Explorer::toggle_dual);
    assert!(h.go(cx, "C:\\a"));
    plug_in(&h, cx, &["C:\\"]);
    assert_eq!(h.tab_paths(cx, 0), ["", "E:\\"], "the tab out of sight stays");
    assert_eq!(h.tab_paths(cx, 1), ["C:\\a"]);
    plug_in(&h, cx, &["C:\\", "E:\\"]);
    h.run(cx, |e, cx| e.focus_pane(0, cx));
    h.run(cx, |e, cx| e.go_back(cx).detach());
    assert_eq!(h.path(cx), "E:\\photos");
}

/// A tab out of sight finds out when it is shown.
#[gpui_kit::test]
fn a_tab_behind_another_leaves_a_drive_that_went_and_back_leads_to_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    standard_disk(&h.disk);
    let stick = |there: bool| {
        if there {
            h.disk.folder("E:\\", vec![folder("E:\\", "photos")]);
            h.disk.folder("E:\\photos", vec![]);
        } else {
            h.disk.remove("E:\\");
            h.disk.remove("E:\\photos");
        }
    };
    stick(true);
    plug_in(&h, cx, &["C:\\", "E:\\"]);
    assert!(h.go(cx, "E:\\photos"));
    let behind = h.read(cx, Explorer::active_tab_id);
    h.run(cx, |e, cx| {
        e.new_tab(Some(Location::parse("C:\\a")), cx);
    });
    stick(false);
    plug_in(&h, cx, &["C:\\"]);
    h.run(cx, |e, cx| e.activate_tab(behind, cx));
    assert_eq!(h.path(cx), "");
    stick(true);
    plug_in(&h, cx, &["C:\\", "E:\\"]);
    h.run(cx, |e, cx| e.go_back(cx).detach());
    assert_eq!(h.path(cx), "E:\\photos");
}

/// Bug: a tab on a stick that wasn't plugged in when Glint started became Home, without a word.
#[gpui_kit::test]
fn tabs_on_a_drive_that_is_not_there_at_start_go_to_this_pc_and_back_leads_to_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    standard_disk(&h.disk);
    let session = Session {
        panes: vec![SessionPane {
            paths: ["E:\\photos", "E:\\films"].map(Location::from_path).to_vec(),
            ..Default::default()
        }],
        ..Default::default()
    };
    h.explorer.update(cx, |e, cx| {
        let app = glint_model::store::AppState {
            session: Some(session),
            ..Default::default()
        };
        e.set_memory(Memory::from_app_state(app), cx);
    });
    h.task(cx, |e, cx| e.init_explorer(Vec::new(), cx));
    let gone = |path: &str| Notice::NoLongerAvailable { path: path.into() };
    assert_eq!((h.path(cx).as_str(), h.notices()), ("", vec![gone("E:\\photos")]));
    // The one behind it, once it is shown.
    h.run(cx, |e, cx| e.select_tab(2, cx));
    assert_eq!(
        (h.path(cx).as_str(), h.notices()),
        ("", vec![gone("E:\\photos"), gone("E:\\films")])
    );
    h.disk
        .folder("E:\\", vec![folder("E:\\", "photos"), folder("E:\\", "films")]);
    for (tab, path) in [(1, "E:\\photos"), (2, "E:\\films")] {
        h.disk.folder(path, vec![]);
        h.run(cx, |e, cx| e.select_tab(tab, cx));
        h.run(cx, |e, cx| e.go_back(cx).detach());
        assert_eq!(h.path(cx), path);
    }
}

/// A tab that is on its way to another drive already goes on, and leaves only if it doesn't get there.
#[gpui_kit::test]
fn a_tab_on_its_way_off_a_drive_that_went_is_not_taken_to_this_pc(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    standard_disk(&h.disk);
    for (opens, ends_at) in [(true, "C:\\a"), (false, "")] {
        h.disk.folder("E:\\", vec![]);
        plug_in(&h, cx, &["C:\\", "E:\\"]);
        assert!(h.go(cx, "E:\\"));
        if !opens {
            h.disk.fail_listing("C:\\a", ListKind::Other, "The device is not ready");
        }
        let gate = h.disk.hold("C:\\a");
        h.run(cx, |e, cx| {
            e.navigate(Location::parse("C:\\a"), NavOptions::default(), cx);
        });
        h.disk.remove("E:\\");
        plug_in(&h, cx, &["C:\\"]);
        assert_eq!(h.path(cx), "E:\\");
        drop(gate);
        cx.run_until_parked();
        assert_eq!(h.path(cx), ends_at);
    }
}

#[gpui_kit::test]
fn a_tab_stays_when_no_drive_of_its_own_went(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    standard_disk(&h.disk);
    let linux = "\\\\wsl.localhost\\Ubuntu";
    h.disk.folder(linux, vec![]);
    plug_in(&h, cx, &["C:\\", linux]);
    assert!(h.go(cx, linux));
    h.events.borrow_mut().clear();
    // A stick comes. A Linux distribution isn't plugged in, and says nothing when it goes.
    plug_in(&h, cx, &["C:\\", "E:\\"]);
    assert_eq!(h.path(cx), linux);
    assert_eq!(h.read(cx, |e| e.drives().len()), 2);
    assert_eq!(h.events(), [ExplorerEvent::DrivesChanged]);
    // No drive at all: Windows couldn't tell.
    assert!(h.go(cx, "C:\\a"));
    plug_in(&h, cx, &[]);
    assert_eq!(h.path(cx), "C:\\a");
}

#[gpui_kit::test]
fn a_list_of_the_drives_that_was_held_up_doesnt_replace_a_newer_one(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    let stick = h.disk.hold_drives();
    h.run(cx, |e, cx| e.refresh_drives(cx).detach());
    cx.executor().advance_clock(Duration::from_millis(250));
    let without = h.disk.hold_drives();
    h.run(cx, |e, cx| e.refresh_drives(cx).detach());
    h.disk.set_drives(drives_at(&["C:\\"]));
    drop(without);
    cx.run_until_parked();
    h.disk.set_drives(drives_at(&["C:\\", "E:\\"]));
    drop(stick);
    cx.run_until_parked();
    assert_eq!(h.read(cx, |e| e.drives().len()), 1);
}

/// Bug: such a drive had no name until the drives were listed for another reason, and then the free space it had before.
#[gpui_kit::test]
fn a_drive_that_is_slow_to_answer_is_shown_as_it_says_once_it_has(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    let late = h.disk.late_drives();
    plug_in(&h, cx, &["C:\\", "E:\\"]);
    let answers = |cx: &mut TestAppContext, label: &str| {
        h.event_log().borrow_mut().clear();
        let mut stick = drives_at(&["E:\\"]).remove(0);
        stick.label = label.into();
        late.try_send(Late::Drive(stick)).unwrap();
        cx.run_until_parked();
        let names = |e: &Explorer| e.drives().iter().map(|drive| drive.label.clone()).collect::<Vec<_>>();
        (h.read(cx, names), h.events())
    };
    let named = vec![String::new(), "Photos".to_owned()];
    assert_eq!(
        answers(cx, "Photos"),
        (named.clone(), vec![ExplorerEvent::DrivesChanged])
    );
    assert_eq!(answers(cx, "Photos"), (named, vec![]), "it says nothing new");
    // It was taken out before it had answered.
    plug_in(&h, cx, &["C:\\"]);
    assert_eq!(answers(cx, "Photos"), (vec![String::new()], vec![]));
}

#[gpui_kit::test]
fn a_folder_read_ahead_can_be_peeked_at_and_stays_put_while_it_is_read_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    standard_disk(&h.disk);
    assert!(h.go(cx, "C:\\"));
    h.read(cx, |e| assert!(e.peeks().is_empty()));
    h.run(cx, |e, cx| e.prefetch_folder("C:\\a", cx));
    // What it holds, under the path its row has.
    let seen = |h: &Harness, cx: &TestAppContext| -> Vec<(String, usize)> {
        h.read(cx, |e| {
            e.peeks()
                .iter()
                .map(|(path, listed)| (path.text().into_owned(), listed.entries.len()))
                .collect()
        })
    };
    assert_eq!(seen(&h, cx), [("C:\\a".to_string(), 5)]);
    // The pointer comes back a while later and the folder is read again: what it held is said until the new
    // listing is in, so the row's words don't blink.
    h.run(cx, |e, _| e.age_prefetched(Duration::from_millis(2500)));
    let gate = h.disk.hold("C:\\a");
    h.run(cx, |e, cx| e.prefetch_folder("C:\\a", cx));
    assert_eq!(seen(&h, cx), [("C:\\a".to_string(), 5)], "still said while it is read");
    gate.close();
    cx.run_until_parked();
    assert_eq!(seen(&h, cx).len(), 1);
    // Opening it takes the listing: there is nothing left to peek at.
    assert!(h.go(cx, "C:\\a"));
    assert_eq!(seen(&h, cx), []);
}

#[gpui_kit::test]
fn a_big_folder_read_ahead_is_let_go_once_nothing_needs_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    standard_disk(&h.disk);
    let roots = ["a", "b", "c", "big"].map(|name| folder("C:\\", name));
    h.disk.folder("C:\\", roots.to_vec());
    let many = (0..=nav::PREFETCH_ENTRIES).map(|i| file("C:\\big", &format!("{i}.txt"), 1, 1));
    h.disk.folder("C:\\big", many.collect());
    assert!(h.go(cx, "C:\\"));
    let peeked = |h: &Harness, cx: &TestAppContext| -> Vec<String> {
        let mut folders: Vec<String> = h.read(cx, |e| {
            e.peeks().iter().map(|(path, _)| path.text().into_owned()).collect()
        });
        folders.sort();
        folders
    };
    let later = |h: &Harness, cx: &mut TestAppContext| h.run(cx, |e, _| e.age_prefetched(Duration::from_millis(2500)));
    // Still fresh, a click may open it with what was read: another folder read ahead leaves it alone.
    h.run(cx, |e, cx| e.prefetch_folder("C:\\big", cx));
    h.run(cx, |e, cx| e.prefetch_folder("C:\\a", cx));
    assert_eq!(peeked(&h, cx), ["C:\\a", "C:\\big"]);
    // A while later, with neither the pointer nor the keyboard on it, the next folder read ahead lets it go. The
    // small one stays.
    later(&h, cx);
    h.run(cx, |e, cx| e.prefetch_folder("C:\\b", cx));
    assert_eq!(peeked(&h, cx), ["C:\\a", "C:\\b"]);
    // The keyboard on it keeps it: its row says what is in it.
    h.run(cx, |e, cx| e.select_only(Some(Path::new("C:\\big")), cx));
    h.run(cx, |e, cx| e.prefetch_folder("C:\\big", cx));
    later(&h, cx);
    h.run(cx, |e, cx| e.prefetch_folder("C:\\a", cx));
    assert_eq!(peeked(&h, cx), ["C:\\a", "C:\\b", "C:\\big"]);
    // So does the pointer resting on it.
    h.run(cx, |e, cx| e.select_only(None, cx));
    h.run(cx, |e, cx| e.hover_folder(Path::new("C:\\big"), cx));
    later(&h, cx);
    h.run(cx, |e, cx| e.prefetch_folder("C:\\b", cx));
    assert_eq!(peeked(&h, cx), ["C:\\a", "C:\\b", "C:\\big"]);
    // The pointer leaves and the tab goes elsewhere: nothing needs it any more.
    h.run(cx, |e, _| e.leave_folder());
    later(&h, cx);
    assert!(h.go(cx, "C:\\c"));
    assert_eq!(peeked(&h, cx), ["C:\\a", "C:\\b"]);
}

#[gpui_kit::test]
fn the_prefetch_generation_moves_only_when_the_peeks_may_have_changed(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    standard_disk(&h.disk);
    assert!(h.go(cx, "C:\\"));
    let generation = |h: &Harness, cx: &TestAppContext| h.read(cx, Explorer::prefetch_generation);
    let start = generation(&h, cx);
    // Looking at the peeks, and looking again, changes nothing.
    h.read(cx, |e| drop(e.peeks()));
    h.read(cx, |e| drop(e.peeks()));
    assert_eq!(generation(&h, cx), start);
    // A folder read ahead, and its listing coming in, are changes.
    h.run(cx, |e, cx| e.prefetch_folder("C:\\a", cx));
    let read = generation(&h, cx);
    assert_ne!(read, start);
    // Nothing happens, nothing moves.
    cx.run_until_parked();
    assert_eq!(generation(&h, cx), read);
    // Opening the folder takes its listing away: another change.
    assert!(h.go(cx, "C:\\a"));
    assert_ne!(generation(&h, cx), read);
}

#[gpui_kit::test]
fn selecting_what_is_already_selected_tells_nobody(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    standard_disk(&h.disk);
    assert!(h.go(cx, "C:\\a"));
    h.run(cx, |e, cx| e.select_only(Some(Path::new("C:\\a\\notes.md")), cx));
    let told = h.events.borrow().len();
    // The second press of a double-click: the same item, the same focus and anchor.
    h.run(cx, |e, cx| e.select_only(Some(Path::new("C:\\a\\notes.md")), cx));
    assert_eq!(h.events.borrow().len(), told, "nothing changed, so nothing was told");
    // Another item is a change; so is nothing selected.
    h.run(cx, |e, cx| e.select_only(Some(Path::new("C:\\a\\file2.txt")), cx));
    let after = h.events.borrow().len();
    assert!(after > told);
    h.run(cx, |e, cx| e.select_only(None, cx));
    assert!(h.events.borrow().len() > after);
}

#[gpui_kit::test]
fn a_folder_says_it_is_loading_only_when_it_takes_a_moment(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    standard_disk(&h.disk);
    assert!(h.go(cx, "C:\\"));
    h.events.borrow_mut().clear();
    let gate = h.disk.hold("C:\\a");
    let opening = h.explorer.update(cx, |e, cx| {
        e.navigate_task(Location::from_path("C:\\a"), NavOptions::default(), cx)
    });
    cx.run_until_parked();
    // Nothing is said at once: a folder read in a few milliseconds is drawn without a frame that says "loading".
    assert!(h.events.borrow().is_empty(), "{:?}", h.events.borrow());
    h.read(cx, |e| {
        assert!(e.active_tab().expect("a tab").loading, "the tab itself knows");
    });
    // This one takes its time: the views are told, once.
    cx.executor().advance_clock(Duration::from_millis(60));
    cx.run_until_parked();
    let tab = h.read(cx, Explorer::active_tab_id);
    assert_eq!(*h.events.borrow(), [ExplorerEvent::TabChanged(tab)]);
    gate.close();
    assert!(cx.foreground_executor().block_test(opening));
    // One that arrives before the moment is up is never said to be loading.
    h.events.borrow_mut().clear();
    assert!(h.go(cx, "C:\\b"));
    cx.executor().advance_clock(Duration::from_millis(60));
    cx.run_until_parked();
    let loading_said = h
        .events
        .borrow()
        .iter()
        .filter(|event| matches!(event, ExplorerEvent::TabChanged(_)))
        .count();
    assert_eq!(loading_said, 1, "only the one that says the folder is open");
}

#[gpui_kit::test]
fn a_big_folders_kind_is_read_from_a_sample_of_it(cx: &mut TestAppContext) {
    use glint_model::columns::FolderKind;
    let _guard = testing::lock();
    let h = harness(cx);
    // Thirty thousand photos with a text file every tenth item: mostly pictures, whichever of them are looked at.
    let entries: Vec<_> = (0..30_000)
        .map(|i| {
            if i % 10 == 0 {
                file("C:\\shots", &format!("note{i}.txt"), 1, 1)
            } else {
                file("C:\\shots", &format!("img{i}.jpg"), 1, 1)
            }
        })
        .collect();
    h.disk.folder("C:\\shots", entries);
    assert!(h.go(cx, "C:\\shots"));
    h.read(cx, |e| {
        assert_eq!(e.active_tab().expect("a tab").kind, FolderKind::Pictures);
    });
}

#[gpui_kit::test]
fn a_big_listing_is_let_go_of_a_moment_later_and_a_small_one_at_once(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let small: Arc<[glint_model::entries::FileEntry]> = Arc::from(vec![file("C:\\x", "a.txt", 1, 1)]);
    let big: Arc<[glint_model::entries::FileEntry]> = Arc::from(
        (0..5000)
            .map(|i| file("C:\\x", &format!("f{i}.txt"), 1, 1))
            .collect::<Vec<_>>(),
    );
    cx.update(|cx| {
        let_go(Some(small.clone()), cx);
        let_go(Some(big.clone()), cx);
        let_go(None, cx);
    });
    assert_eq!(Arc::strong_count(&small), 1, "a small one is simply dropped");
    assert_eq!(
        Arc::strong_count(&big),
        2,
        "a big one is held for a background thread to free"
    );
    cx.executor().advance_clock(Duration::from_millis(600));
    cx.run_until_parked();
    assert_eq!(Arc::strong_count(&big), 1);
}

#[gpui_kit::test]
fn what_fits_a_query_is_selected_alone_or_beside_the_rest(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    let now = 100 * 86_400_000;
    let entries = vec![
        folder("C:\\a", "sub"),
        file("C:\\a", "a.pdf", 1, now - 1000),
        file("C:\\a", "b.txt", 1, now),
        file("C:\\a", "old.pdf", 1, 0),
    ];
    h.disk.folder("C:\\a", entries);
    assert!(h.go(cx, "C:\\a"));
    h.run(cx, |e, cx| e.select_only(Some(Path::new("C:\\a\\b.txt")), cx));
    h.run(cx, |e, cx| e.select_matching("*.pdf", now, true, cx));
    assert_eq!(h.selected(cx), ["b.txt", "a.pdf", "old.pdf"]);
    h.run(cx, |e, cx| e.select_matching("ext:pdf dm:7d", now, false, cx));
    assert_eq!(h.selected(cx), ["a.pdf"]);
    h.run(cx, |e, cx| e.select_matching("*.pdf", now, false, cx));
    h.read(cx, |e| {
        let selection = &e.active_tab().expect("a tab").selection;
        assert_eq!(selection.focus(), Some(Path::new("C:\\a\\a.pdf")));
    });
    // What the files or their marks would have to be read for changes nothing.
    for query in ["width:>1", "label:red", "!tag:x", "nothing"] {
        h.run(cx, |e, cx| e.select_matching(query, now, false, cx));
        assert_eq!(h.selected(cx).len(), 2, "{query}");
    }
}
