//! Selecting the text on the pages with the pointer and the keyboard.

use super::*;
use crate::components::preview::previewer::Copyable;
use crate::theme;
use glint_model::num::nearest_f32;
use gpui_kit::{Modifiers, MouseButton};

/// Opened with the pointer over the pages, so that the text of the ones in view was read.
fn pointed_at(cx: &mut TestAppContext, text: FakeText) -> (Entity<PdfView>, VisualTestContext) {
    let pages = text.pages.len();
    let (view, mut visual) = open_named(cx, "report.pdf", 1000, Fake::letter(pages), text);
    ready(&view, &mut visual);
    visual.simulate_mouse_move(point(px(500.), px(20.)), None, Modifiers::none());
    until(&mut visual, "the text of page 1 is read", |cx| {
        view.read_with(cx, |v, _| v.known_text(0).is_some())
    });
    frames(&mut visual);
    (view, visual)
}

/// The middle of sign `at` (0 is the first) of the line `line` in the window.
fn sign(visual: &mut VisualTestContext, line: &str, at: usize) -> Point<Pixels> {
    let bounds = visual.update(|window, _| window.find_by_label(line).bounds());
    let width = bounds.size.width / nearest_f32(line.chars().count());
    let before = width * (nearest_f32(at) + 0.5);
    let x = if line.contains(is_rtl_letter) {
        bounds.right() - before
    } else {
        bounds.left() + before
    };
    point(x, bounds.top() + bounds.size.height / 2.)
}

/// Just before sign `at`, where the text between it and the one before ends.
fn before(visual: &mut VisualTestContext, line: &str, at: usize) -> Point<Pixels> {
    let (here, next) = (sign(visual, line, at), sign(visual, line, at + 1));
    here - point((next.x - here.x) * 0.4, px(0.))
}

fn down(visual: &mut VisualTestContext, at: Point<Pixels>, modifiers: Modifiers) {
    visual.simulate_mouse_move(at, None, modifiers);
    visual.simulate_mouse_down(at, MouseButton::Left, modifiers);
    frames(visual);
}

fn drag_to(visual: &mut VisualTestContext, at: Point<Pixels>) {
    visual.simulate_mouse_move(at, MouseButton::Left, Modifiers::none());
    frames(visual);
}

fn up(visual: &mut VisualTestContext, at: Point<Pixels>) {
    visual.simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
    frames(visual);
}

/// The text selected, where it is known.
fn selected(view: &Entity<PdfView>, visual: &mut VisualTestContext) -> String {
    match visual.update(|window, cx| view.read(cx).copyable(window, cx)) {
        Some(Copyable::Text(text)) => text.to_string(),
        other => panic!("{other:?}"),
    }
}

/// The marks of the selection on the pages, from the top down.
fn marked(visual: &mut VisualTestContext) -> Vec<Bounds<Pixels>> {
    visual.update(|window, cx| {
        window.render_frame(cx);
        let scale = window.scale_factor();
        let tone = theme::tokens(cx).primary.opacity(0.3).into();
        let mut marks: Vec<_> = window
            .painted_quads()
            .into_iter()
            .filter(|quad| quad.background == tone)
            .map(|quad| quad.bounds.map(|length| px(length.0 / scale)))
            .collect();
        marks.sort_by(|a, b| a.top().partial_cmp(&b.top()).expect("a place"));
        marks
    })
}

