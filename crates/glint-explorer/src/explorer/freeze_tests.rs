//! Headless tests of Freeze order (`freeze.rs`): a folder's rows keep their order and places while it changes,
//! and sort once when the freeze ends. A fake disk stands behind the explorer.

use super::fake::*;
use super::*;
use crate::testing;
use glint_model::entries::{FileEntry, FoldersAt, Sort, SortKey};
use glint_model::groups::GroupBy;
use gpui_kit::{AppContext as _, Entity, TestAppContext};
use std::path::Path;

struct Harness {
    explorer: Entity<Explorer>,
    disk: FakeDisk,
}

fn harness(cx: &mut TestAppContext) -> Harness {
    cx.update(testing::init);
    let disk = FakeDisk::new();
    let explorer = cx.update(|cx| cx.new(|cx| Explorer::new(disk.source(), cx)));
    Harness { explorer, disk }
}

impl ExplorerRig for Harness {
    fn explorer(&self) -> &Entity<Explorer> {
        &self.explorer
    }
}

impl GoAsserts for Harness {}

impl Harness {
    /// The folder is read again, as a change on disk makes it.
    fn reread(&self, cx: &mut TestAppContext) {
        self.run(cx, |e, cx| e.reload(None, cx).detach());
    }

    fn names(&self, cx: &TestAppContext) -> Vec<String> {
        tab_names(&self.explorer, cx)
    }

    fn size_of(&self, cx: &TestAppContext, name: &str) -> Option<u64> {
        self.explorer.read_with(cx, |e, _| {
            e.active_tab()
                .and_then(|t| t.rows.iter().find(|r| r.name == name).map(|r| r.size))
        })
    }

    fn frozen(&self, cx: &TestAppContext) -> bool {
        self.explorer.read_with(cx, |e, _| e.is_frozen(e.active_tab_id()))
    }
}

fn names(list: &[&str]) -> Vec<String> {
    list.iter().map(ToString::to_string).collect()
}

const DIR: &str = "C:\\busy";

/// Four files, by size, largest first: d (40), c (30), b (20), a (10).
fn busy_folder(disk: &FakeDisk) {
    disk.folder(
        DIR,
        vec![
            file(DIR, "a.txt", 10, 1),
            file(DIR, "b.txt", 20, 2),
            file(DIR, "c.txt", 30, 3),
            file(DIR, "d.txt", 40, 4),
        ],
    );
}

fn sorted_by_size(h: &Harness, cx: &mut TestAppContext) {
    h.run(cx, |e, cx| {
        e.set_sort(
            Sort {
                key: SortKey::Size,
                desc: true,
            },
            cx,
        );
    });
}

#[gpui_kit::test]
fn a_frozen_list_keeps_every_row_where_it_is_through_adds_removes_renames_and_new_sizes(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    busy_folder(&h.disk);
    h.go(cx, DIR);
    sorted_by_size(&h, cx);
    assert_eq!(h.names(cx), names(&["d.txt", "c.txt", "b.txt", "a.txt"]));

    h.run(cx, |e, cx| e.set_frozen(None, true, cx));
    assert!(h.frozen(cx));
    assert_eq!(
        h.names(cx),
        names(&["d.txt", "c.txt", "b.txt", "a.txt"]),
        "freezing moves nothing"
    );

    // c grows past d (it would be first), b is deleted, a is renamed, and two files arrive, one of them huge.
    h.disk.folder(
        DIR,
        vec![
            file(DIR, "aa.txt", 10, 5),
            file(DIR, "c.txt", 100, 6),
            file(DIR, "d.txt", 40, 4),
            file(DIR, "huge.bin", 9_000, 7),
            file(DIR, "new.txt", 5, 8),
        ],
    );
    h.reread(cx);
    assert_eq!(
        h.names(cx),
        names(&["d.txt", "c.txt", "b.txt", "a.txt", "aa.txt", "huge.bin", "new.txt"]),
        "the rows are where they were, what went stays, what came is at the end"
    );
    assert_eq!(h.size_of(cx, "c.txt"), Some(100), "sizes still update in place");

    // What went is drawn dimmed (the views dim the cut ones), and the bar can say what came.
    h.explorer.read_with(cx, |e, _| {
        assert!(e.cut_paths().contains(Path::new("C:\\busy\\b.txt")));
        assert!(e.cut_paths().contains(Path::new("C:\\busy\\a.txt")));
        assert!(!e.cut_paths().contains(Path::new("C:\\busy\\c.txt")));
        assert_eq!(
            e.frozen_info(e.active_tab_id()),
            Some(FrozenInfo { arrived: 3, gone: 2 })
        );
    });

    // Another change: positions still hold.
    h.disk.folder(
        DIR,
        vec![
            file(DIR, "aa.txt", 10, 5),
            file(DIR, "c.txt", 100, 6),
            file(DIR, "d.txt", 4_000, 9),
            file(DIR, "huge.bin", 9_000, 7),
            file(DIR, "new.txt", 5, 8),
        ],
    );
    h.reread(cx);
    assert_eq!(
        h.names(cx),
        names(&["d.txt", "c.txt", "b.txt", "a.txt", "aa.txt", "huge.bin", "new.txt"])
    );
    assert_eq!(h.size_of(cx, "d.txt"), Some(4_000));
}

