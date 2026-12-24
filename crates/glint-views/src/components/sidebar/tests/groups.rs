//! Pinned groups in the sidebar: listed under Pinned, opened with a click, renamed and taken off from their menu.

use super::*;
use glint_model::mosaic::{Side, Spot};

impl World {
    /// Tiles `folder` beside what is on screen.
    fn tile(&mut self, folder: &str) {
        let folder = Location::parse(folder);
        self.explorer
            .update(&mut self.cx, |e, cx| e.tile_folder(folder, &Spot::Edge(Side::End), cx));
        self.cx.run_until_parked();
        self.frame();
    }

    /// Pins the group that is on screen.
    fn pin_group(&mut self) {
        let explorer = self.explorer.clone();
        self.cx.update(|_, cx| {
            let lead = explorer.read(cx).lead_of(explorer.read(cx).active_tab_id());
            crate::components::sidebar::groups::pin(lead, cx);
        });
        self.cx.run_until_parked();
        self.frame();
    }

    /// The groups that are listed, and whether each is what is on screen.
    fn groups(&mut self) -> Vec<(String, bool)> {
        let rows = self.rows().into_iter();
        rows.filter_map(|row| match row {
            Row::Group(group) => Some((group.name, group.active)),
            _ => None,
        })
        .collect()
    }

    /// The folders on screen, in the order they read in.
    fn on_screen(&mut self) -> Vec<String> {
        self.explorer.read_with(&self.cx, |e, _| {
            let panes = e.mosaic().panes().into_iter().filter_map(|pane| e.pane_tab(pane));
            panes.map(|tab| tab.location.base_name().into_owned()).collect()
        })
    }

    fn right_click_group(&mut self) {
        let ix = self
            .rows()
            .iter()
            .position(|row| matches!(row, Row::Group(_)))
            .expect("a group");
        self.right_click(("group", ix));
    }
}

#[gpui_kit::test]
fn a_pinned_group_is_under_pinned_and_opens_with_a_click(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    w.tile(DOCS);
    w.pin_group();
    assert_eq!(w.groups(), [("me and Documents".to_string(), true)]);
    let names = w.names();
    let at = names
        .iter()
        .position(|name| name == "[me and Documents]")
        .expect("it is listed");
    assert_eq!(
        names[at - 1],
        "# Pinned",
        "a title of its own for as long as nothing else is pinned"
    );

    // Closed, it is there to be opened again: as it was, in a tab of its own.
    w.explorer.update(&mut w.cx, |e, cx| {
        let group = e.lead_of(e.active_tab_id());
        e.new_tab(None, cx);
        e.close_tab(Some(group), cx);
    });
    w.cx.run_until_parked();
    w.frame();
    assert_eq!(w.groups(), [("me and Documents".to_string(), false)]);
    w.click("me and Documents");
    assert_eq!(
        (w.on_screen(), w.groups()[0].1),
        (vec!["me".into(), "Documents".into()], true)
    );
    // A second click shows the same one.
    let tabs = |w: &World| w.explorer.read_with(&w.cx, |e, _| e.tabs().count());
    let before = tabs(&w);
    w.explorer.update(&mut w.cx, |e, cx| e.select_tab(1, cx));
    w.click("me and Documents");
    assert_eq!((tabs(&w), w.on_screen().len()), (before, 2));
}

/// A group has a line of its own, and begins where what is over it does. By itself it has nothing to lay out as tiles.
#[gpui_kit::test]
fn a_pinned_group_begins_where_the_folders_over_it_do_as_tiles_too(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut w = world(cx);
    w.tile(DOCS);
    w.pin_group();
    assert!(!w.has("Show Pinned as tiles"));
    w.pin("D:\\Work");
    for tiles in [false, true] {
        w.cx.update(|_, cx| state::update(cx, |s| s.pinned.tiles = tiles));
        w.cx.run_until_parked();
        w.frame();
        let rows = w.rows();
        let group = rows.iter().find_map(|row| match row {
            Row::Group(group) => Some(group.clone()),
            _ => None,
        });
        let pin = rows.iter().find_map(|row| match row {
            Row::Place(place) if place.is_pin() => Some(Sidebar::along_place(place).start),
            _ => None,
        });
        assert_eq!(group.map(|group| Sidebar::along_group(&group).start), pin);
    }
}

#[gpui_kit::test]
fn a_pinned_group_is_renamed_and_taken_off_from_its_menu(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    w.tile(DOCS);
    w.pin_group();
    w.right_click_group();
    w.choose("Rename in sidebar…");
    assert!(w.has("Rename in sidebar"));
    w.cx.update(|window, cx| window.input("Work", cx));
    w.cx.run_until_parked();
    w.press("enter");
    w.frame();
    assert_eq!(w.groups(), [("Work".to_string(), true)]);
    // What is changed of the group while it is open is kept.
    w.tile("C:\\");
    let kept = |w: &mut World| {
        w.cx.update(|_, cx| {
            persistence::pinned_sets(cx)
                .iter()
                .map(|kept| kept.set.folders.paths.len())
                .collect::<Vec<_>>()
        })
    };
    assert_eq!(kept(&mut w), [3]);
    w.right_click_group();
    w.choose("Unpin group");
    assert!(w.groups().is_empty() && !w.names().contains(&"# Pinned".to_string()));
    assert_eq!(w.on_screen().len(), 3, "it stays open");
}
