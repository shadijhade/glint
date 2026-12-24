//! Tests of the window in the shapes a theme can give it, and of the Studio beside it.

use super::pane_tests::open_workspace;
use crate::components::style::STUDIO;
use crate::dialogs::plugin::market;
use crate::kit::parts::{self, Part};
use crate::kit::prelude::*;
use crate::testing::{self, has_id, press};
use crate::{actions, explorer, state};
use glint_model::location::Location;
use glint_model::plugins::Plugin;
use glint_model::style::{BarEdge, BarShape, Lines, SheetShape, SidebarAt, Style, TabsAt};
use gpui_kit::test::TestWindowExt as _;
use std::collections::HashMap;

/// The parts of the window and where each is, as somebody finds them who goes over all of it.
pub(super) fn parts_of(visual: &mut VisualTestContext) -> HashMap<Part, Bounds<Pixels>> {
    /// How many places are looked at along a side.
    const STEPS: u16 = 64;
    visual.update(|window, cx| {
        window.render_frame(cx);
        let room = window.viewport_size();
        let along = |side: Pixels, step: u16| side * ((f32::from(step) + 0.5) / f32::from(STEPS));
        let places = (0..STEPS).flat_map(|x| (0..STEPS).map(move |y| (x, y)));
        places
            .filter_map(|(x, y)| parts::under(point(along(room.width, x), along(room.height, y)), window))
            .collect()
    })
}

/// Has the window wear `style`.
fn wear(visual: &mut VisualTestContext, style: Style) {
    visual.update(|_, cx| state::update(cx, |s| s.style = style));
    visual.run_until_parked();
}

/// Looks at the window in `style`: every part is in it, and where it was put.
fn look_at(visual: &mut VisualTestContext, style: &Style, rtl: bool) {
    wear(visual, style.clone());
    let found = parts_of(visual);
    let shape = (style.tabs, style.sidebar, style.bar.edge, style.bar.shape, style.sheet);
    let place = |part: Part| {
        *found
            .get(&part)
            .unwrap_or_else(|| panic!("{part:?} of {shape:?}, rtl {rtl}"))
    };
    let room = visual.update(|window, _| Bounds::new(point(px(0.), px(0.)), window.viewport_size()));
    for (part, place) in &found {
        let out = place.left() < px(-1.)
            || place.top() < px(-1.)
            || place.right() > room.right() + px(1.)
            || place.bottom() > room.bottom() + px(1.);
        assert!(!out, "{part:?} of {shape:?}, rtl {rtl}: {place:?} in {room:?}");
    }
    let (title, address) = (place(Part::Title), place(Part::Address));
    let (sidebar, files, toolbar) = (place(Part::Sidebar), place(Part::Files), place(Part::Toolbar));
    if style.tabs == TabsAt::Title {
        let tabs = place(Part::Tabs);
        assert!(
            title.contains(&tabs.center()),
            "{shape:?}: the tabs are in the title bar"
        );
        for part in [sidebar, files] {
            let is_between = address.top() >= title.bottom() && address.bottom() <= part.top();
            assert!(is_between, "{shape:?}, rtl {rtl}: {title:?}, {address:?}, {part:?}");
        }
        let is_wide = toolbar.size.width > files.size.width + px(1.);
        assert!(
            is_wide || !style.bar_is_under_address(),
            "{shape:?}: the toolbar is over all"
        );
    } else {
        assert!(
            title.contains(&address.center()),
            "{shape:?}: the address is in the title bar"
        );
    }
    let both = sidebar.intersect(&files);
    assert!(
        both.size.width <= px(1.) || both.size.height <= px(1.),
        "{shape:?}, rtl {rtl}: the sidebar {sidebar:?} lies over the files {files:?}"
    );
    let at_the_left = (style.sidebar == SidebarAt::Start) != rtl;
    assert_eq!(
        sidebar.center().x < files.center().x,
        at_the_left,
        "{shape:?}, rtl {rtl}"
    );
    let over = toolbar.center().y < files.center().y;
    assert_eq!(
        over,
        style.bar.edge == BarEdge::Top,
        "{shape:?}: the toolbar is at {toolbar:?}"
    );
    if style.tabs.are_over_files() {
        let tabs = place(Part::Tabs);
        assert!(
            tabs.center().y < files.center().y,
            "{shape:?}: the tabs are over the files"
        );
    }
}

#[gpui_kit::test]
fn every_shape_of_the_window_has_all_its_parts_where_they_were_put(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _) = open_workspace(cx);
    visual.simulate_resize(size(px(1280.), px(800.)));
    let sides = [SidebarAt::Start, SidebarAt::End];
    let edges = [BarEdge::Top, BarEdge::Bottom];
    for &tabs in TabsAt::ALL {
        for (sidebar, edge) in sides.into_iter().flat_map(|side| edges.map(|edge| (side, edge))) {
            for &sheet in SheetShape::ALL {
                for &shape in BarShape::ALL {
                    let mut style = Style {
                        tabs,
                        sidebar,
                        sheet,
                        ..Style::default()
                    };
                    (style.bar.edge, style.bar.shape) = (edge, shape);
                    look_at(&mut visual, &style, false);
                }
            }
            let mut style = Style {
                tabs,
                sidebar,
                ..Style::default()
            };
            style.bar.edge = edge;
            testing::set_rtl(true);
            look_at(&mut visual, &style, true);
            testing::set_rtl(false);
        }
    }
}

