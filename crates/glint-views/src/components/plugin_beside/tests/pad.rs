//! Tests of drawing by hand on a page of a plugin that may change looks.

use super::scenery::{button, change, click, drag, key, middle, rests, style};
use super::*;
use crate::components::settings::widgets;
use glint_model::style::craft::pad::{Area, Board, Dye, Shape, Tool};
use glint_model::style::{Backcloth, Color, Drawing, Drawings, Role as Tint};
use gpui_kit::{Bounds, Modifiers, MouseButton, Pixels, Point};

/// A page with a pad for the drawing that is called so.
fn page(of: &str) -> String {
    format!(r#"[{{"id": "made", "surface": {{"kind": "pad", "of": "{of}"}}}}, {{"id": "changed", "changed": "look"}}]"#)
}

/// A page with a pad for the drawing that is called so, in a world of its own.
fn begins(of: &str, cx: &mut TestAppContext) -> (World, Arc<Code>) {
    let mut w = world(cx);
    let code = w.opens();
    code.shows(&page(of), &mut w.visual);
    w.settles();
    (w, code)
}

/// What the look has as `of`, taken apart.
fn drawn(w: &mut World, of: &str) -> Option<Board> {
    style(w).drawings.get(of).map(Drawing::apart)
}

fn count(w: &mut World, of: &str) -> usize {
    drawn(w, of).map_or(0, |board| board.shapes.len())
}

/// The box round the only shape there is.
fn only(w: &mut World, of: &str) -> Area {
    let board = drawn(w, of).expect("there is a drawing");
    let [shape] = board.shapes.as_slice() else {
        panic!("{} shapes", board.shapes.len())
    };
    shape.area().expect("it is somewhere")
}

fn takes(w: &mut World, code: &Code, tool: Tool) {
    let nth = Tool::ALL.iter().position(|one| *one == tool).expect("it is one");
    click(w, code, ("pad-tool", nth));
}

fn board(w: &mut World) -> Bounds<Pixels> {
    middle(w, "pad-board");
    testing::by_id(&mut w.visual, "pad-board").bounds()
}

/// The place at this share of the board.
fn at(w: &mut World, (across, down): (f32, f32)) -> Point<Pixels> {
    let board = board(w);
    board.origin + point(board.size.width * across, board.size.height * down)
}

/// The pointer goes from one place of the board to the other with the button held.
fn draws(w: &mut World, code: &Code, from: (f32, f32), to: (f32, f32)) {
    let (from, to) = (at(w, from), at(w, to));
    drag(w, code, from, to);
}

/// A press on this place of the board.
fn presses(w: &mut World, code: &Code, place: (f32, f32)) {
    let place = at(w, place);
    testing::press_at(&mut w.visual, place, 1);
    rests(w, code);
}

fn near(one: f64, other: f64, by: f64) -> bool {
    (one - other).abs() <= by
}

#[gpui_kit::test]
fn what_is_drawn_is_in_the_look_at_once_and_can_be_taken_back(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut w, code) = begins("folder", cx);
    let button_of = |w: &mut World| testing::by_id(&mut w.visual, "settings-button-pad-undo").disabled();
    assert_eq!(button_of(&mut w), Some(true), "there is nothing to take back");
    draws(&mut w, &code, (0.25, 0.25), (0.75, 0.75));
    let area = only(&mut w, "folder");
    // A line as thick as the brush, from a quarter of the drawing to three.
    let middle = area.middle();
    assert!(near(middle.0, 24., 0.5) && near(middle.1, 24., 0.5), "{area:?}");
    assert!((24. ..30.).contains(&area.wide), "{area:?}");
    let first = style(&mut w).drawings.get("folder").cloned();
    draws(&mut w, &code, (0.1, 0.9), (0.9, 0.9));
    assert_eq!(count(&mut w, "folder"), 2);
    // The keyboard is on the board: the button of the page with the same keys hears nothing.
    key(&mut w, &code, "ctrl-z");
    assert_eq!(style(&mut w).drawings.get("folder").cloned(), first);
    key(&mut w, &code, "ctrl-z");
    assert_eq!(drawn(&mut w, "folder"), None);
    key(&mut w, &code, "ctrl-shift-z");
    assert_eq!(style(&mut w).drawings.get("folder").cloned(), first);
    button(&mut w, &code, "pad-redo");
    assert_eq!(count(&mut w, "folder"), 2);
    button(&mut w, &code, "pad-clear");
    assert_eq!(drawn(&mut w, "folder"), None);
    button(&mut w, &code, "pad-undo");
    assert_eq!(count(&mut w, "folder"), 2);
}

