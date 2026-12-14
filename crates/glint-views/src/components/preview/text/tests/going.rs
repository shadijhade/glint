//! Going to a line.

use super::*;
use crate::components::preview::spot;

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
    visual.update(|_, cx| spot(cx, "C:\\src\\other.rs", 2));
    visual.run_until_parked();
    assert_eq!(selected(&visual, &view), "");
    for line in [300, 4321] {
        visual.update(|_, cx| spot(cx, "C:\\src\\main.rs", line));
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
