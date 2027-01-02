//! Tests of what a pane keeps for as long as its views live.

use super::Workspace;
use crate::actions;
use crate::explorer::fake::{FakeDisk, file, folder};
use crate::explorer::{self, Explorer};
use crate::kit::prelude::*;
use crate::testing;
use glint_model::location::Location;
use glint_model::mosaic::{Arrangement, Side, Spot};
use glint_model::style::TabsAt;
use gpui_kit::test::TestWindowExt as _;

/// A window on one folder of a fake disk.
pub(super) fn open_workspace(cx: &mut TestAppContext) -> (VisualTestContext, Entity<Workspace>) {
    let disk = FakeDisk::new();
    disk.folder("C:\\", vec![folder("C:\\", "Work")]);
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
                workspace.views(1).is_some_and(|pane| !pane.subscriptions.is_empty())
            }),
            "round {round}: dual view made the second pane, which holds its subscriptions"
        );
        visual.update(|_, cx| explorer::explorer(cx).update(cx, Explorer::toggle_dual));
        visual.run_until_parked();
        assert!(
            workspace.read_with(&visual, |workspace, _| workspace.views(1).is_none()),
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

/// A right click on a folder of the path, in the address bar and over a pane, has that folder's menu, and what is chosen
/// there happens in the pane whose path it is ([#143](https://github.com/shadijhade/glint/issues/143)).
#[gpui_kit::test]
fn a_folder_of_a_path_opens_in_a_new_tab_from_its_menu(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _workspace) = open_workspace(cx);
    visual.update(|_, cx| {
        crate::state::update(cx, |settings| settings.panes.paths = true);
        explorer::explorer(cx).update(cx, |explorer, cx| {
            explorer.toggle_dual(cx);
            explorer.focus_pane(0, cx);
        });
    });
    visual.run_until_parked();
    let tabs = |visual: &VisualTestContext| -> Vec<usize> {
        visual.read(|cx| {
            let explorer = explorer::explorer(cx).read(cx);
            explorer.panes().iter().map(|pane| pane.tabs.len()).collect()
        })
    };
    assert_eq!(tabs(&visual), [1, 1]);
    let parts: [(ElementId, [usize; 2]); 2] = [
        (("address-crumb", 0usize).into(), [2, 1]),
        ("pane-path-1-0".into(), [2, 2]),
    ];
    for (part, after) in parts {
        let at = testing::by_id(&mut visual, part).bounds().center();
        visual.simulate_mouse_down(at, MouseButton::Right, Modifiers::default());
        visual.simulate_mouse_up(at, MouseButton::Right, Modifiers::default());
        visual.run_until_parked();
        testing::click_label(&mut visual, "Open in new tab");
        visual.run_until_parked();
        assert_eq!(tabs(&visual), after);
    }
}

/// A folder with more files than its pane has room for shows no empty part to right-click. The pane's head has the folder's
/// menu too, and what is chosen there happens in that pane ([#221](https://github.com/shadijhade/glint/issues/221)).
#[gpui_kit::test]
fn a_right_click_on_a_panes_head_has_the_menu_of_its_folder(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _workspace) = open_workspace(cx);
    act(&mut visual, |explorer, cx| {
        explorer.toggle_dual(cx);
        explorer.focus_pane(0, cx);
    });
    let at = pane_at(&mut visual, "pane-head", 1).center();
    visual.simulate_mouse_down(at, MouseButton::Right, Modifiers::default());
    visual.simulate_mouse_up(at, MouseButton::Right, Modifiers::default());
    visual.run_until_parked();
    testing::click_label(&mut visual, "Select all");
    visual.run_until_parked();
    let selected = visual.read(|cx| {
        let explorer = explorer::explorer(cx).read(cx);
        [0, 1].map(|pane| explorer.pane_tab(pane).map_or(0, |tab| tab.selection.len()))
    });
    assert_eq!(selected, [0, 1]);
}

/// Where a list of tabs is drawn.
fn list_at(visual: &mut VisualTestContext, list: &'static str) -> Bounds<Pixels> {
    visual.update(|window, cx| {
        window.render_frame(cx);
        window.find(list).bounds()
    })
}

