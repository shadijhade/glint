//! The page of the coats of arms: a name has its windows as soon as it is typed, a press puts one on, and "Undo" takes
//! it back.

use crate::making::arms::{arms_of, theme_of};
use crate::making::theme::{is_same, plain};
use crate::pages::begun::begun;
use crate::sdk::test::{Look, Page, Window};
use std::collections::HashSet;

/// The studio, opened at this page.
fn opened() -> (Window, Page) {
    let (window, page) = begun(Look::default(), None);
    page.press("A coat of arms");
    (window, page)
}

#[test]
fn a_name_has_its_windows_as_soon_as_it_is_typed_a_press_puts_one_on_and_undo_takes_it_back() {
    let (window, page) = opened();
    page.fill("A name", " Zoë ");
    assert!(is_same(&window.theme(), &plain("")));
    page.list("houses").tick(2);
    assert!(is_same(&window.theme(), &theme_of(&arms_of("zoe", 2), "")));
    assert_eq!(window.theme()["name"], "House of Zoë");
    assert_eq!(page.list("houses").ticked(), [2]);
    page.press("Undo");
    assert!(is_same(&window.theme(), &plain("")));
}

#[test]
fn there_are_six_at_once_before_a_name_is_typed_and_always_six_others() {
    let (_, page) = opened();
    let titles = || page.list("houses").titles();
    assert_eq!(titles().len(), 6);
    page.fill("A name", "Zoë");
    let first = titles();
    page.press("Six others");
    let all: HashSet<String> = first.iter().cloned().chain(titles()).collect();
    assert_eq!(all.len(), 12);
    page.fill("A name", "zoe");
    assert_eq!(titles(), first);
}
