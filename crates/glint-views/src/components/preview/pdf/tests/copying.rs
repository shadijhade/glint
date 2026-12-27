//! Copy text, and copying what is selected: pages that the file has text for, and pages that are pictures.

use super::*;
use crate::components::preview::previewer::Copyable;

fn clipboard_text(visual: &mut VisualTestContext) -> Option<String> {
    visual.read_from_clipboard().and_then(|item| item.text())
}

/// What the Copy text button is called now, and what it says it does.
fn button(visual: &mut VisualTestContext) -> (String, String) {
    let button = testing::by_id(visual, "pdf-copy-text");
    let text = |text: Option<&str>| text.unwrap_or_default().to_owned();
    (text(button.label()), text(button.description()))
}

/// Waits as long as copying may take before the button says which page is read.
fn wait_a_while(visual: &mut VisualTestContext) {
    visual.executor().advance_clock(Duration::from_millis(300));
    frames(visual);
}

#[gpui_kit::test]
fn copy_text_copies_the_page_in_view_when_it_was_pressed(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let text = texts(&["Quarterly report alpha", "", "beta\nALPHA gamma"]);
    let (view, mut visual) = open_named(cx, "report.pdf", 1000, Fake::letter(3), text.clone());
    ready(&view, &mut visual);
    assert_eq!(lock(&text.read).len(), 0, "no text is read before something needs it");
    // Copy is pressed on page 1, and the person goes on to page 3 while the text is read.
    let reading = lock(&text.held);
    click(&mut visual, "pdf-copy-text");
    view.update(&mut visual, |v, cx| assert!(v.go_to_page(3, cx)));
    assert_eq!(button(&mut visual).0, "Copy text", "a moment isn't worth a word");
    wait_a_while(&mut visual);
    assert_eq!(button(&mut visual), ("Stop".into(), "Reading page 1 of 3…".into()));
    drop(reading);
    until(&mut visual, "the text is copied", |cx| {
        clipboard_text(cx).as_deref() == Some("Quarterly report alpha")
    });
    assert_eq!(testing::notices(&mut visual), 1, "which page it was is said");
    assert_eq!(view.read_with(&visual, |v, _| v.current_page()), Some(3));
    assert_eq!(button(&mut visual).0, "Copy text");
    assert_eq!(*lock(&text.read), [0], "the other pages' text isn't needed");
    // Page 3 is copied line by line.
    click(&mut visual, "pdf-copy-text");
    until(&mut visual, "page 3 is copied", |cx| {
        clipboard_text(cx).as_deref() == Some("beta\nALPHA gamma")
    });
}

#[gpui_kit::test]
fn a_clipboard_that_another_program_holds_is_said(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let (view, mut visual) = open_named(cx, "report.pdf", 1000, Fake::letter(1), texts(&["words"]));
    ready(&view, &mut visual);
    let _held = testing::held_clipboard(&mut visual, "before");
    click(&mut visual, "pdf-copy-text");
    until(&mut visual, "a notice", |cx| testing::notices(cx) > 0);
    assert!(testing::take_down_not_copied(&mut visual));
    assert_eq!(testing::clipboard_text(&mut visual).as_deref(), Some("before"));
}

#[gpui_kit::test]
fn copy_text_on_a_scanned_page_copies_the_words_in_its_picture(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut text = texts(&["", ""]);
    text.pictures = vec![(0, "words in\na picture")];
    let fake = Fake::letter(2);
    let (view, mut visual) = open_named(cx, "scan.pdf", 1000, fake.clone(), text);
    ready(&view, &mut visual);
    let scanning = lock(&fake.scans);
    click(&mut visual, "pdf-copy-text");
    wait_a_while(&mut visual);
    assert_eq!(button(&mut visual), ("Stop".into(), "Reading page 1 of 2…".into()));
    // The pages go on being drawn and scrolled meanwhile.
    view.update(&mut visual, |v, cx| assert!(v.go_to_page(2, cx)));
    drop(scanning);
    until(&mut visual, "the words are copied", |cx| {
        clipboard_text(cx).as_deref() == Some("words in\na picture")
    });
    assert_eq!(fake.scanned(), [0]);
    // They are known now, so the page isn't drawn for them again.
    visual.write_to_clipboard(ClipboardItem::new_string("before".into()));
    view.update(&mut visual, |v, cx| assert!(v.go_to_page(1, cx)));
    frames(&mut visual);
    click(&mut visual, "pdf-copy-text");
    until(&mut visual, "they are copied again", |cx| {
        clipboard_text(cx).as_deref() == Some("words in\na picture")
    });
    assert_eq!(fake.scanned(), [0]);
}

