//! Headless tests of the grid's tile size (`tiles.rs`): a tab that is zoomed has its own, and the rest follow Settings.

use super::fake::*;
use super::*;
use crate::testing;
use glint_model::grid::{GridRoom, TileSize};
use glint_model::location::Location;
use glint_model::store::Workspace;
use gpui_kit::{Entity, TestAppContext};

struct Harness {
    explorer: Entity<Explorer>,
}

impl ExplorerRig for Harness {
    fn explorer(&self) -> &Entity<Explorer> {
        &self.explorer
    }
}

impl Harness {
    /// How big the tiles of the tab on screen in each pane are.
    fn panes(&self, cx: &TestAppContext) -> Vec<TileSize> {
        self.explorer.read_with(cx, |e, cx| {
            e.visible_tabs()
                .into_iter()
                .map(|id| e.tile_size(Some(id), cx))
                .collect()
        })
    }

    /// The active tab's tiles.
    fn tiles(&self, cx: &TestAppContext) -> TileSize {
        self.explorer.read_with(cx, |e, cx| e.tile_size(None, cx))
    }
}

fn setting(cx: &mut TestAppContext) -> TileSize {
    cx.update(|cx| crate::state::settings(cx).tile_size)
}

/// An explorer on `C:\a`.
fn harness(cx: &mut TestAppContext) -> Harness {
    let (explorer, disk, _) = explorer_on_disk(cx);
    disk.folder("C:\\a", vec![file("C:\\a", "one.png", 1, 1)]);
    disk.folder("C:\\b", vec![file("C:\\b", "two.png", 1, 1)]);
    let h = Harness { explorer };
    assert!(h.task(cx, |e, cx| {
        e.navigate_task(Location::parse("C:\\a"), NavOptions::default(), cx)
    }));
    h
}

#[gpui_kit::test]
fn zooming_steps_the_tabs_own_size_and_leaves_settings_alone(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert_eq!(h.tiles(cx), TileSize::Medium);
    h.run(cx, |e, cx| e.zoom_grid(1, None, cx));
    assert_eq!(h.tiles(cx), TileSize::MediumPlus);
    h.run(cx, |e, cx| e.zoom_grid(99, None, cx));
    assert_eq!(h.tiles(cx), TileSize::Gigantic, "clamped at the biggest");
    h.run(cx, |e, cx| e.zoom_grid(0, None, cx));
    assert_eq!(h.tiles(cx), TileSize::Medium, "0 is medium again");
    assert_eq!(setting(cx), TileSize::Medium);
    assert_eq!(
        h.read(cx, |e| e.active_tab().and_then(|t| t.tiles)),
        None,
        "it follows Settings again"
    );
}

/// In a pane 400 px wide the sizes from Medium to Large all have three tiles to a row, and those from Huge on one: a zoom
/// from one to another of those would show nothing.
#[gpui_kit::test]
fn a_zoom_passes_over_the_sizes_that_look_the_same_in_its_pane(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    h.run(cx, Explorer::toggle_dual);
    h.run(cx, |e, _| {
        for (pane, width) in [(0, 400.0), (1, 1900.0)] {
            let room = GridRoom {
                width,
                height: None,
                rem: 16.0,
                scale: 1.0,
                names: true,
                photos: false,
            };
            e.set_grid_room(pane, room);
        }
    });
    let zoom = |cx: &mut TestAppContext, steps: i64| {
        h.run(cx, |e, cx| {
            for pane in [0, 1] {
                e.zoom_grid(steps, Some(e.pane_tab_id(pane)), cx);
            }
        });
        h.panes(cx)
    };
    assert_eq!(zoom(cx, 1), [TileSize::LargePlus, TileSize::MediumPlus]);
    assert_eq!(zoom(cx, -1), [TileSize::Large, TileSize::Medium]);
    assert_eq!(zoom(cx, 2), [TileSize::Huge, TileSize::Large]);
    assert_eq!(
        zoom(cx, 1),
        [TileSize::Huge, TileSize::LargePlus],
        "no bigger on the left"
    );
}

