//! Headless tests of the frequent folders: the ranking, what is drawn (with Arabic names, in both directions),
//! and what a click, a middle click, a right click and the keys do. They run on a fake disk behind the
//! explorer's `Source`.

use super::*;
use crate::explorer::fake::{FakeDisk, file};
use crate::explorer::{Explorer, FileOp, Memory, Wider};
use crate::platform::dragdrop::{DropAnswers, DropEffect, DropEvent};
use crate::state;
use crate::testing::{self, role_of};
use glint_model::location::{Location, Place};
use glint_model::store::{AppState, OrderedMap, StartFolder};
use gpui_kit::test::{ClickOptions, TestWindowExt};
use gpui_kit::{Entity, MouseButton, TestAppContext, VisualTestContext};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

const DOCS: &str = "C:\\Users\\me\\Documents";
const WORK: &str = "D:\\Work";
const ARABIC: &str = "C:\\Users\\me\\التقارير";

fn visit(count: u64, last: i64) -> Visit {
    Visit { count, last }
}

fn visits(list: &[(&str, Visit)]) -> OrderedMap<Visit> {
    let mut map = OrderedMap::new();
    for (path, visit) in list {
        map.insert((*path).to_string(), *visit);
    }
    map
}

/// The visits as the explorer's memory keeps them.
fn remembered(visits: OrderedMap<Visit>) -> Memory {
    Memory::from_app_state(AppState {
        visits,
        ..AppState::default()
    })
}

const NOW: i64 = 1_800_000_000_000;
const DAY: i64 = 86_400_000;

#[test]
fn the_most_frecent_folders_come_first_and_only_folders_count() {
    let map = visits(&[
        // Seen eight days ago, ten times: 10 x 0.25.
        ("C:\\old", visit(10, NOW - 8 * DAY)),
        // Seen now, once: 1 x 4.
        ("C:\\new", visit(1, NOW)),
        // Seen now, three times: 3 x 4.
        ("C:\\hot", visit(3, NOW)),
        // Not folders on disk: Recent, This PC's own empty path and the Recycle Bin.
        ("shell:Recent", visit(99, NOW)),
        ("", visit(99, NOW)),
        ("shell:RecycleBinFolder", visit(99, NOW)),
    ]);
    assert_eq!(
        texts(frequent(remembered(map).visits(), NOW)),
        ["C:\\hot", "C:\\new", "C:\\old"]
    );
}

#[test]
fn only_eight_show_and_ties_keep_the_order_the_visits_are_kept_in() {
    let paths: Vec<String> = (0..12).map(|i| format!("C:\\f{i}")).collect();
    let list: Vec<(&str, Visit)> = paths.iter().map(|p| (p.as_str(), visit(2, NOW))).collect();
    let shown = texts(frequent(remembered(visits(&list)).visits(), NOW));
    assert_eq!(shown.len(), MOST);
    assert_eq!(
        shown,
        paths[..MOST],
        "equal ranks stay in their order, like a stable sort"
    );
    assert_eq!(texts(frequent(Memory::new().visits(), NOW)), Vec::<String>::new());
}

fn setup(
    cx: &mut TestAppContext,
    visits: OrderedMap<Visit>,
    rtl: bool,
) -> (VisualTestContext, Entity<FrequentFolders>, Entity<Explorer>, FakeDisk) {
    cx.update(testing::init);
    cx.update(|cx| state::update(cx, |settings| settings.start_folder = StartFolder::ThisPc));
    testing::set_rtl(rtl);
    let disk = FakeDisk::new();
    for folder in [DOCS, WORK, ARABIC, "C:\\Users\\me", "C:\\"] {
        disk.folder(folder, vec![file(folder, "a.txt", 1, 1)]);
    }
    cx.update(|cx| crate::explorer::init_with(cx, disk.source()));
    let explorer = cx.update(|cx| explorer(cx));
    let (mut visual, view) = testing::open_window(cx, |window, cx| cx.new(|cx| FrequentFolders::new(0, window, cx)));
    visual.update(|_, cx| {
        explorer.update(cx, |e, cx| {
            let app = AppState {
                visits,
                ..AppState::default()
            };
            e.set_memory(Memory::from_app_state(app), cx);
            e.init_explorer(Vec::new(), cx).detach();
        });
    });
    settle(&mut visual);
    (visual, view, explorer, disk)
}

