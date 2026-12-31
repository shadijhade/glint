//! The sides of a page's dialog, which can be dragged. The window is 1000 px wide.

use super::*;
use crate::testing::{bounds_of, press};
use gpui_kit::{Modifiers, MouseButton};

/// A table has the dialog 860 px wide by itself.
const TABLE: &str = r#"[{"id": "files", "table": {"columns": ["Name", "Size"], "rows": [["a.txt", 5]]}}]"#;

/// How wide the dialog is. It is in the middle of the window, and what can be dragged goes 3 px into it, from the line
/// around it on.
fn width(cx: &mut VisualTestContext) -> Pixels {
    let [left, right] = ["dialog-left", "dialog-right"].map(|side| bounds_of(cx, side));
    let (from, to) = (left.right() - px(4.), right.left() + px(4.));
    assert!((from + to - px(1000.)).abs() < px(1.), "{from:?} to {to:?}");
    to - from
}

/// Drags the `side` by `way`.
fn drag(cx: &mut VisualTestContext, side: &'static str, way: f32) {
    let from = bounds_of(cx, side).center();
    let to = from + point(px(way), px(0.));
    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::default());
    // The first step says only that it is a drag.
    for at in [from + point(px(way.signum() * 4.), px(0.)), to] {
        cx.simulate_mouse_move(at, MouseButton::Left, Modifiers::default());
        testing::frames(cx);
    }
    cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::default());
    testing::frames(cx);
}

/// What is kept of the dialogs' widths.
fn kept(cx: &mut VisualTestContext) -> Vec<(String, f32)> {
    cx.update(|_, cx| {
        let app = persistence::app(cx).expect("there is a state");
        Vec::from_iter(app.plugin_widths.clone())
    })
}

#[gpui_kit::test]
fn a_dialog_is_as_wide_as_its_sides_are_dragged(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _) = page(cx, TABLE);
    assert_eq!(width(&mut visual), px(860.));
    // Its other side goes along, for it stays in the middle.
    drag(&mut visual, "dialog-right", -50.);
    assert_eq!(width(&mut visual), px(760.));
    drag(&mut visual, "dialog-left", -30.);
    assert_eq!(width(&mut visual), px(820.));
    // The window's own edges stay free, and so does what the page needs.
    drag(&mut visual, "dialog-right", 300.);
    assert_eq!(width(&mut visual), px(968.));
    drag(&mut visual, "dialog-left", 450.);
    assert_eq!(width(&mut visual), px(400.));
    assert!(is_open(&mut visual), "a press beside it isn't one on the window");
}

#[gpui_kit::test]
fn a_commands_dialog_comes_up_as_wide_as_it_was_left(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, fake) = window(cx, false);
    let shows = |cx: &mut VisualTestContext, label: &str| {
        choose_of(cx, "pages", label);
        fake.code().shows_first(TABLE, cx);
    };
    shows(&mut visual, "Show");
    drag(&mut visual, "dialog-right", -50.);
    assert_eq!(kept(&mut visual), [("pages/Show".to_owned(), 760.)]);
    press(&mut visual, "escape");
    assert!(!is_open(&mut visual));
    // Another command has a page of its own.
    shows(&mut visual, "Tell");
    assert_eq!(width(&mut visual), px(860.));
    press(&mut visual, "escape");
    shows(&mut visual, "Show");
    assert_eq!(width(&mut visual), px(760.));
    let side = bounds_of(&mut visual, "dialog-left").center();
    for count in 1..=2 {
        testing::press_at(&mut visual, side, count);
    }
    testing::frames(&mut visual);
    assert_eq!((width(&mut visual), kept(&mut visual)), (px(860.), Vec::new()));
}