#[gpui_kit::test]
fn a_window_that_is_narrow_and_low_is_drawn_in_every_shape(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _) = open_workspace(cx);
    visual.simulate_resize(size(px(420.), px(320.)));
    for &tabs in TabsAt::ALL {
        for &sheet in SheetShape::ALL {
            for edge in [BarEdge::Top, BarEdge::Bottom] {
                let mut style = Style {
                    tabs,
                    sheet,
                    lines: Lines::Bold,
                    ..Style::default()
                };
                style.bar.edge = edge;
                wear(&mut visual, style);
                let found = parts_of(&mut visual);
                let files = found
                    .get(&Part::Files)
                    .unwrap_or_else(|| panic!("{tabs:?} {sheet:?} {edge:?}: no files"));
                assert!(files.size.width > px(60.), "{tabs:?} {sheet:?}: {files:?}");
            }
        }
    }
}

/// Drags what is called `id` in the window by `by`.
fn drag(visual: &mut VisualTestContext, id: &'static str, by: Point<Pixels>) {
    let from = visual.update(|window, cx| {
        window.render_frame(cx);
        window.find(id).bounds().center()
    });
    let none = Modifiers::default();
    visual.simulate_mouse_move(from, None, none);
    visual.simulate_mouse_down(from, MouseButton::Left, none);
    visual.simulate_mouse_move(from + by * 0.5, Some(MouseButton::Left), none);
    visual.simulate_mouse_move(from + by, Some(MouseButton::Left), none);
    visual.simulate_mouse_up(from + by, MouseButton::Left, none);
}

/// Where the Studio's panel is, if it is there.
pub(super) fn studio(visual: &mut VisualTestContext) -> Option<Bounds<Pixels>> {
    visual.update(|window, cx| {
        window.render_frame(cx);
        window.try_find("docked-place").map(|panel| panel.bounds())
    })
}

/// Puts the plugin on this PC that has the Theme Studio.
pub(super) fn installs_studio(visual: &mut VisualTestContext) {
    const PLUGIN: &str = r#"{"name": "Theme Studio", "main": "main.js", "may": [{"looks": true, "why": "It makes themes"}],
        "places": [{"label": "Theme Studio", "call": "studio", "beside": true}]}"#;
    let explorer = visual.update(|_, cx| explorer::explorer(cx));
    let plugin = Plugin::read(STUDIO.0, PLUGIN).expect("a plugin");
    explorer.update(visual, |explorer, cx| explorer.set_plugins(&[plugin].into(), cx));
}

/// Asks for the Studio, as Glint's menu does.
fn toggles(visual: &mut VisualTestContext) {
    visual.dispatch_action(actions::OpenStudio);
    visual.run_until_parked();
}

#[gpui_kit::test]
fn the_studio_stands_beside_the_files_and_an_escape_closes_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _) = open_workspace(cx);
    installs_studio(&mut visual);
    visual.simulate_resize(size(px(1400.), px(900.)));
    let before = parts_of(&mut visual)[&Part::Files];
    assert_eq!(studio(&mut visual), None);
    toggles(&mut visual);
    let panel = studio(&mut visual).expect("it is open");
    let files = parts_of(&mut visual)[&Part::Files];
    assert!(files.right() <= panel.left() + px(1.), "{files:?} beside {panel:?}");
    assert!(files.size.width < before.size.width && panel.right() >= px(1399.));
    press(&mut visual, "escape");
    assert_eq!(studio(&mut visual), None);
    assert_eq!(parts_of(&mut visual)[&Part::Files], before);
    // In a window with no room for both it lies over the files.
    visual.simulate_resize(size(px(640.), px(700.)));
    let before = parts_of(&mut visual)[&Part::Files];
    toggles(&mut visual);
    let panel = studio(&mut visual).expect("it is open");
    assert!(panel.left() < before.right() && panel.left() > px(0.));
    // The same command closes it.
    toggles(&mut visual);
    assert_eq!(studio(&mut visual), None);
}

#[gpui_kit::test]
fn the_studio_is_as_wide_as_it_was_dragged_wherever_it_is_opened_from(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _) = open_workspace(cx);
    installs_studio(&mut visual);
    visual.simulate_resize(size(px(1400.), px(900.)));
    let explorer = visual.update(|_, cx| explorer::explorer(cx));
    toggles(&mut visual);
    let panel = studio(&mut visual).expect("it is open");
    drag(&mut visual, "docked-resize", point(px(-80.), px(0.)));
    let wider = studio(&mut visual).expect("it is still there");
    assert!(
        (wider.size.width - panel.size.width - px(80.)).abs() < px(2.),
        "{wider:?} was {panel:?}"
    );
    toggles(&mut visual);
    assert_eq!(studio(&mut visual), None);
    // From the sidebar it opens there too, and the tab stays in its folder.
    let place = |visual: &VisualTestContext| {
        explorer.read_with(visual, |explorer, _| explorer.current_location().text().into_owned())
    };
    let before = place(&visual);
    let page = Location::parse("plugin:theme-studio/Theme Studio");
    explorer.update(&mut visual, |explorer, cx| {
        explorer.navigate(page, explorer::NavOptions::default(), cx);
    });
    visual.run_until_parked();
    assert!(has_id(&mut visual, "plugin-beside"));
    assert_eq!(studio(&mut visual), Some(wider));
    assert_eq!(place(&visual), before);
}

#[gpui_kit::test]
fn the_marketplace_opens_where_there_is_no_studio_yet(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _) = open_workspace(cx);
    visual.update(|_, cx| market::offline::init(cx));
    toggles(&mut visual);
    assert_eq!(studio(&mut visual), None);
    assert!(visual.update(WindowExt::has_active_dialog));
    press(&mut visual, "escape");
    installs_studio(&mut visual);
    toggles(&mut visual);
    assert!(studio(&mut visual).is_some());
}
