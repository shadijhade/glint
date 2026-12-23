//! Headless tests of how the panes are laid out (`mosaic.rs`): the arrangement, its seams, and what is kept of it.

use super::fake::*;
use super::*;
use crate::testing;
use glint_model::location::Location;
use glint_model::mosaic::{Axis, Mosaic, Rect, Room, Side, Spot};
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
    /// Where each pane on screen is in [`ROOM`].
    fn laid(&self, cx: &TestAppContext) -> Vec<(usize, Rect)> {
        self.read(cx, |e| e.mosaic().laid(&ROOM).panes)
    }
}

/// A room of 1000 by 600 with nothing between the panes.
const ROOM: Room = Room {
    rect: Rect {
        x: 0.0,
        y: 0.0,
        w: 1000.0,
        h: 600.0,
    },
    gap: 0.0,
    least: 100.0,
    rtl: false,
};

/// An explorer on `C:\a`.
fn harness(cx: &mut TestAppContext) -> Harness {
    let (explorer, disk, _) = explorer_on_disk(cx);
    disk.folder("C:\\a", vec![file("C:\\a", "one.png", 1, 1)]);
    let h = Harness { explorer };
    assert!(h.task(cx, |e, cx| {
        e.navigate_task(Location::parse("C:\\a"), NavOptions::default(), cx)
    }));
    h
}

/// Two panes, the second over the first.
fn stacked() -> Mosaic<usize> {
    let mut mosaic = Mosaic::of(0);
    assert!(mosaic.place(1, &Spot::Edge(Side::Top)));
    mosaic
}

fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::new(x, y, w, h)
}

#[gpui_kit::test]
fn two_panes_are_side_by_side_until_they_are_arranged(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert_eq!(h.read(cx, |e| e.mosaic().clone()), Mosaic::of(0));
    h.run(cx, Explorer::toggle_dual);
    assert_eq!(
        h.laid(cx),
        [(0, rect(0., 0., 500., 600.)), (1, rect(500., 0., 500., 600.))]
    );

    assert!(h.run(cx, |e, cx| e.set_mosaic(stacked(), cx)));
    assert_eq!(
        h.laid(cx),
        [(1, rect(0., 0., 1000., 300.)), (0, rect(0., 300., 1000., 300.))]
    );
    // Not a mosaic of the panes on screen: one pane, and three.
    let mut three = stacked();
    assert!(three.place(2, &Spot::Edge(Side::End)));
    for other in [Mosaic::of(0), three] {
        assert!(!h.run(cx, |e, cx| e.set_mosaic(other, cx)));
    }
    assert_eq!(h.read(cx, |e| e.mosaic().clone()), stacked());

    // The second pane out of sight and back: as it was arranged.
    h.run(cx, Explorer::toggle_dual);
    assert_eq!(h.read(cx, |e| e.mosaic().clone()), Mosaic::of(0));
    h.run(cx, Explorer::toggle_dual);
    assert_eq!(h.read(cx, |e| e.mosaic().clone()), stacked());
}

#[gpui_kit::test]
fn a_seam_is_dragged_and_evened_out(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    h.run(cx, Explorer::toggle_dual);
    let seam = h.read(cx, |e| e.mosaic().laid(&ROOM).seams).remove(0);
    assert_eq!(seam.axis, Axis::Row);
    h.run(cx, |e, cx| e.drag_seam(&seam.seam, 300.0, &ROOM, cx));
    assert_eq!(
        h.laid(cx),
        [(0, rect(0., 0., 300., 600.)), (1, rect(300., 0., 700., 600.))]
    );
    assert!(
        h.read(cx, Explorer::first_share)
            .is_some_and(|share| (share - 0.3).abs() < 1e-4)
    );
    h.run(cx, Explorer::seam_released);
    h.run(cx, |e, cx| e.even_out_seam(&seam.seam, cx));
    assert_eq!(
        h.laid(cx),
        [(0, rect(0., 0., 500., 600.)), (1, rect(500., 0., 500., 600.))]
    );
}

#[gpui_kit::test]
fn settings_split_is_the_first_panes_share_of_two(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    // Said before there are two panes, it holds for them once there are.
    h.run(cx, |e, cx| e.set_first_share(Some(0.3), cx));
    assert_eq!(
        (h.read(cx, |e| e.mosaic().clone()), h.read(cx, Explorer::first_share)),
        (Mosaic::of(0), None)
    );
    h.run(cx, Explorer::toggle_dual);
    assert_eq!(
        h.laid(cx),
        [(0, rect(0., 0., 300., 600.)), (1, rect(300., 0., 700., 600.))]
    );
    h.run(cx, |e, cx| e.set_first_share(None, cx));
    assert_eq!(
        h.laid(cx),
        [(0, rect(0., 0., 500., 600.)), (1, rect(500., 0., 500., 600.))]
    );

    // The first is the one that reads first, whichever way they go.
    assert!(h.run(cx, |e, cx| e.set_mosaic(stacked(), cx)));
    h.run(cx, |e, cx| e.set_first_share(Some(0.25), cx));
    assert_eq!(
        h.laid(cx),
        [(1, rect(0., 0., 1000., 150.)), (0, rect(0., 150., 1000., 450.))]
    );
}

#[gpui_kit::test]
fn the_arrangement_is_kept_with_the_session_and_comes_back(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert_eq!(h.read(cx, |e| e.session_now().mosaic), None, "a single pane has none");
    h.run(cx, Explorer::toggle_dual);
    assert!(h.run(cx, |e, cx| e.set_mosaic(stacked(), cx)));
    let session = h.read(cx, Explorer::session_now);
    assert_eq!(session.mosaic, Some(stacked().saved()));

    // Another window's explorer takes it from the session.
    let other = harness(cx);
    assert!(other.run(cx, |e, _| e.restore_session(&session)));
    assert_eq!(other.read(cx, |e| e.mosaic().clone()), stacked());
    // A session kept before panes had a mosaic, and one whose mosaic is of other panes: side by side.
    for mosaic in [None, Some(Mosaic::of(0).saved())] {
        let older = glint_model::store::Session {
            mosaic,
            ..session.clone()
        };
        assert!(other.run(cx, |e, _| e.restore_session(&older)));
        assert_eq!(
            other.laid(cx),
            [(0, rect(0., 0., 500., 600.)), (1, rect(500., 0., 500., 600.))]
        );
    }
}
