//! Tests of the window in the shapes a theme can give it, and of the Studio beside it.

use super::open_main_window;
use super::pane_tests::open_workspace;
use crate::components::shown::shown_in;
use crate::components::style::STUDIO;
use crate::dialogs::plugin::market;
use crate::explorer::fake::FakeDisk;
use crate::kit::parts::{self, Part};
use crate::kit::prelude::*;
use crate::testing::{self, AtWork, bounds_of, by_id, frames, has_id, press};
use crate::{actions, art, explorer, state, theme};
use glint_model::location::Location;
use glint_model::plugins::Plugin;
use glint_model::store::Backdrop;
use glint_model::style::{
    BarAlign, BarEdge, BarShape, Buttons, CardGap, CornerShape, CrumbStyle, HeadEffect, HeadTracking, LineStyle,
    LineWidth, Lines, Marks, MeterStyle, Motif, RailStyle, SheetShape, SidebarAt, Spot, StickOn, Sticker, Style,
    TabShape, TabsAt, TreeGuides,
};
use gpui_kit::component::Theme;
use gpui_kit::test::TestWindowExt as _;
use std::collections::HashMap;
use std::time::Duration;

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
pub(super) fn wear(visual: &mut VisualTestContext, style: Style) {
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

/// A frame as a theme draws one, for `color`.
fn frame(color: &str) -> String {
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><rect x="1" y="1" width="22" height="22"
        fill="none" stroke="{color}" stroke-width="2"/><rect id="slice" x="8" y="8" width="8" height="8"/></svg>"#
    )
}

/// A style that has at once what a theme can carve and what it can have behind, on and over the window: frames round
/// every part, buttons and pockets of its own, glass, a backdrop, specks and what is done to the whole picture.
fn everything_at_once() -> Style {
    let sign = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M5 5h14v14H5z"/></svg>"#;
    let frames = ["sheet", "card", "panel", "head", "bar", "selected", "field", "button"];
    let mut drawings: serde_json::Map<String, serde_json::Value> = frames
        .iter()
        .map(|part| (format!("frame-{part}"), frame("@accent").into()))
        .collect();
    for own in [
        "btn-min",
        "btn-max",
        "btn-close",
        "folder-back",
        "folder-front",
        "ext-txt",
    ] {
        drawings.insert(own.to_owned(), sign.into());
    }
    let style = serde_json::json!({
        "cornerShape": "notch", "cornerShapeTabs": "step", "cornerShapeControls": "chamfer",
        "cornerShapePanels": "squircle", "cornerShapeBar": "chamfer", "cornerShapeRows": "squircle",
        "lineStyle": "double", "lineWidth": "thick", "cardGap": "wide", "railStyle": "floating",
        "treeGuides": "curved", "tabShape": "angled", "tabs": "top", "meterStyle": "striped", "crumbStyle": "ribbons",
        "headTracking": "wide", "headEffect": "outline", "headCover": "card", "buttons": "own", "sheet": "card",
        "marks": "frame", "tiles": "card", "glass": "all",
        "material": {"bevelProfile": "doubleRidge", "finish": "linen", "rimIntensity": 200},
        "materials": {"cards": {"blur": 0}, "head": {"finish": "brushedMetal"}},
        "backdropFx": "nebula", "emitters": [{"draw": "spark"}, {"draw": "ring", "on": "files"}],
        "postFx": {"crt": true, "bloom": true, "grain": true, "vignette": true},
        "drawings": drawings,
    });
    serde_json::from_value(style).expect("a style")
}