/// Bug: with the tabs in a row, each pane's list had half of it, wherever the seam between the panes was
/// ([#125](https://github.com/shadijhade/glint/issues/125)).
#[gpui_kit::test]
fn the_tabs_of_the_second_pane_go_along_with_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _workspace) = open_workspace(cx);
    visual.simulate_resize(size(px(2200.), px(800.)));
    act(&mut visual, Explorer::toggle_dual);
    for &tabs in TabsAt::ALL.iter().filter(|&&tabs| tabs != TabsAt::Sidebar) {
        for (rtl, share) in [(false, 0.3), (false, 0.7), (true, 0.3), (true, 0.7)] {
            testing::set_rtl(rtl);
            visual.update(|_, cx| {
                crate::state::update(cx, |settings| {
                    settings.style.tabs = tabs;
                    settings.dual_split = Some(share);
                });
            });
            visual.run_until_parked();
            let (list, pane) = (list_at(&mut visual, "tab-strip-1"), pane_at(&mut visual, "pane", 1));
            let after = if rtl {
                pane.right() - list.right()
            } else {
                list.left() - pane.left()
            };
            assert!(
                after >= px(0.) && after < px(40.),
                "{tabs:?}, {share}, rtl {rtl}: {list:?} over {pane:?}"
            );
        }
        testing::set_rtl(false);
        // The panes change places, and their tabs with them.
        act(&mut visual, Explorer::swap_panes);
        let (list, pane) = (list_at(&mut visual, "tab-strip-0"), pane_at(&mut visual, "pane", 0));
        let other = list_at(&mut visual, "tab-strip-1");
        assert!(pane.left() > pane_at(&mut visual, "pane", 1).left());
        assert!(
            list.left() >= pane.left() && list.left() < pane.left() + px(40.) && other.right() <= list.left(),
            "{tabs:?}: {list:?} over {pane:?}, after {other:?}"
        );
        act(&mut visual, Explorer::swap_panes);
        // So they do when the window gets another size.
        visual.simulate_resize(size(px(1900.), px(800.)));
        visual.run_until_parked();
        let (list, pane) = (list_at(&mut visual, "tab-strip-1"), pane_at(&mut visual, "pane", 1));
        assert!(
            list.left() >= pane.left() && list.left() < pane.left() + px(40.),
            "{tabs:?}: {list:?} over {pane:?}"
        );
        visual.simulate_resize(size(px(2200.), px(800.)));
    }
}

/// Runs `f` on the explorer and draws the frame after it.
fn act(visual: &mut VisualTestContext, f: impl FnOnce(&mut Explorer, &mut Context<Explorer>)) {
    visual.update(|_, cx| explorer::explorer(cx).update(cx, f));
    visual.run_until_parked();
    visual.update(test::TestWindowExt::render_frame);
}

/// The panes that have views, by their numbers.
fn with_views(visual: &VisualTestContext, workspace: &Entity<Workspace>) -> Vec<usize> {
    workspace.read_with(visual, |workspace, _| {
        let panes = 0..workspace.panes.len();
        panes.filter(|&pane| workspace.views(pane).is_some()).collect()
    })
}

/// The folders tiled in a tab each have a pane with a head to carry it by, and the views of all but the ones on screen
/// are let go of: each of them follows the explorer.
#[gpui_kit::test]
fn a_tab_with_several_folders_has_a_pane_for_each_while_it_is_in_front(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, workspace) = open_workspace(cx);
    act(&mut visual, |e, cx| {
        for side in [Side::End, Side::Bottom] {
            e.tile_folder(Location::from_path("C:\\Work"), &Spot::Edge(side), cx);
        }
    });
    assert_eq!(with_views(&visual, &workspace), [0, 1, 2]);
    for pane in 0..3 {
        let (head, whole) = (
            pane_at(&mut visual, "pane-grip", pane),
            pane_at(&mut visual, "pane", pane),
        );
        assert!(
            whole.contains(&head.center()) && whole.size.height > head.size.height * 2.,
            "{pane}"
        );
    }
    // This PC has no head of its own: there is a line to carry the pane by, and to close it with.
    act(&mut visual, |e, cx| {
        e.navigate(Location::default(), explorer::NavOptions::default(), cx);
    });
    let line = pane_at(&mut visual, "pane-line", 2);
    assert!(pane_at(&mut visual, "pane", 2).contains(&line.center()));

    // Another tab in front: only its pane is there. The others come back with theirs.
    act(&mut visual, |e, cx| e.new_tab(None, cx));
    assert_eq!(with_views(&visual, &workspace), [0]);
    act(&mut visual, |e, cx| e.cycle_tab(1, cx));
    assert_eq!(with_views(&visual, &workspace), [0, 1, 2]);
    let came = workspace.read_with(&visual, |workspace, _| {
        workspace.panes.iter().map(|pane| pane.came).collect::<Vec<_>>()
    });
    assert_eq!(came, [None, None, None], "they were there before: nothing arrives");

    // The pane whose number the list had closes, and the list goes on in another one's.
    let first = visual.read(|cx| explorer::explorer(cx).read(cx).lists()[0]);
    act(&mut visual, |e, cx| e.close_pane(first, cx));
    assert!(!with_views(&visual, &workspace).contains(&first));
    assert_eq!(with_views(&visual, &workspace).len(), 2);
}

