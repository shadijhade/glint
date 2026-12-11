//! Tests of what a pane keeps for as long as its views live.

use super::Workspace;
use crate::explorer::fake::{FakeDisk, file};
use crate::explorer::{self, Explorer};
use crate::kit::prelude::*;
use crate::testing;
use glint_model::location::Location;

/// A window on one folder of a fake disk.
fn open_workspace(cx: &mut TestAppContext) -> (VisualTestContext, Entity<Workspace>) {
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

/// Each time dual view opens it makes the second pane's views and their subscriptions: closing it must let both go,
/// or every toggle would keep another set of dead subscriptions for the window's life.
#[gpui_kit::test]
fn the_second_panes_subscriptions_go_with_its_views(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, workspace) = open_workspace(cx);
    let held = |visual: &VisualTestContext| {
        workspace.read_with(visual, |workspace, _| {
            workspace.panes[1].as_ref().map_or(0, |pane| pane.subscriptions.len())
        })
    };
    let mut first = None;
    for round in 0..2 {
        visual.update(|_, cx| explorer::explorer(cx).update(cx, Explorer::toggle_dual));
        visual.run_until_parked();
        let count = held(&visual);
        assert!(count > 0, "round {round}: the second pane holds its subscriptions");
        let expected = *first.get_or_insert(count);
        assert_eq!(
            count, expected,
            "round {round}: a reopened pane holds the same set, not more"
        );
        visual.update(|_, cx| explorer::explorer(cx).update(cx, Explorer::toggle_dual));
        visual.run_until_parked();
        assert!(
            workspace.read_with(&visual, |workspace, _| workspace.panes[1].is_none()),
            "round {round}: closing dual view let the second pane go"
        );
    }
}
