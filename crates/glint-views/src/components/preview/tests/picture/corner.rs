//! The button over the corner of a picture, which copies it.

use super::*;

/// The button, and what it stands on.
const COPY: &str = "preview-copy-over";
const PLATE: &str = "preview-corner";

impl Picture {
    /// What the button's tooltip says.
    fn says(&mut self) -> String {
        let button = testing::by_id(&mut self.env.visual, COPY);
        button.description().expect("it has a tooltip").to_owned()
    }

    /// Presses the button and waits for `done`.
    fn copy_until(&mut self, what: &str, done: impl FnMut(&mut Env) -> bool) {
        self.click(COPY);
        self.env.until(what, done);
    }
}

fn confirmed(env: &mut Env) -> bool {
    testing::by_id(&mut env.visual, COPY).description() == Some("Copied")
}

/// Issue #179.
#[gpui_kit::test]
fn the_button_over_a_picture_copies_it_and_says_so_for_a_moment(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut picture = Picture::small(cx);
    // Where the row under the picture has no room for that tool.
    picture.give_width(120.);
    assert!(!picture.env.has_id("preview-copy-picture"));
    let hint = picture.says();
    picture.copy_until("it is confirmed", confirmed);
    assert_eq!(picture.env.fake.count("copy"), 1);
    assert_eq!(testing::notices(&mut picture.env.visual), 0);
    picture.env.executor.advance_clock(Duration::from_secs(2));
    picture.rest();
    assert_eq!(picture.says(), hint);

    // What went wrong is said, and nothing is confirmed.
    picture.copy_until("it is confirmed", confirmed);
    picture.env.fake.clipboard_busy.set(true);
    picture.copy_until("a notice", |env| testing::notices(&mut env.visual) == 1);
    assert_eq!(picture.says(), hint);
}

#[gpui_kit::test]
fn the_button_over_a_picture_is_reached_and_pressed_with_the_keyboard(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut picture = Picture::small(cx);
    let env = &mut picture.env;
    let on_it = |env: &mut Env| testing::by_id(&mut env.visual, COPY).focused() == Some(true);
    // In a window just opened nothing has the keyboard, and a key goes nowhere.
    env.visual.update(|window, cx| {
        if window.focused(cx).is_none() {
            window.focus_next(cx);
        }
    });
    let reached = (0..200).any(|_| {
        env.press("tab");
        on_it(env)
    });
    assert!(reached, "Tab gets to it");
    assert!(testing::fills_in(&mut env.visual, PLATE)[0].a > 0., "it is in sight");
    env.press("enter");
    env.until("it is confirmed", confirmed);
    assert!(on_it(env), "the keyboard stays on it");
}

#[gpui_kit::test]
fn a_picture_that_is_copied_once_another_file_is_shown_is_said_in_a_notice(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut picture = Picture::small(cx);
    let (open, gate) = async_channel::bounded(1);
    *picture.env.fake.copy_gate.borrow_mut() = Some(gate);
    picture.click(COPY);
    picture.env.select("notes.txt");
    assert_eq!(testing::notices(&mut picture.env.visual), 0);
    open.try_send(()).expect("it waits");
    picture
        .env
        .until("a notice", |env| testing::notices(&mut env.visual) == 1);
}

/// It lies over the picture, which a press and a drag there would take hold of, and two would zoom.
#[gpui_kit::test]
fn a_press_on_the_button_over_a_picture_is_none_on_the_picture(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut picture = Picture::photo(cx);
    let view = picture.view.clone();
    picture.env.focus(&view);
    picture.press("1");
    let (placed, at) = (
        picture.placed(),
        testing::bounds_of(&mut picture.env.visual, COPY).center(),
    );
    assert!(placed.contains(&at));
    let (left, none) = (MouseButton::Left, Modifiers::none());
    picture.env.visual.simulate_mouse_down(at, left, none);
    picture
        .env
        .visual
        .simulate_mouse_move(at - point(px(80.), px(-40.)), left, none);
    picture
        .env
        .visual
        .simulate_mouse_up(at - point(px(80.), px(-40.)), left, none);
    for clicks in [1, 2] {
        testing::press_at(&mut picture.env.visual, at, clicks);
    }
    picture.rest();
    assert_eq!(picture.placed(), placed);
    // The wheel is the picture's there too.
    picture.wheel(at, point(0., 1.), Modifiers::control());
    assert!(picture.placed().size.width > placed.size.width);
}

#[gpui_kit::test]
fn the_button_over_a_picture_is_where_one_can_be_copied_and_out_of_the_lens_way(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut picture = Picture::small(cx);
    assert!(picture.env.has_id(COPY));
    picture.click("preview-colors");
    assert!(!picture.env.has_id(COPY));
    picture.click("preview-colors");
    for rtl in [false, true] {
        testing::mirror(&mut picture.env.visual, rtl);
        picture.rest();
        let plate = testing::bounds_of(&mut picture.env.visual, PLATE);
        let space = picture.space();
        assert!(space.contains(&plate.origin) && space.contains(&plate.bottom_right()));
        assert_eq!(plate.center().x < space.center().x, rtl);
    }
    testing::mirror(&mut picture.env.visual, false);
    // Windows doesn't read Photoshop's.
    picture
        .env
        .open_files("art", &[("cover.psd", &psd(60, 40, [200, 30, 30], true))]);
    picture.env.select("cover.psd");
    assert!(picture.env.has_id("preview-picture") && !picture.env.has_id(COPY));
}