/// Styles that carve the window as a theme can: every way of each such choice once with the rest as it comes, those that
/// move the window's parts in every shape that goes with them, and one that has everything at once.
fn carved() -> Vec<Style> {
    let mut all = vec![everything_at_once()];
    let mut one = |change: &dyn Fn(&mut Style)| {
        let mut style = Style::default();
        change(&mut style);
        all.push(style);
    };
    for &shape in CornerShape::ALL {
        one(&|style| style.shape = shape);
    }
    for &line in LineStyle::ALL {
        one(&|style| (style.line_style, style.line_width, style.lines) = (line, LineWidth::Thick, Lines::Bold));
    }
    for &rail in RailStyle::ALL {
        for &sheet in SheetShape::ALL {
            for gap in [CardGap::Compact, CardGap::Airy] {
                one(&|style| (style.rail, style.sheet, style.card_gap) = (rail, sheet, gap));
            }
        }
    }
    for &shape in TabShape::ALL {
        for &tabs in TabsAt::ALL {
            one(&|style| (style.tab_shape, style.tabs) = (shape, tabs));
        }
    }
    for &guides in TreeGuides::ALL {
        one(&|style| style.guides = guides);
    }
    for &meter in MeterStyle::ALL {
        one(&|style| style.meter = meter);
    }
    for &crumbs in CrumbStyle::ALL {
        one(&|style| style.crumbs = crumbs);
    }
    for &tracking in HeadTracking::ALL {
        for &effect in HeadEffect::ALL {
            one(&|style| (style.head.tracking, style.head.effect) = (tracking, effect));
        }
    }
    for &buttons in Buttons::ALL {
        one(&|style| style.buttons = buttons);
    }
    for &marks in Marks::ALL {
        one(&|style| (style.marks, style.tab_marks) = (marks, Some(marks)));
    }
    all
}

#[gpui_kit::test]
fn a_window_that_a_theme_carves_has_all_its_parts_where_they_were_put(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _) = open_workspace(cx);
    visual.simulate_resize(size(px(1280.), px(800.)));
    for rtl in [false, true] {
        testing::set_rtl(rtl);
        for style in carved() {
            look_at(&mut visual, &style, rtl);
        }
    }
    testing::set_rtl(false);
    // And none of it is in the way of drawing a window that is narrow and low.
    visual.simulate_resize(size(px(420.), px(320.)));
    for style in carved() {
        let shape = (style.shape, style.rail, style.tab_shape, style.tabs, style.sheet);
        wear(&mut visual, style);
        assert!(parts_of(&mut visual).contains_key(&Part::Files), "{shape:?}: no files");
    }
}

/// A sidebar that floats is a card of its own under every sheet: it stands off the window's edge by the room there is
/// between cards, at the side where one begins to read.
#[gpui_kit::test]
fn a_sidebar_that_floats_stands_off_the_windows_edge_by_the_room_between_cards(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _) = open_workspace(cx);
    let window = size(px(1280.), px(800.));
    visual.simulate_resize(window);
    // How far it is from the edge it stands at, and from the window's foot.
    let off = |visual: &mut VisualTestContext, rtl: bool| {
        let sidebar = parts_of(visual)[&Part::Sidebar];
        let aside = if rtl {
            window.width - sidebar.right()
        } else {
            sidebar.left()
        };
        (aside, window.height - sidebar.bottom())
    };
    wear(&mut visual, Style::default());
    let (aside, under) = off(&mut visual, false);
    assert!(
        aside <= px(1.) && under <= px(1.),
        "as it comes it is the window's edge: {aside:?}, {under:?}"
    );
    for rtl in [false, true] {
        testing::set_rtl(rtl);
        for &sheet in SheetShape::ALL {
            for &gap in CardGap::ALL {
                let style = Style {
                    rail: RailStyle::Floating,
                    sheet,
                    card_gap: gap,
                    ..Style::default()
                };
                wear(&mut visual, style);
                let (apart, (aside, under)) = (px(gap.px()), off(&mut visual, rtl));
                for side in [aside, under] {
                    let is_apart = side >= apart && side <= apart + px(4.);
                    assert!(
                        is_apart,
                        "{sheet:?} {gap:?}, rtl {rtl}: {aside:?} and {under:?} for {apart:?}"
                    );
                }
            }
        }
    }
    testing::set_rtl(false);
}

/// What Windows moves the window by where the pointer is, or what else of the window's frame is there.
pub(super) fn frame_at(visual: &mut VisualTestContext, at: Point<Pixels>) -> Option<WindowControlArea> {
    visual.simulate_mouse_move(at, None, Modifiers::default());
    visual.update(|window, _| window.window_control_at_mouse())
}

