//! Tests of what a pane keeps for as long as its views live.

use super::Workspace;
use crate::explorer::fake::{FakeDisk, file};
use crate::explorer::{self, Explorer};
use crate::kit::prelude::*;
use crate::testing;
use glint_model::location::Location;
use gpui_kit::test::TestWindowExt as _;

/// A window on one folder of a fake disk.
pub(super) fn open_workspace(cx: &mut TestAppContext) -> (VisualTestContext, Entity<Workspace>) {
    let disk = FakeDisk::new();
    disk.folder("C:\\Work", vec![file("C:\\Work", "notes.txt", 120, 0)]);
    cx.update(|cx| {
        testing::init(cx);
        explorer::init_with(cx, disk.source());
    });
    let (mut visual, workspace) = testing::open_window(cx, |window, cx| cx.new(|cx| Workspace::new(window, cx)));
    visual.update(|_, cx| {
        explorer::explorer(cx).update(cx, |e, cx| {
            e.init_explorer(
                vec![explorer::LaunchTarget {
                    path: Location::from_path("C:\\Work"),
                    select: None,
                }],
                cx,
            )
            .detach();
        });
    });
    visual.run_until_parked();
    (visual, workspace)
}

/// How many subscriptions the window holds itself.
#[expect(
    clippy::used_underscore_binding,
    reason = "the field is held for its subscriptions' Drop, and the test counts them"
)]
fn held(visual: &VisualTestContext, workspace: &Entity<Workspace>) -> usize {
    workspace.read_with(visual, |workspace, _| workspace._subscriptions.len())
}

/// Each time dual view opens it makes the second pane's views and their subscriptions: closing it must let both go,
/// or every toggle would keep another set of dead subscriptions for the window's life.
#[gpui_kit::test]
fn the_second_panes_subscriptions_go_with_its_views(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, workspace) = open_workspace(cx);
    let before = held(&visual, &workspace);
    for round in 0..2 {
        visual.update(|_, cx| explorer::explorer(cx).update(cx, Explorer::toggle_dual));
        visual.run_until_parked();
        assert!(
            workspace.read_with(&visual, |workspace, _| {
                workspace.panes[1]
                    .as_ref()
                    .is_some_and(|pane| !pane.subscriptions.is_empty())
            }),
            "round {round}: dual view made the second pane, which holds its subscriptions"
        );
        visual.update(|_, cx| explorer::explorer(cx).update(cx, Explorer::toggle_dual));
        visual.run_until_parked();
        assert!(
            workspace.read_with(&visual, |workspace, _| workspace.panes[1].is_none()),
            "round {round}: closing dual view let the second pane go"
        );
        assert_eq!(
            held(&visual, &workspace),
            before,
            "round {round}: the window kept nothing of the dropped pane"
        );
    }
}

/// Where pane `pane` is drawn.
fn pane_at(visual: &mut VisualTestContext, id: &'static str, pane: usize) -> Bounds<Pixels> {
    visual.update(|window, cx| {
        window.render_frame(cx);
        window.find((id, pane)).bounds()
    })
}

/// The second pane is carried by its head to the foot of the window: the two are one above the other from then on,
/// and Settings' split, which is for two panes side by side or stacked alike, is their share still.
#[gpui_kit::test]
fn a_pane_carried_by_its_head_is_laid_out_where_it_lands(cx: &mut TestAppContext) {
    use glint_model::mosaic::Side;

    let _guard = testing::lock();
    let (mut visual, _workspace) = open_workspace(cx);
    visual.update(|_, cx| explorer::explorer(cx).update(cx, Explorer::toggle_dual));
    visual.run_until_parked();
    let (first, second) = (pane_at(&mut visual, "pane", 0), pane_at(&mut visual, "pane", 1));
    assert!(
        second.left() > first.right() && second.top() == first.top(),
        "side by side: {first:?} and {second:?}"
    );
    let along = |visual: &VisualTestContext| visual.read(|cx| explorer::explorer(cx).read(cx).mosaic().along(1));
    assert_eq!(along(&visual), Some(Side::End));

    let head = pane_at(&mut visual, "pane-grip", 1);
    let hold = point(head.right() - px(24.), head.top() + px(8.));
    let foot = point(first.left() + px(120.), first.bottom() - px(60.));
    visual.simulate_mouse_down(hold, MouseButton::Left, Modifiers::default());
    visual.simulate_mouse_move(hold + point(px(0.), px(24.)), MouseButton::Left, Modifiers::default());
    assert!(visual.update(|_, cx| cx.has_active_drag()), "the pane is carried");
    visual.simulate_mouse_move(foot, MouseButton::Left, Modifiers::default());
    visual.simulate_mouse_up(foot, MouseButton::Left, Modifiers::default());
    visual.run_until_parked();

    assert_eq!(along(&visual), Some(Side::Bottom));
    let (first, second) = (pane_at(&mut visual, "pane", 0), pane_at(&mut visual, "pane", 1));
    assert!(
        second.top() > first.bottom() && second.left() == first.left() && second.size.width == first.size.width,
        "one above the other: {first:?} and {second:?}"
    );
    // The seam between them is theirs to drag, and Settings keep the share for what reads it there.
    visual.update(|_, cx| {
        crate::state::update(cx, |settings| settings.dual_split = Some(0.25));
    });
    visual.run_until_parked();
    let (first, second) = (pane_at(&mut visual, "pane", 0), pane_at(&mut visual, "pane", 1));
    assert!(
        first.size.height * 2. < second.size.height,
        "a quarter of the height: {first:?} and {second:?}"
    );
}
