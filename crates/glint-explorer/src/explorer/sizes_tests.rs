//! Headless tests of the folder sizes: Folder sizes and Stop, the sizes the index gives as a folder opens, an
//! archive's own sizes, sorting and grouping by them, and closing a tab. They run on the fake disk behind the same
//! `Source` the app uses for glint-core, with an Arabic folder name where a name is shown.

use super::actions_tests::{Harness, harness};
use super::fake::*;
use super::*;
use crate::testing;
use glint_core::sizes::SizesOnDisk;
use glint_model::columns::ColumnId;
use glint_model::entries::{Sort, SortKey};
use glint_model::groups::GroupBy;
use glint_model::location::Location;
use gpui_kit::TestAppContext;
use std::time::Duration;

impl Harness {
    fn sizes_events(&self) -> usize {
        self.events()
            .iter()
            .filter(|e| matches!(e, ExplorerEvent::SizesChanged { .. }))
            .count()
    }
}

#[gpui_kit::test]
fn folder_sizes_measures_each_subfolder_and_the_total(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, "C:\\a"));
    assert!(h.read(cx, |e| e.size_run(&Location::parse("C:\\a")).is_none()
        && !e.is_sizing()));
    h.run(cx, Explorer::calc_sizes);

    assert_eq!(
        h.disk.size_calls(),
        [SizeCall {
            path: "C:\\a".into(),
            lane: "tab1".into(),
            index_only: false
        }]
    );
    h.read(cx, |e| {
        let run = e
            .size_run(&Location::parse("c:\\A\\"))
            .expect("sized, whatever the case or the separator");
        assert!(!run.running);
        assert_eq!(run.engine, "pdu");
        assert_eq!(run.total, 150 + 5000 + 7 + 10 + 20 + 30 + 40);
        assert_eq!(run.size_of("sub"), Some(150), "a folder's folders are counted");
        assert_eq!(e.folder_size(&Location::parse("C:\\a"), "big"), Some(5000));
        assert_eq!(e.folder_size(&Location::parse("C:\\a"), "تقارير"), Some(7));
        assert_eq!(
            e.folder_size(&Location::parse("C:\\a"), "one.txt"),
            None,
            "only folders have a measured size"
        );
        assert!(!e.is_sizing());
        let line = run.sized().expect("done");
        assert_eq!((line.engine, line.total), ("pdu", 5257));
    });
    assert!(h.sizes_events() >= 2, "started and done were both told");
    assert_eq!(h.said(), []);
}

#[gpui_kit::test]
fn a_slow_measuring_shows_as_running_and_stop_ends_it_leaving_nothing_said(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, "C:\\a"));
    let gate = h.disk.hold_sizes();
    h.run(cx, Explorer::calc_sizes);
    h.read(cx, |e| {
        assert!(e.is_sizing(), "the command bar says Stop");
        let run = e
            .size_run(&Location::parse("C:\\a"))
            .expect("a run is on file while it runs");
        assert!(run.running && run.sizes.is_empty() && run.sized().is_none());
    });

    h.run(cx, |e, _| e.stop_sizes());
    assert_eq!(h.disk.sizes_stopped(), ["tab1"]);
    gate.close();
    cx.run_until_parked();
    h.read(cx, |e| {
        assert!(
            e.size_run(&Location::parse("C:\\a")).is_none(),
            "nothing was there before, so nothing is"
        );
        assert!(!e.is_sizing());
    });
    assert!(h.said().is_empty(), "stopping is not a failure");
}

#[gpui_kit::test]
fn a_stopped_remeasuring_keeps_the_sizes_it_had_and_a_failure_says_why(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, "C:\\a"));
    h.run(cx, Explorer::calc_sizes);
    let version = h.read(cx, |e| e.size_run(&Location::parse("C:\\a")).map(|r| r.version));

    h.disk.fail_action("sizes", "pdu isn't there");
    h.run(cx, Explorer::calc_sizes);
    h.read(cx, |e| {
        let run = e.size_run(&Location::parse("C:\\a")).expect("the earlier sizes stay");
        assert!(!run.running);
        assert_eq!(run.size_of("big"), Some(5000));
        assert_eq!(Some(run.version), version, "the sizes are the same ones");
    });
    assert_eq!(
        h.said(),
        [ActionNotice::Failed {
            what: ActionFailure::FolderSizes,
            message: "pdu isn't there".into()
        }]
    );
}

