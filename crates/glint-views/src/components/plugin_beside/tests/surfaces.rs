//! Tests of what a look is made with by hand, on a page of a plugin that may change looks.

use super::*;
use glint_model::plugins::page::By;
use glint_model::style::craft::wheel::Spot;
use glint_model::style::{Color, Fill};
use gpui_kit::{Modifiers, MouseButton, Pixels, Point};

/// A wheel with two handles that stay across from each other. The first is the accent of the look.
const WHEEL: &str = r#"[{"id": "wheel", "surface": {"kind": "wheel", "handles": [
        {"across": 0.75, "down": 0.5, "light": 0.7, "label": "Main", "sets": ["accent"]},
        {"across": 0.25, "down": 0.5, "light": 0.7, "label": "Beside it"}],
        "turns": [0, 180], "move": "moved", "relight": "relit"}},
    {"id": "changed", "changed": "look"}]"#;

/// The same, once the code has both handles at other places.
const TURNED: &str = r#"[{"id": "wheel", "surface": {"kind": "wheel", "handles": [
        {"across": 0.5, "down": 0.75, "light": 0.7, "label": "Main", "sets": ["accent"]},
        {"across": 0.5, "down": 0.25, "light": 0.7, "label": "Beside it"}],
        "turns": [0, 180], "move": "moved", "relight": "relit"}},
    {"id": "changed", "changed": "look"}]"#;

/// Where the middle of the handle of this number is.
fn grip(w: &mut World, at: usize) -> Point<Pixels> {
    testing::by_id(&mut w.visual, ("plugin-wheel-handle", at))
        .bounds()
        .center()
}

/// The accent of the look that is seen.
fn accent(w: &mut World) -> Option<Color> {
    w.visual.update(|_, cx| {
        let style = &state::settings(cx).style;
        style.palette(theme::is_dark(cx)).accent.map(Fill::first)
    })
}

/// What the code heard last: the function, and what the person did.
fn heard(code: &Code) -> (String, Option<By>) {
    let press = code.last();
    (press.press, press.by)
}

fn near(one: f64, other: f64) -> bool {
    (one - other).abs() < 0.01
}

fn alike(one: Color, other: Color) -> bool {
    (0..3).all(|part| one.0[part].abs_diff(other.0[part]) <= 2)
}

#[gpui_kit::test]
fn a_handle_of_the_wheel_is_dragged_and_the_look_has_its_color_at_once(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    let code = w.opens();
    code.shows(WHEEL, &mut w.visual);
    w.settles();
    let (left, none) = (MouseButton::Left, Modifiers::default());
    let (main, other) = (grip(&mut w, 0), grip(&mut w, 1));
    // They are half a wheel apart.
    let wide = (main.x - other.x) * 2.;
    assert!(wide > px(100.) && main.y == other.y, "{main:?} {other:?}");
    let before = accent(&mut w);
    w.visual.simulate_mouse_down(main, left, none);
    testing::frames(&mut w.visual);
    assert_eq!(code.pressed(), [""; 0], "it is held where it is");
    assert_eq!(accent(&mut w), before);
    // A quarter of the wheel up.
    w.visual
        .simulate_mouse_move(main + point(px(0.), -wide / 4.), left, none);
    testing::frames(&mut w.visual);
    let (function, by) = heard(&code);
    let Some(By::Handle {
        handle: 0,
        across,
        down,
    }) = by
    else {
        panic!("{by:?}")
    };
    assert!(
        function == "moved" && near(across, 0.75) && near(down, 0.25),
        "{function} {by:?}"
    );
    let now = accent(&mut w).expect("the look has it");
    assert!(alike(now, Spot::at(0.75, 0.25).color(0.7)), "{now:?}");
    // The other one stays across from it.
    let across_from_it = other + point(px(0.), wide / 4.);
    let other_now = grip(&mut w, 1);
    assert!(
        (other_now.x - across_from_it.x).abs() < px(2.) && (other_now.y - across_from_it.y).abs() < px(2.),
        "{other_now:?}"
    );
    // What the code is told by the wheel itself is not a look that someone else changed.
    assert_eq!(code.pressed(), ["moved"]);
    // The code is behind: it hears of all that was done meanwhile at once, and its places wait for the hand.
    w.visual
        .simulate_mouse_move(main + point(px(0.), -wide / 8.), left, none);
    w.visual.simulate_mouse_move(main, left, none);
    testing::frames(&mut w.visual);
    assert_eq!(code.pressed(), ["moved"]);
    code.shows(TURNED, &mut w.visual);
    code.ends(Ok(()), &mut w.visual);
    w.settles();
    assert_eq!(code.pressed(), ["moved", "moved"]);
    let Some(By::Handle {
        handle: 0,
        across,
        down,
    }) = heard(&code).1
    else {
        panic!("the last place")
    };
    assert!(near(across, 0.75) && near(down, 0.5), "{across} {down}");
    assert_eq!(grip(&mut w, 0), main, "the hand has it");
    code.ends(Ok(()), &mut w.visual);
    w.visual.simulate_mouse_up(main, left, none);
    w.settles();
    // Let go, they are where the code has them.
    let turned = grip(&mut w, 0);
    assert!(
        (turned.x - (main.x - wide / 4.)).abs() < px(2.) && (turned.y - (main.y + wide / 4.)).abs() < px(2.),
        "{turned:?}"
    );
    assert_eq!(code.pressed(), ["moved", "moved"]);
}

