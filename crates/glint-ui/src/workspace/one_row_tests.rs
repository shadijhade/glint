//! Tests of the address and the toolbar in one low row (issue #180).

use super::Workspace;
use super::look_tests::{frame_at, parts_of, wear};
use super::pane_tests::open_workspace;
use crate::kit::parts::Part;
use crate::kit::prelude::*;
use crate::testing::{self, bounds_of, by_id, has_id};
use crate::{explorer, state};
use glint_model::style::{BarAlign, BarEdge, BarShape, Style, TabsAt};
use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};

/// The window's sizes in these tests: one that has room for both, and one that hasn't.
const WIDE: f32 = 1500.;
const NARROW: f32 = 900.;

/// A window that is `wide`, with the setting on.
fn open_low(cx: &mut TestAppContext, wide: f32) -> (VisualTestContext, Entity<Workspace>) {
    let (mut visual, workspace) = open_workspace(cx);
    visual.update(|_, cx| state::update(cx, |s| s.title_bar.one_row = true));
    resize(&mut visual, wide);
    (visual, workspace)
}

fn resize(visual: &mut VisualTestContext, wide: f32) {
    visual.simulate_resize(size(px(wide), px(800.)));
    // What a frame measured is drawn in the next.
    testing::frames(visual);
}

/// Whether the toolbar is beside the address.
fn is_beside(visual: &mut VisualTestContext) -> bool {
    has_id(visual, "bar-beside-address")
}

/// A style with its tabs and its toolbar there.
fn style_of(tabs: TabsAt, edge: BarEdge, shape: BarShape) -> Style {
    let mut style = Style {
        tabs,
        ..Style::default()
    };
    (style.bar.edge, style.bar.shape) = (edge, shape);
    style
}

/// All the places and shapes a toolbar has.
fn styles() -> impl Iterator<Item = Style> {
    TabsAt::ALL.iter().flat_map(|&tabs| {
        BarEdge::ALL
            .iter()
            .flat_map(move |&edge| BarShape::ALL.iter().map(move |&shape| style_of(tabs, edge, shape)))
    })
}

#[gpui_kit::test]
fn in_every_shape_of_the_window_the_toolbar_is_beside_the_address(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, workspace) = open_low(cx, WIDE);
    for (style, rtl) in styles().flat_map(|style| [(style.clone(), false), (style, true)]) {
        testing::set_rtl(rtl);
        wear(&mut visual, style.clone());
        testing::frames(&mut visual);
        let shape = (style.tabs, style.bar.edge, style.bar.shape, rtl);
        let (address, bar) = (
            bounds_of(&mut visual, "address-omni"),
            bounds_of(&mut visual, "command-bar"),
        );
        let place = bounds_of(&mut visual, "bar-beside-address");
        let apart = (address.center().y - bar.center().y).abs();
        assert!(apart <= px(1.), "{shape:?}: {address:?} and {bar:?} in one row");
        // What is written in the search box is in the middle of the row as well.
        let search = visual.update(|window, cx| {
            window.render_frame(cx);
            window
                .find_by_label("Search Work and its subfolders.")
                .bounds()
                .center()
                .y
        });
        assert!(
            (search - address.center().y).abs() <= px(1.),
            "{shape:?}: {search:?} in {address:?}"
        );
        let is_after = if rtl {
            bar.right() <= address.left()
        } else {
            address.right() <= bar.left()
        };
        assert!(is_after, "{shape:?}: {bar:?} after {address:?}");
        let is_inside = place.left() <= bar.left() && bar.right() <= place.right();
        assert!(is_inside, "{shape:?}: {bar:?} in its place {place:?}");
        // The window's own buttons are clear of it, and what is left of its place moves the window.
        assert_eq!(frame_at(&mut visual, bar.center()), None, "{shape:?}");
        let beside = point(place.left() + px(2.), bar.center().y);
        assert_eq!(
            frame_at(&mut visual, beside),
            Some(WindowControlArea::Drag),
            "{shape:?}: {place:?}, {bar:?}"
        );
        // The files have the rest: the dock is as low as its words, and they have all of it.
        let dock = bounds_of(&mut visual, "dock").size;
        let told = workspace.read_with(&visual, |workspace, cx| workspace.status.read(cx).ends().get().each);
        assert_eq!(dock.height, px(36.), "{shape:?}");
        assert!(
            px(told * 2.) > dock.width - px(50.),
            "{shape:?}: {told} at each end of {dock:?}"
        );
        // And the rows are lower than they are without it.
        let files = parts_of(&mut visual)[&Part::Files];
        visual.update(|_, cx| state::update(cx, |s| s.title_bar.one_row = false));
        testing::frames(&mut visual);
        assert!(!is_beside(&mut visual), "{shape:?}");
        let before = parts_of(&mut visual)[&Part::Files];
        assert!(files.top() < before.top(), "{shape:?}: {files:?} and {before:?} before");
        assert!(
            files.size.height > before.size.height,
            "{shape:?}: {files:?}, {before:?}"
        );
        visual.update(|_, cx| state::update(cx, |s| s.title_bar.one_row = true));
        testing::set_rtl(false);
    }
}

