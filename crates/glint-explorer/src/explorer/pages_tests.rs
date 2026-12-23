//! Headless tests of what plugins add to a tab: a page as a place that it is at, and columns.

use super::fake::*;
use super::*;
use crate::testing;
use glint_model::columns::ColumnId;
use glint_model::entries::{Sort, SortKey};
use glint_model::i18n::{self, Language};
use glint_model::location::Location;
use glint_model::plugins::value::Value;
use glint_model::plugins::{OfPlugin, Plugin};
use gpui_kit::{Entity, TestAppContext};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

const PROJECTS: &str = "plugin:projects/Projects";

struct Rig {
    explorer: Entity<Explorer>,
    events: Rc<RefCell<Vec<ExplorerEvent>>>,
}

impl ExplorerRig for Rig {
    fn explorer(&self) -> &Entity<Explorer> {
        &self.explorer
    }
}

impl GoAsserts for Rig {}

/// `C:\` with the folder `a`. The disk has nothing where the page is: asked for it, it would fail.
fn rig(cx: &mut TestAppContext) -> Rig {
    let (explorer, disk, events) = explorer_on_disk(cx);
    disk.folder("C:\\", vec![folder("C:\\", "a")]);
    disk.folder("C:\\a", vec![file("C:\\a", "notes.txt", 1, 1)]);
    Rig { explorer, events }
}

/// The plugin with the page, which has a German name too.
fn projects() -> Arc<[Plugin]> {
    let manifest = r#"{
        "name": "Projects", "version": "1.0.0", "main": "main.js",
        "places": [{ "label": "Projects", "call": "projects" }],
        "words": { "de": { "Projects": "Projekte" } }
    }"#;
    Arc::from([Plugin::read("projects", manifest).expect("a plugin")])
}

fn name(rig: &Rig, cx: &TestAppContext) -> String {
    rig.read(cx, |e| e.tab_name(e.current_location()))
}

#[gpui_kit::test]
fn a_tab_goes_to_a_plugins_page_and_back(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let rig = rig(cx);
    rig.go(cx, "C:\\a");
    rig.go(cx, PROJECTS);
    rig.read(cx, |e| {
        let tab = e.active_tab().expect("a tab");
        assert!(tab.listing.is_none() && tab.shows_a_page());
        assert_eq!(
            tab.plugin_place().map(|place| (place.plugin(), place.label())),
            Some(("projects", "Projects"))
        );
        assert!(matches!(
            tab.load,
            LoadState::Ready(Loaded {
                engine: Engine::Page,
                ..
            })
        ));
    });
    assert!(rig.task(cx, Explorer::go_back));
    assert_eq!(rig.path(cx), "C:\\a");
    assert!(rig.task(cx, Explorer::go_forward));
    assert_eq!(rig.path(cx), PROJECTS);
    assert!(rig.task(cx, Explorer::go_up));
    assert_eq!(rig.path(cx), "");
    // As the address bar has it.
    assert!(rig.task(cx, |e, cx| e.go_to(" Plugin:projects/Projects ", cx)));
    assert_eq!(rig.path(cx), PROJECTS);
}

#[gpui_kit::test]
fn a_page_is_called_what_its_plugin_calls_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let rig = rig(cx);
    rig.go(cx, PROJECTS);
    i18n::speaking(Language::De, || {
        assert_eq!(name(&rig, cx), "Projects", "no plugin is known yet");
    });
    rig.run(cx, |e, cx| e.set_plugins(&projects(), cx));
    assert_eq!(name(&rig, cx), "Projects");
    i18n::speaking(Language::De, || {
        assert_eq!(name(&rig, cx), "Projekte");
    });
    // The plugin has no such page (any more).
    rig.go(cx, "plugin:projects/Folders");
    assert_eq!(name(&rig, cx), "Folders");
}

#[gpui_kit::test]
fn a_page_begins_anew_when_the_person_asks_for_it_alone(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let rig = rig(cx);
    rig.go(cx, PROJECTS);
    let tab = rig.read(cx, Explorer::active_tab_id);
    let anew = |rig: &Rig| {
        let mut events = rig.events.borrow_mut();
        let count = events
            .iter()
            .filter(|event| **event == ExplorerEvent::PageRefreshed(tab))
            .count();
        events.clear();
        count
    };
    // Another tab comes to the front, and this one again.
    rig.run(cx, |e, cx| e.new_tab(Some(Location::parse("C:\\a")), cx));
    rig.run(cx, |e, cx| e.activate_tab(tab, cx));
    rig.task(cx, |e, cx| e.reload(Some(tab), cx));
    assert_eq!((anew(&rig), rig.path(cx).as_str()), (0, PROJECTS));
    rig.run(cx, |e, cx| {
        let Refresh::Folder(reading) = e.refresh(cx) else {
            panic!("no search is shown");
        };
        reading.detach();
    });
    assert_eq!(anew(&rig), 1);
}