/// A download goes on: the file that grows stays where it is, and the one that was gone for a moment is back.
#[gpui_kit::test]
fn a_frozen_file_that_only_grows_shows_its_new_size(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    let holds = |files: &[(&str, u64)]| {
        let files = files.iter().map(|(name, size)| file(DIR, name, *size, 1)).collect();
        h.disk.folder(DIR, files);
    };
    holds(&[("a.txt", 1), ("b.txt", 2), ("c.txt", 3)]);
    h.go(cx, DIR);
    sorted_by_size(&h, cx);
    h.run(cx, |e, cx| e.set_frozen(None, true, cx));
    for (files, gone) in [
        (&[("b.txt", 20), ("c.txt", 3)][..], 1),
        (&[("a.txt", 100), ("b.txt", 200), ("c.txt", 3)], 0),
        (&[("a.txt", 900), ("b.txt", 200), ("c.txt", 3)], 0),
    ] {
        holds(files);
        h.reread(cx);
        assert_eq!(h.names(cx), names(&["c.txt", "b.txt", "a.txt"]));
        for (name, size) in files {
            assert_eq!(h.size_of(cx, name), Some(*size));
        }
        h.explorer.read_with(cx, |e, _| {
            assert_eq!(e.frozen_info(e.active_tab_id()), Some(FrozenInfo { arrived: 0, gone }));
            assert_eq!(e.cut_paths().contains(Path::new("C:\\busy\\a.txt")), gone == 1);
        });
    }
}

#[gpui_kit::test]
fn turning_the_freeze_off_sorts_once_and_drops_what_went(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    busy_folder(&h.disk);
    h.go(cx, DIR);
    sorted_by_size(&h, cx);
    h.run(cx, |e, cx| e.set_frozen(None, true, cx));
    h.disk.folder(
        DIR,
        vec![
            file(DIR, "a.txt", 10, 1),
            file(DIR, "c.txt", 100, 6),
            file(DIR, "d.txt", 40, 4),
            file(DIR, "huge.bin", 9_000, 7),
        ],
    );
    h.reread(cx);
    assert_eq!(h.names(cx), names(&["d.txt", "c.txt", "b.txt", "a.txt", "huge.bin"]));

    h.run(cx, |e, cx| e.set_frozen(None, false, cx));
    assert!(!h.frozen(cx));
    assert_eq!(
        h.names(cx),
        names(&["huge.bin", "c.txt", "d.txt", "a.txt"]),
        "sorted by size again, with b gone for good"
    );
    h.explorer.read_with(cx, |e, _| {
        assert!(
            !e.cut_paths().contains(Path::new("C:\\busy\\b.txt")),
            "nothing is dimmed any more"
        );
    });
}

#[gpui_kit::test]
fn toggling_and_leaving_the_folder_end_the_freeze(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    busy_folder(&h.disk);
    h.disk.folder("C:\\other", vec![file("C:\\other", "o.txt", 1, 1)]);
    h.go(cx, DIR);
    assert!(h.explorer.read_with(cx, |e, _| e.can_freeze(None)));
    h.run(cx, |e, cx| e.toggle_frozen(None, cx));
    assert!(h.frozen(cx));
    h.run(cx, |e, cx| e.toggle_frozen(None, cx));
    assert!(!h.frozen(cx));
    h.run(cx, |e, cx| e.toggle_frozen(None, cx));
    assert!(h.frozen(cx));
    h.go(cx, "C:\\other");
    assert!(!h.frozen(cx), "leaving the folder unfreezes");
    assert_eq!(h.names(cx), names(&["o.txt"]));
    h.explorer.read_with(cx, |e, _| assert!(e.freezes.is_empty()));
}

#[gpui_kit::test]
fn a_column_header_sort_ends_the_freeze_and_a_search_or_this_pc_cannot_be_frozen(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    busy_folder(&h.disk);
    h.go(cx, DIR);
    h.run(cx, |e, cx| e.set_frozen(None, true, cx));
    sorted_by_size(&h, cx);
    assert!(!h.frozen(cx), "asking for an order ends the freeze");
    assert_eq!(h.names(cx), names(&["d.txt", "c.txt", "b.txt", "a.txt"]));

    h.go(cx, glint_model::paths::THIS_PC);
    assert!(!h.explorer.read_with(cx, |e, _| e.can_freeze(None)));
    h.run(cx, |e, cx| e.set_frozen(None, true, cx));
    assert!(!h.frozen(cx));
}

