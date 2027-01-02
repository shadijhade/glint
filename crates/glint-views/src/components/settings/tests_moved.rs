//! Tests of Settings that are dragged aside and pulled larger and smaller.

use super::open_with;
use super::tests::{Fake, open_settings};
use crate::kit::prelude::*;
use crate::testing;
use gpui_kit::component::Theme;
use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{TestAppContext, VisualTestContext};
use std::sync::Arc;

/// Presses the button at `from`, takes the pointer `by` as much and lets go. Where Settings are then.
fn dragged(visual: &mut VisualTestContext, from: Point<Pixels>, by: Point<Pixels>) -> Bounds<Pixels> {
    let (left, none) = (MouseButton::Left, Modifiers::none());
    visual.simulate_mouse_down(from, left, none);
    visual.simulate_mouse_move(from + by, left, none);
    testing::frames(visual);
    visual.simulate_mouse_up(from + by, left, none);
    testing::frames(visual);
    testing::bounds_of(visual, "settings")
}

/// Whether what is behind the dialog is dimmed.
fn is_dimmed(visual: &mut VisualTestContext) -> bool {
    visual.update(|window, cx| {
        window.render_frame(cx);
        let whole = window.viewport_size().scale(window.scale_factor());
        let dim = Theme::global(cx).overlay;
        let mut quads = window.painted_quads().into_iter();
        quads.any(|quad| quad.bounds.size == whole && quad.background == dim.into())
    })
}

/// What Windows would take a press at `at` for: the window's caption, or none of its frame.
fn caption_at(visual: &mut VisualTestContext, at: Point<Pixels>) -> Option<WindowControlArea> {
    visual.simulate_mouse_move(at, None, Modifiers::default());
    visual.update(|window, _| window.window_control_at_mouse())
}

/// [#206](https://github.com/shadijhade/glint/issues/206), [#225](https://github.com/shadijhade/glint/issues/225): beside
/// Settings one sees what they change.
#[gpui_kit::test]
fn settings_are_dragged_by_their_top_and_what_is_behind_them_is_clear_then(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Arc::new(Fake::new());
    let (mut visual, _) = open_settings(cx, &fake, None);
    let start = testing::bounds_of(&mut visual, "settings");
    let top = testing::bounds_of(&mut visual, "settings-page-top").center();
    assert_eq!(dragged(&mut visual, top, point(px(3.), px(2.))), start, "a hand slips");
    assert!(is_dimmed(&mut visual));
    let by = point(px(-150.), px(90.));
    assert_eq!(dragged(&mut visual, top, by), start + by);
    assert!(!is_dimmed(&mut visual));
    // What is over the list of pages is their top too.
    let side = testing::bounds_of(&mut visual, "settings-side-top").center();
    let back = point(px(250.), px(-60.));
    assert_eq!(dragged(&mut visual, side, back), start + by + back);
    // What is on the page is pressed as before.
    let body = testing::bounds_of(&mut visual, "settings-body").center();
    assert_eq!(dragged(&mut visual, body, by), start + by + back);

    // Wherever they are dragged to, the pointer gets hold of them again.
    let window = visual.update(|window, _| window.viewport_size());
    for (far, seen) in [
        (point(px(-4000.), px(-4000.)), point(px(96.), px(0.))),
        (
            point(px(4000.), px(4000.)),
            point(window.width - px(96.), window.height - px(48.)),
        ),
    ] {
        let from = testing::bounds_of(&mut visual, "settings-page-top").center();
        let at = dragged(&mut visual, from, far);
        // What is left in the window of their top.
        let (edge, inside) = if far.x < px(0.) {
            (at.right(), at.right() - px(70.))
        } else {
            (at.left(), at.left() + px(70.))
        };
        assert_eq!(point(edge, at.top()), seen, "{at:?}");
        let on_top = point(inside, at.top() + px(8.));
        assert_eq!(caption_at(&mut visual, on_top), None, "also over the title bar");
        for click in [1, 2] {
            testing::press_at(&mut visual, on_top, click);
        }
        testing::frames(&mut visual);
        assert_eq!(testing::bounds_of(&mut visual, "settings"), start, "a double click");
        assert!(is_dimmed(&mut visual));
    }
}

/// Clicks twice on the top of the page: Settings are in the middle then, as large as they always are.
fn put_back(visual: &mut VisualTestContext) -> Bounds<Pixels> {
    let top = testing::bounds_of(visual, "settings-page-top").center();
    for click in [1, 2] {
        testing::press_at(visual, top, click);
    }
    testing::frames(visual);
    testing::bounds_of(visual, "settings")
}

/// The left, the upper, the right and the lower edge of `at` are where `expected` has them, to half a pixel.
#[track_caller]
fn assert_edges(at: Bounds<Pixels>, expected: [Pixels; 4], what: &str) {
    let edges = [at.left(), at.top(), at.right(), at.bottom()];
    let mut both = edges.into_iter().zip(expected);
    let is_near = both.all(|(at, expected)| (at - expected).abs() <= px(0.5));
    assert!(is_near, "{what}: {edges:?} in place of {expected:?}");
}

