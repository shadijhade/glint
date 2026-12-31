//! Headless tests of folded groups ([`folds`](super::folds)), and of Downloads grouped by date.

use super::fake::*;
use super::*;
use crate::testing;
use glint_model::groups::GroupBy;
use glint_model::location::Location;
use glint_model::paths::KnownId;
use gpui_kit::{Entity, TestAppContext};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

const A: &str = "C:\\a";
const B: &str = "C:\\b";

struct Rig {
    explorer: Entity<Explorer>,
    disk: FakeDisk,
    events: Rc<RefCell<Vec<ExplorerEvent>>>,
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

/// Three groups by type in `C:\a`: one JPG picture, two PDF documents and two TXT files, in this order.
fn files() -> Vec<glint_model::entries::FileEntry> {
    ["a.jpg", "b.pdf", "c.pdf", "d.txt", "e.txt"]
        .map(|name| file(A, name, 1, 1))
        .to_vec()
}

fn rig(cx: &mut TestAppContext) -> Rig {
    let (explorer, disk, events) = explorer_on_disk(cx);
    disk.folder("C:\\", vec![folder("C:\\", "a"), folder("C:\\", "b")]);
    disk.folder(A, files());
    disk.folder(B, vec![file(B, "two.txt", 1, 1)]);
    let rig = Rig { explorer, disk, events };
    rig.go(cx, A);
    rig.run(cx, |e, cx| e.set_group(GroupBy::Type, cx));
    rig
}

impl Rig {
    /// The key of the group that `name` is in.
    fn key(&self, cx: &TestAppContext, name: &str) -> String {
        self.read(cx, |e| {
            let rows = &e.active_tab().expect("a tab").rows;
            let at = rows.iter().position(|entry| entry.name == name).expect("a row");
            rows.header_of(at).expect("a group").key.clone()
        })
    }

    fn fold(&self, cx: &mut TestAppContext, name: &str) {
        let key = self.key(cx, name);
        self.run(cx, |e, cx| e.fold_group(e.active_tab_id(), &key, true, cx));
    }

    /// The first item of each folded group.
    fn folded(&self, cx: &TestAppContext) -> Vec<String> {
        self.read(cx, |e| {
            let rows = &e.active_tab().expect("a tab").rows;
            let folded = rows.headers().iter().filter(|header| header.folded);
            let first = folded.filter_map(|header| rows.get(header.first));
            first.map(|entry| entry.name.clone()).collect()
        })
    }

    fn select(&self, cx: &mut TestAppContext, name: &str) {
        let path = PathBuf::from(format!("{A}\\{name}"));
        self.run(cx, |e, cx| e.select_only(Some(&path), cx));
    }

