//! Going to a line.

use super::*;
use crate::components::preview::{Found, FoundAt, spot};
use std::time::Duration;

/// Types `text` with the keyboard.
fn type_in(visual: &mut VisualTestContext, text: &str) {
    for key in text.chars() {
        visual.update(|window, cx| window.input(&key.to_string(), cx));
    }
    visual.run_until_parked();
}

/// Whether the box is there, and has the keyboard.
fn asks(visual: &mut VisualTestContext) -> bool {
    let input = testing::element(visual, "Go to line");
    input.is_some_and(|input| input.role() == Some(Role::TextInput) && input.focused() == Some(true))
}

/// Presses Ctrl+G, as the frame around the previewer hears it.
fn ask(visual: &mut VisualTestContext, view: &Entity<TextPreview>) {
    assert!(view.update_in(visual, Previewer::go_to_line));
    visual.run_until_parked();
}

/// Gives the keyboard to the text.
fn focus_text(visual: &mut VisualTestContext, view: &Entity<TextPreview>) {
    view.update_in(visual, |v, window, cx| {
        v.editor.update(cx, |editor, cx| editor.focus(window, cx));
    });
    visual.run_until_parked();
}

fn text_has_keyboard(visual: &mut VisualTestContext, view: &Entity<TextPreview>) -> bool {
    let editor = view.read_with(visual, |v, cx| v.editor.read(cx).focus_handle(cx));
    visual.update(|window, _| editor.is_focused(window))
}

#[gpui_kit::test]
fn a_line_is_gone_to_by_its_number(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let (view, mut visual) = preview(cx, "C:\\src\\long.rs", read_of(&lines(900)));
    focus_text(&mut visual, &view);
    ask(&mut visual, &view);
    assert!(asks(&mut visual));
    type_in(&mut visual, "450");
    press(&mut visual, "enter");
    assert!(!asks(&mut visual));
    assert_eq!(selected(&visual, &view), "line 450");
    assert!(text_has_keyboard(&mut visual, &view), "it goes back to what had it");
    // The line is in the middle, with what is around it.
    let rows = in_view(&mut visual, &view);
    let middle = rows.start.midpoint(rows.end);
    assert!(middle.abs_diff(449) <= 2, "{rows:?}");

    // It is there in the first frame: no empty one is drawn before.
    view.update_in(&mut visual, |v, window, cx| v.go_to(800, window, cx));
    let first = visual.update(|window, cx| {
        window.render_frame(cx);
        view.read(cx).editor.read(cx).visible_row_range()
    });
    assert!(first.is_some_and(|rows| rows.contains(&799)));

    // One in view is gone to without scrolling.
    let place = scrolled(&mut visual, &view);
    view.update_in(&mut visual, |v, window, cx| v.go_to(805, window, cx));
    assert_eq!(scrolled(&mut visual, &view), place);
    assert_eq!(selected(&visual, &view), "line 805");
}

#[gpui_kit::test]
fn what_is_typed_can_be_an_editors_place_or_past_the_end(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let (view, mut visual) = preview(cx, "C:\\src\\long.rs", read_of(lines(900).trim_end()));
    let typed = [
        ("120:5", "line 120"),
        ("٣٥", "line 35"),
        ("0", "line 1"),
        ("99999999999999999999999", "line 900"),
    ];
    for (typed, line) in typed {
        ask(&mut visual, &view);
        type_in(&mut visual, typed);
        press(&mut visual, "enter");
        assert_eq!(selected(&visual, &view), line, "{typed}");
    }
    // What is no number is left to be put right.
    ask(&mut visual, &view);
    type_in(&mut visual, "ten");
    press(&mut visual, "enter");
    assert!(asks(&mut visual));
}

#[gpui_kit::test]
fn escape_or_leaving_closes_the_box(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let (view, mut visual) = preview(cx, "C:\\src\\long.rs", read_of(&lines(900)));
    // A press on the count opens it too. Nothing had the keyboard, so the text has it after.
    click(&mut visual, "text-lines");
    assert!(asks(&mut visual));
    press(&mut visual, "escape");
    assert!(!asks(&mut visual));
    assert!(text_has_keyboard(&mut visual, &view));
    assert_eq!(selected(&visual, &view), "");

    ask(&mut visual, &view);
    visual.deactivate_window();
    visual.run_until_parked();
    visual.update(|window, _| window.activate_window());
    visual.run_until_parked();
    assert!(asks(&mut visual), "the number may be looked up in another window");
    focus_text(&mut visual, &view);
    frames(&mut visual);
    assert!(element(&mut visual, "text-lines").is_some());
}