#[gpui_kit::test]
fn a_new_scene_is_seen_as_soon_as_it_is_drawn(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut w, code) = begins("scene", cx);
    assert_eq!(style(&mut w).scene, Backcloth::default());
    let shape = board(&mut w).size;
    assert!(
        (shape.width / shape.height - 1.6).abs() < 0.02,
        "as wide to its height as a window: {shape:?}"
    );
    takes(&mut w, &code, Tool::Oval);
    draws(&mut w, &code, (0.4, 0.4), (0.6, 0.6));
    assert_ne!(style(&mut w).scene, Backcloth::default());
    let area = only(&mut w, "scene");
    assert!(near(area.left, 640., 6.) && near(area.wide, 320., 8.), "{area:?}");
}

#[gpui_kit::test]
fn a_shape_is_chosen_moved_sized_turned_and_taken_off(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut w, code) = begins("folder", cx);
    takes(&mut w, &code, Tool::Box);
    draws(&mut w, &code, (0.25, 0.25), (0.5, 0.375));
    takes(&mut w, &code, Tool::Select);
    assert!(!has_id(&mut w.visual, "pad-turn"));
    let begun = only(&mut w, "folder");
    assert!(near(begun.wide, 12., 0.3) && near(begun.high, 6., 0.3), "{begun:?}");
    // It is held by its middle, and goes along.
    draws(&mut w, &code, (0.375, 0.3), (0.475, 0.55));
    let moved = only(&mut w, "folder");
    assert!(
        near(moved.left - begun.left, 4.8, 0.8) && near(moved.top - begun.top, 12., 0.8),
        "{moved:?}"
    );
    assert!(near(moved.wide, begun.wide, 0.1) && near(moved.high, begun.high, 0.1));
    // The corner at the foot of its end.
    let corner = testing::by_id(&mut w.visual, ("pad-size", 3_usize)).bounds().center();
    let by = board(&mut w).size.width / 4.;
    drag(&mut w, &code, corner, corner + point(by, by));
    let sized = only(&mut w, "folder");
    assert!(
        near(sized.wide, moved.wide + 12., 0.6) && near(sized.high, moved.high + 12., 0.6),
        "{sized:?}"
    );
    assert!(near(sized.left, moved.left, 0.1) && near(sized.top, moved.top, 0.1));
    button(&mut w, &code, "pad-quarter");
    let turned = only(&mut w, "folder");
    assert!(
        near(turned.wide, sized.high, 0.1) && near(turned.high, sized.wide, 0.1),
        "{turned:?}"
    );
    // One more of it is in front of it.
    button(&mut w, &code, "pad-double");
    assert_eq!(count(&mut w, "folder"), 2);
    button(&mut w, &code, "pad-backward");
    button(&mut w, &code, "pad-remove");
    assert_eq!(count(&mut w, "folder"), 1);
    let left = only(&mut w, "folder");
    assert!(near(left.left, turned.left, 0.1), "the first one is left: {left:?}");
}

#[gpui_kit::test]
fn the_dot_over_a_shape_turns_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut w, code) = begins("folder", cx);
    takes(&mut w, &code, Tool::Box);
    draws(&mut w, &code, (0.25, 0.375), (0.75, 0.625));
    takes(&mut w, &code, Tool::Select);
    presses(&mut w, &code, (0.5, 0.5));
    let turn = testing::by_id(&mut w.visual, "pad-turn").bounds().center();
    let around = at(&mut w, (0.5, 0.5));
    let far = around.y - turn.y;
    assert!(far > px(0.), "it is over the shape");
    // A quarter of the way round, or nearly: it holds there.
    drag(&mut w, &code, turn, around + point(far, px(2.)));
    let turned = only(&mut w, "folder");
    assert!(near(turned.wide, 12., 0.3) && near(turned.high, 24., 0.3), "{turned:?}");
}

