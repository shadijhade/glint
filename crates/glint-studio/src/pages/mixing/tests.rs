//! Mixing: what the slider and the ticks make of two looks, how it is taken back, and that nothing is lost that was
//! changed elsewhere meanwhile.

use crate::making::theme::{Part, Theme, differs, is_same, plain, with_colors, with_style};
use crate::pages::begun::{begun, called};
use crate::pages::studio::Tab;
use crate::sdk::test::{Look, Page, Window};
use serde_json::json;

/// A look with one color, a scene and corners.
fn look(color: (&str, &str), style: &[(&str, &str)]) -> Theme {
    let (key, color) = color;
    let theme = with_colors(&plain(""), false, [(key, Some(color.to_owned()))]);
    with_style(&theme, style.iter().map(|(key, value)| (*key, Some(json!(value)))))
}

fn red() -> Theme {
    look(("accent", "#c81e1e"), &[("corners", "round"), ("scene", "dunes")])
}

fn sea() -> Theme {
    called("Sea", &look(("window", "#cfe6f0"), &[("scene", "sea")]))
}

fn wood() -> Theme {
    called("Wood", &look(("window", "#d8e8c8"), &[("scene", "forest")]))
}

/// The page with "Sea" as the second look.
fn with_sea() -> (Window, Page) {
    let look = Look {
        saved: vec![sea(), wood()],
        ..Look::of(red())
    };
    let (window, page) = begun(look, Some(Tab::Garden));
    page.press("Mix with another look");
    page.tab("Yours");
    page.list_of("second own").tick(0);
    (window, page)
}

#[test]
fn the_colors_go_from_the_one_look_to_the_other() {
    let (window, page) = with_sea();
    assert_eq!(differs(&red(), &window.theme()), [Part::Colors]);
    page.fill("Colors", 100);
    assert!(!differs(&sea(), &window.theme()).contains(&Part::Colors));
    assert_eq!(window.at("/style/scene"), "dunes");
    page.fill("Colors", 0);
    assert!(is_same(&window.theme(), &red()));
}

#[test]
fn each_other_part_comes_from_the_one_look_or_the_other() {
    let (window, page) = with_sea();
    page.fill("Colors", 0);
    let at = page.list("parts").number("Background");
    page.list("parts").tick(at);
    assert_eq!(differs(&red(), &window.theme()), [Part::Background]);
    assert_eq!(window.at("/style/scene"), "sea");
    page.press("Undo");
    assert_eq!(page.list("parts").ticked(), [0; 0]);
    assert_eq!(window.at("/style/scene"), "dunes");
}

#[test]
fn each_of_the_two_looks_can_be_had_as_a_whole() {
    let (window, page) = with_sea();
    page.list("both").tick(1);
    assert!(is_same(&window.theme(), &sea()));
    page.list("both").tick(0);
    assert!(is_same(&window.theme(), &red()));
}

#[test]
fn another_second_look_is_mixed_into_the_same_first_one() {
    let (window, page) = with_sea();
    page.press("Mix with another look");
    page.list_of("second own").tick(1);
    assert_eq!(page.list("both").titles(), ["This one", "Wood"]);
    page.fill("Colors", 0);
    assert!(is_same(&window.theme(), &red()));
}

#[test]
fn what_is_changed_elsewhere_is_a_part_of_the_first_look_from_then_on() {
    let (window, page) = with_sea();
    window.wear(&with_style(&window.theme(), [("corners", Some(json!("square")))]), None);
    page.fill("Colors", 30);
    assert_eq!(window.at("/style/corners"), "square");
}