#[gpui_kit::test]
fn the_wheel_is_used_with_the_keyboard_and_its_slider_says_how_light_a_color_is(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    let code = w.opens();
    code.shows(WHEEL, &mut w.visual);
    w.settles();
    let first = testing::by_id(&mut w.visual, ("plugin-wheel-handle", 0_usize));
    assert_eq!((first.role(), first.label()), (Some(Role::Slider), Some("Main")));
    // A press on the second one takes it, which the code hears: the slider is for that one now.
    let other = grip(&mut w, 1);
    testing::press_at(&mut w.visual, other, 1);
    w.settles();
    let Some(By::Handle {
        handle: 1,
        across,
        down,
    }) = heard(&code).1
    else {
        panic!("the second one")
    };
    assert!(near(across, 0.25) && near(down, 0.5), "{across} {down}");
    code.ends(Ok(()), &mut w.visual);
    w.settles();
    // The arrows move it from there.
    press(&mut w.visual, "left");
    w.settles();
    let Some(By::Handle {
        handle: 1,
        across,
        down,
    }) = heard(&code).1
    else {
        panic!("the second one")
    };
    assert!(near(across, 0.24) && near(down, 0.5), "{across} {down}");
    code.ends(Ok(()), &mut w.visual);
    w.settles();
    // The slider is of the one that was moved last.
    let slider = testing::element(&mut w.visual, "Beside it: lightness").expect("its slider");
    assert_eq!(slider.role(), Some(Role::Slider));
    let bounds = slider.bounds();
    testing::press_at(
        &mut w.visual,
        point(bounds.left() + bounds.size.width / 4., bounds.center().y),
        1,
    );
    w.settles();
    let (function, by) = heard(&code);
    let Some(By::Level(light)) = by else { panic!("{by:?}") };
    assert!(function == "relit" && (0.2..0.4).contains(&light), "{function} {light}");
    code.ends(Ok(()), &mut w.visual);
    w.settles();
    press(&mut w.visual, "end");
    w.settles();
    assert_eq!(heard(&code), ("relit".to_owned(), Some(By::Level(0.97))));
    // The first one went with the second, and the look has its color, which is as light as it was.
    let now = accent(&mut w).expect("the look has it");
    assert!(alike(now, Spot::at(0.76, 0.5).color(0.7)), "{now:?}");
}

#[gpui_kit::test]
fn what_a_look_is_made_with_stays_while_the_page_says_other_things_of_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    let code = w.opens();
    code.shows(WHEEL, &mut w.visual);
    w.settles();
    let other = grip(&mut w, 1);
    testing::press_at(&mut w.visual, other, 1);
    w.settles();
    assert_eq!(code.pressed(), ["moved"]);
    // The page is another, and the keyboard is still on the handle, which is where the code has it.
    code.shows(TURNED, &mut w.visual);
    code.ends(Ok(()), &mut w.visual);
    w.settles();
    assert_eq!(code.pressed(), ["moved"]);
    press(&mut w.visual, "up");
    w.settles();
    let Some(By::Handle {
        handle: 1,
        across,
        down,
    }) = heard(&code).1
    else {
        panic!("the second one")
    };
    assert!(near(across, 0.5) && near(down, 0.24), "{across} {down}");
}

/// A page with the color of the window to go over to others, which hears when the look is another.
const FILL: &str = r#"[{"id": "fill", "surface": {"kind": "fill", "of": "window"}},
    {"id": "changed", "changed": "look"}]"#;