#[gpui_kit::test]
fn a_path_goes_from_corner_to_corner_and_is_closed_on_the_first(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut w, code) = begins("folder", cx);
    takes(&mut w, &code, Tool::Pen);
    let corners = [(0.25, 0.25), (0.75, 0.25), (0.75, 0.75), (0.5, 0.9)];
    for corner in corners {
        presses(&mut w, &code, corner);
    }
    assert!(has_id(&mut w.visual, ("pad-corner", 3_usize)));
    assert_eq!(drawn(&mut w, "folder"), None, "it isn't done yet");
    key(&mut w, &code, "ctrl-z");
    assert!(!has_id(&mut w.visual, ("pad-corner", 3_usize)));
    presses(&mut w, &code, (0.26, 0.25));
    assert!(!has_id(&mut w.visual, ("pad-corner", 0_usize)));
    let board = drawn(&mut w, "folder").expect("there is a path");
    let shape: &Shape = &board.shapes[0];
    assert!(shape.places[0][0].is_closed && shape.fill.is_some(), "{shape:?}");
    let area = only(&mut w, "folder");
    assert!(near(area.wide, 24., 0.3) && near(area.high, 24., 0.3), "{area:?}");
    // Another path is ended open with Enter, and one is gone with Escape.
    presses(&mut w, &code, (0.1, 0.1));
    presses(&mut w, &code, (0.9, 0.1));
    key(&mut w, &code, "enter");
    assert_eq!(count(&mut w, "folder"), 2);
    presses(&mut w, &code, (0.1, 0.5));
    presses(&mut w, &code, (0.9, 0.5));
    key(&mut w, &code, "escape");
    assert_eq!((count(&mut w, "folder"), *w.closed.borrow()), (2, 0));
}

#[gpui_kit::test]
fn pixels_are_painted_filled_and_rubbed_out(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut w, code) = begins("folder", cx);
    takes(&mut w, &code, Tool::Pixels);
    click(&mut w, &code, ("pad-count", 0_usize));
    // Eight along each side, on both sides of a mirror.
    click(&mut w, &code, ("pad-symmetry", 1_usize));
    draws(&mut w, &code, (0.05, 0.05), (0.05, 0.3));
    let cells = |w: &mut World| {
        let board = drawn(w, "folder").expect("there are pixels");
        let grid = glint_model::style::craft::pad::Grid::of(board.view, 8);
        let each = board.shapes.iter().filter_map(|shape| grid.cells(shape));
        each.flatten().collect::<std::collections::BTreeSet<_>>()
    };
    assert_eq!(cells(&mut w), [(0, 0), (0, 1), (0, 2), (7, 0), (7, 1), (7, 2)].into());
    takes(&mut w, &code, Tool::Rubber);
    presses(&mut w, &code, (0.05, 0.2));
    assert_eq!(cells(&mut w), [(0, 0), (0, 2), (7, 0), (7, 2)].into());
    takes(&mut w, &code, Tool::Fill);
    click(&mut w, &code, ("pad-ink", 2_usize));
    presses(&mut w, &code, (0.05, 0.05));
    let board = drawn(&mut w, "folder").expect("there are pixels");
    assert_eq!(board.shapes.len(), 2, "one for each color");
    // The page that opens next goes on in pixels as many as these.
    code.shows(r#"["That was it."]"#, &mut w.visual);
    w.settles();
    code.shows(&page("folder"), &mut w.visual);
    w.settles();
    let count = testing::by_id(&mut w.visual, ("pad-count", 0_usize));
    assert_eq!(count.checked(), Some(true));
}

#[gpui_kit::test]
fn all_of_it_goes_with_the_keyboard(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut w, code) = begins("folder", cx);
    takes(&mut w, &code, Tool::Star);
    presses(&mut w, &code, (0.5, 0.5));
    assert_eq!(drawn(&mut w, "folder"), None, "a press alone draws no star");
    key(&mut w, &code, "space");
    let begun = only(&mut w, "folder");
    assert!(near(begun.middle().0, 24., 1.5), "{begun:?} is in the middle");
    assert!(has_id(&mut w.visual, "pad-turn"), "it is chosen then");
    let dot = 48. / f64::from(board(&mut w).size.width / px(1.));
    key(&mut w, &code, "right");
    key(&mut w, &code, "shift-down");
    let moved = only(&mut w, "folder");
    assert!(near(moved.left - begun.left, dot, 0.05) && near(moved.top - begun.top, 10. * dot, 0.05));
    key(&mut w, &code, "+");
    assert!(near(only(&mut w, "folder").wide, begun.wide * 1.05, 0.05));
    key(&mut w, &code, "ctrl-d");
    assert_eq!(count(&mut w, "folder"), 2);
    key(&mut w, &code, "delete");
    key(&mut w, &code, "space");
    key(&mut w, &code, "backspace");
    assert_eq!(drawn(&mut w, "folder"), None);
    // Pixels are painted where the arrows go.
    takes(&mut w, &code, Tool::Pixels);
    click(&mut w, &code, ("pad-count", 0_usize));
    presses(&mut w, &code, (0.95, 0.95));
    for one in ["right", "down", "space"] {
        key(&mut w, &code, one);
    }
    let area = only(&mut w, "folder");
    assert!(
        near(area.left, 6., 0.1) && near(area.wide, 42., 0.1),
        "from the second cell to the last: {area:?}"
    );
    assert!(has_id(&mut w.visual, "pad-cell"));
    // With nothing chosen, Escape is the page's: that has the keyboard then, and goes with the next one.
    key(&mut w, &code, "escape");
    assert!(!has_id(&mut w.visual, "pad-cell"));
    key(&mut w, &code, "escape");
    assert_eq!(*w.closed.borrow(), 1);
}

