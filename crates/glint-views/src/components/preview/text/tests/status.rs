//! The line under the text.

use super::*;
use crate::components::menus::Node;
use crate::components::preview::text::encodings::ENCODINGS;
use crate::components::preview::text::languages::LANGUAGES;
use glint_model::entries::attr;
use glint_model::i18n::{Language, speaking};
use std::path::PathBuf;

/// The rows of the menu that is open: their names and which of them are checked.
fn rows(visual: &VisualTestContext, view: &Entity<TextPreview>) -> Vec<(String, Option<bool>)> {
    view.read_with(visual, |v, cx| {
        let (_, menu) = v.menu.as_ref().expect("a menu is open");
        let row = |node: &Node| match node {
            Node::Item(entry) => Some((entry.label.to_string(), entry.check)),
            _ => None,
        };
        menu.view().read(cx).nodes().iter().filter_map(row).collect()
    })
}

/// The names of the rows that are checked.
fn checked(visual: &VisualTestContext, view: &Entity<TextPreview>) -> Vec<String> {
    let rows = rows(visual, view).into_iter();
    rows.filter(|(_, check)| *check == Some(true))
        .map(|(name, _)| name)
        .collect()
}

/// Chooses the row `name` of the menu that is open, by typing it.
fn choose(visual: &mut VisualTestContext, name: &str) {
    for key in name.chars() {
        visual.update(|window, cx| window.input(&key.to_string(), cx));
    }
    visual.run_until_parked();
    press(visual, "enter");
}

/// What a screen reader says for the element `id` of the line.
fn said(visual: &mut VisualTestContext, id: &'static str) -> Option<String> {
    Some(element(visual, id)?.label()?.to_owned())
}

#[gpui_kit::test]
fn the_line_says_how_much_is_shown_and_what_the_text_is_taken_for(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let (_view, mut visual) = preview(cx, "C:\\src\\main.rs", read_of("fn main() {\r\n}\r\n"));
    assert_eq!(said(&mut visual, "text-lines").as_deref(), Some("2 lines"));
    assert_eq!(said(&mut visual, "text-language").as_deref(), Some("Rust"));
    assert_eq!(said(&mut visual, "text-encoding").as_deref(), Some("UTF-8"));
    assert_eq!(
        said(&mut visual, "text-line-ends").as_deref(),
        Some("Windows line endings (CRLF)")
    );
    for id in ["text-more", "text-rest", "text-reading"] {
        assert!(element(&mut visual, id).is_none(), "{id}");
    }

    let (_view, mut visual) = preview_file(cx, "C:\\t\\big", &lines(2001));
    assert_eq!(said(&mut visual, "text-lines").as_deref(), Some("First 2,000 lines"));
    assert_eq!(said(&mut visual, "text-more").as_deref(), Some("Show more"));
    assert_eq!(said(&mut visual, "text-language").as_deref(), Some("Plain text"));
    assert_eq!(
        said(&mut visual, "text-line-ends").as_deref(),
        Some("Unix line endings (LF)")
    );

    // One line has no line end.
    let (_view, mut visual) = preview(cx, "C:\\t\\one.txt", read_of("one"));
    assert_eq!(said(&mut visual, "text-lines").as_deref(), Some("1 line"));
    assert!(element(&mut visual, "text-line-ends").is_none());
}

/// There is more of the file than a preview shows, and no way to show it: past the most that is read of one, and past
/// the longest line.
#[gpui_kit::test]
fn the_line_says_to_open_a_file_that_is_not_shown_whole(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    cx.update(testing::init);
    let cut = Start::of(first(&lines(900), 5000), Extent::MOST);
    let long = Start::of(read_of(&"x".repeat(100_000)), Extent::START);
    for start in [cut, long] {
        let (_view, mut visual) = preview_start(cx, entry_of("C:\\t\\a.txt"), start);
        assert_eq!(
            said(&mut visual, "text-rest").as_deref(),
            Some("Open it to see the rest")
        );
        assert!(element(&mut visual, "text-more").is_none());
    }
}

