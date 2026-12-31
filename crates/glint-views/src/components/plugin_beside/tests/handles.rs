//! Tests of what is taken hold of in the window itself while a page of a plugin that may change looks asks for it.

use super::scenery::{button, change, click, drag, page, rests, style};
use super::*;
use glint_model::style::craft::specks;
use glint_model::style::{Drawing, Drawings, Glow, GlowShape, Motif, Sticker};
use glint_model::wallpaper::Percent;
use gpui_kit::{Bounds, Modifiers, MouseButton, Pixels, Point};

/// Where what is found by `id` is over the window.
fn place(w: &mut World, id: impl Into<ElementId>) -> Bounds<Pixels> {
    testing::by_id(&mut w.visual, id).bounds()
}

/// The part of the window that the handles lie over: all of it but the page.
fn window(w: &mut World) -> Bounds<Pixels> {
    let page = place(w, "plugin-beside");
    let all = w.visual.update(|window, _| window.viewport_size());
    Bounds::new(Point::default(), size(page.left(), all.height))
}

fn glow(w: &mut World) -> Glow {
    style(w).glow
}

#[gpui_kit::test]
fn the_light_is_dragged_in_the_window(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    let code = w.opens();
    change(&mut w, |style| {
        style.glow.shape = GlowShape::Corner;
        style.glow.strength = Percent::new(40);
    });
    code.shows(&page("handles"), &mut w.visual);
    w.settles();
    assert!(!has_id(&mut w.visual, "look-light"), "the stickers come first");
    click(&mut w, &code, ("look-grip", 1_usize));
    let all = window(&mut w);
    let sun = place(&mut w, "look-light").center();
    assert!(sun.x < all.size.width * 0.2 && sun.y < all.size.height * 0.2, "{sun:?}");
    // It goes to the place that it is let go nearest to, and the sun stays under the pointer until then.
    let (left, none) = (MouseButton::Left, Modifiers::default());
    let to = point(all.size.width * 0.55, all.size.height * 0.16);
    w.visual.simulate_mouse_down(sun, left, none);
    testing::frames(&mut w.visual);
    w.visual.simulate_mouse_move(to, left, none);
    testing::frames(&mut w.visual);
    assert_eq!(glow(&mut w).shape, GlowShape::Lamp, "the look has it at once");
    let held = place(&mut w, "look-light").center();
    assert!(
        (held.x - to.x).abs() < px(1.) && (held.y - to.y).abs() < px(1.),
        "{held:?}"
    );
    w.visual.simulate_mouse_up(to, left, none);
    rests(&mut w, &code);
    let there = place(&mut w, "look-light").center();
    assert!(
        (there.x - all.size.width / 2.).abs() < px(1.),
        "{there:?} is the middle"
    );
    // The arrow of a lamp goes down: the farther its end, the stronger it is.
    let tip = place(&mut w, "look-light-strength").center();
    drag(&mut w, &code, tip, tip + point(px(20.), px(30.)));
    assert_eq!(glow(&mut w).strength, Percent::new(60));
    let kept = w.visual.update(|_, cx| cx.global::<Kept>().before.is_some());
    assert!(kept, "the look before it can be brought back");
}

#[gpui_kit::test]
fn the_light_comes_from_the_right_where_that_is_the_start(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    let code = w.opens();
    change(&mut w, |style| style.glow.shape = GlowShape::Corner);
    code.shows(&page("handles"), &mut w.visual);
    w.settles();
    click(&mut w, &code, ("look-grip", 1_usize));
    let left = place(&mut w, "look-light").center();
    testing::mirror(&mut w.visual, true);
    w.settles();
    // The page is at the other side then too.
    let page = place(&mut w, "plugin-beside");
    let right = place(&mut w, "look-light").center();
    let all = w.visual.update(|window, _| window.viewport_size());
    assert_eq!(page.left(), px(0.));
    assert!((all.width - right.x - left.x).abs() < px(1.), "{left:?} {right:?}");
    testing::mirror(&mut w.visual, false);
}

/// A page about one thing has its handle there at once, and no buttons for the others.
#[gpui_kit::test]
fn a_page_can_have_the_handles_of_one_thing_alone(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    let code = w.opens();
    change(&mut w, |style| {
        style.glow.shape = GlowShape::Corner;
        style.emitters = style
            .emitters
            .with(|there| *there = vec![specks::Start::Snow.emitter()]);
    });
    let only = |of: &str| {
        format!(
            r#"[{{"id": "made", "surface": {{"kind": "handles", "of": "{of}"}}}}, {{"id": "changed", "changed": "look"}}]"#
        )
    };
    for (of, there, other) in [
        ("light", "look-light", "look-wind"),
        ("wind", "look-wind", "look-light"),
    ] {
        code.shows(&only(of), &mut w.visual);
        w.settles();
        let mut has = |id: &'static str| has_id(&mut w.visual, id) || has_id(&mut w.visual, (id, 0_usize));
        assert!(has(there), "{of}");
        assert!(!has(other), "{of}");
        assert!(!has("look-grip"), "{of}");
    }
}

#[gpui_kit::test]
fn the_wind_is_dragged_in_the_window(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    let code = w.opens();
    let all = [specks::Start::Snow, specks::Start::Embers].map(specks::Start::emitter);
    change(&mut w, |style| {
        style.emitters = style.emitters.with(|there| *there = all.to_vec());
    });
    code.shows(&page("handles"), &mut w.visual);
    w.settles();
    click(&mut w, &code, ("look-grip", 2_usize));
    // Each has an arrow of its own. The second is taken hold of, and is the one that the page is about then.
    let tip = place(&mut w, ("look-wind", 1_usize)).center();
    drag(&mut w, &code, tip, tip + point(px(60.), px(0.)));
    let now = style(&mut w).emitters;
    assert_eq!(now[0], all[0]);
    // They rose, and are blown to the right as well.
    let (before, after) = (all[1].velocity, now[1].velocity);
    assert!(before.0 < 50 && after.0 > 300 && after.1 < 0, "{before:?} {after:?}");
    button(&mut w, &code, "specks-remove");
    assert_eq!(style(&mut w).emitters.to_vec(), [all[0].clone()]);
}

#[gpui_kit::test]
fn the_stickers_have_their_handles_and_their_keys(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    let code = w.opens();
    let drawing = r##"<svg viewBox="0 0 48 48"><circle cx="24" cy="24" r="20" fill="#e05050"/></svg>"##;
    let drawing = Drawing::read(drawing).expect("a drawing");
    change(&mut w, |style| {
        style.drawings = Drawings::default().with("moon", Some(drawing));
        let moon = Sticker::new(Motif::parse("own:moon").expect("a motif"));
        style.stickers = style.stickers.with(|all| all.push(moon));
    });
    code.shows(&page("handles"), &mut w.visual);
    w.settles();
    click(&mut w, &code, ("sticker", 0_usize));
    assert!(has_id(&mut w.visual, "settings-sticker"));
    press(&mut w.visual, "escape");
    w.settles();
    assert!(!has_id(&mut w.visual, "settings-sticker"));
    assert_eq!(*w.closed.borrow(), 0, "the page is still there");
    // The page has the keyboard after the next one, and goes with the one after that.
    press(&mut w.visual, "escape");
    press(&mut w.visual, "escape");
    assert_eq!(*w.closed.borrow(), 1);
}
