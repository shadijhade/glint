//! The tab "Begin": what a press on it makes of the look, and that the rest of the look stays where only a part is asked
//! for.

use crate::making::theme::{Theme, is_same, plain, with_colors, with_style};
use crate::pages::begun::{begun, called};
use crate::sdk::test::Look;
use serde_json::json;

fn red() -> Theme {
    let red = with_colors(&plain(""), false, [("accent", Some("#c81e1e".into()))]);
    called("Red", &with_style(&red, [("corners", Some(json!("round")))]))
}

#[test]
fn a_surprise_is_another_whole_look_on_the_same_side_and_can_be_taken_back() {
    let look = Look {
        is_dark: true,
        ..Look::of(red())
    };
    let (window, page) = begun(look, None);
    page.press("Surprise me");
    assert!(!is_same(&window.theme(), &red()));
    assert_ne!(window.theme()["name"], "Red");
    assert!(window.is_dark());
    page.press("Undo");
    assert!(is_same(&window.theme(), &red()));
}

#[test]
fn where_only_a_part_is_to_be_another_one_the_rest_stays() {
    let (window, page) = begun(Look::of(red()), None);
    page.press("Other colors");
    assert_ne!(window.at("/style/light/accent"), "#c81e1e");
    assert_eq!(window.at("/style/corners"), "round");
    page.press("Undo");
    page.press("Other shapes and letters");
    assert_eq!(window.at("/style/light/accent"), "#c81e1e");
    assert_ne!(window.at("/style/corners"), "round");
}

#[test]
fn a_right_click_takes_one_part_of_an_idea_and_the_rest_stays() {
    let (window, page) = begun(Look::of(red()), None);
    let ideas = || page.list("ideas");
    let has_colors = || ideas().menu(0).contains(&"Only its colors".to_owned());
    assert!(has_colors());
    ideas().choose("Only its colors", 0);
    assert_ne!(window.at("/style/light/accent"), "#c81e1e");
    assert_eq!(window.at("/style/corners"), "round");
    assert!(!has_colors(), "it has them now");
    ideas().choose("Only its shapes", 0);
    page.press("Undo");
    page.press("Undo");
    assert!(is_same(&window.theme(), &red()));
}

#[test]
fn a_press_puts_an_idea_on_and_there_are_more_that_are_like_it() {
    let (window, page) = begun(Look::of(red()), None);
    let before = page.titles();
    page.list("ideas").tick(1);
    assert_eq!(window.theme()["name"], before[1].as_str());
    assert_eq!(page.list("ideas").ticked(), [1]);
    let idea = window.theme();
    page.press("More like this");
    assert!(is_same(&window.theme(), &idea));
    assert_eq!(page.titles().len(), before.len());
    page.list("ideas").tick(0);
    assert!(!is_same(&window.theme(), &idea));
    page.press("Six others");
    assert_ne!(page.titles(), before);
}

#[test]
fn a_theme_that_is_there_is_found_by_a_word_and_put_on() {
    let mut tide = called(
        "Tide",
        &with_colors(&plain(""), false, [("window", Some("#cfe6f0".into()))]),
    );
    tide.insert("author".into(), json!("Mara"));
    tide.insert("tags".into(), json!(["sea"]));
    let mut harbor = called(
        "Harbor",
        &with_colors(&plain(""), true, [("window", Some("#101820".into()))]),
    );
    harbor.insert("author".into(), json!("Élan"));
    harbor.insert("mode".into(), json!("dark"));
    let look = Look {
        saved: vec![red()],
        shared: vec![tide, harbor],
        ..Look::default()
    };
    let (window, page) = begun(look, None);
    page.press("A theme");
    assert_eq!(page.texts(), ["### Yours", "### From others"]);
    page.fill("Find a theme", "elan har");
    assert_eq!(page.texts(), ["### From others"]);
    page.list("shared").tick(0);
    assert_eq!(window.theme()["name"], "Harbor");
    assert!(window.is_dark());
    page.fill("Find a theme", "nothing like it");
    assert_eq!(page.texts(), ["Nothing matches that"]);
    page.press("Back");
    assert_eq!(page.open_tab(), "Begin");
}

#[test]
fn ideas_for_words_that_name_known_colors_are_in_those() {
    let (window, page) = begun(Look::default(), None);
    page.fill("A word or a mood", "gruvbox");
    page.list("ideas").tick(0);
    let famous = crate::making::famous::famous_in("gruvbox").expect("everybody knows that one");
    let worn = crate::making::famous::in_famous(&window.theme(), famous);
    assert!(is_same(&window.theme(), &worn));
}