#[gpui_kit::test]
fn a_text_is_highlighted_as_the_language_chosen(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let (view, mut visual) = preview_file(cx, "C:\\t\\main.txt", &lines(5000));
    let language = |visual: &VisualTestContext| view.read_with(visual, |v, cx| v.editor.read(cx).language_name());
    assert_eq!(language(&visual), "text");
    click(&mut visual, "text-language");
    assert_eq!(rows(&visual, &view).len(), 1 + LANGUAGES.len());
    assert_eq!(checked(&visual, &view), ["Plain text"]);
    assert_eq!(testing::by_id(&mut visual, "text-language").expanded(), Some(true));
    assert_eq!(testing::by_id(&mut visual, "text-encoding").expanded(), Some(false));
    choose(&mut visual, "Rust");
    assert_eq!(language(&visual), "Rust");
    assert_eq!(said(&mut visual, "text-language").as_deref(), Some("Rust"));
    assert!(view.read_with(&visual, |v, _| v.menu.is_none()));
    // It holds for what is read of the file after.
    click(&mut visual, "text-more");
    assert_eq!(language(&visual), "Rust");
    click(&mut visual, "text-language");
    assert_eq!(checked(&visual, &view), ["Rust"]);
    choose(&mut visual, "Plain");
    assert_eq!(language(&visual), "text");
}

#[gpui_kit::test]
fn the_encoding_chosen_is_the_one_the_file_is_read_in(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let (view, mut visual) = preview(cx, r"C:\old\a.txt", old_arabic_read());
    let button = testing::by_id(&mut visual, "text-encoding");
    assert_eq!(button.label(), Some("Windows-1256"));
    assert_eq!(
        button.description(),
        Some("Detected as Arabic (Windows-1256): choose another")
    );
    let asked = visual.update(|_, cx| fake::texts(cx, || Ok(read_of("again"))));
    click(&mut visual, "text-encoding");
    assert_eq!(checked(&visual, &view), ["Arabic (Windows-1256)"]);
    choose(&mut visual, "ISO-8859-6");
    assert_eq!(
        *asked.borrow(),
        [(PathBuf::from(r"C:\old\a.txt"), Some("ISO-8859-6".to_string()))]
    );
    assert!(view.read_with(&visual, |v, _| v.menu.is_none()));
}

#[gpui_kit::test]
fn the_encodings_have_convert_above_them_only_for_a_file_that_is_not_utf8(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut first_row = |entry: FileEntry, read: TextRead| {
        let (view, mut visual) = preview_of(cx, entry, read);
        click(&mut visual, "text-encoding");
        let rows = rows(&visual, &view);
        (rows[0].0.clone(), rows.len() - ENCODINGS.len(), checked(&visual, &view))
    };
    let (arabic, utf_8) = ("Arabic (Windows-1256)".to_string(), "Unicode (UTF-8)".to_string());
    let old = first_row(entry_of("C:\\old\\a.txt"), old_arabic_read());
    assert_eq!(old, ("Convert to UTF-8".to_string(), 1, vec![arabic.clone()]));
    let plain = first_row(entry_of("C:\\old\\b.txt"), read_of("plain"));
    assert_eq!(plain, (utf_8.clone(), 0, vec![utf_8.clone()]));
    // One in an archive or the Recycle Bin is read, never rewritten.
    let inside = marked("C:\\old\\bundle.zip\\a.txt", attr::IN_ARCHIVE);
    for entry in [inside, marked(RECYCLED, attr::RECYCLED)] {
        let read = first_row(entry, old_arabic_read());
        assert_eq!(read, (utf_8.clone(), 0, vec![arabic.clone()]));
    }
}

/// Presses Tab until the element `id` has the keyboard.
fn tab_to(visual: &mut VisualTestContext, id: &'static str) {
    visual.update(Window::focus_next);
    let reached = (0..10).any(|_| {
        press(visual, "tab");
        testing::by_id(visual, id).focused() == Some(true)
    });
    assert!(reached, "Tab comes to {id}");
}