/// With the button, which is Stop then, and with Escape on the pages.
#[gpui_kit::test]
fn copying_can_be_stopped(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    for by_key in [false, true] {
        let mut text = texts(&["", ""]);
        text.pictures = vec![(0, "words")];
        let fake = Fake::letter(2);
        let (view, mut visual) = open_named(cx, "scan.pdf", 1000, fake.clone(), text);
        ready(&view, &mut visual);
        visual.write_to_clipboard(ClipboardItem::new_string("before".into()));
        let scanning = lock(&fake.scans);
        click(&mut visual, "pdf-copy-text");
        wait_a_while(&mut visual);
        if by_key {
            focus(&view, &mut visual);
            press(&mut visual, "escape");
        } else {
            click(&mut visual, "pdf-copy-text");
        }
        assert_eq!(button(&mut visual).0, "Copy text", "by key: {by_key}");
        drop(scanning);
        std::thread::sleep(Duration::from_millis(50));
        frames(&mut visual);
        assert_eq!(clipboard_text(&mut visual).as_deref(), Some("before"));
        assert_eq!(testing::notices(&mut visual), 0, "who stopped it knows");
    }
}

#[gpui_kit::test]
fn a_page_without_words_and_a_windows_without_ocr_are_said(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    for no_language in [false, true] {
        let mut text = texts(&["", "two"]);
        text.no_language = no_language;
        let (view, mut visual) = open_named(cx, "scan.pdf", 1000, Fake::letter(2), text);
        ready(&view, &mut visual);
        visual.write_to_clipboard(ClipboardItem::new_string("before".into()));
        click(&mut visual, "pdf-copy-text");
        until(&mut visual, "a notice", |cx| testing::notices(cx) == 1);
        assert_eq!(clipboard_text(&mut visual).as_deref(), Some("before"));
        // The page that has text is copied all the same.
        focus(&view, &mut visual);
        press(&mut visual, "ctrl-a");
        press(&mut visual, "ctrl-c");
        until(&mut visual, "the other page is copied", |cx| {
            clipboard_text(cx).as_deref() == Some("two")
        });
        until(&mut visual, "another notice", |cx| testing::notices(cx) == 2);
    }
}

/// Text that can't be read out of the file is read in its pages' pictures.
#[gpui_kit::test]
fn a_file_whose_text_cannot_be_read_is_read_in_its_pictures(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut text = texts(&["one", "two"]);
    text.unread = Some("the file is damaged");
    text.pictures = vec![(0, "first"), (1, "second")];
    let (view, mut visual) = open_named(cx, "odd.pdf", 1000, Fake::letter(2), text.clone());
    ready(&view, &mut visual);
    focus(&view, &mut visual);
    press(&mut visual, "ctrl-a");
    press(&mut visual, "ctrl-c");
    until(&mut visual, "both are copied", |cx| {
        clipboard_text(cx).as_deref() == Some("first\nsecond")
    });
    assert_eq!(*lock(&text.read), [0], "a file that can't be read is tried once");
}

#[gpui_kit::test]
fn all_text_is_copied_across_pages_and_the_menu_has_what_is_selected(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut text = texts(&["one", "", "three\nfour"]);
    text.pictures = vec![(1, "two")];
    let mut fake = Fake::letter(3);
    fake.slow = Duration::from_millis(200);
    let (view, mut visual) = open_named(cx, "mixed.pdf", 1000, fake, text);
    let copyable = |visual: &mut VisualTestContext| visual.update(|window, cx| view.read(cx).copyable(window, cx));
    assert_eq!(copyable(&mut visual), None, "nothing to copy before it is open");
    ready(&view, &mut visual);
    assert_eq!(copyable(&mut visual), Some(Copyable::Text("".into())));
    visual.update(|window, cx| view.update(cx, |v, cx| v.select_all(window, cx)));
    assert_eq!(copyable(&mut visual), Some(Copyable::Unread));
    visual.update(|window, cx| view.update(cx, |v, cx| v.copy_unread(window, cx)));
    until(&mut visual, "all is copied", |cx| {
        clipboard_text(cx).as_deref() == Some("one\ntwo\nthree\nfour")
    });
    assert_eq!(
        testing::notices(&mut visual),
        1,
        "how many pages that is, as they aren't all in view"
    );
}

/// The password that opened the file is given to what reads its text too.
#[gpui_kit::test]
fn the_text_of_a_locked_pdf_is_read_with_its_password(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut fake = Fake::letter(1);
    fake.password = Some("secret");
    let text = texts(&["words"]);
    let (view, mut visual) = open_named(cx, "locked.pdf", 1000, fake, text.clone());
    until(&mut visual, "the password is asked for", |cx| {
        view.read_with(cx, |v, _| matches!(v.state(), State::Password { .. }))
    });
    visual.update(|window, cx| {
        let input = view.read(cx).password.as_ref().unwrap().input.clone();
        input.update(cx, |input, cx| input.set_value("secret", window, cx));
    });
    click(&mut visual, "pdf-password-open");
    ready(&view, &mut visual);
    click(&mut visual, "pdf-copy-text");
    until(&mut visual, "it is copied", |cx| {
        clipboard_text(cx).as_deref() == Some("words")
    });
    assert_eq!(lock(&text.passwords).last(), Some(&Some("secret".to_owned())));
}