#[gpui_kit::test]
fn a_folder_has_no_sizes_where_it_is_not_a_folder_on_disk(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    h.run(cx, Explorer::calc_sizes);
    assert!(h.disk.size_calls().is_empty(), "This PC has no subfolders to measure");
    assert!(h.go(cx, glint_model::paths::RECYCLE_BIN));
    h.run(cx, Explorer::calc_sizes);
    assert_eq!(h.disk.size_calls(), []);
}

#[gpui_kit::test]
fn a_folder_the_index_has_shows_its_sizes_as_it_opens_and_after_each_refresh(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    h.disk.set_indexed("C:\\a");
    // The index is not known to be ready: nothing is asked.
    assert!(h.go(cx, "C:\\a"));
    assert_eq!(h.disk.size_calls(), []);

    h.run(cx, |e, cx| {
        e.set_search_index(
            Some(SearchIndex {
                on: true,
                ready: vec!["C:".into()],
                ..Default::default()
            }),
            cx,
        );
    });
    // The drive just became ready: the folder on screen shows its sizes at once, from the index alone.
    assert_eq!(
        h.disk.size_calls(),
        [SizeCall {
            path: "C:\\a".into(),
            lane: "tab1".into(),
            index_only: true
        }]
    );
    h.read(cx, |e| {
        let run = e.size_run(&Location::parse("C:\\a")).expect("sized");
        assert_eq!((run.engine.as_str(), run.running), ("index", false));
    });

    // Another folder on the drive: sized as it opens, and again after a refresh.
    h.disk.set_indexed("C:\\b");
    assert!(h.go(cx, "C:\\b"));
    h.task(cx, |e, cx| e.reload(None, cx));
    let asked: Vec<String> = h.disk.size_calls().into_iter().map(|c| c.path).collect();
    assert_eq!(asked, ["C:\\a", "C:\\b", "C:\\b"]);
    assert_eq!(h.said(), []);
}

#[gpui_kit::test]
fn an_index_that_cannot_answer_is_not_a_failure_and_shows_nothing(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    let index = |outdated| SearchIndex {
        on: true,
        outdated,
        ready: vec!["C:".into()],
        ..Default::default()
    };
    h.run(cx, |e, cx| e.set_search_index(Some(index(true)), cx));
    // The drive is ready but the index has no such folder (not marked on the fake).
    assert!(h.go(cx, "C:\\a"));
    let state = |h: &Harness, cx: &TestAppContext| {
        let is_sized = h.read(cx, |e| e.size_run(&Location::parse("C:\\a")).is_some());
        (h.disk.size_calls().len(), is_sized)
    };
    assert_eq!(state(&h, cx), (1, false));
    assert_eq!(h.said(), []);
    // The service was just being replaced by a newer one, which has it. Nothing is asked while the state is the same.
    h.disk.set_indexed("C:\\a");
    h.run(cx, |e, cx| e.set_search_index(Some(index(true)), cx));
    assert_eq!(state(&h, cx), (1, false));
    h.run(cx, |e, cx| e.set_search_index(Some(index(false)), cx));
    assert_eq!(state(&h, cx), (2, true));
}

#[gpui_kit::test]
fn a_folder_in_an_archive_has_its_sizes_from_the_listing(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    let outer = "C:\\a\\أرشيف.zip";
    let mut docs = folder(outer, "docs");
    docs.size = 900;
    h.disk
        .archive_folder(outer, outer, vec![docs, file(outer, "inner.txt", 100, 1)]);
    assert!(h.go(cx, outer));
    h.read(cx, |e| {
        let run = e.size_run(&Location::parse(outer)).expect("made from the listing");
        assert_eq!(
            (run.engine.as_str(), run.total, run.running, run.elapsed),
            ("zip", 1000, false, 0.0)
        );
        assert_eq!(e.folder_size(&Location::parse(outer), "docs"), Some(900));
    });
    assert!(h.disk.size_calls().is_empty(), "nothing is measured for it");
}

