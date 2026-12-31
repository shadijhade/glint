//! What the page for something that was copied makes of the look.

use crate::making::theme::{Theme, is_same, plain, with_colors, with_style};
use crate::pages::begun::{begun, called};
use crate::sdk::test::{Look, Page, Window};
use serde_json::json;

fn round() -> Theme {
    with_style(&plain(""), [("corners", Some(json!("round")))])
}

fn harbor() -> Theme {
    let mut theme = called(
        "Harbor",
        &with_colors(&plain(""), true, [("accent", Some("#f2a65a".into()))]),
    );
    theme.insert("mode".into(), json!("dark"));
    theme
}

fn text_of(theme: &Theme) -> String {
    json!(theme).to_string()
}

fn opened() -> (Window, Page) {
    begun(Look::of(round()), None)
}

#[test]
fn the_window_has_the_colors_or_the_theme_that_is_pasted_and_undo_takes_it_off() {
    let (window, page) = opened();
    page.press("Something copied");
    page.fill("text", "264653-2a9d8f-e9c46a");
    assert_eq!(window.theme()["name"], "");
    assert_eq!(page.list("colors").tiles().len(), 4);
    page.press("Undo");
    assert!(is_same(&window.theme(), &round()));
    page.fill("text", text_of(&harbor()));
    assert_eq!(window.theme()["name"], "Harbor");
    assert!(window.is_dark());
    assert_eq!(page.list("found").tiles().len(), 2);
    let theme = window.theme();
    page.fill("text", "good morning");
    assert_eq!(page.texts(), ["There is no theme and no color in it"]);
    assert!(is_same(&window.theme(), &theme));
}

#[test]
fn the_file_of_a_theme_is_picked_or_dropped_and_one_without_a_theme_says_so() {
    let (window, page) = opened();
    let [theme, notes] = ["C:\\Harbor.json", "C:\\notes.json"];
    {
        let mut files = window.around.files.borrow_mut();
        files.add(theme, text_of(&harbor()));
        files.add(notes, "{ \"notes\": [] }");
    }
    window.around.picks.borrow_mut().push_back(Some(theme.to_owned()));
    page.press("Something copied");
    page.press("Open a file…");
    assert_eq!(window.theme()["name"], "Harbor");
    page.press("Undo");
    page.press("Back");
    assert_eq!(page.failed(page.drops(&[notes])), "There is no theme in it");
    assert!(is_same(&window.theme(), &round()));
    page.drop(&[theme]);
    assert_eq!(page.title(), "Harbor.json");
    assert_eq!(window.theme()["name"], "Harbor");
}

#[test]
fn what_is_typed_is_one_step_as_long_as_it_goes_on() {
    let (window, page) = opened();
    page.press("Something copied");
    for text in ["#264653", "#264653 #2a9d8f", "#264653 #2a9d8f #e9c46a"] {
        page.fill("text", text);
    }
    assert!(!is_same(&window.theme(), &round()));
    page.press("Undo");
    assert!(is_same(&window.theme(), &round()));
}
