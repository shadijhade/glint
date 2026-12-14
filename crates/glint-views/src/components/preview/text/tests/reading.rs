//! Reading the file again: more of it, in another encoding, as it was written since.

use super::*;
use crate::components::preview::probe::NoText;
use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

/// How many lines are shown.
fn shown(visual: &VisualTestContext, view: &Entity<TextPreview>) -> usize {
    view.read_with(visual, |v, cx| v.shown_text(cx).lines().count())
}

/// Tells the preview that its file was written since.
fn written(visual: &mut VisualTestContext, view: &Entity<TextPreview>) {
    let mut entry = view.read_with(visual, |v, _| v.entry.clone());
    entry.modified += 1000;
    assert!(view.update_in(visual, |v, window, cx| v.renew(&entry, window, cx)));
    visual.run_until_parked();
}

#[gpui_kit::test]
fn show_more_doubles_the_lines_and_keeps_the_place(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let (view, mut visual) = preview_file(cx, "C:\\logs\\big.log", &lines(7000));
    assert_eq!(shown(&visual, &view), 2000);
    view.update_in(&mut visual, |v, window, cx| v.go_to(1500, window, cx));
    let place = scrolled(&mut visual, &view);
    assert!(place.y < px(0.));

    for count in [4000, 7000] {
        click(&mut visual, "text-more");
        assert_eq!(shown(&visual, &view), count);
        assert_eq!(scrolled(&mut visual, &view), place, "it is where it was");
        assert_eq!(selected(&visual, &view), "line 1500");
    }
    let text = view.read_with(&visual, TextPreview::shown_text);
    assert_eq!(text, lines(7000));
    assert!(element(&mut visual, "text-more").is_none(), "that is all there is");
}

/// The file is read in pieces that double, until there is a line more in one of them.
#[gpui_kit::test]
fn show_more_shows_a_line_more_however_long_the_lines_are(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let long = format!("{}\n", "x".repeat(TEXT_BYTES));
    let text = format!("one\ntwo\n{long}{long}{long}last\n");
    let (view, mut visual) = preview_file(cx, "C:\\logs\\long.log", &text);
    assert_eq!(shown(&visual, &view), 3, "the start of the first long line is there");
    let asked = holds(&mut visual, &text);
    click(&mut visual, "text-more");
    assert_eq!(shown(&visual, &view), 4);
    click(&mut visual, "text-more");
    assert_eq!(shown(&visual, &view), 6);
    assert_eq!(asked.borrow().len(), 2);
}

#[gpui_kit::test]
fn the_keyboard_goes_on_to_the_text_when_there_is_no_more_to_show(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let (view, mut visual) = preview_file(cx, "C:\\logs\\big.log", &lines(5000));
    let button = view.read_with(&visual, |v, _| v.more_button.clone());
    assert!(testing::tab_reaches(&mut visual, &button));
    press(&mut visual, "enter");
    assert_eq!(shown(&visual, &view), 4000);
    assert!(
        visual.update(|window, _| button.is_focused(window)),
        "there is more to show"
    );
    press(&mut visual, "enter");
    assert_eq!(shown(&visual, &view), 5000);
    let editor = view.read_with(&visual, |v, cx| v.editor.read(cx).focus_handle(cx));
    assert!(visual.update(|window, _| editor.is_focused(window)));
}