#[gpui_kit::test]
fn it_is_drawn_on_over_the_whole_window(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut w, code) = begins("scene", cx);
    let small = board(&mut w).size.width;
    button(&mut w, &code, "pad-enlarge");
    w.settles();
    assert!(has_id(&mut w.visual, "pad-large"));
    let large = testing::by_id(&mut w.visual, "pad-board").bounds();
    assert!(large.size.width > small * 1.2, "{large:?} over {small:?}");
    let to = |across: f32, down: f32| large.origin + point(large.size.width * across, large.size.height * down);
    click(&mut w, &code, ("pad-tool", 4_usize));
    drag(&mut w, &code, to(0.25, 0.25), to(0.75, 0.75));
    let area = only(&mut w, "scene");
    assert!(near(area.left, 400., 4.) && near(area.wide, 800., 6.), "{area:?}");
    // The keyboard is on the board: Escape has it in the panel again.
    press(&mut w.visual, "escape");
    rests(&mut w, &code);
    assert!(!has_id(&mut w.visual, "pad-large"));
    assert_eq!(board(&mut w).size.width, small);
    button(&mut w, &code, "pad-enlarge");
    testing::click(&mut w.visual, "settings-button-pad-done");
    rests(&mut w, &code);
    assert!(!has_id(&mut w.visual, "pad-large"));
}

#[gpui_kit::test]
fn what_another_gives_the_look_is_one_more_step(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut w, code) = begins("folder", cx);
    draws(&mut w, &code, (0.25, 0.25), (0.75, 0.75));
    let mine = style(&mut w).drawings.get("folder").cloned();
    let other = r##"<svg viewBox="0 0 24 24"><path d="M2 2h20v20h-20z" fill="#e05050"/></svg>"##;
    let other = Drawing::read(other).expect("a drawing");
    change(&mut w, |style| {
        style.drawings = style.drawings.with("folder", Some(other.clone()));
    });
    rests(&mut w, &code);
    // Its color isn't the theme's yet, and is given to it.
    click(&mut w, &code, widgets::id(&["look-role", "0", Tint::Accent.slot()]));
    let board = drawn(&mut w, "folder").expect("there is one");
    let fill = board.shapes[0].fill.map(|paint| paint.dye);
    assert_eq!(fill, Some(Dye::of(Tint::Accent)));
    button(&mut w, &code, "pad-undo");
    assert_eq!(style(&mut w).drawings.get("folder"), Some(&other), "to the letter");
    button(&mut w, &code, "pad-undo");
    assert_eq!(style(&mut w).drawings.get("folder").cloned(), mine);
}