fn recent_visits() -> OrderedMap<Visit> {
    let now = now_ms();
    visits(&[(DOCS, visit(5, now)), (WORK, visit(2, now)), (ARABIC, visit(9, now))])
}

fn settle(visual: &mut VisualTestContext) {
    for _ in 0..20 {
        visual.run_until_parked();
    }
}

fn frame(visual: &mut VisualTestContext) {
    visual.update(TestWindowExt::render_frame);
}

fn path(visual: &mut VisualTestContext, explorer: &Entity<Explorer>) -> String {
    explorer.read_with(&*visual, |e, _| {
        e.pane_tab(0)
            .map(|t| t.location.text().into_owned())
            .unwrap_or_default()
    })
}

fn press(visual: &mut VisualTestContext, key: &str) {
    visual.update(|window, cx| {
        window.render_frame(cx);
        window.press(key, cx);
    });
    settle(visual);
}

fn focused_tile(visual: &mut VisualTestContext, view: &Entity<FrequentFolders>) -> Option<usize> {
    visual.update(|window, cx| {
        view.read(cx)
            .tiles
            .iter()
            .position(|tile| tile.focus.is_focused(window))
    })
}

#[gpui_kit::test]
fn the_tiles_are_named_buttons_best_first_with_an_arabic_name(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, view, _explorer, _disk) = setup(cx, recent_visits(), false);
    // The Arabic folder was opened most, then Documents, then Work.
    assert_eq!(texts(view.read_with(&visual, |v, _| v.paths())), [ARABIC, DOCS, WORK]);
    assert_eq!(role_of(&mut visual, "Frequent folders"), Some(Role::Group));
    assert_eq!(role_of(&mut visual, "التقارير"), Some(Role::Button));
    assert_eq!(role_of(&mut visual, "Documents"), Some(Role::Button));
    assert_eq!(role_of(&mut visual, "Work"), Some(Role::Button));
}

#[gpui_kit::test]
fn a_root_is_named_by_its_drive_and_shows_its_whole_path_for_parent(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, view, _explorer, _disk) = setup(cx, visits(&[("C:\\", visit(3, now_ms()))]), false);
    frame(&mut visual);
    assert_eq!(texts(view.read_with(&visual, |v, _| v.paths())), ["C:\\"]);
    assert_eq!(role_of(&mut visual, "C:"), Some(Role::Button));
    let (name, parent) = view.read_with(&visual, |v, _| (v.tiles[0].name.clone(), v.tiles[0].parent.clone()));
    assert_eq!(
        (name.as_ref(), parent.as_ref()),
        ("C:", "C:\\"),
        "a root has no parent folder to name"
    );
}

#[gpui_kit::test]
fn with_no_visits_nothing_is_drawn(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, view, _explorer, _disk) = setup(cx, OrderedMap::new(), false);
    assert!(view.read_with(&visual, |v, _| v.is_empty()));
    assert_eq!(
        role_of(&mut visual, "Frequent folders"),
        None,
        "no group, as `return null`"
    );
}

#[gpui_kit::test]
fn a_click_opens_the_folder_in_this_pane(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _view, explorer, _disk) = setup(cx, recent_visits(), false);
    frame(&mut visual);
    visual.update(|window, cx| window.click(("frequent-folder", 1usize), cx));
    settle(&mut visual);
    assert_eq!(path(&mut visual, &explorer), DOCS);
}

#[gpui_kit::test]
fn a_middle_click_opens_a_new_tab_and_stays_here(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _view, explorer, _disk) = setup(cx, recent_visits(), false);
    frame(&mut visual);
    visual.update(|window, cx| {
        window.click_with_options(
            ("frequent-folder", 2usize),
            ClickOptions::default().with_button(MouseButton::Middle),
            cx,
        );
    });
    settle(&mut visual);
    explorer.read_with(&visual, |e, _| {
        let tabs = &e.panes()[0].tabs;
        assert_eq!(tabs.len(), 2);
        assert_eq!(e.tab(tabs[1]).map(|t| &t.location), Some(&Location::parse(WORK)));
        assert_ne!(
            e.tab(tabs[0]).map(|t| &t.location),
            Some(&Location::parse(WORK)),
            "this tab stays where it was"
        );
    });
}