#[gpui_kit::test]
fn sorting_by_size_orders_folders_by_what_was_measured_and_unmeasured_ones_come_first(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, "C:\\a"));
    h.run(cx, |e, cx| {
        e.set_sort(
            Sort {
                key: SortKey::Size,
                desc: false,
            },
            cx,
        );
    });
    // Nothing measured: every folder is alike and keeps the engine's name order.
    assert_eq!(h.names(cx)[..3], ["big", "sub", "تقارير"]);
    h.run(cx, Explorer::calc_sizes);
    assert_eq!(
        h.names(cx),
        ["تقارير", "sub", "big", "one.txt", "تقرير.pdf", "pic.jpg", "أرشيف.zip"],
        "folders by their measured size (7, 150, 5000), then files by theirs"
    );
    h.run(cx, |e, cx| {
        e.set_sort(
            Sort {
                key: SortKey::Size,
                desc: true,
            },
            cx,
        );
    });
    assert_eq!(h.names(cx)[..3], ["big", "sub", "تقارير"]);
}

#[gpui_kit::test]
fn grouping_by_size_puts_a_measured_folder_in_its_size_group(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, "C:\\a"));
    h.disk.set_measured(
        "C:\\a",
        Measured {
            total: 200 << 20,
            sizes: vec![("big".into(), 200 << 20), ("sub".into(), 10), ("تقارير".into(), 0)],
            on_disk: None,
            elapsed: 3.0,
            engine: "pdu".into(),
        },
    );
    h.run(cx, |e, cx| e.set_group(GroupBy::Size, cx));
    let headers = |h: &Harness, cx: &TestAppContext| -> Vec<String> {
        h.read(cx, |e| {
            e.active_tab()
                .and_then(|t| {
                    t.rows
                        .groups()
                        .map(|g| g.headers.iter().map(|x| x.label.clone()).collect())
                })
                .unwrap_or_default()
        })
    };
    assert!(
        headers(&h, cx).contains(&"Folders".to_string()),
        "unmeasured folders are plain folders"
    );
    h.run(cx, Explorer::calc_sizes);
    let after = headers(&h, cx);
    assert!(after.iter().any(|l| l.starts_with("Large")), "{after:?}");
    assert!(
        after.contains(&"Empty".to_string()),
        "{after:?}: the Arabic folder measured 0 bytes"
    );
}

#[gpui_kit::test]
fn closing_a_tab_stops_what_it_was_measuring(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, "C:\\a"));
    h.run(cx, |e, cx| e.new_tab(Some(Location::parse("C:\\b")), cx));
    let second = h.read(cx, Explorer::active_tab_id);
    assert!(h.go(cx, "C:\\a"));
    let _gate = h.disk.hold_sizes();
    h.run(cx, Explorer::calc_sizes);
    assert_eq!(h.disk.size_calls()[0].lane, second.to_string());
    h.run(cx, |e, cx| e.close_tab(None, cx));
    assert_eq!(h.disk.sizes_stopped(), [second.to_string()]);
}

#[gpui_kit::test]
fn leaving_a_folder_stops_its_measuring_once_no_tab_shows_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, "C:\\a"));
    let first = h.read(cx, Explorer::active_tab_id);
    h.run(cx, |e, cx| e.new_tab(Some(Location::parse("C:\\a")), cx));
    let second = h.read(cx, Explorer::active_tab_id);
    let _gate = h.disk.hold_sizes();
    h.run(cx, Explorer::calc_sizes);
    assert!(h.go(cx, "C:\\b"));
    assert!(h.disk.sizes_stopped().is_empty(), "the first tab shows them too");
    h.run(cx, |e, cx| e.activate_tab(first, cx));
    assert!(h.go(cx, "C:\\b"));
    assert_eq!(h.disk.sizes_stopped(), [second.to_string()]);
}

#[gpui_kit::test]
fn an_older_size_run_does_not_overwrite_the_sizes_a_newer_listing_made(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    let outer = "C:\\a\\أرشيف.zip";
    h.disk
        .archive_folder(outer, outer, vec![folder(outer, "sub"), file(outer, "in.txt", 7, 1)]);
    assert!(h.go(cx, outer));
    let gate = h.disk.hold_sizes();
    h.run(cx, Explorer::calc_sizes);
    // The folder is read again while the measuring is held: its archive listing has every size.
    assert!(h.go(cx, outer));
    gate.close();
    cx.executor().advance_clock(Duration::from_millis(10));
    cx.run_until_parked();
    h.read(cx, |e| {
        let run = e.size_run(&Location::parse(outer)).expect("a run is on file");
        assert_eq!(run.engine, "zip", "the archive's sizes stand");
    });
}