#[gpui_kit::test]
fn a_shape_has_the_color_that_is_chosen_for_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut w, code) = begins("scene", cx);
    takes(&mut w, &code, Tool::Oval);
    click(&mut w, &code, ("pad-ink", 3_usize));
    draws(&mut w, &code, (0.3, 0.3), (0.6, 0.6));
    let look = |w: &mut World| {
        let board = drawn(w, "scene").expect("there is one");
        let shape = &board.shapes[0];
        (shape.fill.map(|paint| paint.dye), shape.line.map(|paint| paint.dye))
    };
    let role = |nth: usize| Some(Dye::of(Tint::ALL[nth]));
    // The first of them is none.
    assert_eq!(look(&mut w), (role(2), None));
    takes(&mut w, &code, Tool::Select);
    presses(&mut w, &code, (0.45, 0.45));
    click(&mut w, &code, ("pad-ink", 5_usize));
    assert_eq!(look(&mut w), (role(4), None));
    click(&mut w, &code, ("pad-of", 1_usize));
    click(&mut w, &code, ("pad-ink", 1_usize));
    assert_eq!(look(&mut w), (role(4), role(0)));
    // It can have only its outline, but not nothing at all.
    click(&mut w, &code, ("pad-of", 0_usize));
    click(&mut w, &code, ("pad-ink", 0_usize));
    click(&mut w, &code, ("pad-of", 1_usize));
    click(&mut w, &code, ("pad-ink", 0_usize));
    assert_eq!(look(&mut w), (None, role(0)));
    let steps = (0..3).map(|_| {
        button(&mut w, &code, "pad-undo");
        look(&mut w)
    });
    let steps: Vec<_> = steps.collect();
    assert_eq!(steps, [(role(4), role(0)), (role(4), None), (role(2), None)]);
}

#[gpui_kit::test]
fn a_folder_has_a_place_for_its_sign_and_a_frame_a_middle(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut w, code) = begins("folder", cx);
    takes(&mut w, &code, Tool::Box);
    draws(&mut w, &code, (0.1, 0.1), (0.9, 0.9));
    let sign = "settings-switch-pad-sign";
    click(&mut w, &code, sign);
    let mark = |w: &mut World| drawn(w, "folder").and_then(|board| board.mark).map(|mark| mark.area);
    let begun = mark(&mut w).expect("it has one");
    assert!(near(begun.wide, 24., 0.1) && near(begun.left, 12., 0.1), "{begun:?}");
    // Its corner is dragged: no shape is chosen, so the dots are those of the sign.
    let corner = testing::by_id(&mut w.visual, ("pad-size", 0_usize)).bounds().center();
    let by = board(&mut w).size.width / 8.;
    drag(&mut w, &code, corner, corner + point(by, by));
    let sized = mark(&mut w).expect("it has one");
    assert!(near(sized.left, 18., 0.3) && near(sized.wide, 18., 0.3), "{sized:?}");
    click(&mut w, &code, sign);
    assert_eq!(mark(&mut w), None);

    code.shows(&page("frame-card"), &mut w.visual);
    w.settles();
    takes(&mut w, &code, Tool::Box);
    draws(&mut w, &code, (0.05, 0.05), (0.95, 0.95));
    let middle = |w: &mut World| drawn(w, "frame-card").and_then(|board| board.middle);
    let begun = middle(&mut w).expect("a frame has one");
    assert!(near(begun.area.left, 32., 0.1) && !begun.tiles, "{begun:?}");
    takes(&mut w, &code, Tool::Select);
    key(&mut w, &code, "escape");
    let corner = testing::by_id(&mut w.visual, ("pad-size", 0_usize)).bounds().center();
    let by = board(&mut w).size.width / 12.;
    drag(&mut w, &code, corner, corner - point(by, by));
    click(&mut w, &code, "settings-switch-pad-tiles");
    let after = middle(&mut w).expect("a frame has one");
    assert!(near(after.area.left, 24., 0.6) && after.tiles, "{after:?}");
}

#[gpui_kit::test]
fn a_file_that_is_dropped_on_it_is_gone_on_with(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut w, code) = begins("folder", cx);
    let files = testing::Scratch::new("pad");
    let file = files.join("sun.svg");
    let sun = r##"<svg viewBox="0 0 24 24"><circle cx="12" cy="12" r="8" fill="#f0c040"/></svg>"##;
    std::fs::write(&file, sun).expect("it is written");
    let position = at(&mut w, (0.5, 0.5));
    let paths = ExternalPaths(vec![file].into());
    for event in [
        FileDropEvent::Entered { position, paths },
        FileDropEvent::Pending { position },
        FileDropEvent::Submit { position },
    ] {
        w.visual
            .update(|window, cx| window.dispatch_event(PlatformInput::FileDrop(event), cx));
        w.settles();
    }
    rests(&mut w, &code);
    let board = drawn(&mut w, "folder").expect("it is the drawing now");
    let color = board.shapes[0].fill.map(|paint| paint.dye);
    assert_eq!(color, Some(Dye::Is(Color([0xf0, 0xc0, 0x40]))));
    takes(&mut w, &code, Tool::Oval);
    draws(&mut w, &code, (0.1, 0.1), (0.2, 0.2));
    assert_eq!(count(&mut w, "folder"), 2);
}