#[gpui_kit::test]
fn a_line_past_those_shown_is_read_on_to(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let text = lines(9000).trim_end().to_owned();
    let (view, mut visual) = preview_file(cx, "C:\\logs\\big.log", &text);
    let asked = holds(&mut visual, &text);
    let mut go_to = |line| {
        view.update_in(&mut visual, |v, window, cx| v.go_to(line, window, cx));
        visual.run_until_parked();
        (selected(&visual, &view), in_view(&mut visual, &view))
    };
    let (line, rows) = go_to(7777);
    assert_eq!(line, "line 7777");
    assert!(rows.contains(&7776), "{rows:?}");
    assert_eq!(asked.borrow().len(), 1, "at once, and not twice as much at a time");
    // Past the end of the file, to its last line.
    let (line, rows) = go_to(1_000_000);
    assert_eq!(line, "line 9000");
    assert!(rows.end >= 9000, "{rows:?}");
}

/// No other line is selected in the place of one that the preview doesn't reach.
#[gpui_kit::test]
fn a_line_past_all_that_is_ever_shown_goes_to_the_end_alone(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    cx.update(testing::init);
    let start = Start::of(first(&lines(900), 5000), Extent::MOST);
    let (view, mut visual) = preview_start(cx, entry_of("C:\\logs\\huge.log"), start);
    let count = view.read_with(&visual, |v, _| v.start.count);
    view.update_in(&mut visual, |v, window, cx| v.go_to(800, window, cx));
    assert!(in_view(&mut visual, &view).end >= count);
    assert_eq!(selected(&visual, &view), "");
}

#[gpui_kit::test]
fn the_line_a_search_found_is_shown_while_the_keyboard_stays_in_the_list(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let (view, mut visual) = preview_file(cx, "C:\\src\\main.rs", &lines(5000));
    let list = visual.update(|window, cx| {
        let list = cx.focus_handle();
        window.focus(&list, cx);
        list
    });
    // Another file's line is not this one's.
    visual.update(|_, cx| spot(cx, Found::line("C:\\src\\other.rs", 2)));
    visual.run_until_parked();
    assert_eq!(selected(&visual, &view), "");
    for line in [300, 4321] {
        visual.update(|_, cx| spot(cx, Found::line("C:\\src\\main.rs", line)));
        visual.run_until_parked();
        assert_eq!(selected(&visual, &view), format!("line {line}"));
        let row = usize::try_from(line - 1).expect("a line of the text");
        assert!(in_view(&mut visual, &view).contains(&row));
        assert!(visual.update(|window, _| list.is_focused(window)));
        // It is drawn as selected although the keyboard is elsewhere.
        assert!(view.update_in(&mut visual, |v, window, cx| {
            v.editor.read(cx).has_selection_focus(window, cx)
        }));
    }
}

/// A pressed line of `C:\src\main.rs`, in which `first` was found, once the text stands still.
fn press_found(visual: &mut VisualTestContext, line: u64, first: Range<usize>) {
    let first = Some(first);
    let found = Found {
        path: "C:\\src\\main.rs".into(),
        at: FoundAt::Line { line, first },
    };
    visual.update(|_, cx| spot(cx, found));
    stand_still(visual);
}

fn stand_still(visual: &mut VisualTestContext) {
    visual.run_until_parked();
    for _ in 0..4 {
        testing::frame_after(visual, Duration::from_millis(16));
    }
}

/// How far `place` of the text lies over each edge of the view: left, right, top, bottom. None does where it is in sight.
fn beyond(visual: &VisualTestContext, view: &Entity<TextPreview>, place: &Range<usize>) -> [Pixels; 4] {
    view.read_with(visual, |v, cx| {
        let editor = v.editor.read(cx);
        let text = editor.input_bounds();
        let at = |offset: usize| editor.range_to_bounds(&(offset..offset)).expect("it is laid out");
        let (first, last) = (at(place.start), at(place.end));
        [
            text.left() - first.left().min(last.left()),
            first.left().max(last.left()) - text.right(),
            text.top() - first.top(),
            last.bottom() - text.bottom(),
        ]
        .map(|over| over.max(px(0.)))
    })
}

const IN_SIGHT: [Pixels; 4] = [px(0.); 4];