/// Issue 26: the wheel over one pane changed both.
#[gpui_kit::test]
fn each_pane_is_zoomed_by_itself(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    h.run(cx, Explorer::toggle_dual);
    assert_eq!(h.panes(cx), [TileSize::Medium, TileSize::Medium]);
    // The right pane, which is the active one, then the left one by its tab.
    h.run(cx, |e, cx| e.zoom_grid(2, None, cx));
    assert_eq!(h.panes(cx), [TileSize::Medium, TileSize::Large]);
    h.run(cx, |e, cx| {
        let left = e.pane_tab_id(0);
        e.zoom_grid(-1, Some(left), cx);
    });
    assert_eq!(h.panes(cx), [TileSize::SmallPlus, TileSize::Large]);
}

#[gpui_kit::test]
fn a_tab_made_from_another_takes_its_size_over(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    h.run(cx, |e, cx| e.set_tile_size(TileSize::Huge, None, cx));
    let first = h.read(cx, Explorer::active_tab_id);
    h.run(cx, |e, cx| e.new_tab(None, cx));
    assert_eq!(h.tiles(cx), TileSize::Huge, "a new tab");
    h.run(cx, |e, cx| e.set_tile_size(TileSize::Small, None, cx));
    h.run(cx, |e, cx| e.duplicate_tab(first, cx));
    assert_eq!(
        h.tiles(cx),
        TileSize::Huge,
        "a copy of the first tab, not of the active one"
    );
    h.run(cx, |e, cx| e.close_tab(None, cx));
    h.run(cx, Explorer::reopen_closed_tab);
    assert_eq!(h.tiles(cx), TileSize::Huge, "brought back");
    h.run(cx, Explorer::toggle_dual);
    assert_eq!(h.panes(cx), [TileSize::Huge, TileSize::Huge], "the second pane");
}

#[gpui_kit::test]
fn a_size_chosen_in_settings_is_every_tabs(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    h.run(cx, Explorer::toggle_dual);
    h.run(cx, |e, cx| e.set_tile_size(TileSize::Huge, None, cx));
    // Any other setting leaves the zoomed tab its size.
    cx.update(|cx| crate::state::update(cx, |settings| settings.show_hidden = true));
    cx.run_until_parked();
    assert_eq!(h.panes(cx), [TileSize::Medium, TileSize::Huge]);
    cx.update(|cx| crate::state::update(cx, |settings| settings.tile_size = TileSize::Large));
    cx.run_until_parked();
    assert_eq!(h.panes(cx), [TileSize::Large, TileSize::Large]);
}

#[gpui_kit::test]
fn a_workspace_keeps_the_size_of_each_tab(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    h.run(cx, |e, cx| e.set_tile_size(TileSize::Huge, None, cx));
    let (session, scrolls) = h.read(cx, Explorer::workspace_layout);
    assert_eq!(session.panes[0].tiles, Some(vec![Some(TileSize::Huge)]));
    let kept = Workspace {
        session,
        scrolls,
        ..Workspace::default()
    };
    h.run(cx, |e, cx| e.zoom_grid(0, None, cx));
    assert_eq!(
        h.read(cx, Explorer::workspace_layout).0.panes[0].tiles,
        None,
        "nothing to keep"
    );
    // The tab that shows the folder already is the one that stays, and it has the size again.
    assert!(h.run(cx, |e, cx| e.apply_workspace(&kept, cx)));
    assert_eq!(h.tiles(cx), TileSize::Huge);
    // So does one opened for it.
    assert!(h.task(cx, |e, cx| {
        e.navigate_task(Location::parse("C:\\b"), NavOptions::default(), cx)
    }));
    h.run(cx, |e, cx| e.zoom_grid(0, None, cx));
    assert!(h.run(cx, |e, cx| e.apply_workspace(&kept, cx)));
    assert_eq!((h.path(cx).as_str(), h.tiles(cx)), ("C:\\a", TileSize::Huge));
}
