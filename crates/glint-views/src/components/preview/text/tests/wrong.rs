//! The line that is wrong in a file that isn't the data its name says.

use super::*;

/// The line marked as wrong.
fn wrong(visual: &VisualTestContext, view: &Entity<TextPreview>) -> Option<String> {
    view.read_with(visual, TextPreview::marked_wrong)
}

fn is_wrong(visual: &mut VisualTestContext, view: &Entity<TextPreview>, line: impl Into<Option<usize>>) {
    let line = line.into();
    view.update_in(visual, |v, window, cx| v.show_wrong(line, window, cx));
    visual.run_until_parked();
}

/// The file was written and holds `text`, whose `line` is wrong: which is known before the text has been read again.
fn written(visual: &mut VisualTestContext, view: &Entity<TextPreview>, text: &str, line: usize) {
    holds(visual, text);
    let release = visual.update(|_, cx| fake::hold_texts(cx));
    view.update_in(visual, |v, window, cx| {
        let entry = v.entry.clone();
        v.renew(&entry, window, cx);
        v.show_wrong(Some(line), window, cx);
    });
    visual.run_until_parked();
    release.close();
    visual.run_until_parked();
}

fn scroll_to(visual: &mut VisualTestContext, view: &Entity<TextPreview>, y: Pixels) {
    view.update(visual, |v, cx| {
        v.editor
            .update(cx, |editor, cx| editor.set_scroll_offset(point(px(0.), y), cx));
    });
    frames(visual);
}

#[gpui_kit::test]
fn the_wrong_line_is_marked_and_shown_and_not_selected(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let (view, mut visual) = preview_file(cx, "C:\\src\\a.json", &lines(1000));
    is_wrong(&mut visual, &view, 700);
    assert_eq!(wrong(&visual, &view).as_deref(), Some("line 700"));
    assert!(in_view(&mut visual, &view).contains(&699));
    assert_eq!(selected(&visual, &view), "");
    let copyable = view.update_in(&mut visual, |v, window, cx| v.copyable(window, cx).is_some());
    assert!(!copyable, "nobody selected anything, so Ctrl+C is for the file");
    is_wrong(&mut visual, &view, None);
    assert_eq!(wrong(&visual, &view), None);
    // The next mistake is a new one, wherever the text was scrolled to meanwhile.
    scroll_to(&mut visual, &view, px(0.));
    is_wrong(&mut visual, &view, 900);
    assert!(in_view(&mut visual, &view).contains(&899));
}

#[gpui_kit::test]
fn the_only_line_of_a_text_isnt_marked(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let (view, mut visual) = preview_file(cx, "C:\\src\\a.json", "{\"all\": \"on one line\"");
    is_wrong(&mut visual, &view, 1);
    assert_eq!(wrong(&visual, &view), None);
}

/// Nothing of the line has been read, as the first one is so long.
#[gpui_kit::test]
fn a_wrong_line_under_a_very_long_one_is_read_on_to(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let text = format!("{{\"all\": \"{}\",\n  wrong\n}}\n", "x".repeat(TEXT_BYTES));
    let (view, mut visual) = preview_file(cx, "C:\\src\\a.json", &text);
    is_wrong(&mut visual, &view, 2);
    assert_eq!(wrong(&visual, &view).as_deref(), Some("  wrong"));
}

/// Reading as far as a text is shown would be for nothing.
#[gpui_kit::test]
fn a_wrong_line_past_the_last_that_can_be_shown_is_left_alone(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let text = lines(5000);
    let (view, mut visual) = preview_file(cx, "C:\\src\\a.json", &text);
    let asked = holds(&mut visual, &text);
    is_wrong(&mut visual, &view, 200_000);
    assert_eq!((wrong(&visual, &view), asked.borrow().len()), (None, 0));
}

/// Nobody asked for the line, so nobody is told that there is no reading on to it. It is shown once there is.
#[gpui_kit::test]
fn a_wrong_line_past_those_shown_is_read_on_to_without_a_word(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let text = lines(5000);
    let (view, mut visual) = preview_file(cx, "C:\\src\\a.json", &text);
    visual.update(|_, cx| fake::texts(cx, || Err(denied())));
    is_wrong(&mut visual, &view, 4321);
    assert_eq!(wrong(&visual, &view), None);
    assert_eq!(testing::notices(&mut visual), 0);
    assert_eq!(in_view(&mut visual, &view).start, 0);

    written(&mut visual, &view, &text, 4321);
    assert_eq!(wrong(&visual, &view).as_deref(), Some("line 4321"));
    assert!(in_view(&mut visual, &view).contains(&4320));
}

#[gpui_kit::test]
fn whoever_looks_at_the_wrong_line_is_shown_the_next_and_nobody_else(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let text = lines(1000);
    let (view, mut visual) = preview_file(cx, "C:\\src\\a.json", &text);
    let marked = |visual: &VisualTestContext| wrong(visual, &view).expect("a line is marked");
    is_wrong(&mut visual, &view, 100);
    written(&mut visual, &view, &text, 700);
    assert_eq!(marked(&visual), "line 700");
    assert!(in_view(&mut visual, &view).contains(&699));

    // Somebody scrolled away from it.
    scroll_to(&mut visual, &view, px(0.));
    written(&mut visual, &view, &text, 710);
    assert_eq!(marked(&visual), "line 710");
    assert_eq!(in_view(&mut visual, &view).start, 0);

    // The line is laid out, and stands right under those in view.
    let under = in_view(&mut visual, &view).end;
    is_wrong(&mut visual, &view, under);
    assert_eq!(marked(&visual), format!("line {under}"));
    written(&mut visual, &view, &text, 710);
    assert_eq!(in_view(&mut visual, &view).start, 0);

    // Somebody selected a line beside it.
    view.update_in(&mut visual, |v, window, cx| v.go_to(705, window, cx));
    let place = scrolled(&mut visual, &view);
    assert!(in_view(&mut visual, &view).contains(&709));
    written(&mut visual, &view, &text, 100);
    assert_eq!(marked(&visual), "line 100");
    assert_eq!(selected(&visual, &view), "line 705");
    assert_eq!(scrolled(&mut visual, &view), place);
}

/// The line that somebody goes to while the file is read isn't left for the one that is wrong.
#[gpui_kit::test]
fn a_line_asked_for_meanwhile_is_the_one_shown(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let (view, mut visual) = preview_file(cx, "C:\\src\\a.json", &lines(9000));
    let release = visual.update(|_, cx| fake::hold_texts(cx));
    is_wrong(&mut visual, &view, 3000);
    view.update_in(&mut visual, |v, window, cx| v.go_to(8000, window, cx));
    release.close();
    visual.run_until_parked();
    assert_eq!(selected(&visual, &view), "line 8000");
    assert!(in_view(&mut visual, &view).contains(&7999));
    assert_eq!(wrong(&visual, &view).as_deref(), Some("line 3000"));
}
