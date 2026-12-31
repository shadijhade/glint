//! Tests of the stickers' controls, and of their handles in the window.

use super::stick::{Handles, Stick};
use crate::kit::prelude::*;
use crate::testing::{self, click, has_id, press};
use crate::{art, state, theme};
use glint_model::store::Theme;
use glint_model::style::{ModeFilter, Motif, Moves, Spot, StickOn, Sticker, Stickers, Style};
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
fn drag(visual: &mut VisualTestContext, id: impl Into<ElementId>, by: Point<Pixels>) {
    drag_with(visual, id, by, Modifiers::default());
}

/// [`drag`] with these `keys` held.
fn drag_with(visual: &mut VisualTestContext, id: impl Into<ElementId>, by: Point<Pixels>, keys: Modifiers) {
    let id = id.into();
    let from = visual.update(|window, cx| {
        window.render_frame(cx);
        window.find(id).bounds().center()
    });
    visual.simulate_mouse_move(from, None, keys);
    visual.simulate_mouse_down(from, MouseButton::Left, keys);
    visual.simulate_mouse_move(from + by * 0.5, Some(MouseButton::Left), keys);
    visual.simulate_mouse_move(from + by, Some(MouseButton::Left), keys);
    visual.simulate_mouse_up(from + by, MouseButton::Left, keys);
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

/// Two cats over the window, one of them `apart` from the other, and the first of them chosen.
fn two_cats(visual: &mut VisualTestContext, apart: (i16, i16)) {
    visual.update(|_, cx| {
        state::update(cx, |s| {
            let mut one = Sticker::new(Motif::Sign("cat".into()));
            one.on = StickOn::Top;
            (one.x, one.y) = (80, 80);
            let mut other = one.clone();
            (other.x, other.y) = (one.x + apart.0, one.y + apart.1);
            s.style.stickers = Stickers::default().with(|all| all.extend([one, other]));
        });
    });
    click(visual, ("sticker", 0_usize));
}

/// Presses what is called `id` with Ctrl held.
fn click_too(visual: &mut VisualTestContext, id: impl Into<ElementId>) {
    let id = id.into();
    let at = visual.update(|window, cx| {
        window.render_frame(cx);
        window.find(id).bounds().center()
    });
    let ctrl = Modifiers {
        control: true,
        ..Modifiers::default()
    };
    testing::press_with_at(visual, at, 1, ctrl);
}

/// How far each sticker is from the place that it keeps to.
fn places(visual: &mut VisualTestContext) -> Vec<(i16, i16)> {
    let stickers = style(visual).stickers;
    stickers.iter().map(|sticker| (sticker.x, sticker.y)).collect()
}

#[gpui_kit::test]
fn stickers_that_are_chosen_together_go_together(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx);
    two_cats(&mut visual, (100, 150));
    assert!(has_id(&mut visual, "settings-sticker"), "one alone has its own choices");
    click_too(&mut visual, ("sticker", 1_usize));
    assert!(has_id(&mut visual, "settings-stickers-chosen"));
    assert!(!has_id(&mut visual, "settings-sticker"));
    press(&mut visual, "shift-left");
    assert_eq!(
        places(&mut visual),
        [(90, 80), (190, 230)],
        "they are at the end, and go in from there"
    );
    drag(&mut visual, "sticker-sizes", point(px(60.), px(60.)));
    let sizes: Vec<u16> = style(&mut visual).stickers.iter().map(|sticker| sticker.size).collect();
    assert!(sizes[0] > Sticker::USUAL_SIZE && sizes[0] == sizes[1], "{sizes:?}");
    press(&mut visual, "ctrl-d");
    assert_eq!(style(&mut visual).stickers.len(), 4, "another like each of them");
    press(&mut visual, "delete");
    assert_eq!(
        style(&mut visual).stickers.len(),
        2,
        "and those are what is chosen then"
    );
    click(&mut visual, ("sticker", 0_usize));
    press(&mut visual, "ctrl-a");
    press(&mut visual, "delete");
    assert!(style(&mut visual).stickers.is_empty());
}

#[gpui_kit::test]
fn the_chosen_stickers_are_put_on_one_line(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx);
    two_cats(&mut visual, (100, 150));
    click_too(&mut visual, ("sticker", 1_usize));
    click(&mut visual, "settings-button-stickers-top");
    let [(first, upper), (second, lower)] = places(&mut visual)[..] else {
        panic!("there are two");
    };
    assert_eq!((first, second), (80, 180), "they stay where they are from side to side");
    assert_eq!((upper, lower), (230, 230), "the lower one goes up to the other");
    click(&mut visual, "settings-button-stickers-right");
    assert_eq!(places(&mut visual), [(80, 230), (80, 230)]);
}