    fn focus(&self, cx: &TestAppContext) -> Option<String> {
        self.read(cx, |e| {
            let focus = e.active_tab()?.selection.focus()?;
            Some(focus.file_name()?.to_str()?.to_owned())
        })
    }
}

#[gpui_kit::test]
fn a_folded_group_keeps_its_items_and_only_its_title_is_a_line(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    let rows = |r: &Rig, cx: &TestAppContext| {
        r.read(cx, |e| {
            let rows = &e.active_tab().expect("a tab").rows;
            (rows.id(), rows.layout(), rows.len(), rows.line_count(), rows.stops())
        })
    };
    let (id, before, len, lines, stops) = rows(&r, cx);
    assert_eq!((len, lines, stops), (5, 8, 5));
    r.fold(cx, "b.pdf");
    let (same, after, len, lines, stops) = rows(&r, cx);
    assert_eq!((same, len, lines, stops), (id, 5, 6, 4), "the same rows, laid out anew");
    assert_ne!(before, after);
    assert_eq!(r.folded(cx), ["b.pdf"]);
    // The keyboard goes over the title as over one row.
    r.read(cx, |e| {
        let rows = &e.active_tab().expect("a tab").rows;
        let stops: Vec<usize> = (0..5).map(|at| rows.stop_of(at)).collect();
        assert_eq!(stops, [0, 1, 1, 2, 3]);
        let rows_at: Vec<usize> = (0..4).map(|stop| rows.row_at_stop(stop)).collect();
        assert_eq!(rows_at, [0, 1, 3, 4]);
        assert_eq!((rows.with_folded(0, 1), rows.with_folded(2, 3)), ((0, 2), (1, 3)));
    });
    let id = r.read(cx, Explorer::active_tab_id);
    r.run(cx, |e, cx| e.fold_groups(id, true, cx));
    assert_eq!(r.folded(cx), ["a.jpg", "b.pdf", "d.txt"]);
    r.run(cx, |e, cx| e.fold_groups(id, false, cx));
    assert_eq!(rows(&r, cx).3, 8);
}

#[gpui_kit::test]
fn what_is_folded_is_the_folders_and_the_groupings_for_as_long_as_glint_runs(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.fold(cx, "b.pdf");
    r.go(cx, B);
    assert_eq!(r.folded(cx), Vec::<String>::new());
    assert!(r.task(cx, |e, cx| e.go_through_history(true, 1, cx)));
    assert_eq!(r.folded(cx), ["b.pdf"]);
    // Another tab of the folder has it so, and follows this one.
    r.run(cx, |e, cx| e.new_tab(Some(Location::parse(A)), cx));
    assert_eq!(r.folded(cx), ["b.pdf"]);
    r.fold(cx, "d.txt");
    r.run(cx, |e, _| {
        let folded = e
            .tabs()
            .map(|tab| tab.rows.headers().iter().filter(|header| header.folded).count());
        assert_eq!(folded.collect::<Vec<_>>(), [2, 2]);
    });
    r.run(cx, |e, cx| e.set_group(GroupBy::Size, cx));
    assert!(r.folded(cx).is_empty(), "other groups");
    r.run(cx, |e, cx| e.set_group(GroupBy::Type, cx));
    assert_eq!(r.folded(cx), ["b.pdf", "d.txt"]);
}

#[gpui_kit::test]
fn an_item_that_is_gone_to_unfolds_its_group_and_one_that_only_arrives_does_not(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.fold(cx, "b.pdf");
    r.fold(cx, "d.txt");
    r.select(cx, "c.pdf");
    assert_eq!(
        (r.folded(cx), r.selected(cx)),
        (vec!["d.txt".into()], vec!["c.pdf".into()])
    );
    // A new file in a folded group: its title only counts one more.
    let mut more = files();
    more.push(file(A, "f.txt", 1, 1));
    r.disk.folder(A, more);
    cx.update(|cx| crate::core_bridge::emit(cx, crate::core_bridge::CoreEvent::DirChanged(A.into())));
    cx.run_until_parked();
    let count = r.read(cx, |e| {
        let rows = &e.active_tab().expect("a tab").rows;
        rows.headers()
            .iter()
            .find(|header| header.folded)
            .map(|header| header.count)
    });
    assert_eq!(count, Some(3));
    // Back into the folder from one inside it, or to an item by its path: the item is shown.
    r.go(cx, B);
    let item = PathBuf::from(format!("{A}\\e.txt"));
    r.task(cx, |e, cx| e.reveal_in_app(&item, cx));
    assert_eq!((r.path(cx), r.selected(cx)), (A.into(), vec!["e.txt".into()]));
    assert_eq!(r.folded(cx), Vec::<String>::new());
}

#[gpui_kit::test]
fn folding_leaves_nothing_selected_that_is_out_of_sight_but_a_whole_group(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.select(cx, "b.pdf");
    r.fold(cx, "b.pdf");
    assert_eq!((r.selected(cx), r.focus(cx)), (vec![], Some("b.pdf".into())));
    // The title of a folded group selects it, and it stays selected as it folds.
    r.run(cx, |e, cx| {
        let rows = e.active_tab().expect("a tab").rows.clone();
        e.select_group(&rows, 1, false, cx);
    });
    assert_eq!((r.selected(cx).len(), r.folded(cx).len()), (2, 1));
    r.run(cx, Explorer::fold_focused_group);
    r.run(cx, Explorer::fold_focused_group);
    assert_eq!((r.selected(cx).len(), r.folded(cx).len()), (2, 1));
    // A range takes the folded group between whole, and one that ends in it too.
    r.select(cx, "a.jpg");
    r.run(cx, |e, cx| {
        let rows = e.active_tab().expect("a tab").rows.clone();
        e.select_range(&rows, 1, false, cx);
    });
    assert_eq!(r.selected(cx), ["a.jpg", "b.pdf", "c.pdf"]);
    assert_eq!(r.folded(cx), ["b.pdf"]);
    // The keyboard on the title selects nothing.
    r.run(cx, |e, cx| e.focus_folded(1, false, cx));
    assert_eq!((r.selected(cx), r.focus(cx)), (vec![], Some("b.pdf".into())));
}

#[gpui_kit::test]
fn downloads_is_grouped_by_date_where_that_is_wanted_and_nothing_else_was_chosen(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.run(cx, |e, _| {
        e.known = vec![KnownFolder {
            id: KnownId::Downloads,
            name: "Downloads",
            path: B.into(),
        }]
        .into();
    });
    let grouped = |r: &Rig, cx: &TestAppContext| r.read(cx, |e| e.active_tab().expect("a tab").group);
    r.go(cx, B);
    assert_eq!(grouped(&r, cx), GroupBy::None, "off at first");
    cx.update(|cx| crate::state::update(cx, |settings| settings.list.group_downloads = true));
    cx.run_until_parked();
    assert_eq!(grouped(&r, cx), GroupBy::Date, "at once");
    r.go(cx, "C:\\");
    assert_eq!(grouped(&r, cx), GroupBy::None, "only there");
    r.go(cx, B);
    r.run(cx, |e, cx| e.set_group(GroupBy::None, cx));
    r.go(cx, "C:\\");
    r.go(cx, B);
    assert_eq!(grouped(&r, cx), GroupBy::None, "what is chosen in it stays");
}
