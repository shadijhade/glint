//! Tests of the stickers' controls, and of their handles in the window.

use super::stick::{Handles, Stick};
use crate::kit::prelude::*;
use crate::testing::{self, click, has_id, press};
use crate::{art, state, theme};
use glint_model::store::Theme;
use glint_model::style::{Motif, StickOn, Sticker, Stickers, Style};
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{Corners, Modifiers, TestAppContext, VisualTestContext, size};

/// How wide the controls are: as on a page beside the files.
const WIDE: Pixels = px(352.);

/// A window with the controls in it, and the handles over all of it.
struct Held {
    focus: FocusHandle,
    stick: Entity<Stick>,
    handles: Entity<Handles>,
    _lost: Subscription,
}

impl Render for Held {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .relative()
            .size_full()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                this.stick.update(cx, |stick, cx| stick.key(event, cx));
            }))
            .child(div().w(WIDE).h_full().child(self.stick.clone()))
            .children(art::stickers(theme::stickers(cx), StickOn::Top, Corners::default(), cx))
            .child(self.handles.clone())
    }
}

/// Such a window, in the dark.
fn open(cx: &mut TestAppContext) -> VisualTestContext {
    cx.update(testing::init);
    cx.update(|cx| state::update(cx, |s| s.theme = Theme::Dark));
    let (visual, _) = testing::open_window(cx, |window, cx| {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let stick = cx.new(|cx| Stick::new(focus.clone(), window, cx));
        let handles = cx.new(|cx| Handles::new(stick.clone(), window, cx));
        cx.new(|cx| Held {
            focus,
            stick,
            handles,
            // What had the keyboard is gone, and the keys are the page's again.
            _lost: cx.on_focus_lost(window, |held: &mut Held, window, cx| held.focus.focus(window, cx)),
        })
    });
    visual.simulate_resize(size(px(900.), px(2400.)));
    visual
}

fn style(visual: &mut VisualTestContext) -> Style {
    visual.update(|_, cx| state::settings(cx).style.clone())
}

/// The only sticker there is.
fn sticker(visual: &mut VisualTestContext) -> Sticker {
    let stickers = style(visual).stickers;
    assert_eq!(stickers.len(), 1);
    stickers[0].clone()
}

/// Puts the chosen sticker over all of the window, which is the one layer that this one has.
fn put_on_top(visual: &mut VisualTestContext) {
    let top = StickOn::ALL.iter().position(|on| *on == StickOn::Top);
    click(visual, format!("settings-choice-sticker-on-{}", top.expect("a layer")));
}

#[gpui_kit::test]
fn a_sticker_is_added_and_moved_and_taken_off(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx);
    // Without one, what one is chosen in is open at once.
    assert!(has_id(&mut visual, "look-chooser"));
    click(&mut visual, "look-motif-art:cat-sitting");
    let added = sticker(&mut visual);
    assert_eq!(added.draw, Motif::Art("cat-sitting".into()));
    // It is chosen, so the keys are its own.
    put_on_top(&mut visual);
    let from = sticker(&mut visual);
    assert_eq!(from.on, StickOn::Top);
    press(&mut visual, "left");
    press(&mut visual, "shift-up");
    let moved = sticker(&mut visual);
    assert_eq!(
        (moved.x - from.x, moved.y - from.y),
        (1, 10),
        "it is at the foot and the end"
    );
    click(&mut visual, "settings-button-sticker-flip");
    assert!(sticker(&mut visual).flip);
    press(&mut visual, "ctrl-d");
    assert_eq!(style(&mut visual).stickers.len(), 2, "and Ctrl+D sticks another one on");
    press(&mut visual, "delete");
    assert_eq!(sticker(&mut visual).draw, added.draw);
    // None is chosen now, and Delete has nothing to take off.
    press(&mut visual, "delete");
    assert_eq!(style(&mut visual).stickers.len(), 1);
}

#[gpui_kit::test]
fn the_sidebar_keeps_a_sticker_clear_at_its_ends_only(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx);
    click(&mut visual, "look-motif-art:cat-sitting");
    let clear = "settings-switch-sticker-clear";
    assert!(!has_id(&mut visual, clear), "it is under the files");
    let sidebar = StickOn::ALL.iter().position(|on| *on == StickOn::Sidebar);
    click(
        &mut visual,
        format!("settings-choice-sticker-on-{}", sidebar.expect("a layer")),
    );
    click(&mut visual, clear);
    assert!(sticker(&mut visual).keeps_clear);
    click(&mut visual, "sticker-at-middle");
    assert!(!has_id(&mut visual, clear), "in the middle rows are on both sides");
    click(&mut visual, "sticker-at-top");
    click(&mut visual, clear);
    assert!(!sticker(&mut visual).keeps_clear);
}

#[gpui_kit::test]
fn a_drag_moves_a_sticker_to_where_it_is_let_go(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx);
    visual.update(|_, cx| {
        state::update(cx, |s| {
            let mut one = Sticker::new(Motif::Sign("cat".into()));
            one.on = StickOn::Top;
            s.style.stickers = Stickers::default().with(|all| all.push(one));
        });
    });
    let handle = visual.update(|window, cx| {
        window.render_frame(cx);
        window.find(("sticker-handle", 0_usize)).bounds()
    });
    let (from, to) = (handle.center(), handle.center() - point(px(120.), px(200.)));
    let none = Modifiers::default();
    visual.simulate_mouse_down(from, MouseButton::Left, none);
    visual.simulate_mouse_move(from - point(px(20.), px(20.)), Some(MouseButton::Left), none);
    visual.simulate_mouse_move(to, Some(MouseButton::Left), none);
    visual.simulate_mouse_up(to, MouseButton::Left, none);
    let moved = visual.update(|window, cx| {
        window.render_frame(cx);
        window.find(("sticker-handle", 0_usize)).bounds()
    });
    let off = moved.center() - to;
    assert!(off.x.abs() < px(3.) && off.y.abs() < px(3.), "{off:?}");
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

#[gpui_kit::test]
fn a_sticker_is_sized_and_turned_by_its_dots(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx);
    click(&mut visual, "look-motif-art:fox");
    put_on_top(&mut visual);
    let first = sticker(&mut visual);
    drag(&mut visual, "sticker-sizes", point(px(40.), px(30.)));
    let larger = sticker(&mut visual);
    assert!(larger.size > first.size, "{larger:?}");
    drag(&mut visual, "sticker-turns", point(px(60.), px(20.)));
    let turned = sticker(&mut visual);
    assert!(turned.turn > 0, "{turned:?}");
    assert_eq!(turned.size, larger.size);
}