#[gpui_kit::test]
fn a_right_click_asks_for_the_folders_menu_and_opens_nothing(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, view, explorer, _disk) = setup(cx, recent_visits(), false);
    let events = Rc::new(RefCell::new(Vec::new()));
    let sink = events.clone();
    visual.update(|_, cx| {
        cx.subscribe(&view, move |_, event: &FrequentFoldersEvent, _| {
            sink.borrow_mut().push(event.clone());
        })
        .detach();
    });
    let before = path(&mut visual, &explorer);
    frame(&mut visual);
    visual.update(|window, cx| window.right_click(("frequent-folder", 0usize), cx));
    settle(&mut visual);
    let raised = events.borrow();
    assert!(matches!(raised.as_slice(), [FrequentFoldersEvent::ContextMenu { path, .. }] if path.text() == ARABIC));
    assert_eq!(path(&mut visual, &explorer), before);
    drop(raised);

    // The menu key asks for the menu of the tile the keyboard is on, under it. The click put it on the first.
    press(&mut visual, "right");
    press(&mut visual, "shift-f10");
    let tile = visual.update(|window, cx| {
        window.render_frame(cx);
        window.find(("frequent-folder", 1usize)).bounds()
    });
    let raised = events.borrow();
    // Shift+F10 is the menu key, not a click with Shift.
    let Some(FrequentFoldersEvent::ContextMenu {
        path: asked,
        position,
        shift: false,
    }) = raised.last()
    else {
        panic!("{raised:?}");
    };
    assert_eq!((asked.text().as_ref(), *position), (DOCS, tile.bottom_left()));
    assert_eq!(path(&mut visual, &explorer), before);
}

#[gpui_kit::test]
fn the_arrows_move_between_tiles_and_enter_opens(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, view, explorer, _disk) = setup(cx, recent_visits(), false);
    frame(&mut visual);
    // Tab puts the keyboard on the first tile.
    visual.update(Window::focus_next);
    press(&mut visual, "right");
    press(&mut visual, "right");
    press(&mut visual, "left");
    assert_eq!(
        focused_tile(&mut visual, &view),
        Some(1),
        "right, right, left from the first tile"
    );
    press(&mut visual, "enter");
    assert_eq!(path(&mut visual, &explorer), DOCS);
}

#[gpui_kit::test]
fn up_and_down_go_to_the_tile_above_and_below(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let now = now_ms();
    let four = [ARABIC, DOCS, WORK, "C:\\Users\\me"].map(|path| (path, visit(5, now)));
    let (mut visual, view, _explorer, _disk) = setup(cx, visits(&four), false);
    // Two tiles in a row.
    visual.simulate_resize(size(px(440.), px(400.)));
    frame(&mut visual);
    visual.update(Window::focus_next);
    let mut goes = |key: &str| {
        press(&mut visual, key);
        focused_tile(&mut visual, &view)
    };
    let went = ["up", "right", "down", "down", "left", "up"].map(&mut goes);
    assert_eq!(went, [0, 1, 3, 3, 2, 0].map(Some));
}