#[gpui_kit::test]
fn a_frozen_list_with_its_files_first_stays_so_until_another_place_is_chosen(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    let there = |files: &[&str]| {
        let files = files.iter().map(|name| file(DIR, name, 10, 1));
        h.disk
            .folder(DIR, std::iter::once(folder(DIR, "sub")).chain(files).collect());
    };
    there(&["a.txt", "b.txt"]);
    h.go(cx, DIR);
    h.run(cx, |e, cx| e.set_folders_at(FoldersAt::Last, cx));
    h.run(cx, |e, cx| e.set_frozen(None, true, cx));
    assert_eq!(h.names(cx), names(&["a.txt", "b.txt", "sub"]), "freezing moves nothing");
    there(&["a.txt", "aa.txt", "b.txt"]);
    h.reread(cx);
    assert_eq!(
        h.names(cx),
        names(&["a.txt", "b.txt", "sub", "aa.txt"]),
        "what came is at the end"
    );
    h.run(cx, |e, cx| e.set_group(GroupBy::Kind, cx));
    assert!(h.frozen(cx));
    assert_eq!(
        h.names(cx),
        names(&["a.txt", "b.txt", "aa.txt", "sub"]),
        "the folders' group is the last"
    );
    h.run(cx, |e, cx| e.set_group(GroupBy::None, cx));
    h.run(cx, |e, cx| e.set_folders_at(FoldersAt::First, cx));
    assert!(!h.frozen(cx), "asking for an order ends the freeze");
    assert_eq!(h.names(cx), names(&["sub", "a.txt", "aa.txt", "b.txt"]));
}

#[gpui_kit::test]
fn freezing_a_list_that_was_filtered_or_hides_items_keeps_them_all_in_the_listing(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    h.disk.folder(
        DIR,
        vec![
            file(DIR, "a.txt", 10, 1),
            file(DIR, "b.log", 20, 2),
            file(DIR, "c.txt", 30, 3),
            hidden(DIR, ".secret"),
        ],
    );
    h.go(cx, DIR);
    sorted_by_size(&h, cx);
    h.run(cx, |e, cx| e.set_filter("txt", None, cx));
    assert_eq!(h.names(cx), names(&["c.txt", "a.txt"]));
    h.run(cx, |e, cx| e.set_frozen(None, true, cx));
    assert_eq!(h.names(cx), names(&["c.txt", "a.txt"]), "the filter still narrows");
    h.run(cx, |e, cx| e.set_filter("", None, cx));
    assert_eq!(
        h.names(cx),
        names(&["c.txt", "a.txt", "b.log"]),
        "what the filter hid comes back after the rows that were shown"
    );
}

/// A big folder's rows follow its listing a moment later, put in order on a background thread. Frozen in that moment,
/// it holds what the folder has now, in the order on screen.
#[gpui_kit::test]
fn a_big_folder_frozen_before_its_rows_have_caught_up_holds_what_is_there_now(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    let files = |sizes: std::ops::Range<u32>| -> Vec<FileEntry> {
        sizes
            .map(|i| file(DIR, &format!("f{i:05}.txt"), u64::from(i), 1))
            .collect()
    };
    h.disk.folder(DIR, files(0..6_000));
    h.go(cx, DIR);
    sorted_by_size(&h, cx);
    // The biggest file goes and another grows.
    let mut now = files(0..5_999);
    now[10].size = 7;
    h.disk.folder(DIR, now);
    h.explorer.update(cx, |e, cx| e.reload(None, cx).detach());
    let listed = |cx: &TestAppContext| {
        h.explorer.read_with(cx, |e, _| {
            e.active_tab().and_then(|t| t.listing.as_ref().map(|l| l.entries.len()))
        })
    };
    while listed(cx) != Some(5_999) {
        assert!(cx.executor().tick(), "the folder is read again");
    }
    assert_eq!(h.names(cx).len(), 6_000, "its rows are still on their way");
    h.run(cx, |e, cx| e.set_frozen(None, true, cx));
    let shown = h.names(cx);
    assert_eq!(shown.len(), 5_999, "what went isn't held");
    assert!(shown.is_sorted_by(|a, b| a > b), "the order on screen");
    assert_eq!(h.size_of(cx, "f00010.txt"), Some(7));
}