#[gpui_kit::test]
fn the_look_itself_is_seen_while_its_colors_are_mixed(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    let code = w.opens();
    let itself = |w: &mut World| w.visual.update(|_, cx| theme::tried(cx).itself);
    // From one of the tools to the other, and on to a page without any.
    for (page, is_mixed) in [
        (WHEEL, true),
        (FILL, true),
        (r#"["Nothing to mix."]"#, false),
        (FILL, true),
    ] {
        code.shows(page, &mut w.visual);
        w.settles();
        assert_eq!(itself(&mut w), is_mixed, "{page}");
    }
}

/// What the window is filled with in the look that is seen.
fn window_fill(w: &mut World) -> Option<Fill> {
    w.visual.update(|_, cx| {
        let style = &state::settings(cx).style;
        style.palette(theme::is_dark(cx)).window
    })
}

#[gpui_kit::test]
fn a_color_of_the_look_goes_over_to_others_on_a_page(cx: &mut TestAppContext) {
    use glint_model::style::Spread;
    use glint_model::style::craft::blend::{self, Way};
    let _guard = testing::lock();
    let mut w = world(cx);
    let code = w.opens();
    code.shows(FILL, &mut w.visual);
    w.settles();
    assert_eq!(window_fill(&mut w), None, "nothing is chosen yet");
    let way = |w: &mut World, nth: usize| {
        testing::click(&mut w.visual, ("fill-way", nth));
        w.settles();
        window_fill(w).expect("it is chosen now")
    };
    // Along a line it has a second color, and the code hears that the look is another.
    let line = way(&mut w, 1);
    assert_eq!((Way::of(line), blend::stops(line).len()), (Way::Line, 2));
    assert_eq!(code.pressed(), ["look"]);
    code.ends(Ok(()), &mut w.visual);
    let kept = w.visual.update(|_, cx| cx.global::<Kept>().before.is_some());
    assert!(kept, "the look before it can be brought back");
    // A press on the line between its two colors puts one more there, and Delete takes it away again.
    let ends = [0_usize, 1].map(|nth| testing::by_id(&mut w.visual, ("fill-stop", nth)).bounds().center());
    let middle = point((ends[0].x + ends[1].x) / 2., ends[0].y);
    testing::press_at(&mut w.visual, middle, 1);
    w.settles();
    let three = window_fill(&mut w).expect("a fill");
    let at: Vec<u8> = blend::stops(three).iter().map(|stop| stop.at.get()).collect();
    assert_eq!(at, [0, 50, 100]);
    code.ends(Ok(()), &mut w.visual);
    press(&mut w.visual, "right");
    w.settles();
    let moved = window_fill(&mut w).expect("a fill");
    assert_eq!(blend::stops(moved)[1].at.get(), 51);
    code.ends(Ok(()), &mut w.visual);
    press(&mut w.visual, "delete");
    w.settles();
    assert_eq!(window_fill(&mut w), Some(line));
    code.ends(Ok(()), &mut w.visual);
    // Between points it is a grid, whose points are dragged.
    let grid = way(&mut w, 4);
    assert_eq!(Way::of(grid), Way::Grid);
    code.ends(Ok(()), &mut w.visual);
    let last = testing::by_id(&mut w.visual, ("fill-point", 3_usize)).bounds().center();
    let (left, none) = (MouseButton::Left, Modifiers::default());
    w.visual.simulate_mouse_down(last, left, none);
    testing::frames(&mut w.visual);
    w.visual.simulate_mouse_move(last - point(px(40.), px(20.)), left, none);
    testing::frames(&mut w.visual);
    w.visual.simulate_mouse_up(last - point(px(40.), px(20.)), left, none);
    w.settles();
    let Some(Spread::Mesh(mesh)) = window_fill(&mut w).and_then(Fill::spread) else {
        panic!("a grid")
    };
    let (across, down) = mesh.moved()[3];
    assert!(across < -5 && down < -5, "{across} {down}");
    assert_eq!(mesh.moved()[..3], [(0, 0); 3]);
    code.ends(Ok(()), &mut w.visual);
    // What mixes its colors is chosen beside it.
    testing::click(&mut w.visual, ("fill-space", 2_usize));
    w.settles();
    let mixed = window_fill(&mut w).expect("a fill");
    assert_eq!(blend::space(mixed), glint_model::style::ColorSpace::Oklch);
}

#[gpui_kit::test]
fn a_page_says_how_well_the_look_is_read_by_every_eye(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    let code = w.opens();
    code.shows(r#"[{"id": "read", "surface": {"kind": "contrast"}}]"#, &mut w.visual);
    w.settles();
    let table = testing::by_id(&mut w.visual, "look-readings");
    assert_eq!(table.role(), Some(Role::Table));
    // The first cell is the text on the files, and says how well that is read.
    let read = |w: &mut World| {
        let cell = testing::by_id(&mut w.visual, ("look-read", 0_usize));
        let label = cell.label().expect("it says what it is").to_owned();
        let said = label
            .strip_prefix("Text on Files: ")
            .unwrap_or_else(|| panic!("{label}"));
        let ratio = said.split(' ').next().expect("a number");
        (ratio.parse::<f64>().expect("a number"), label)
    };
    let (usual, label) = read(&mut w);
    assert!(usual >= 4.5 && label.ends_with("to 1"), "{label}");
    // In the sun all of it is paler.
    testing::click(&mut w.visual, ("look-eye", 5_usize));
    w.settles();
    let (in_sun, label) = read(&mut w);
    assert!(in_sun < usual, "{label}");
    let eye = testing::by_id(&mut w.visual, ("look-eye", 5_usize));
    assert_eq!(eye.label(), Some("In bright sun"));
    assert_eq!(code.pressed(), [""; 0], "looking at it changes nothing");
}