/// What Windows' Notepad once called "ANSI" is another encoding in another country.
#[gpui_kit::test]
fn another_encoding_reads_the_file_again_as_it_is_shown(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let (view, mut visual) = preview(cx, "C:\\old\\a.txt", old_arabic_read());
    let read_as = |visual: &VisualTestContext| {
        view.read_with(visual, |v, _| {
            v.encoding_read().map(|(label, guessed)| (label.to_owned(), guessed))
        })
    };
    assert_eq!(read_as(&visual), Some(("windows-1256".into(), true)));
    click(&mut visual, "text-wrap");
    assert_eq!(find(&mut visual, &view, look("letters")), "No matches");
    let other = || {
        Ok(TextRead {
            encoding: Some("ISO-8859-6".into()),
            ..read_of("other letters")
        })
    };
    let asked = visual.update(|_, cx| fake::texts(cx, other));
    let release = visual.update(|_, cx| fake::hold_texts(cx));
    view.update_in(&mut visual, |v, window, cx| v.read_as(Some("ISO-8859-6"), window, cx));
    visual.run_until_parked();
    assert_eq!(
        *asked.borrow(),
        [(PathBuf::from("C:\\old\\a.txt"), Some("ISO-8859-6".to_string()))]
    );
    assert_eq!(
        view.read_with(&visual, TextPreview::shown_text),
        "مرحبا",
        "it stays until then"
    );
    release.close();
    visual.run_until_parked();
    assert_eq!(view.read_with(&visual, TextPreview::shown_text), "other letters");
    assert_eq!(read_as(&visual), Some(("ISO-8859-6".into(), false)));
    assert!(view.read_with(&visual, |v, _| v.wrapping()), "it is still wrapped");
    // And searched for the same words.
    let status = view.read_with(&visual, Previewer::find_status);
    assert_eq!(status.map(|status| status.text), Some("1 of 1".into()));
    assert_eq!(marks(&visual, &view).1, Some(6..13));
}

/// The encoding that was chosen holds for whatever is read of the file after.
#[gpui_kit::test]
fn more_of_the_file_is_read_in_the_encoding_chosen(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let text = lines(5000);
    let (view, mut visual) = preview_file(cx, "C:\\old\\a.txt", &text);
    let asked = holds(&mut visual, &text);
    view.update_in(&mut visual, |v, window, cx| {
        v.read_as(Some("windows-1252"), window, cx);
    });
    visual.run_until_parked();
    click(&mut visual, "text-more");
    written(&mut visual, &view);
    let encodings: Vec<_> = asked.borrow().iter().map(|(_, encoding)| encoding.clone()).collect();
    assert_eq!(encodings, vec![Some("windows-1252".to_string()); 3]);
    assert_eq!(shown(&visual, &view), 4000);
}

#[gpui_kit::test]
fn a_text_that_cannot_be_read_again_stays_as_it_was_and_says_why(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let (view, mut visual) = preview(cx, "C:\\old\\a.txt", old_arabic_read());
    let mut notices = |encoding: &'static str, answer: fn() -> Result<TextRead, Unread>| {
        view.update_in(&mut visual, |v, window, cx| {
            fake::texts(cx, answer);
            v.read_as(Some(encoding), window, cx);
        });
        visual.run_until_parked();
        assert_eq!(view.read_with(&visual, TextPreview::shown_text), "مرحبا");
        let read_as = view.read_with(&visual, |v, _| v.encoding_read().map(|(label, _)| label.to_owned()));
        assert_eq!(read_as.as_deref(), Some("windows-1256"));
        testing::notices(&mut visual)
    };
    assert_eq!(notices("ISO-8859-6", || Err(denied())), 1, "a notice says why");
    let binary = || {
        Ok(TextRead {
            binary: true,
            ..read_of("")
        })
    };
    assert_eq!(notices("UTF-16LE", binary), 2, "and that it isn't text any more");
}

#[gpui_kit::test]
fn a_file_that_takes_long_to_read_says_so(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let (view, mut visual) = preview_file(cx, "Z:\\far\\big.log", &lines(5000));
    let release = visual.update(|_, cx| fake::hold_texts(cx));
    click(&mut visual, "text-more");
    assert!(
        element(&mut visual, "text-reading").is_none(),
        "most are read before one could see it"
    );
    visual.executor().advance_clock(Duration::from_millis(300));
    visual.run_until_parked();
    let reading = element(&mut visual, "text-reading").expect("it says that it reads");
    assert_eq!(
        (reading.role(), reading.label()),
        (Some(Role::Status), Some("Reading…"))
    );
    release.close();
    visual.run_until_parked();
    assert!(element(&mut visual, "text-reading").is_none());
    assert_eq!(shown(&visual, &view), 4000);
}