/// Issue #114: the header gives its room to the files. One of several panes has a line to carry it by instead.
#[gpui_kit::test]
fn a_hidden_header_leaves_a_line_only_where_there_are_several_panes(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _workspace) = open_workspace(cx);
    let files = |visual: &mut VisualTestContext| pane_at(visual, "file-row", 0).top();
    let usual = files(&mut visual);
    assert!(testing::has_id(&mut visual, "pane-head-title"));
    visual.update(|_, cx| crate::state::update(cx, |s| s.hides.head = true));
    visual.run_until_parked();
    assert!(!testing::has_id(&mut visual, "pane-head-title"));
    assert!(!testing::has_id(&mut visual, ("pane-line", 0_usize)));
    assert!(files(&mut visual) < usual - px(32.), "{usual:?}");
    act(&mut visual, |e, cx| {
        e.tile_folder(Location::from_path("C:\\Work"), &Spot::Edge(Side::End), cx);
    });
    for pane in 0..2 {
        let line = pane_at(&mut visual, "pane-line", pane);
        assert!(pane_at(&mut visual, "pane", pane).contains(&line.center()), "{pane}");
    }
}

#[gpui_kit::test]
fn the_heads_buttons_zoom_and_close_a_pane(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, workspace) = open_workspace(cx);
    act(&mut visual, |e, cx| {
        e.tile_folder(Location::from_path("C:\\Work"), &Spot::Edge(Side::End), cx);
    });
    let whole = {
        let (one, two) = (pane_at(&mut visual, "pane", 0), pane_at(&mut visual, "pane", 1));
        two.right() - one.left()
    };
    testing::click(&mut visual, ("pane-zoom", 1usize));
    visual.update(|_, cx| cx.set_reduce_motion(true));
    assert_eq!(pane_at(&mut visual, "pane", 1).size.width, whole);
    testing::click(&mut visual, ("pane-zoom", 1usize));
    assert!(pane_at(&mut visual, "pane", 1).size.width < whole * 0.6);
    // A double-click on the name does the same, when both clicks were on it.
    let name = pane_at(&mut visual, "pane-head-name", 1).center();
    testing::second_click_at(&mut visual, name);
    assert!(pane_at(&mut visual, "pane", 1).size.width < whole * 0.6);
    for click in 1..=2 {
        testing::press_at(&mut visual, name, click);
    }
    assert_eq!(pane_at(&mut visual, "pane", 1).size.width, whole);
    testing::click(&mut visual, ("pane-close", 1usize));
    visual.run_until_parked();
    assert_eq!(with_views(&visual, &workspace), [0]);
    assert_eq!(pane_at(&mut visual, "pane", 0).size.width, whole);
}

