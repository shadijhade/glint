//! The path over a pane: when it is there, where its folders and its menu go, and what it leaves out.

use super::*;
use crate::explorer::fake::{FakeDisk, file, folder};
use crate::testing;
use glint_model::location::Place;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{Modifiers, TestAppContext, VisualTestContext};
use std::cell::RefCell;
use std::rc::Rc;

/// A window holding the path over the second pane, with two panes open on `C:\Work\src` and the keyboard in the first.
fn open(cx: &mut TestAppContext) -> (Entity<PanePath>, VisualTestContext) {
    let disk = FakeDisk::new();
    disk.folder("C:\\", vec![folder("C:\\", "Work")]);
    disk.folder("C:\\Work", vec![folder("C:\\Work", "src")]);
    disk.folder("C:\\Work\\src", vec![file("C:\\Work\\src", "a.txt", 1, 0)]);
    for deep in [DEEP_1, DEEP_2, DEEP_3] {
        disk.folder(deep, Vec::new());
    }
    cx.update(|cx| {
        testing::init(cx);
        explorer::init_with(cx, disk.source());
    });
    let (path, visual) = cx.add_window_view(|window, cx| PanePath::new(1, window, cx));
    let mut visual = visual.clone();
    visual.run_until_parked();
    visual.update(|_, cx| {
        explorer::explorer(cx).update(cx, |e, cx| {
            e.toggle_dual(cx);
        });
    });
    visual.run_until_parked();
    for pane in [1, 0] {
        visual.update(|_, cx| places::go(&explorer::explorer(cx), pane, Location::parse("C:\\Work\\src"), cx));
        visual.run_until_parked();
    }
    (path, visual)
}

/// Folders under folders, with names of some length.
const DEEP_1: &str = "C:\\Work\\src\\components";
const DEEP_2: &str = "C:\\Work\\src\\components\\address bar";
const DEEP_3: &str = "C:\\Work\\src\\components\\address bar\\tests";

fn show(visual: &mut VisualTestContext, yes: bool) {
    visual.update(|_, cx| state::update(cx, |s| s.panes.paths = yes));
    testing::frames(visual);
}

/// Where each pane is, and which one the keyboard is in.
fn panes(visual: &mut VisualTestContext) -> (Vec<String>, usize) {
    visual.update(|_, cx| {
        let explorer = explorer::explorer(cx).read(cx);
        let at = |pane| explorer.pane_tab(pane).map(|tab| tab.location.text().into_owned());
        ((0..2).filter_map(at).collect(), explorer.active_pane())
    })
}

#[gpui_kit::test]
fn a_folder_of_the_path_opens_in_its_own_pane_without_picking_the_pane_first(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (_path, mut visual) = open(cx);
    assert!(
        !testing::has_id(&mut visual, ("pane-path", 1usize)),
        "only once Settings asks for it"
    );
    show(&mut visual, true);
    assert!(testing::has_id(&mut visual, ("pane-path", 1usize)));
    let (before, active) = panes(&mut visual);
    assert_eq!((before, active), (vec!["C:\\Work\\src".into(); 2], 0));
    testing::click(&mut visual, "pane-path-1-1");
    assert_eq!(panes(&mut visual), (vec!["C:\\Work\\src".into(), "C:\\Work".into()], 1));
    // One pane has the address bar to itself.
    visual.update(|_, cx| explorer::explorer(cx).update(cx, Explorer::toggle_dual));
    testing::frames(&mut visual);
    assert!(!testing::has_id(&mut visual, ("pane-path", 1usize)));
}

/// The menu of a folder of the path is the pane's: what is chosen from it happens in this pane.
#[gpui_kit::test]
fn a_right_click_on_a_folder_of_the_path_asks_for_its_menu_in_its_own_pane(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (path, mut visual) = open(cx);
    show(&mut visual, true);
    let asked: Rc<RefCell<Vec<PanePathEvent>>> = Rc::default();
    let sink = Rc::clone(&asked);
    visual.update(|_, cx| {
        cx.subscribe(&path, move |_, event: &PanePathEvent, _| {
            sink.borrow_mut().push(event.clone());
        })
        .detach();
    });
    let right_click = |visual: &mut VisualTestContext, id: ElementId| {
        let at = testing::by_id(visual, id).bounds().center();
        visual.simulate_mouse_down(at, MouseButton::Right, Modifiers::default());
        visual.simulate_mouse_up(at, MouseButton::Right, Modifiers::default());
        testing::frames(visual);
        at
    };
    assert_eq!(panes(&mut visual).1, 0);
    let at = right_click(&mut visual, "pane-path-1-1".into());
    let folder = Location::parse("C:\\Work");
    assert_eq!(asked.take(), [PanePathEvent::FolderMenu { folder, at }]);
    assert_eq!(panes(&mut visual), (vec!["C:\\Work\\src".into(); 2], 1));
    // This PC has no head, so its own name is in the line.
    visual.update(|_, cx| places::go(&explorer::explorer(cx), 1, Location::default(), cx));
    testing::frames(&mut visual);
    let at = right_click(&mut visual, ("pane-path-here", 1usize).into());
    let folder = Location::default();
    assert_eq!(asked.take(), [PanePathEvent::FolderMenu { folder, at }]);
}