#[gpui_kit::test]
fn a_window_too_narrow_for_both_has_the_toolbar_in_its_own_place(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _workspace) = open_low(cx, NARROW);
    for style in styles() {
        wear(&mut visual, style.clone());
        testing::frames(&mut visual);
        let shape = (style.tabs, style.bar.edge, style.bar.shape);
        assert!(!is_beside(&mut visual), "{shape:?}");
        let parts = parts_of(&mut visual);
        let (address, bar, files) = (parts[&Part::Address], parts[&Part::Toolbar], parts[&Part::Files]);
        assert!(bar.top() >= address.bottom(), "{shape:?}: {bar:?} under {address:?}");
        let is_over = bar.center().y < files.center().y;
        assert_eq!(is_over, style.bar.edge == BarEdge::Top, "{shape:?}: {bar:?}, {files:?}");
    }
}

/// The address has its room wherever the toolbar is beside it, and at the limit the toolbar goes once and comes once.
#[gpui_kit::test]
fn the_toolbar_goes_and_comes_back_once_while_the_window_is_dragged(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _workspace) = open_low(cx, WIDE);
    for tabs in [TabsAt::Sidebar, TabsAt::Title] {
        resize(&mut visual, WIDE);
        wear(&mut visual, style_of(tabs, BarEdge::Bottom, BarShape::Floating));
        testing::frames(&mut visual);
        let mut widths = (0..=90_u16).map(|step| WIDE - 8. * f32::from(step)).collect::<Vec<_>>();
        let gone = widths.iter().position(|&wide| {
            resize(&mut visual, wide);
            let is_there = is_beside(&mut visual);
            if is_there {
                let (path, search) = (
                    bounds_of(&mut visual, "address-crumb-bar").size.width,
                    bounds_of(&mut visual, "address-search").size.width,
                );
                // A name of twelve rems, with what is before and after it.
                assert!(path >= px(16. * 18.), "{tabs:?}, {wide}: the path has {path:?}");
                assert!(search >= px(16. * 9.), "{tabs:?}, {wide}: the search has {search:?}");
            }
            !is_there
        });
        let gone = gone.unwrap_or_else(|| panic!("{tabs:?}: beside the address in any window"));
        assert!(gone > 0, "{tabs:?}: not in a window of {WIDE}");
        let narrower = &widths[gone + 1..];
        assert!(
            narrower.iter().all(|&wide| {
                resize(&mut visual, wide);
                !is_beside(&mut visual)
            }),
            "{tabs:?}: it is back in a narrower window"
        );
        widths.reverse();
        let back = widths.iter().position(|&wide| {
            resize(&mut visual, wide);
            is_beside(&mut visual)
        });
        let back = widths[back.unwrap_or_else(|| panic!("{tabs:?}: it never comes back"))];
        let limit = widths[widths.len() - 1 - gone];
        assert!(back > limit + 16., "{tabs:?}: gone at {limit}, back at {back}");
    }
}