#[gpui_kit::test]
fn a_file_that_comes_back_takes_its_old_place(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    busy_folder(&h.disk);
    h.go(cx, DIR);
    sorted_by_size(&h, cx);
    h.run(cx, |e, cx| e.set_frozen(None, true, cx));
    // An editor saves by deleting and writing again: the file is gone in one read and back in the next.
    h.disk.folder(
        DIR,
        vec![
            file(DIR, "a.txt", 10, 1),
            file(DIR, "c.txt", 30, 3),
            file(DIR, "d.txt", 40, 4),
        ],
    );
    h.reread(cx);
    assert_eq!(h.names(cx), names(&["d.txt", "c.txt", "b.txt", "a.txt"]));
    busy_folder(&h.disk);
    h.reread(cx);
    assert_eq!(h.names(cx), names(&["d.txt", "c.txt", "b.txt", "a.txt"]));
    h.explorer.read_with(cx, |e, _| {
        assert_eq!(e.frozen_info(e.active_tab_id()), Some(FrozenInfo::default()));
        assert!(!e.cut_paths().contains(Path::new("C:\\busy\\b.txt")));
    });
}

#[gpui_kit::test]
fn arabic_names_keep_their_places_too(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    h.disk
        .folder(DIR, vec![file(DIR, "تقرير.pdf", 30, 1), file(DIR, "ملاحظات.txt", 20, 2)]);
    h.go(cx, DIR);
    sorted_by_size(&h, cx);
    h.run(cx, |e, cx| e.set_frozen(None, true, cx));
    h.disk.folder(
        DIR,
        vec![
            file(DIR, "تقرير.pdf", 5, 1),
            file(DIR, "ملاحظات.txt", 20, 2),
            file(DIR, "جديد.txt", 50, 3),
        ],
    );
    h.reread(cx);
    assert_eq!(h.names(cx), names(&["تقرير.pdf", "ملاحظات.txt", "جديد.txt"]));
    assert_eq!(h.size_of(cx, "تقرير.pdf"), Some(5));
}

/// Costs nothing while off: the hooks are an emptiness check. Prints what a re-read of a big frozen folder costs,
/// for the record.
#[gpui_kit::test]
fn a_big_folder_costs_one_pass_a_re_read_while_frozen_and_nothing_while_off(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    let big: Vec<_> = (0..100_000)
        .map(|i| file(DIR, &format!("file{i:06}.dat"), i % 977, i.cast_signed()))
        .collect();
    h.disk.folder(DIR, big.clone());
    h.go(cx, DIR);
    h.explorer
        .read_with(cx, |e, _| assert!(e.freezes.is_empty(), "nothing is held while off"));

    sorted_by_size(&h, cx);
    h.run(cx, |e, cx| e.set_frozen(None, true, cx));
    let mut changed = big;
    changed.push(file(DIR, "zzz.dat", 1, 1));
    h.disk.folder(DIR, changed);
    let started = std::time::Instant::now();
    h.reread(cx);
    println!(
        "re-read of 100,000 frozen entries, with the fake disk's sort: {:.1} ms",
        started.elapsed().as_secs_f64() * 1000.
    );
    assert_eq!(h.names(cx).last().map(String::as_str), Some("zzz.dat"));
}

/// A tab that a workspace has no place for closes as any other does: its freeze ends, and what went from its folder
/// is no longer drawn dimmed in every tab. The freeze was held for the rest of the run.
#[gpui_kit::test]
fn a_workspace_that_closes_a_frozen_tab_ends_its_freeze(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    busy_folder(&h.disk);
    let other = "C:\\other";
    h.disk.folder(other, vec![file(other, "x.txt", 1, 1)]);
    h.go(cx, DIR);
    h.run(cx, |e, cx| e.set_frozen(None, true, cx));
    // b goes.
    h.disk.folder(
        DIR,
        vec![
            file(DIR, "a.txt", 10, 1),
            file(DIR, "c.txt", 30, 3),
            file(DIR, "d.txt", 40, 4),
        ],
    );
    h.reread(cx);
    let gone = Path::new(DIR).join("b.txt");
    assert!(h.explorer.read_with(cx, |e, _| e.cut_paths().contains(&gone)));
    let workspace = glint_model::store::Workspace {
        id: "ws-1".into(),
        name: "Other".into(),
        session: glint_model::store::Session {
            dual: false,
            active_pane: 0,
            mosaic: None,
            panes: vec![glint_model::store::SessionPane {
                paths: vec![glint_model::location::Location::parse(other)],
                active: 0,
                views: None,
                tiles: None,
                sets: None,
            }],
            closed: Vec::new(),
        },
        dual_split: None,
        scrolls: Vec::new(),
    };
    h.run(cx, |e, cx| assert!(e.apply_workspace(&workspace, cx)));
    h.explorer.read_with(cx, |e, _| {
        assert_eq!(e.tabs.len(), 1);
        assert!(e.freezes.is_empty(), "the closed tab's freeze ended");
        assert!(!e.cut_paths().contains(&gone), "and its gone item isn't drawn dimmed");
    });
}