#[gpui_kit::test]
fn in_arabic_the_first_tile_is_at_the_right_and_the_arrows_follow_the_reading_direction(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, view, _explorer, _disk) = setup(cx, recent_visits(), true);
    frame(&mut visual);
    let (first, second) = visual.update(|window, _| {
        (
            window.try_find(("frequent-folder", 0usize)).map(|e| e.bounds()),
            window.try_find(("frequent-folder", 1usize)).map(|e| e.bounds()),
        )
    });
    let (first, second) = (first.expect("first tile"), second.expect("second tile"));
    assert!(
        first.origin.x > second.origin.x,
        "the best folder starts at the right edge: {first:?} {second:?}"
    );
    // In Arabic the left arrow is "next".
    visual.update(Window::focus_next);
    press(&mut visual, "left");
    assert_eq!(focused_tile(&mut visual, &view), Some(1));
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn the_ranking_is_redone_when_the_visits_change(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, view, explorer, _disk) = setup(cx, recent_visits(), false);
    assert_eq!(texts(view.read_with(&visual, |v, _| v.paths())).len(), 3);
    visual.update(|_, cx| {
        explorer.update(cx, |e, cx| {
            let mut app = e.memory().app().clone();
            app.visits.insert(WORK.to_string(), visit(100, now_ms()));
            e.set_memory(Memory::from_app_state(app), cx);
        });
    });
    settle(&mut visual);
    assert_eq!(
        texts(view.read_with(&visual, |v, _| v.paths()))[0],
        WORK,
        "Work was opened a hundred times"
    );
}

#[gpui_kit::test]
fn files_go_into_the_folder_they_are_dropped_on_and_not_through_a_dialog(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, view, _explorer, disk) = setup(cx, recent_visits(), false);
    frame(&mut visual);
    let work = view.read_with(&visual, |v, _| v.places.borrow()[2].center());
    let (x, y) = (f32::from(work.x), f32::from(work.y));
    let files = vec![PathBuf::from(r"C:\other\ملف.txt")];
    let answers = DropAnswers::default();
    let over = |visual: &mut VisualTestContext| {
        frame(visual);
        let paths = files.clone();
        visual.update(|window, cx| {
            drops::dispatch(DropEvent::Enter { paths, x, y }, &answers, window, cx);
            drops::dispatch(DropEvent::Over { x, y }, &answers, window, cx);
        });
        answers.get()
    };
    assert!(matches!(over(&mut visual), Answer::Accept(under) if under.name == "Work"));
    let dropped = DropEvent::Drop {
        paths: files.clone(),
        x,
        y,
        drag: testing::drag_for(DropEffect::Copy),
    };
    visual.update(|window, cx| drops::dispatch(dropped, &answers, window, cx));
    settle(&mut visual);
    assert_eq!(
        disk.ops(),
        [FileOp::Copy {
            sources: files.clone(),
            dest: WORK.into()
        }]
    );
    // Bug: the dragged picture named the folder under a dialog, where nothing can be dropped.
    visual.update(|window, cx| window.open_dialog(cx, |dialog, _, _| dialog));
    assert_eq!(over(&mut visual), Answer::Refuse);
}

#[gpui_kit::test]
fn it_is_for_recent_without_a_search(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _view, explorer, disk) = setup(cx, recent_visits(), false);
    disk.folder("shell:Recent", vec![]);
    visual.update(|_, cx| {
        explorer.update(cx, |e, cx| {
            e.navigate(Location::Place(Place::Recent), NavOptions::default(), cx);
        });
    });
    settle(&mut visual);
    explorer.read_with(&visual, |e, _| {
        let tab = e.pane_tab(0).expect("a tab");
        assert!(shown_for(tab), "Recent gets them");
    });
    visual.update(|_, cx| {
        explorer.update(cx, |e, cx| {
            // Recent itself has no folders to search: this is a search of the drive.
            e.run_find("report D:\\", &Wider::default(), cx).detach();
        });
    });
    settle(&mut visual);
    explorer.read_with(&visual, |e, _| {
        let tab = e.pane_tab(0).expect("a tab");
        assert!(tab.find.is_some(), "a search runs");
        assert!(!shown_for(tab), "its results do not get them");
    });
    visual.update(|_, cx| {
        explorer.update(cx, |e, cx| {
            e.navigate(Location::from_path(DOCS), NavOptions::default(), cx);
        });
    });
    settle(&mut visual);
    explorer.read_with(&visual, |e, _| assert!(!shown_for(e.pane_tab(0).expect("a tab"))));
}

/// The places' texts, to compare with the folders the tests write.
fn texts(places: impl IntoIterator<Item = Location>) -> Vec<String> {
    places.into_iter().map(|place| place.text().into_owned()).collect()
}