#[gpui_kit::test]
fn text_is_selected_from_where_the_button_went_down_to_where_it_came_up(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let (view, mut visual) = pointed_at(cx, texts(&["some words here\nand below them"]));
    let (from, to) = (
        before(&mut visual, "some words here", 5),
        before(&mut visual, "and below them", 3),
    );
    down(&mut visual, from, Modifiers::none());
    assert_eq!(selected(&view, &mut visual), "", "a press alone selects nothing");
    drag_to(&mut visual, to);
    assert_eq!(selected(&view, &mut visual), "words here\nand");
    assert_eq!(marked(&mut visual).len(), 2, "a mark on each line");
    // Back over where it began: the other way round.
    let start = before(&mut visual, "some words here", 2);
    drag_to(&mut visual, start);
    assert_eq!(selected(&view, &mut visual), "me ");
    up(&mut visual, start);
    // Moving on without the button changes nothing.
    visual.simulate_mouse_move(to, None, Modifiers::none());
    frames(&mut visual);
    assert_eq!(selected(&view, &mut visual), "me ");
    press(&mut visual, "ctrl-c");
    until(&mut visual, "it is copied", |cx| {
        testing::clipboard_text(cx).as_deref() == Some("me ")
    });
    assert_eq!(testing::notices(&mut visual), 0, "one sees what was copied");
    // Copy text copies it too, rather than the page.
    let copied = testing::clipboard_text(&mut visual);
    visual.write_to_clipboard(ClipboardItem::new_string("before".into()));
    click(&mut visual, "pdf-copy-text");
    until(&mut visual, "it is copied again", |cx| {
        testing::clipboard_text(cx) == copied
    });
}

#[gpui_kit::test]
fn a_second_press_takes_the_word_and_a_third_the_line_and_shift_goes_on(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let (view, mut visual) = pointed_at(cx, texts(&["some words here\nand below them"]));
    let press_times = |visual: &mut VisualTestContext, at: Point<Pixels>, times: usize| {
        for click_count in 1..=times {
            visual.simulate_event(MouseDownEvent {
                button: MouseButton::Left,
                position: at,
                modifiers: Modifiers::none(),
                click_count,
                first_mouse: false,
            });
            visual.simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
        }
        frames(visual);
    };
    let words = sign(&mut visual, "some words here", 6);
    press_times(&mut visual, words, 2);
    assert_eq!(selected(&view, &mut visual), "words");
    press_times(&mut visual, words, 3);
    assert_eq!(selected(&view, &mut visual), "some words here");
    // With Shift it goes on from what was taken first, a line at a time as that was.
    let below = sign(&mut visual, "and below them", 5);
    down(&mut visual, below, Modifiers::shift());
    up(&mut visual, below);
    assert_eq!(selected(&view, &mut visual), "some words here\nand below them");
    // A word, and on to another: words whole, the first one kept in both directions.
    press_times(&mut visual, words, 2);
    down(&mut visual, below, Modifiers::shift());
    assert_eq!(selected(&view, &mut visual), "words here\nand below");
    let some = sign(&mut visual, "some words here", 1);
    drag_to(&mut visual, some);
    up(&mut visual, some);
    assert_eq!(selected(&view, &mut visual), "some words");
    // After a plain press, Shift selects from there.
    let here = before(&mut visual, "some words here", 11);
    down(&mut visual, here, Modifiers::none());
    up(&mut visual, here);
    let end = before(&mut visual, "and below them", 3);
    down(&mut visual, end, Modifiers::shift());
    up(&mut visual, end);
    assert_eq!(selected(&view, &mut visual), "here\nand");
}

#[gpui_kit::test]
fn arabic_is_selected_from_the_right(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let line = "تقرير ربع سنوي";
    let (view, mut visual) = pointed_at(cx, texts(&[line]));
    testing::set_rtl(true);
    let (from, to) = (before(&mut visual, line, 0), before(&mut visual, line, 5));
    assert!(from.x > to.x);
    down(&mut visual, from, Modifiers::none());
    drag_to(&mut visual, to);
    up(&mut visual, to);
    let words = selected(&view, &mut visual);
    let marks = marked(&mut visual);
    testing::set_rtl(false);
    assert_eq!(words, "تقرير");
    assert!(marks[0].left() < from.x && marks[0].right() > to.x, "{marks:?}");
}