/// The line is at the foot of the window: its menus open upwards, over the button.
#[gpui_kit::test]
fn the_lines_menus_open_over_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (view, mut visual) = preview(cx, "C:\\t\\a.txt", read_of("one\n"));
    for rtl in [false, true] {
        testing::set_rtl(rtl);
        frames(&mut visual);
        let button = testing::by_id(&mut visual, "text-language").bounds();
        // Pressed by key, the menu is at the button, and not where the pointer is.
        tab_to(&mut visual, "text-language");
        press(&mut visual, "enter");
        let menu = view.read_with(&visual, |v, _| v.menu.as_ref().map(|(_, menu)| menu.at()));
        press(&mut visual, "escape");
        testing::set_rtl(false);
        let at = menu.expect("the menu is open");
        let start = if rtl { button.right() } else { button.left() };
        assert!((at.x - start).abs() <= px(1.), "{at:?} {button:?}");
        assert!(at.y < button.top(), "{at:?} {button:?}");
    }
}

#[gpui_kit::test]
fn the_line_wraps_in_a_narrow_pane_and_begins_at_the_right_in_arabic(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let text = lines(5000).replace('\n', "\r\n");
    let (_view, mut visual) = preview_file(cx, "C:\\t\\big.log", &text);
    let ids = [
        "text-lines",
        "text-more",
        "text-language",
        "text-encoding",
        "text-line-ends",
    ];
    let places = |visual: &mut VisualTestContext| {
        frames(visual);
        let line = testing::by_id(visual, "text-status").bounds();
        let each = ids.map(|id| testing::by_id(visual, id).bounds());
        for (id, bounds) in ids.iter().zip(&each) {
            let inside = bounds.left() >= line.left() && bounds.right() <= line.right();
            assert!(inside, "{id}: {bounds:?} in {line:?}");
        }
        (line, each)
    };
    let (line, [count, .., ends]) = places(&mut visual);
    assert!((count.center().y - ends.center().y).abs() < px(1.), "on one line");
    assert!(count.left() - line.left() < px(10.) && line.right() - ends.right() < px(10.));

    testing::set_rtl(true);
    let (line, [count, .., ends]) = places(&mut visual);
    testing::set_rtl(false);
    assert!(line.right() - count.right() < px(10.) && ends.left() - line.left() < px(10.));

    visual.simulate_resize(size(px(256.), px(500.)));
    let (_, [count, .., ends]) = places(&mut visual);
    assert!(ends.top() >= count.bottom(), "on a second line: {count:?} {ends:?}");
}

/// Typing a line's number moves nothing around it.
#[gpui_kit::test]
fn the_box_for_a_line_is_no_taller_than_the_line_it_opens_in(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let (_view, mut visual) = preview(cx, "C:\\t\\a.txt", read_of("one\ntwo\n"));
    frames(&mut visual);
    let before = testing::by_id(&mut visual, "text-status").bounds();
    click(&mut visual, "text-lines");
    frames(&mut visual);
    assert!(has(&mut visual, "Go to line"));
    assert_eq!(testing::by_id(&mut visual, "text-status").bounds(), before);
}

#[gpui_kit::test]
fn the_line_is_in_the_interfaces_language(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let (_view, mut visual) = preview(cx, "C:\\t\\a.txt", first(&lines(900), 5000));
    let ids = ["text-lines", "text-more", "text-language", "text-line-ends"];
    let english = ids.map(|id| said(&mut visual, id));
    let pseudo = speaking(Language::Pseudo, || {
        visual.update(|window, _| window.refresh());
        ids.map(|id| said(&mut visual, id))
    });
    for (english, pseudo) in english.iter().zip(&pseudo) {
        assert!(english.is_some() && pseudo.is_some());
        assert_ne!(english, pseudo);
    }
}