#[gpui_kit::test]
fn a_run_that_was_replaced_by_a_newer_one_does_not_undo_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, "C:\\a"));
    let gate = h.disk.hold_sizes();
    h.run(cx, Explorer::calc_sizes);
    // Core ends the first run when a second starts in the same tab: the first comes back cancelled.
    h.run(cx, Explorer::calc_sizes);
    h.run(cx, |e, _| e.stop_sizes());
    gate.close();
    cx.executor().advance_clock(Duration::from_millis(10));
    cx.run_until_parked();
    h.read(cx, |e| assert!(!e.is_sizing()));
    assert_eq!(h.said(), []);
}

/// What measuring `C:\a` gives while Settings wants to know what is taken up on the disk.
/// A share with a folder of 700 bytes and one in that.
const SHARE: &str = r"\\nas\media";
const FILMS: &str = r"\\nas\media\films";

/// [`harness`] with that share, and with a folder on a network drive.
fn on_the_network(cx: &mut TestAppContext) -> Harness {
    let h = harness(cx);
    h.disk
        .folder(SHARE, vec![folder(SHARE, "films"), file(SHARE, "list.txt", 5, 1)]);
    h.disk
        .folder(FILMS, vec![folder(FILMS, "old"), file(FILMS, "new.mkv", 500, 1)]);
    let old = format!(r"{FILMS}\old");
    h.disk.folder(&old, vec![file(&old, "first.mkv", 200, 1)]);
    h.disk.folder(r"Z:\", vec![folder(r"Z:\", "songs")]);
    h.disk.folder(r"Z:\songs", vec![file(r"Z:\songs", "a.mp3", 90, 1)]);
    h
}

fn want_network_sizes(cx: &mut TestAppContext, on: bool) {
    cx.update(|cx| crate::state::update(cx, |settings| settings.list.network_sizes = on));
    cx.run_until_parked();
}

impl Harness {
    /// The folders measured so far, in order.
    fn measured(&self) -> Vec<String> {
        let calls = self.disk.size_calls();
        assert!(calls.iter().all(|call| !call.index_only), "{calls:?}");
        calls.into_iter().map(|call| call.path).collect()
    }

    /// F5.
    fn refresh(&self, cx: &mut TestAppContext) {
        self.run(cx, |e, cx| match e.refresh(cx) {
            Refresh::Folder(task) => task.detach(),
            Refresh::Search { .. } => panic!("it is a folder"),
        });
    }

    fn size_in(&self, cx: &mut TestAppContext, folder: &str, name: &str) -> Option<u64> {
        self.read(cx, |e| e.folder_size(&Location::parse(folder), name))
    }
}

/// [#211](https://github.com/shadijhade/glint/issues/211)
#[gpui_kit::test]
fn folders_on_other_computers_are_measured_as_they_open_once_settings_want_that(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = on_the_network(cx);
    assert!(h.go(cx, SHARE));
    assert_eq!(h.disk.size_calls(), []);
    // What is on screen is measured at once.
    want_network_sizes(cx, true);
    assert_eq!(h.measured(), [SHARE]);
    assert_eq!(h.size_in(cx, SHARE, "films"), Some(700));
    // A change in the folder, and somebody back at the window, measure nothing again. F5 does.
    h.run(cx, |e, cx| e.reload_folder(SHARE, cx));
    h.run(cx, Explorer::look_again);
    assert_eq!(h.measured(), [SHARE]);
    h.refresh(cx);
    assert_eq!(h.measured(), [SHARE, SHARE]);
    // So does opening another folder there, and coming back.
    assert!(h.go(cx, FILMS));
    assert_eq!(h.size_in(cx, FILMS, "old"), Some(200));
    assert!(h.go(cx, SHARE));
    assert_eq!(h.measured(), [SHARE, SHARE, FILMS, SHARE]);
    // This PC's own folders are left to the index, and a server has shares and no folders.
    h.disk.folder(r"\\nas", vec![folder(r"\\nas", "media")]);
    assert!(h.go(cx, "C:\\a") && h.go(cx, r"\\nas"));
    // Nor is there anything to measure where files alone are.
    assert!(h.go(cx, &format!(r"{FILMS}\old")));
    assert_eq!(h.measured().len(), 4);
    assert_eq!(h.said(), []);
}

#[gpui_kit::test]
fn a_network_drive_is_on_another_computer_once_windows_has_said_so(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = on_the_network(cx);
    want_network_sizes(cx, true);
    // At the start a folder can be there before the drives are.
    assert!(h.go(cx, r"z:\"));
    assert_eq!(h.disk.size_calls(), []);
    let drive = |path: &str, kind| Drive {
        path: path.into(),
        label: String::new(),
        kind,
        fs: "NTFS".into(),
        total: 100,
        free: 50,
    };
    h.disk
        .set_drives(vec![drive("C:\\", DriveKind::Fixed), drive("Z:\\", DriveKind::Network)]);
    h.run(cx, |e, cx| e.refresh_drives(cx).detach());
    assert_eq!(h.size_in(cx, "Z:\\", "songs"), Some(90));
    assert!(h.go(cx, "C:\\a"));
    assert_eq!(h.measured().len(), 1);
}

#[gpui_kit::test]
fn stop_holds_until_the_folder_on_the_network_is_opened_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = on_the_network(cx);
    want_network_sizes(cx, true);
    let gate = h.disk.hold_sizes();
    assert!(h.go(cx, SHARE));
    assert!(h.read(cx, Explorer::is_sizing), "the command bar says Stop");
    h.run(cx, |e, _| e.stop_sizes());
    assert_eq!(h.disk.sizes_stopped().len(), 1);
    gate.close();
    cx.run_until_parked();
    assert!(!h.read(cx, Explorer::is_sizing));
    h.run(cx, |e, cx| e.reload_folder(SHARE, cx));
    h.run(cx, Explorer::look_again);
    assert_eq!(h.measured(), [SHARE]);
    assert!(h.go(cx, "C:\\b") && h.go(cx, SHARE));
    assert_eq!(h.measured(), [SHARE, SHARE]);
    assert_eq!(h.size_in(cx, SHARE, "films"), Some(700));
}

/// The window was put away, which stops all measuring, and is back.
#[gpui_kit::test]
fn a_folder_on_the_network_is_measured_when_the_window_is_back(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = on_the_network(cx);
    want_network_sizes(cx, true);
    let gate = h.disk.hold_sizes();
    assert!(h.go(cx, SHARE));
    h.run(cx, |e, _| e.stop_all_sizes());
    gate.close();
    cx.run_until_parked();
    assert_eq!(h.size_in(cx, SHARE, "films"), None);
    h.run(cx, Explorer::look_again);
    assert_eq!(h.size_in(cx, SHARE, "films"), Some(700));
}

/// Nobody asked for it: that it failed isn't said, and it isn't tried again and again.
#[gpui_kit::test]
fn a_folder_on_the_network_that_cannot_be_measured_is_left_without_a_word(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = on_the_network(cx);
    want_network_sizes(cx, true);
    h.disk.fail_action("sizes", "the server is gone");
    assert!(h.go(cx, SHARE));
    h.run(cx, Explorer::look_again);
    assert_eq!((h.measured().len(), h.said()), (1, vec![]));
    assert!(!h.read(cx, Explorer::is_sizing));
    // Whoever asks is told.
    h.disk.fail_action("sizes", "the server is gone");
    h.run(cx, Explorer::calc_sizes);
    assert_eq!(h.said().len(), 1);
}

#[gpui_kit::test]
fn what_is_measured_on_the_network_stops_once_settings_no_longer_want_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = on_the_network(cx);
    want_network_sizes(cx, true);
    let _gate = h.disk.hold_sizes();
    assert!(h.go(cx, SHARE));
    want_network_sizes(cx, false);
    assert_eq!(h.disk.sizes_stopped().len(), 1);
    assert!(h.go(cx, FILMS));
    assert_eq!(h.measured(), [SHARE]);
}

/// Two panes with one folder: it is measured once, and both show it.
#[gpui_kit::test]
fn a_folder_on_the_network_that_is_measured_already_is_not_measured_twice(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = on_the_network(cx);
    want_network_sizes(cx, true);
    let gate = h.disk.hold_sizes();
    assert!(h.go(cx, SHARE));
    h.run(cx, |e, cx| e.new_tab(Some(Location::parse(SHARE)), cx));
    h.refresh(cx);
    assert_eq!(h.measured(), [SHARE]);
    gate.close();
    cx.run_until_parked();
    assert_eq!(h.size_in(cx, SHARE, "films"), Some(700));
}

fn measured_on_disk(engine: &str, on_disk: SizesOnDisk) -> Measured {
    Measured {
        total: 300,
        sizes: vec![("big".into(), 200), ("sub".into(), 90), ("تقارير".into(), 10)],
        on_disk: Some(on_disk),
        elapsed: 1.0,
        engine: engine.into(),
    }
}

/// As the core says it: in the order of the sizes.
fn known_on_disk() -> SizesOnDisk {
    SizesOnDisk::Known {
        total: 9000,
        sizes: vec![16, 8192, 512],
    }
}

fn want_on_disk(cx: &mut TestAppContext, on: bool) {
    cx.update(|cx| crate::state::update(cx, |settings| settings.list.on_disk = on));
    cx.run_until_parked();
}

const LARGEST_ON_DISK: Sort = Sort {
    key: SortKey::OnDisk,
    desc: true,
};

#[gpui_kit::test]
fn folders_sort_by_what_they_take_up_on_the_disk_once_that_is_measured(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    want_on_disk(cx, true);
    let here = Location::parse("C:\\a");
    assert!(h.go(cx, "C:\\a"));
    h.disk.set_measured("C:\\a", measured_on_disk("Glint", known_on_disk()));
    h.run(cx, |e, cx| e.set_sort(LARGEST_ON_DISK, cx));
    assert_eq!(
        h.names(cx)[..3],
        ["big", "sub", "تقارير"],
        "the engine's order until then"
    );
    h.run(cx, Explorer::calc_sizes);
    assert_eq!(h.names(cx)[..3], ["sub", "تقارير", "big"]);
    h.read(cx, |e| {
        let on_disk = |name| e.folder_on_disk(&here, name);
        assert_eq!(
            (on_disk("big"), on_disk("sub"), on_disk("one.txt")),
            (Some(16), Some(8192), None)
        );
        assert_eq!(e.folder_size(&here, "big"), Some(200));
    });
    // An index service from before it says the sizes alone: what was measured of the disk stays.
    h.disk.set_measured(
        "C:\\a",
        Measured {
            on_disk: None,
            ..measured_on_disk("index", SizesOnDisk::Reading)
        },
    );
    h.run(cx, Explorer::calc_sizes);
    h.read(cx, |e| assert_eq!(e.folder_on_disk(&here, "sub"), Some(8192)));
}

#[gpui_kit::test]
fn the_index_is_asked_again_until_it_knows_what_is_taken_up_on_the_disk(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    want_on_disk(cx, true);
    let here = Location::parse("C:\\a");
    for indexed in ["C:\\a", "C:\\b"] {
        h.disk.set_indexed(indexed);
    }
    h.disk
        .set_measured("C:\\a", measured_on_disk("index", SizesOnDisk::Reading));
    h.run(cx, |e, cx| {
        let ready = SearchIndex {
            on: true,
            ready: vec!["C:".into()],
            ..Default::default()
        };
        e.set_search_index(Some(ready), cx);
    });
    assert!(h.go(cx, "C:\\a"));
    let later = |cx: &mut TestAppContext| {
        cx.executor().advance_clock(Duration::from_secs(1));
        cx.run_until_parked();
    };
    let state = |h: &Harness, cx: &TestAppContext| {
        h.read(cx, |e| {
            let run = e.size_run(&here).expect("the sizes are there at once");
            (run.version, run.reads_the_disk(), run.on_disk_of("sub"))
        })
    };
    let (first, reads, on_disk) = state(&h, cx);
    assert_eq!((h.disk.size_calls().len(), reads, on_disk), (1, true, None));
    later(cx);
    assert_eq!(h.disk.size_calls().len(), 2);
    assert_eq!(state(&h, cx), (first, true, None), "nothing new to draw");
    h.disk.set_measured("C:\\a", measured_on_disk("index", known_on_disk()));
    later(cx);
    let (known, reads, on_disk) = state(&h, cx);
    assert!(known > first && !reads);
    assert_eq!(on_disk, Some(8192));
    later(cx);
    assert_eq!(h.disk.size_calls().len(), 3, "it knows");
    assert!(h.disk.size_calls().iter().all(|call| call.index_only));

    // The service began anew: what was known stays until it knows again, and nobody asks for a folder that was left.
    h.disk
        .set_measured("C:\\a", measured_on_disk("index", SizesOnDisk::Reading));
    h.task(cx, |e, cx| e.reload(None, cx));
    let (_, reads, on_disk) = state(&h, cx);
    assert_eq!((reads, on_disk), (false, Some(8192)));
    assert!(h.go(cx, "C:\\b"));
    let asked = h.disk.size_calls().len();
    later(cx);
    assert_eq!(h.disk.size_calls().len(), asked);
}

#[gpui_kit::test]
fn the_size_on_disk_is_a_column_and_a_sort_only_while_settings_wants_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, "C:\\a"));
    assert_eq!(h.disk.on_disk_wanted(), [false], "told at the start");
    let shown = |h: &Harness, cx: &TestAppContext| {
        h.read(cx, |e| {
            let tab = e.active_tab().expect("a tab");
            (tab.columns.contains(&ColumnId::OnDisk), tab.sort.key)
        })
    };
    assert_eq!(shown(&h, cx), (false, SortKey::Name));
    let before = h.listed("C:\\a");
    want_on_disk(cx, true);
    assert_eq!(h.disk.on_disk_wanted(), [false, true]);
    assert_eq!(h.listed("C:\\a"), before + 1, "the folder is read again, with it");
    h.run(cx, |e, cx| e.set_sort(LARGEST_ON_DISK, cx));
    assert_eq!(shown(&h, cx), (true, SortKey::OnDisk));
    // Another folder has it beside its size as well, and the Recycle Bin, whose items say nothing of it, doesn't.
    assert!(h.go(cx, "C:\\b"));
    assert_eq!(shown(&h, cx), (true, SortKey::Name));
    assert!(h.go(cx, glint_model::paths::RECYCLE_BIN));
    assert!(!shown(&h, cx).0);
    // It can be left out of one folder.
    assert!(h.go(cx, "C:\\b"));
    h.run(cx, |e, cx| e.set_columns(vec![ColumnId::Modified, ColumnId::Size], cx));
    assert!(!shown(&h, cx).0);
    assert!(h.go(cx, "C:\\a"));
    want_on_disk(cx, false);
    assert_eq!(h.disk.on_disk_wanted(), [false, true, false]);
    assert_eq!(
        shown(&h, cx),
        (false, SortKey::Size),
        "its order stays as near as it can"
    );
    want_on_disk(cx, true);
    assert_eq!(shown(&h, cx), (true, SortKey::OnDisk));
    // One set of columns for every folder has it only where it was chosen, which the switch in Settings does.
    cx.update(|cx| crate::state::update(cx, |settings| settings.folder.per_folder_views = false));
    cx.run_until_parked();
    assert!(!shown(&h, cx).0);
    h.run(cx, |e, cx| e.set_columns(vec![ColumnId::Size, ColumnId::OnDisk], cx));
    assert!(shown(&h, cx).0);
    // While it can't show, a change to the columns that do leaves it chosen.
    want_on_disk(cx, false);
    h.run(cx, |e, cx| {
        e.set_columns(vec![ColumnId::Size, ColumnId::Modified], cx);
    });
    assert!(!shown(&h, cx).0);
    want_on_disk(cx, true);
    let columns = |cx: &TestAppContext| h.read(cx, |e| e.active_tab().expect("a tab").columns.clone());
    assert_eq!(columns(cx), [ColumnId::Size, ColumnId::OnDisk, ColumnId::Modified]);
    // It comes back where it was put, which needn't be beside the size.
    let moved = [ColumnId::OnDisk, ColumnId::Modified, ColumnId::Size];
    h.run(cx, |e, cx| e.set_columns(moved.to_vec(), cx));
    want_on_disk(cx, false);
    h.run(cx, |e, cx| {
        e.set_columns(vec![ColumnId::Size, ColumnId::Modified], cx);
    });
    want_on_disk(cx, true);
    assert_eq!(columns(cx), [ColumnId::OnDisk, ColumnId::Size, ColumnId::Modified]);
}