#[gpui_kit::test]
fn what_is_selected_never_moves_the_toolbar_to_another_place(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, workspace) = open_low(cx, WIDE);
    workspace.update_in(&mut visual, Workspace::focus_files);
    let mut places = [false, true].map(|selects| {
        // Escape with nothing selected would put the window away.
        if selects {
            testing::press(&mut visual, "ctrl-a");
        }
        let is_selected = visual.update(|_, cx| {
            let tab = explorer::explorer(cx).read(cx).active_tab();
            tab.is_some_and(|tab| !tab.selection.is_empty())
        });
        assert_eq!(is_selected, selects);
        let at = (0..=90_u16)
            .map(|step| WIDE - 8. * f32::from(step))
            .map(|wide| {
                resize(&mut visual, wide);
                let place = is_beside(&mut visual).then(|| bounds_of(&mut visual, "bar-beside-address"));
                if let Some(place) = place {
                    // Its buttons fold to what it has.
                    let bar = bounds_of(&mut visual, "command-bar");
                    assert!(
                        bar.left() >= place.left() && bar.right() <= place.right(),
                        "{wide}, selected {selects}: {bar:?} in {place:?}"
                    );
                }
                place
            })
            .collect::<Vec<_>>();
        resize(&mut visual, WIDE);
        at
    });
    let selected = std::mem::take(&mut places[1]);
    assert_eq!(places[0], selected);
}

/// The keyboard goes from the address to the toolbar, whose buttons have their names though no words are on them.
#[gpui_kit::test]
fn tab_goes_from_the_address_to_the_toolbar_and_its_buttons_have_names(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _workspace) = open_low(cx, WIDE);
    visual.update(|window, _| window.activate_window());
    testing::press(&mut visual, "ctrl-f");
    let steps = (0..8).position(|_| {
        testing::press(&mut visual, "tab");
        by_id(&mut visual, "new-folder").has_keyboard()
    });
    assert!(
        steps.is_some(),
        "the toolbar's first button comes soon after the search"
    );
    let (tools, bar) = (by_id(&mut visual, "tools"), bounds_of(&mut visual, "command-bar"));
    assert_eq!(tools.role(), Some(Role::Button));
    assert_eq!(tools.label(), Some("Tools"));
    // It is a picture alone, and high enough for a mouse.
    let at = tools.bounds();
    assert!(at.size.width < px(60.), "{at:?}");
    assert!(
        at.size.height >= px(26.) && at.bottom() <= bar.bottom(),
        "{at:?} in {bar:?}"
    );
    // What it opens hangs under it.
    testing::click(&mut visual, "tools");
    testing::frames(&mut visual);
    let menu = visual.update(|window, cx| {
        window.render_frame(cx);
        window.find_by_label("Command palette").bounds()
    });
    assert!(menu.top() >= bar.bottom(), "{menu:?} under {bar:?}");
}

#[gpui_kit::test]
fn a_hidden_toolbar_leaves_the_low_row_to_the_address(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _workspace) = open_low(cx, WIDE);
    visual.update(|_, cx| state::update(cx, |s| s.hides.toolbar = true));
    for tabs in [TabsAt::Sidebar, TabsAt::Title] {
        let mut style = style_of(tabs, BarEdge::Top, BarShape::Flat);
        style.bar.align = BarAlign::End;
        wear(&mut visual, style);
        testing::frames(&mut visual);
        assert!(!is_beside(&mut visual), "{tabs:?}");
        assert!(!parts_of(&mut visual).contains_key(&Part::Toolbar), "{tabs:?}");
        assert_eq!(bounds_of(&mut visual, "address-omni").size.height, px(30.), "{tabs:?}");
    }
}
