//! Tests of Settings that are dragged aside.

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