/// Bug: the line was shown from its start, with what was found in it out of sight.
#[gpui_kit::test]
fn what_a_search_found_is_seen_however_far_along_its_line_it_is(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let far = format!("{}needle{}", "word ".repeat(100), " word".repeat(100));
    let near = format!("a needle{}", " word".repeat(100));
    let text = format!("{}{far}\n{near}\n{}", lines(299), lines(300));
    let (view, mut visual) = preview_file(cx, "C:\\src\\main.rs", &text);
    press_found(&mut visual, 300, 500..506);
    let place = selection(&visual, &view);
    assert_eq!(selected(&visual, &view), "needle");
    assert_eq!(beyond(&visual, &view, &place), IN_SIGHT);
    let words = in_view(&mut visual, &view);
    assert!(words.contains(&299), "{words:?}");

    // One that is seen from the start of its line is shown from there.
    press_found(&mut visual, 301, 2..8);
    let place = selection(&visual, &view);
    assert_eq!(text.get(place.clone()), Some("needle"));
    assert_eq!(beyond(&visual, &view, &place), IN_SIGHT);
    assert_eq!(scrolled(&mut visual, &view).x, px(0.));

    // More than there is room for is seen from where it begins.
    press_found(&mut visual, 300, 500..1006);
    let place = selection(&visual, &view);
    let [left, right, ..] = beyond(&visual, &view, &(place.start..place.start + 10));
    assert_eq!([left, right], [px(0.); 2]);

    // The line isn't what it was when it was found: what is left of it is shown.
    press_found(&mut visual, 3, 500..506);
    assert_eq!(selected(&visual, &view), "line 3");
    press_found(&mut visual, 4, 5..506);
    assert_eq!(selected(&visual, &view), "4");
}

/// Draws a preview once it is given one.
struct Later(Option<Entity<TextPreview>>);

impl Render for Later {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().children(self.0.clone())
    }
}

/// Bug: where the labels of a file on a share came long after its text, the preview was drawn with what was found in it
/// out of sight.
#[gpui_kit::test]
fn what_a_search_found_is_seen_in_a_preview_that_is_drawn_later(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    cx.update(testing::init);
    let (mut visual, window) = testing::open_window(cx, |_, cx| cx.new(|_| Later(None)));
    let text = format!("{}{}needle\n{}", lines(299), "word ".repeat(100), lines(300));
    press_found(&mut visual, 300, 500..506);
    let start = Start::of(first(&text, TEXT_BYTES), Extent::START);
    let entry = entry_of("C:\\src\\main.rs");
    let view = visual.update(|window, cx| {
        cx.new(|cx| TextPreview::new(&entry, start, window, cx).showing_lines(Place::Pane, window, cx))
    });
    stand_still(&mut visual);
    window.update(&mut visual, |window, cx| {
        window.0 = Some(view.clone());
        cx.notify();
    });
    stand_still(&mut visual);
    let place = selection(&visual, &view);
    assert_eq!(selected(&visual, &view), "needle");
    assert_eq!(beyond(&visual, &view, &place), IN_SIGHT);
}

#[gpui_kit::test]
fn what_a_search_found_in_a_wrapped_line_is_seen_on_whichever_of_its_rows_it_is(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let before = "word ".repeat(4000);
    let text = format!("{}{before}needle\n{}", lines(20), lines(20));
    let (view, mut visual) = preview_file(cx, "C:\\src\\main.rs", &text);
    view.update_in(&mut visual, |v, window, cx| v.set_wrap(true, window, cx));
    press_found(&mut visual, 21, before.len()..before.len() + 6);
    let place = selection(&visual, &view);
    assert_eq!(selected(&visual, &view), "needle");
    assert_eq!(beyond(&visual, &view, &place), IN_SIGHT);
    view.update_in(&mut visual, |v, window, cx| v.set_wrap(false, window, cx));
}

/// Such a line begins at its right end, which is where the text is out of sight.
#[gpui_kit::test]
fn what_a_search_found_in_a_long_line_of_arabic_is_seen(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let word = "كلمة ";
    let text = format!("{}إبرة {}\n", word.repeat(5), word.repeat(200));
    let (view, mut visual) = preview_file(cx, "C:\\src\\main.rs", &text);
    let start = word.len() * 5;
    press_found(&mut visual, 1, start..start + "إبرة".len());
    let place = selection(&visual, &view);
    assert_eq!(selected(&visual, &view), "إبرة");
    assert_eq!(beyond(&visual, &view, &place), IN_SIGHT);
}

/// Bug: the text went to the line of a match, and not along it.
#[gpui_kit::test]
fn a_match_far_along_a_line_is_gone_to_as_any_other(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let far = format!("{}needle", "word ".repeat(100));
    let text = format!("{}{far}\n{}needle\n{}", lines(300), lines(300), lines(50));
    let (view, mut visual) = preview_file(cx, "C:\\src\\main.rs", &text);
    assert_eq!(find(&mut visual, &view, look("needle")), "1 of 2");
    stand_still(&mut visual);
    let place = selection(&visual, &view);
    assert_eq!(beyond(&visual, &view, &place), IN_SIGHT);
    assert!(scrolled(&mut visual, &view).x < px(0.));
    // The next one is at the start of its line, which was out of sight to the left.
    assert_eq!(find(&mut visual, &view, FindCommand::Next), "2 of 2");
    stand_still(&mut visual);
    let place = selection(&visual, &view);
    assert_eq!(beyond(&visual, &view, &place), IN_SIGHT);
    assert_eq!(scrolled(&mut visual, &view).x, px(0.));
}