#[gpui_kit::test]
fn whoever_makes_a_theme_has_a_switch_for_light_and_dark_in_the_title_bar(cx: &mut TestAppContext) {
    const SWITCH: &str = "mode-switch";
    let _guard = testing::lock();
    let (mut visual, workspace) = open_workspace(cx);
    visual.simulate_resize(size(px(1280.), px(800.)));
    assert!(!has_id(&mut visual, SWITCH), "it is for those who want it");
    visual.update(|_, cx| state::update(cx, |s| s.title_bar.mode_switch = true));
    for (&tabs, rtl) in TabsAt::ALL.iter().flat_map(|tabs| [(tabs, false), (tabs, true)]) {
        testing::set_rtl(rtl);
        wear(
            &mut visual,
            Style {
                tabs,
                ..Style::default()
            },
        );
        let at = bounds_of(&mut visual, SWITCH);
        let title = parts_of(&mut visual)[&Part::Title];
        assert!(title.contains(&at.center()), "{tabs:?}, rtl {rtl}: {at:?} in {title:?}");
        // It is under none of the window's own buttons, and a press on it moves no window.
        for x in [at.left() + px(1.), at.right() - px(1.)] {
            let there = frame_at(&mut visual, point(x, at.center().y));
            assert_eq!(there, None, "{tabs:?}, rtl {rtl}: {at:?}");
        }
        testing::set_rtl(false);
    }
    workspace.update_in(&mut visual, super::Workspace::focus_files);
    for (name, dark) in [("Switch to dark theme", true), ("Switch to light theme", false)] {
        assert_eq!(by_id(&mut visual, SWITCH).label(), Some(name));
        testing::click(&mut visual, SWITCH);
        frames(&mut visual);
        assert_eq!(visual.update(|_, cx| theme::is_dark(cx)), dark);
        let has_keyboard = visual.update(|window, cx| workspace.read(cx).view_focused(0, shown_in(0, cx), window, cx));
        assert!(has_keyboard, "the files have it still");
    }
}

/// Where the tab is that is shown.
fn open_tab(visual: &mut VisualTestContext) -> Bounds<Pixels> {
    let id = visual.update(|_, cx| explorer::explorer(cx).read(cx).active_tab().map(|tab| tab.id.0));
    by_id(visual, SharedString::from(format!("tab-{}", id.expect("a tab")))).bounds()
}

#[gpui_kit::test]
fn a_tab_is_dragged_and_the_room_beside_the_tabs_moves_the_window(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _) = open_workspace(cx);
    visual.simulate_resize(size(px(1280.), px(800.)));
    for &tabs in TabsAt::ALL.iter().filter(|&&tabs| tabs != TabsAt::Sidebar) {
        wear(
            &mut visual,
            Style {
                tabs,
                ..Style::default()
            },
        );
        let (tab, row) = (open_tab(&mut visual), parts_of(&mut visual)[&Part::Tabs]);
        assert_eq!(
            frame_at(&mut visual, tab.center()),
            None,
            "{tabs:?}: the tab at {tab:?}"
        );
        let beside = point(row.right() - px(6.), tab.center().y);
        assert_eq!(
            frame_at(&mut visual, beside),
            Some(WindowControlArea::Drag),
            "{tabs:?}: beside it, in {row:?}"
        );
    }
}

#[gpui_kit::test]
fn a_tab_that_is_a_part_of_a_card_is_clear_of_its_round_corner(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _) = open_workspace(cx);
    visual.simulate_resize(size(px(1280.), px(800.)));
    for sidebar in [SidebarAt::Start, SidebarAt::End] {
        for sheet in [SheetShape::Joined, SheetShape::Card, SheetShape::Islands] {
            wear(
                &mut visual,
                Style {
                    tabs: TabsAt::Folder,
                    sidebar,
                    sheet,
                    ..Style::default()
                },
            );
            let (tab, files) = (open_tab(&mut visual), parts_of(&mut visual)[&Part::Files]);
            let aside = tab.left() - files.left();
            // The corner is ten round and the foot goes out by five, less the line that the card has round it.
            assert!(
                aside >= px(14.) && aside <= px(16.),
                "{sidebar:?}, {sheet:?}: {aside:?}"
            );
        }
    }
}

