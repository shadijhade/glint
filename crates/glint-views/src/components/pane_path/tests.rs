//! The path over a pane: when it is there, where its folders and its menu go, and what it leaves out.

use super::*;
use crate::explorer::fake::{FakeDisk, file, folder};
use crate::testing;
use glint_model::location::Place;
use gpui_kit::{TestAppContext, VisualTestContext};

/// A window holding the path over the second pane, with two panes open on `C:\Work\src` and the keyboard in the first.
fn open(cx: &mut TestAppContext) -> (Entity<PanePath>, VisualTestContext) {
    let disk = FakeDisk::new();
    disk.folder("C:\\", vec![folder("C:\\", "Work")]);
    disk.folder("C:\\Work", vec![folder("C:\\Work", "src")]);
    disk.folder("C:\\Work\\src", vec![file("C:\\Work\\src", "a.txt", 1, 0)]);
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
