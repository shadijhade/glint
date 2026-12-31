//! The tab "Garden": a child is put on with a press and is the next parent, each generation can be had again, and what is
//! to stay does so.

use crate::making::theme::{Part, Theme, differs, is_same, plain, with_colors, with_style};
use crate::pages::begun::{begun, called};
use crate::pages::studio::Tab;
use crate::sdk::test::{Look, Page, Window};
use serde_json::json;

/// A look with one color and a scene.
fn look(key: &str, color: &str, scene: &str) -> Theme {
    let theme = with_colors(&plain(""), false, [(key, Some(color.to_owned()))]);
    with_style(&theme, [("scene", Some(json!(scene)))])
}

fn red() -> Theme {
    with_style(&look("accent", "#c81e1e", "dunes"), [("corners", Some(json!("round")))])
}

fn opened() -> (Window, Page) {
    begun(Look::of(red()), Some(Tab::Garden))
}

#[test]
fn a_child_that_is_put_on_gets_children_of_its_own() {
    let (window, page) = opened();
    page.list("children").tick(2);
    let child = window.theme();
    assert!(!is_same(&child, &red()));
    page.press("Breed this one");
    assert!(is_same(&window.theme(), &child));
    assert_eq!(page.list("parents").ticked(), [1]);
    page.list("children").tick(2);
    assert!(!is_same(&window.theme(), &child));
}

#[test]
fn a_generation_before_is_there_with_its_children() {
    let (window, page) = opened();
    page.list("children").tick(2);
    let child = window.theme();
    page.press("Breed this one");
    page.list("children").tick(0);
    page.list("parents").tick(0);
    assert!(is_same(&window.theme(), &red()));
    assert_eq!(page.list("parents").tiles().len(), 2);
    page.list("children").tick(2);
    assert!(is_same(&window.theme(), &child));
}

#[test]
fn one_part_of_a_child_can_be_taken_alone_and_what_comes_of_it_can_have_children() {
    let (window, page) = opened();
    let children = page.list("children").tiles();
    let only = "Only its background";
    let has = |nth: &usize| page.list("children").menu(*nth).iter().any(|entry| entry == only);
    let nth = (0..children.len()).find(has).expect("one has another background");
    page.list("children").choose(only, nth);
    assert_eq!(differs(&red(), &window.theme()), [Part::Background]);
    assert_eq!(page.list("children").tiles(), children);
    assert!(!has(&nth), "it has that now");
    page.press("Breed this one");
    assert_eq!(page.list("parents").tiles().len(), 2);
}

#[test]
fn undo_brings_back_the_children_that_there_were() {
    let (window, page) = opened();
    page.list("children").tick(2);
    let child = window.theme();
    page.press("Breed this one");
    page.list("children").tick(0);
    page.press("Undo");
    page.press("Undo");
    page.list("children").tick(2);
    assert!(is_same(&window.theme(), &child));
}

#[test]
fn what_stays_as_it_is_does_so_in_all_children() {
    let (window, page) = opened();
    page.list("locked").tick(0);
    page.list("locked").tick(1);
    for nth in 0..6 {
        page.list("children").tick(nth);
        let parts = differs(&red(), &window.theme());
        assert!(!parts.contains(&Part::Colors) && !parts.contains(&Part::Background));
    }
}

#[test]
fn a_saved_theme_is_the_second_parent() {
    let sea = called("Sea", &look("window", "#cfe6f0", "sea"));
    let look = Look {
        saved: vec![sea.clone()],
        ..Look::of(red())
    };
    let (window, page) = begun(look, Some(Tab::Garden));
    page.press("A second parent");
    page.tab("Yours");
    page.list_of("second own").tick(0);
    assert_eq!(page.open_tab(), "Garden");
    assert!(is_same(&window.theme(), &red()));
    assert_eq!(page.list("parents").tiles().len(), 2);
    page.list("parents").tick(1);
    assert!(is_same(&window.theme(), &sea));
}

#[test]
fn the_children_are_as_wild_as_the_slider_says_once_it_rests() {
    let (window, page) = opened();
    let before = page.list("children").tiles();
    page.fill("How wild they are", 5);
    window.pass(200.0);
    page.fill("How wild they are", 10);
    window.pass(299.0);
    assert_eq!(page.list("children").tiles(), before);
    window.pass(1.0);
    assert_ne!(page.list("children").tiles(), before);
}