#[gpui_kit::test]
fn under_a_toolbar_over_all_of_the_window_the_words_at_the_foot_have_the_files_room(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, workspace) = open_workspace(cx);
    visual.simulate_resize(size(px(1280.), px(800.)));
    let mut style = Style {
        tabs: TabsAt::Title,
        ..Style::default()
    };
    (style.bar.edge, style.bar.shape) = (BarEdge::Top, BarShape::Flat);
    wear(&mut visual, style);
    let files = parts_of(&mut visual)[&Part::Files];
    let dock = bounds_of(&mut visual, "dock");
    let beside = workspace.read_with(&visual, |workspace, cx| workspace.status.read(cx).ends().get().each);
    assert!(
        beside > 0. && px(beside * 2.) < dock.size.width,
        "{beside} at each end of {dock:?}"
    );
    // And a notice at the top of the window is under the rows of the address and the toolbar.
    let notices = |cx: &App| Theme::global(cx).notification.margins.top;
    let under = visual.update(|_, cx| notices(cx));
    assert!(under > files.top(), "{under:?} from the top, over {files:?}");
}

/// Issue #115: wherever a theme has its toolbar, nothing is left of a hidden one, and the files have its room.
#[gpui_kit::test]
fn a_hidden_toolbar_gives_its_room_to_the_files_in_every_shape(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, workspace) = open_workspace(cx);
    visual.simulate_resize(size(px(1280.), px(800.)));
    let mut files_of = |style: &Style, hides: bool| {
        visual.update(|_, cx| state::update(cx, |s| s.hides.toolbar = hides));
        wear(&mut visual, style.clone());
        let parts = parts_of(&mut visual);
        assert_eq!(
            parts.contains_key(&Part::Toolbar),
            !hides,
            "{:?} {:?}",
            style.tabs,
            style.bar
        );
        if hides {
            // The words at the foot have the dock to themselves but for its margins, and it is as low as they are.
            let dock = bounds_of(&mut visual, "dock").size;
            let beside = workspace.read_with(&visual, |workspace, cx| workspace.status.read(cx).ends().get().each);
            assert_eq!(dock.height, px(36.));
            assert!(
                px(beside * 2.) > dock.width - px(50.),
                "{beside} at each end of {dock:?}"
            );
        }
        parts[&Part::Files].size.height
    };
    let edges = [BarEdge::Top, BarEdge::Bottom];
    for &tabs in TabsAt::ALL {
        for (edge, &shape) in edges
            .into_iter()
            .flat_map(|edge| BarShape::ALL.iter().map(move |shape| (edge, shape)))
        {
            let mut style = Style {
                tabs,
                ..Style::default()
            };
            (style.bar.edge, style.bar.shape) = (edge, shape);
            let (with, without) = (files_of(&style, false), files_of(&style, true));
            assert!(without > with, "{tabs:?} {edge:?} {shape:?}: {without:?} for {with:?}");
        }
    }
    // The basket's pill comes with something in it, and the dock is as high as it is with the toolbar.
    assert!(!has_id(&mut visual, "basket"));
    let explorer = visual.update(|_, cx| explorer::explorer(cx));
    explorer.update(&mut visual, |e, cx| e.add_to_basket(vec!["C:\\Work\\a.txt".into()], cx));
    testing::settle(&mut visual, "the pill", |visual| has_id(visual, "basket"));
    let (pill, dock) = (bounds_of(&mut visual, "basket"), bounds_of(&mut visual, "dock"));
    assert!(
        dock.contains(&pill.center()) && dock.size.height == px(52.),
        "{pill:?} in {dock:?}"
    );
}

/// [#208](https://github.com/shadijhade/glint/issues/208): the words at the foot may have all that its end leaves, but for
/// where the toolbar or what is left of it stands between the two. What is free there moves the window.
#[gpui_kit::test]
fn the_words_at_the_foot_have_the_room_of_a_toolbar_that_is_not_between_them(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, workspace) = open_workspace(cx);
    visual.simulate_resize(size(px(1280.), px(800.)));
    let meet = |visual: &mut VisualTestContext| {
        frames(visual);
        workspace.read_with(visual, |workspace, cx| workspace.status.read(cx).ends().get().meet)
    };
    for (edge, align, hides, is_open) in [
        (BarEdge::Bottom, BarAlign::Center, false, false),
        (BarEdge::Bottom, BarAlign::Start, false, true),
        (BarEdge::Bottom, BarAlign::End, false, true),
        (BarEdge::Top, BarAlign::Center, false, true),
        (BarEdge::Bottom, BarAlign::Center, true, true),
    ] {
        let mut style = Style::default();
        (style.bar.edge, style.bar.align) = (edge, align);
        visual.update(|_, cx| state::update(cx, |s| s.hides.toolbar = hides));
        wear(&mut visual, style);
        assert_eq!(meet(&mut visual), is_open, "{edge:?} {align:?}, hidden: {hides}");
    }
    let words = bounds_of(&mut visual, "status-counts");
    let end = bounds_of(&mut visual, "status-bar-details");
    let between = point((words.right() + end.left()) / 2., words.center().y);
    assert!(between.x > words.right() + px(50.), "{words:?} and {end:?}");
    assert_eq!(frame_at(&mut visual, between), Some(WindowControlArea::Drag));
    assert_eq!(frame_at(&mut visual, words.center()), None);
    // The basket's pill stands in the middle again.
    let explorer = visual.update(|_, cx| explorer::explorer(cx));
    explorer.update(&mut visual, |e, cx| e.add_to_basket(vec!["C:\\Work\\a.txt".into()], cx));
    testing::settle(&mut visual, "the pill", |visual| has_id(visual, "basket"));
    assert!(!meet(&mut visual));
}