#[gpui_kit::test]
fn a_folder_is_sorted_by_a_plugins_column_once_that_is_handed_in(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (explorer, disk, events) = explorer_on_disk(cx);
    let rig = Rig { explorer, events };
    let each = ["a.txt", "b.txt", "c.txt"].map(|name| file("C:\\a", name, 1, 1));
    disk.folder("C:\\a", each.to_vec());
    rig.go(cx, "C:\\a");
    let [commit, by] =
        ["Last commit", "Changed by"].map(|label| OfPlugin::new("git", label).expect("neither is empty"));
    let shown = [ColumnId::Size, ColumnId::Plugin(commit), ColumnId::Modified];
    rig.run(cx, |e, cx| e.set_columns(shown.to_vec(), cx));
    let tab = rig.read(cx, Explorer::active_tab_id);
    let columns = rig.read(cx, |e| e.tab(tab).map(|tab| tab.columns.clone()));
    assert_eq!(
        columns,
        Some(vec![ColumnId::Modified, ColumnId::Plugin(commit), ColumnId::Size])
    );

    let wants = |rig: &Rig, cx: &TestAppContext| rig.read(cx, |e| e.wants_row_cells(tab));
    assert_eq!(wants(&rig, cx), None);
    let sort = |key| Sort { key, desc: true };
    rig.run(cx, |e, cx| e.set_sort(sort(SortKey::Plugin(commit)), cx));
    assert_eq!(wants(&rig, cx), Some(commit));
    assert_eq!(rig.names(cx), ["a.txt", "b.txt", "c.txt"], "nothing is known yet");
    let cells = |column| {
        let dates = [("a.txt", 1), ("b.txt", 3), ("c.txt", 2)];
        let values = dates.map(|(name, date)| (PathBuf::from("C:\\a").join(name), Value::Date(date)));
        Some(RowCells {
            column,
            values: Arc::new(values.into_iter().collect()),
        })
    };
    rig.run(cx, |e, cx| e.set_row_cells(tab, cells(by), cx));
    assert_eq!(rig.names(cx), ["a.txt", "b.txt", "c.txt"], "another column's");
    rig.run(cx, |e, cx| e.set_row_cells(tab, cells(commit), cx));
    assert_eq!(rig.names(cx), ["b.txt", "c.txt", "a.txt"]);
    rig.run(cx, |e, cx| e.set_sort(sort(SortKey::Name), cx));
    assert_eq!(
        (wants(&rig, cx), rig.names(cx).join(" ")),
        (None, "c.txt b.txt a.txt".into())
    );
}

#[gpui_kit::test]
fn a_page_that_is_closed_leads_back(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let rig = rig(cx);
    let path_of = |tab: TabId, cx: &TestAppContext| {
        rig.read(cx, |e| {
            e.tab(tab)
                .map(|tab| tab.location.text().into_owned())
                .unwrap_or_default()
        })
    };
    rig.go(cx, "C:\\a");
    rig.go(cx, PROJECTS);
    let first = rig.read(cx, Explorer::active_tab_id);
    rig.run(cx, |e, cx| e.new_tab(Some(Location::parse(PROJECTS)), cx));
    let second = rig.read(cx, Explorer::active_tab_id);
    // One of them is in the background.
    rig.run(cx, |e, cx| e.leave_page(first, cx));
    assert_eq!(
        (path_of(first, cx), path_of(second, cx)),
        ("C:\\a".into(), PROJECTS.into())
    );
    rig.run(cx, |e, cx| e.leave_page(second, cx));
    assert_eq!(path_of(second, cx), "", "it was nowhere else before");
    // Neither is at a page any more.
    rig.run(cx, |e, cx| e.leave_page(first, cx));
    assert_eq!(path_of(first, cx), "C:\\a");
}

#[gpui_kit::test]
fn a_page_keeps_no_view_and_is_searched_like_this_pc(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let rig = rig(cx);
    rig.go(cx, PROJECTS);
    rig.run(cx, |e, cx| e.set_view(ViewMode::Grid, None, cx));
    let page = Location::parse(PROJECTS);
    rig.read(cx, |e| assert!(e.memory().folder_view(&page).is_none()));
    assert_eq!(find::find_scope("notes", &page), Location::default());
    assert_eq!(find::find_scope("D:\\notes", &page), Location::default());
}