/// [#225](https://github.com/shadijhade/glint/issues/225)
#[gpui_kit::test]
fn settings_are_pulled_by_their_edges_and_corners(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Arc::new(Fake::new());
    let (mut visual, _) = open_settings(cx, &fake, None);
    let start = testing::bounds_of(&mut visual, "settings");
    let by = point(px(30.), px(-20.));
    for (edge, follow) in [
        ("dialog-left", [1., 0., 0., 0.]),
        ("dialog-top", [0., 1., 0., 0.]),
        ("dialog-right", [0., 0., 1., 0.]),
        ("dialog-bottom", [0., 0., 0., 1.]),
        ("dialog-top-left", [1., 1., 0., 0.]),
        ("dialog-top-right", [0., 1., 1., 0.]),
        ("dialog-bottom-left", [1., 0., 0., 1.]),
        ("dialog-bottom-right", [0., 0., 1., 1.]),
    ] {
        let strip = testing::bounds_of(&mut visual, edge);
        // Outside of the line too, where a press closes Settings else.
        let outer = |from: Pixels, to: Pixels, first: f32, last: f32| {
            let middle = from + (to - from) * 0.5;
            let to_last = to - px(1.) - middle;
            middle + to_last * last - to_last * first
        };
        let [left, top, right, bottom] = follow;
        let from = point(
            outer(strip.left(), strip.right(), left, right),
            outer(strip.top(), strip.bottom(), top, bottom),
        );
        assert!(!start.contains(&from), "{edge}: {from:?}");
        assert_eq!(caption_at(&mut visual, from), None, "{edge}");
        let now = dragged(&mut visual, from, by);
        let expected = [
            start.left() + by.x * left,
            start.top() + by.y * top,
            start.right() + by.x * right,
            start.bottom() + by.y * bottom,
        ];
        assert_edges(now, expected, edge);
        assert!(!is_dimmed(&mut visual), "{edge}");
        assert_eq!(put_back(&mut visual), start, "{edge}");
        assert!(is_dimmed(&mut visual), "{edge}");
    }
}

/// They never get too small for what is on them, and never leave the window: in a small one they fit as before.
#[gpui_kit::test]
fn settings_are_pulled_only_as_far_as_they_can_be_used(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Arc::new(Fake::new());
    let (mut visual, _) = open_settings(cx, &fake, None);
    let start = testing::bounds_of(&mut visual, "settings");
    let window = visual.update(|window, _| window.viewport_size());
    let pull = |visual: &mut VisualTestContext, edge: &'static str, far: f32| {
        let from = testing::bounds_of(visual, edge).center();
        dragged(visual, from, point(px(far), px(far)))
    };
    assert!(testing::has_id(&mut visual, "settings-side-top"));
    let small = pull(&mut visual, "dialog-bottom-right", -4000.);
    assert_eq!(small, Bounds::new(start.origin, size(px(480.), px(320.))));
    assert!(
        !testing::has_id(&mut visual, "settings-side-top"),
        "the list has the signs of the pages alone"
    );
    let up = pull(&mut visual, "dialog-top-left", -4000.);
    assert_edges(up, [px(0.), px(0.), small.right(), small.bottom()], "up");
    assert_eq!(
        caption_at(&mut visual, point(px(200.), px(1.))),
        None,
        "over the title bar"
    );
    let large = pull(&mut visual, "dialog-bottom-right", 4000.);
    let most = window.map(|long| long - px(34.));
    assert_edges(large, [px(0.), px(0.), most.width, most.height], "large");
    visual.simulate_resize(size(px(600.), px(500.)));
    testing::frames(&mut visual);
    assert_eq!(
        testing::bounds_of(&mut visual, "settings").size,
        size(px(566.), px(466.))
    );
}

/// They are where they always were the next time. In a narrow window the search box is a part of their top, and what is
/// pressed in it is its own.
#[gpui_kit::test]
fn settings_that_were_dragged_open_in_the_middle_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Arc::new(Fake::new());
    let (mut visual, _) = open_settings(cx, &fake, None);
    visual.simulate_resize(size(px(700.), px(700.)));
    let start = testing::bounds_of(&mut visual, "settings");
    let search = visual.update(|window, _| window.find_by_label("Search settings").bounds().center());
    let by = point(px(60.), px(40.));
    assert_eq!(dragged(&mut visual, search, by), start);
    let top = testing::bounds_of(&mut visual, "settings-page-top").origin + point(px(20.), px(10.));
    assert_eq!(dragged(&mut visual, top, by), start + by);
    visual.simulate_keystrokes("escape");
    testing::frames(&mut visual);
    assert!(!testing::has_id(&mut visual, "settings"));
    visual.update(|window, cx| open_with(window, cx, fake.clone(), false, None));
    testing::frames(&mut visual);
    assert_eq!(testing::bounds_of(&mut visual, "settings").center().x, start.center().x);
    assert!(is_dimmed(&mut visual));
}