#[gpui_kit::test]
fn over_a_head_the_line_has_only_the_folders_above_and_a_drive_has_no_line(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (_path, mut visual) = open(cx);
    show(&mut visual, true);
    // The head under it says "src" and has the menu of drives and places.
    assert!(testing::has_id(&mut visual, "pane-path-1-0"));
    assert!(testing::has_id(&mut visual, "pane-path-1-1"));
    assert!(!testing::has_id(&mut visual, ("pane-path-here", 1usize)));
    assert!(!testing::has_id(&mut visual, ("pane-path-places", 1usize)));
    testing::click(&mut visual, "pane-path-1-0");
    testing::frames(&mut visual);
    assert_eq!(panes(&mut visual).0[1], "C:\\");
    assert!(
        !testing::has_id(&mut visual, ("pane-path", 1usize)),
        "nothing is above a drive"
    );
    // This PC has no head, so its line is whole.
    visual.update(|_, cx| places::go(&explorer::explorer(cx), 1, Location::default(), cx));
    testing::frames(&mut visual);
    assert!(testing::has_id(&mut visual, ("pane-path-here", 1usize)));
    assert!(testing::has_id(&mut visual, ("pane-path-places", 1usize)));
}

#[gpui_kit::test]
fn its_menu_of_places_opens_one_in_that_pane(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (path, mut visual) = open(cx);
    show(&mut visual, true);
    // This PC has no head to open the menu from.
    visual.update(|_, cx| places::go(&explorer::explorer(cx), 1, Location::default(), cx));
    testing::frames(&mut visual);
    testing::click(&mut visual, ("pane-path-places", 1usize));
    let names = path.read_with(&visual, |path, cx| path.places.menu().map(|menu| menu.rows(cx)));
    let names: Vec<String> = names.expect("it is open").into_iter().map(|(name, _)| name).collect();
    assert!(names.contains(&"Recycle Bin".to_string()), "{names:?}");
    let at = names
        .iter()
        .position(|name| name == "Recycle Bin")
        .expect("the bin is there");
    for _ in 0..at {
        testing::press(&mut visual, "down");
    }
    testing::press(&mut visual, "enter");
    let bin = Location::Place(Place::RecycleBin).text().into_owned();
    assert_eq!(panes(&mut visual), (vec!["C:\\Work\\src".into(), bin], 1));
}

/// The folders are made for the width the line has in the frame that draws it: a pane made narrower at once
/// (a third opens, the preview comes beside it) shows no frame of the folders it had room for before.
#[gpui_kit::test]
fn the_folders_are_right_in_the_first_frame_of_a_new_width(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (_path, mut visual) = open(cx);
    show(&mut visual, true);
    visual.update(|_, cx| places::go(&explorer::explorer(cx), 1, Location::parse(DEEP_3), cx));
    testing::frames(&mut visual);
    // What the frame on screen shows, without drawing another: which folders, and whether the "…" is there.
    let shown = |visual: &mut VisualTestContext| {
        visual.update(|window, _| {
            let folders: Vec<bool> = (0..5)
                .map(|i| {
                    window
                        .try_find(SharedString::from(format!("pane-path-1-{i}")))
                        .is_some()
                })
                .collect();
            (folders, window.try_find(("pane-path-above", 1usize)).is_some())
        })
    };
    let whole = shown(&mut visual);
    assert_eq!(whole, (vec![true; 5], false), "a wide pane has them all");
    let mut seen = vec![whole];
    // Narrower by steps, then wide again at once.
    for width in (5..=30u16).rev().map(|step| step * 30).chain([900]) {
        // The resize draws one frame.
        visual.simulate_resize(size(px(f32::from(width)), px(400.)));
        let first = shown(&mut visual);
        testing::frames(&mut visual);
        assert_eq!(first, shown(&mut visual), "at {width}");
        if !seen.contains(&first) {
            seen.push(first);
        }
    }
    assert!(seen.len() >= 3, "the widths ask for different folds: {seen:?}");
}

#[test]
fn the_folders_with_no_room_are_left_out_from_the_start_and_the_one_shown_never_is() {
    assert_eq!(left_out(&[], 10., 100.), 0);
    assert_eq!(
        left_out(&[40., 40., 20.], 10., 100.),
        0,
        "all of them fit, to the pixel"
    );
    // The "…" takes its room once one is left out.
    assert_eq!(left_out(&[40., 40., 20.], 10., 99.), 1);
    assert_eq!(left_out(&[40., 40., 20.], 10., 69.), 2);
    // Too narrow for the one shown: it is alone, and cut.
    assert_eq!(left_out(&[40., 40., 200.], 10., 50.), 2);
    assert_eq!(left_out(&[200.], 10., 50.), 0);
}