#[gpui_kit::test]
fn a_sticker_goes_to_the_line_of_another_and_with_alt_it_does_not(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx);
    // Four pixels beside a line, once it is dragged away down.
    two_cats(&mut visual, (4, 300));
    click(&mut visual, ("sticker", 1_usize));
    drag(&mut visual, ("sticker-handle", 1_usize), point(px(0.), px(-60.)));
    let [(first, _), (second, _)] = places(&mut visual)[..] else {
        panic!("there are two");
    };
    assert_eq!(first, second, "their sides are on one line");
    two_cats(&mut visual, (4, 300));
    click(&mut visual, ("sticker", 1_usize));
    let alt = Modifiers {
        alt: true,
        ..Modifiers::default()
    };
    drag_with(&mut visual, ("sticker-handle", 1_usize), point(px(0.), px(-60.)), alt);
    let [(first, _), (second, _)] = places(&mut visual)[..] else {
        panic!("there are two");
    };
    assert_eq!(second - first, 4, "it is where the pointer has it");
}

#[gpui_kit::test]
fn a_sticker_that_swings_hangs_from_the_point_that_is_chosen(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx);
    two_cats(&mut visual, (100, 150));
    let first = |visual: &mut VisualTestContext| style(visual).stickers[0].clone();
    assert!(!has_id(&mut visual, "sticker-hangs"), "it stays still");
    assert!(!has_id(&mut visual, "settings-level-sticker-speed"));
    let swings = Moves::ALL.iter().position(|moves| *moves == Moves::Swings);
    click(
        &mut visual,
        format!("settings-choice-sticker-moves-{}", swings.expect("a motion")),
    );
    assert_eq!(first(&mut visual).moves, Moves::Swings);
    assert!(has_id(&mut visual, "settings-level-sticker-speed"));
    click(&mut visual, "sticker-hangs-bottom");
    assert_eq!(first(&mut visual).pivot, Spot::Bottom);
    // It is dragged in the window too.
    let size = f32::from(first(&mut visual).size);
    drag(&mut visual, "sticker-pivot", point(px(-size / 2.), px(-size)));
    assert_eq!(first(&mut visual).pivot, Spot::TopStart);
}

#[gpui_kit::test]
fn a_sticker_shows_a_few_pictures_one_after_another(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx);
    click(&mut visual, "look-motif-art:cat-sitting");
    let pace = "settings-choice-sticker-pace";
    assert!(!has_id(&mut visual, pace), "it shows one");
    click(&mut visual, "settings-button-sticker-frame");
    click(&mut visual, "look-motif-art:cat-sleeping");
    assert!(
        !has_id(&mut visual, "settings-switch-sticker-back"),
        "with two it is the same"
    );
    click(&mut visual, "look-motif-art:fox");
    let shown = sticker(&mut visual);
    let names: Vec<String> = shown.frames.iter().map(Motif::text).collect();
    assert_eq!(names, ["art:cat-sleeping", "art:fox"]);
    assert_eq!(shown.draw, Motif::Art("cat-sitting".into()));
    assert!(shown.fps > 0, "it changes from then on");
    click(&mut visual, format!("{pace}-3"));
    assert_eq!(sticker(&mut visual).fps, 8);
    click(&mut visual, "settings-switch-sticker-back");
    assert!(sticker(&mut visual).ping_pong);
    click(&mut visual, "settings-button-sticker-frame-1");
    let names: Vec<String> = sticker(&mut visual).frames.iter().map(Motif::text).collect();
    assert_eq!(names, ["art:fox"]);
}

#[gpui_kit::test]
fn a_sticker_is_there_in_one_mode_and_goes_along_with_the_pointer(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx);
    click(&mut visual, "look-motif-art:fox");
    let light = ModeFilter::ALL.iter().position(|mode| *mode == ModeFilter::Light);
    click(
        &mut visual,
        format!("settings-choice-sticker-mode-{}", light.expect("a mode")),
    );
    assert_eq!(sticker(&mut visual).mode, ModeFilter::Light);
    click(&mut visual, "settings-level-sticker-pointer-x");
    press(&mut visual, "end");
    press(&mut visual, "left");
    let along = sticker(&mut visual).parallax;
    assert_eq!((along.pointer_x, along.pointer_y), (98, 0));
}