/// The arrow in the title bar goes up in the pane with the keyboard. With several panes, each has one for itself (issue
/// #106).
#[gpui_kit::test]
fn the_arrow_in_a_panes_head_goes_up_in_that_pane(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _workspace) = open_workspace(cx);
    assert!(!testing::has_id(&mut visual, ("pane-up", 0usize)));
    act(&mut visual, |e, cx| {
        e.tile_folder(Location::from_path("C:\\Work"), &Spot::Edge(Side::End), cx);
    });
    let shown = |visual: &VisualTestContext| {
        visual.read(|cx| {
            let e = explorer::explorer(cx).read(cx);
            let shown = [0, 1].map(|pane| e.pane_tab(pane).expect("a tab").location.text().into_owned());
            (e.active_pane(), shown)
        })
    };
    let work = "C:\\Work".to_owned();
    assert_eq!(shown(&visual), (1, [work.clone(), work.clone()]));
    let arrow = pane_at(&mut visual, "pane-up", 0).center();
    testing::click(&mut visual, ("pane-up", 0usize));
    visual.run_until_parked();
    assert_eq!(shown(&visual), (0, ["C:\\".to_owned(), work.clone()]));
    // It stays under the pointer as far as This PC, and there is nothing over that.
    testing::press_at(&mut visual, arrow, 1);
    visual.run_until_parked();
    assert_eq!(shown(&visual), (0, [Location::default().text().into_owned(), work]));
    let there = pane_at(&mut visual, "pane-up", 0);
    assert!((there.center().x - arrow.x).abs() < px(2.), "{there:?} under {arrow:?}");
    assert_eq!(
        visual.update(|window, _| window.find(("pane-up", 0usize)).disabled()),
        Some(true)
    );
}

/// A key shows the folder in a second pane, and from then on in the other one, and the keyboard stays in the files it was
/// in ([#174](https://github.com/shadijhade/glint/issues/174)).
#[gpui_kit::test]
fn a_key_shows_the_folder_in_the_other_pane(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _workspace) = open_workspace(cx);
    let after = |visual: &mut VisualTestContext, keys: &str| {
        testing::press(visual, keys);
        visual.run_until_parked();
        visual.read(|cx| {
            let e = explorer::explorer(cx).read(cx);
            let shown = |pane: usize| e.pane_tab(pane).map(|tab| tab.location.text().into_owned());
            (e.active_pane(), shown(0), shown(1))
        })
    };
    let (work, disk) = (Some("C:\\Work".to_owned()), Some("C:\\".to_owned()));
    assert_eq!(after(&mut visual, "ctrl-shift-o"), (0, work.clone(), work.clone()));
    assert_eq!(after(&mut visual, "alt-up"), (0, disk.clone(), work.clone()));
    // The files of the first pane still have the keyboard: Enter opens the folder that is selected there.
    assert_eq!(after(&mut visual, "enter"), (0, work.clone(), work.clone()));
    after(&mut visual, "alt-up");
    assert_eq!(after(&mut visual, "ctrl-shift-o"), (0, disk.clone(), disk.clone()));

    // The way back has no key of its own until it is given one.
    after(&mut visual, "enter");
    visual.dispatch_action(actions::OtherPaneHere);
    visual.run_until_parked();
    assert_eq!(after(&mut visual, "f6"), (1, disk.clone(), disk));
}

#[gpui_kit::test]
fn the_keys_go_from_pane_to_pane_and_lay_them_out(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _workspace) = open_workspace(cx);
    act(&mut visual, |e, cx| {
        for side in [Side::End, Side::End] {
            e.tile_folder(Location::from_path("C:\\Work"), &Spot::Edge(side), cx);
        }
    });
    let press = |visual: &mut VisualTestContext, keys: &str| {
        testing::press(visual, keys);
        visual.run_until_parked();
        visual.read(|cx| {
            let e = explorer::explorer(cx).read(cx);
            (e.active_pane(), e.mosaic().panes(), e.mosaic().arrangement())
        })
    };
    assert_eq!(
        press(&mut visual, "ctrl-alt-left"),
        (1, vec![0, 1, 2], Some(Arrangement::Columns))
    );
    assert_eq!(press(&mut visual, "ctrl-alt-shift-left").1, [1, 0, 2]);
    assert_eq!(press(&mut visual, "ctrl-alt-right").0, 0);
    assert_eq!(press(&mut visual, "ctrl-shift-g").2, Some(Arrangement::Rows));
    press(&mut visual, "ctrl-shift-enter");
    let zoomed = visual.read(|cx| explorer::explorer(cx).read(cx).mosaic().zoomed());
    assert_eq!(zoomed, Some(0));
}