/// A drawing is the same way round in every language.
#[gpui_kit::test]
fn a_language_that_is_read_from_the_right_has_the_same_drawing(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut w, code) = begins("folder", cx);
    testing::mirror(&mut w.visual, true);
    w.settles();
    takes(&mut w, &code, Tool::Box);
    draws(&mut w, &code, (0.125, 0.25), (0.375, 0.5));
    let area = only(&mut w, "folder");
    assert!(near(area.left, 6., 0.3) && near(area.wide, 12., 0.3), "{area:?}");
    takes(&mut w, &code, Tool::Select);
    presses(&mut w, &code, (0.25, 0.4));
    let foot = testing::by_id(&mut w.visual, ("pad-size", 3_usize)).bounds().center();
    let there = at(&mut w, (0.375, 0.5));
    assert!(
        (foot.x - there.x).abs() < px(2.) && (foot.y - there.y).abs() < px(2.),
        "{foot:?} {there:?}"
    );
    testing::mirror(&mut w.visual, false);
}

/// The pointer doesn't have to stay on the board to go on with what it holds there.
#[gpui_kit::test]
fn what_is_held_goes_on_outside_of_the_board(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut w, code) = begins("folder", cx);
    takes(&mut w, &code, Tool::Box);
    let (left, none) = (MouseButton::Left, Modifiers::default());
    let (from, out) = (at(&mut w, (0.5, 0.5)), at(&mut w, (1.0, 1.0)) + point(px(6.), px(6.)));
    w.visual.simulate_mouse_down(from, left, none);
    testing::frames(&mut w.visual);
    w.visual.simulate_mouse_move(out, left, none);
    testing::frames(&mut w.visual);
    assert_eq!(
        drawn(&mut w, "folder"),
        None,
        "it is in the look once the pointer lets go"
    );
    w.visual.simulate_mouse_up(out, left, none);
    rests(&mut w, &code);
    let area = only(&mut w, "folder");
    assert!(near(area.left, 24., 0.3) && area.far().0 > 48., "{area:?}");
}

#[gpui_kit::test]
fn there_is_only_room_for_so_many_drawings(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut w, code) = begins("folder", cx);
    let dot = Drawing::read(r#"<svg viewBox="0 0 4 4"><circle cx="2" cy="2" r="1"/></svg>"#).expect("a drawing");
    let full = |all: Drawings, nth: usize| all.with(&format!("dot-{nth}"), Some(dot.clone()));
    change(&mut w, |style| {
        style.drawings = (0..Drawings::MOST).fold(Drawings::default(), full);
    });
    draws(&mut w, &code, (0.25, 0.25), (0.75, 0.75));
    assert_eq!(drawn(&mut w, "folder"), None);
    assert!(has_id(&mut w.visual, widgets::id(&["pad", "refusal"])));
    change(&mut w, |style| style.drawings = style.drawings.with("dot-0", None));
    draws(&mut w, &code, (0.25, 0.25), (0.75, 0.75));
    assert_eq!(count(&mut w, "folder"), 1);
    assert!(!has_id(&mut w.visual, widgets::id(&["pad", "refusal"])));
}

#[gpui_kit::test]
fn from_right_to_left_all_that_is_chosen_begins_at_the_right_of_the_page(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut w, code) = begins("scene", cx);
    testing::mirror(&mut w.visual, true);
    w.settles();
    takes(&mut w, &code, Tool::Pixels);
    let right = board(&mut w).right();
    let ids: [ElementId; 5] = [
        ("pad-tool", 0_usize).into(),
        ("pad-count", 0_usize).into(),
        ("pad-symmetry", 0_usize).into(),
        ("pad-of", 0_usize).into(),
        ("pad-ink", 0_usize).into(),
    ];
    let mut ends: Vec<Pixels> = Vec::new();
    for id in ids {
        middle(&mut w, id.clone());
        ends.push(testing::by_id(&mut w.visual, id).bounds().right());
    }
    testing::mirror(&mut w.visual, false);
    assert!(
        ends.iter().all(|end| (*end - right).abs() <= px(2.)),
        "{ends:?} at {right:?}"
    );
}