/// The pages scroll on while the pointer is under them, and the text that comes into view is selected.
#[gpui_kit::test]
fn a_drag_past_the_edge_scrolls_and_selects_on_to_the_next_pages(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let (view, mut visual) = pointed_at(cx, texts(&["first page", "second page", "third page"]));
    let from = before(&mut visual, "first page", 6);
    down(&mut visual, from, Modifiers::none());
    let under = point(from.x, px(1400.));
    drag_to(&mut visual, under);
    for _ in 0..400 {
        visual.executor().advance_clock(Duration::from_millis(16));
        visual.run_until_parked();
        if view.read_with(&visual, |v, _| v.current_page()) == Some(3) {
            break;
        }
    }
    assert_eq!(view.read_with(&visual, |v, _| v.current_page()), Some(3));
    until(&mut visual, "the text of page 2 is read", |cx| {
        view.read_with(cx, |v, _| v.known_text(1).is_some())
    });
    up(&mut visual, under);
    let scrolled = view.read_with(&visual, |v, _| v.scrolled());
    visual.executor().advance_clock(Duration::from_secs(1));
    frames(&mut visual);
    assert_eq!(
        view.read_with(&visual, |v, _| v.scrolled()),
        scrolled,
        "at rest once the button is up"
    );
    press(&mut visual, "ctrl-c");
    until(&mut visual, "it is copied", |cx| {
        testing::clipboard_text(cx).is_some_and(|text| text.starts_with("page\nsecond page"))
    });
}

/// Beside the text the pointer takes hold of the pages, which moves them when they are wider than the box, and a press
/// there lets go of the selection.
#[gpui_kit::test]
fn beside_the_text_the_pages_are_moved(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let (view, mut visual) = pointed_at(cx, texts(&["some words here"]));
    let line = sign(&mut visual, "some words here", 2);
    press(&mut visual, "ctrl-a");
    assert_eq!(
        selected(&view, &mut visual),
        "",
        "the keys are for who has the keyboard"
    );
    down(&mut visual, line, Modifiers::none());
    up(&mut visual, line);
    press(&mut visual, "ctrl-a");
    assert_eq!(selected(&view, &mut visual), "some words here");
    let beside = line + point(px(0.), px(200.));
    down(&mut visual, beside, Modifiers::none());
    assert_eq!(selected(&view, &mut visual), "");
    drag_to(&mut visual, beside - point(px(0.), px(120.)));
    assert_eq!(view.read_with(&visual, |v, _| v.scrolled()), 120.);
    // Outside the box too, until the button comes up, which it may do anywhere.
    drag_to(&mut visual, beside - point(px(0.), px(450.)));
    assert_eq!(view.read_with(&visual, |v, _| v.scrolled()), 450.);
    up(&mut visual, point(px(999.), px(1.)));
    visual.simulate_mouse_move(beside, None, Modifiers::none());
    frames(&mut visual);
    assert_eq!(view.read_with(&visual, |v, _| v.scrolled()), 450.);
}

#[gpui_kit::test]
fn escape_lets_go_of_the_selection_before_it_goes_on(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let (view, mut visual) = pointed_at(cx, texts(&["some words"]));
    focus(&view, &mut visual);
    press(&mut visual, "ctrl-a");
    assert_eq!(selected(&view, &mut visual), "some words");
    let given_up = |visual: &mut VisualTestContext| view.update(visual, PdfView::give_up);
    press(&mut visual, "escape");
    assert_eq!(selected(&view, &mut visual), "");
    assert!(!given_up(&mut visual), "nothing is left for another Escape");
}

/// A page whose text isn't known is selected as a whole, and marked as one.
#[gpui_kit::test]
fn a_page_that_is_a_picture_is_selected_as_a_whole(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let (view, mut visual) = open_named(cx, "scan.pdf", 1000, Fake::letter(1), texts(&[""]));
    ready(&view, &mut visual);
    focus(&view, &mut visual);
    press(&mut visual, "ctrl-a");
    frames(&mut visual);
    let page = visual.update(|window, _| window.find_by_label("Page 1").bounds());
    assert_eq!(marked(&mut visual), [page]);
}