/// Windows' material is seen through what a theme leaves of the window's fill, and through nothing that is under it.
#[gpui_kit::test]
fn nothing_is_painted_under_the_windows_own_fill(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    cx.executor().allow_parking();
    let window = cx.update(|cx| {
        testing::init(cx);
        explorer::init_with(cx, FakeDisk::new().source());
        state::update(cx, |s| s.backdrop = Backdrop::Solid);
        open_main_window(cx).expect("the window opens").0
    });
    let mut visual = VisualTestContext::from_window(window, cx);
    visual.run_until_parked();
    let (first, fill) = visual.update(|window, cx| {
        window.render_frame(cx);
        let first = window.painted_quads().into_iter().next().map(|quad| quad.background);
        (first, theme::window_fill(cx))
    });
    assert_eq!(first, Some(fill.into()));
}

/// A figure that stands in a head and comes down over the files is in one piece where the preview is beside them.
#[gpui_kit::test]
fn what_is_stuck_at_the_top_of_the_files_ends_where_their_head_does(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _) = open_workspace(cx);
    visual.simulate_resize(size(px(1400.), px(800.)));
    let [top, foot] = [Spot::TopEnd, Spot::BottomEnd].map(|at| Sticker {
        at,
        x: 0,
        y: 0,
        ..Sticker::new(Motif::parse("cat").expect("a sign"))
    });
    for &sheet in SheetShape::ALL {
        let style = Style {
            sheet,
            stickers: [top.clone(), foot.clone()].into_iter().collect(),
            ..Style::default()
        };
        wear(&mut visual, style);
        let parts = parts_of(&mut visual);
        let (head, preview) = (parts[&Part::Header], parts[&Part::Preview]);
        assert!(
            head.right() < preview.left() + px(2.),
            "{sheet:?}: the preview is beside them"
        );
        let ends = visual
            .update(|_, cx| [&top, &foot].map(|sticker| art::sticker_box(sticker, cx).expect("it is drawn").right()));
        let of_foot = if sheet == SheetShape::Islands { head } else { preview };
        for (end, part) in ends.into_iter().zip([head, of_foot]) {
            assert!((end - part.right()).abs() <= px(3.), "{sheet:?}: {end:?} at {part:?}");
        }
    }
}

/// A figure that has the sidebar's foot to itself has it also under Settings, and with the preview over those.
#[gpui_kit::test]
fn settings_end_over_what_keeps_the_sidebars_foot_clear(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _) = open_workspace(cx);
    visual.simulate_resize(size(px(1400.), px(900.)));
    let figure = Sticker {
        on: StickOn::Sidebar,
        at: Spot::Bottom,
        keeps_clear: true,
        ..Sticker::new(Motif::parse("cat").expect("a sign"))
    };
    let style = Style {
        stickers: [figure.clone()].into_iter().collect(),
        ..Style::default()
    };
    wear(&mut visual, style);
    let settings_over_it = |visual: &mut VisualTestContext| {
        let figure = visual.update(|_, cx| art::sticker_box(&figure, cx).expect("it is drawn"));
        let buttons = ["sidebar-plugins", "sidebar-themes", "sidebar-settings"].map(|id| bounds_of(visual, id));
        for button in buttons {
            assert!(button.bottom() <= figure.top(), "{button:?} over {figure:?}");
        }
        buttons[0]
    };
    settings_over_it(&mut visual);
    visual.dispatch_action(actions::MovePreview);
    for compact in [true, false] {
        visual.update(|_, cx| state::update(cx, |s| s.rail.compact_footer = compact));
        for high in [900., 600.] {
            visual.simulate_resize(size(px(1400.), px(high)));
            let top_foot = settings_over_it(&mut visual);
            let preview = bounds_of(&mut visual, "sidebar-preview");
            assert!(preview.bottom() <= top_foot.top(), "{preview:?} over {top_foot:?}");
        }
    }
}