#[gpui_kit::test]
fn a_file_written_since_is_shown_as_it_is_now_where_it_is(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let text = lines(1000);
    let (view, mut visual) = preview_file(cx, "C:\\src\\notes.txt", &text);
    click(&mut visual, "text-wrap");
    assert_eq!(find(&mut visual, &view, look("line 500")), "1 of 1");
    let place = scrolled(&mut visual, &view);
    assert!(place.y < px(0.));

    let now = text.replace("line 2\n", "line two\n").replace("line 900\n", "");
    holds(&mut visual, &now);
    written(&mut visual, &view);
    assert_eq!(view.read_with(&visual, TextPreview::shown_text), now);
    assert_eq!(scrolled(&mut visual, &view), place);
    assert_eq!(selected(&visual, &view), "line 500");
    assert!(view.read_with(&visual, |v, _| v.wrapping()));
    let status = view.read_with(&visual, Previewer::find_status);
    assert_eq!(status.map(|status| status.text), Some("1 of 1".into()));
}

/// Somebody who looks at the end of a log sees what is added to it.
#[gpui_kit::test]
fn a_text_scrolled_to_its_end_stays_there_as_the_file_grows(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let (view, mut visual) = preview_file(cx, "C:\\logs\\app.log", &lines(500));
    let last = |visual: &mut VisualTestContext| in_view(visual, &view).end;
    assert!(last(&mut visual) < 500);
    // One that is at its start isn't followed.
    holds(&mut visual, &lines(600));
    written(&mut visual, &view);
    assert!(last(&mut visual) < 500);

    view.update(&mut visual, TextPreview::go_to_end);
    assert!(last(&mut visual) >= 600);
    holds(&mut visual, &lines(800));
    written(&mut visual, &view);
    assert!(last(&mut visual) >= 800);
}

/// One read is under way at a time, and what was written meanwhile is read after it: a log that is written all the time
/// would never be read to the end otherwise.
#[gpui_kit::test]
fn a_file_written_while_it_is_read_is_read_once_more(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let (view, mut visual) = preview_file(cx, "C:\\logs\\app.log", &lines(5000));
    let asked = holds(&mut visual, &lines(5000));
    let release = visual.update(|_, cx| fake::hold_texts(cx));
    // A click on "Show more" isn't lost to it either.
    click(&mut visual, "text-more");
    for _ in 0..3 {
        written(&mut visual, &view);
    }
    assert_eq!(asked.borrow().len(), 1);
    release.close();
    visual.run_until_parked();
    assert_eq!(asked.borrow().len(), 2);
    assert_eq!(shown(&visual, &view), 4000);
}

/// What is in the file now is for another view, which the one around this makes.
#[gpui_kit::test]
fn a_file_written_since_that_is_no_text_any_more_is_given_up(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let answers: [fn() -> Result<TextRead, Unread>; 3] = [
        || Err(denied()),
        || Ok(read_of(" \n")),
        || {
            Ok(TextRead {
                binary: true,
                ..read_of("")
            })
        },
    ];
    for answer in answers {
        let (view, mut visual) = preview(cx, "C:\\src\\a.txt", read_of("text"));
        let given_up = Rc::new(Cell::new(0));
        let count = given_up.clone();
        visual.update(|_, cx| {
            fake::texts(cx, answer);
            cx.subscribe(&view, move |_, _: &NoText, _| count.set(count.get() + 1))
                .detach();
        });
        written(&mut visual, &view);
        assert_eq!(given_up.get(), 1);
        assert_eq!(testing::notices(&mut visual), 0, "nobody asked for it");
    }
}