#[gpui_kit::test]
fn what_hangs_under_the_address_ends_in_the_window_where_that_has_a_row_of_its_own(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, workspace) = open_workspace(cx);
    visual.simulate_resize(size(px(900.), px(360.)));
    visual.update(|window, _| window.activate_window());
    for tabs in [TabsAt::Sidebar, TabsAt::Title] {
        wear(
            &mut visual,
            Style {
                tabs,
                ..Style::default()
            },
        );
        visual.update(|window, cx| workspace.update(cx, |workspace, cx| workspace.focus_files(window, cx)));
        visual.dispatch_action(actions::SearchHere);
        // The box hears that it has the keyboard with the first frame that shows it so.
        testing::settle(&mut visual, "the hints", |visual| has_id(visual, "address-hints"));
        let hints = bounds_of(&mut visual, "address-hints");
        assert!(
            hints.bottom() <= px(360.) && hints.size.height > px(200.),
            "{tabs:?}: {hints:?}"
        );
        press(&mut visual, "escape");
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

/// The plugin that has the Theme Studio.
fn plugin() -> Plugin {
    const PLUGIN: &str = r#"{"name": "Theme Studio", "main": "main.js", "may": [{"looks": true, "why": "It makes themes"}],
        "places": [{"label": "Theme Studio", "call": "studio", "beside": true}]}"#;
    Plugin::read(STUDIO.0, PLUGIN).expect("a plugin")
}

/// Puts it on this PC.
pub(super) fn installs_studio(visual: &mut VisualTestContext) {
    let explorer = visual.update(|_, cx| explorer::explorer(cx));
    explorer.update(visual, |explorer, cx| explorer.set_plugins(&[plugin()].into(), cx));
}

/// Its code runs too, and does nothing. What this gives says which agent is at work for the Studio.
pub(super) fn runs_studio(visual: &mut VisualTestContext) -> AtWork {
    installs_studio(visual);
    visual.update(|_, cx| testing::idle_plugin(cx, plugin()))
}

/// Asks for the Studio, as Glint's menu does.
pub(super) fn toggles(visual: &mut VisualTestContext) {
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
fn the_studio_goes_on_out_of_sight_while_an_agent_is_at_work(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, workspace) = open_workspace(cx);
    let agent = runs_studio(&mut visual);
    let works = |name| *agent.lock().expect("no test has failed") = name;
    let aside = |visual: &mut VisualTestContext| {
        testing::settle_notifications(visual);
        (
            workspace.read_with(visual, |workspace, _| workspace.aside.len()),
            testing::notices(visual),
        )
    };
    toggles(&mut visual);
    press(&mut visual, "escape");
    assert_eq!((studio(&mut visual), aside(&mut visual)), (None, (0, 0)), "it is gone");
    toggles(&mut visual);
    works(Some("Claude Code"));
    press(&mut visual, "escape");
    assert_eq!((studio(&mut visual), aside(&mut visual)), (None, (1, 1)));
    // Each way there leads to the same page.
    toggles(&mut visual);
    assert!(studio(&mut visual).is_some());
    assert_eq!(aside(&mut visual), (0, 0));
    toggles(&mut visual);
    testing::click_label(&mut visual, "Show");
    assert_eq!(aside(&mut visual), (0, 0));
    assert!(studio(&mut visual).is_some());
    // The person can stop the agent, and it can end.
    toggles(&mut visual);
    testing::click_label(&mut visual, "Stop");
    assert_eq!((studio(&mut visual), aside(&mut visual)), (None, (0, 0)));
    toggles(&mut visual);
    toggles(&mut visual);
    works(None);
    for (time, there) in [(Duration::from_secs(3), 1), (Duration::from_mins(5), 0)] {
        visual.executor().advance_clock(time);
        assert_eq!(aside(&mut visual), (there, 0), "{time:?}");
    }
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
