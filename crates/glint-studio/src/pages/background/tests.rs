//! The tab "Background": that a drawing goes on and can be taken back, that its sliders are found again, and that the
//! parts of the window from close by are drawn as the script draws them.

use super::near::{as_svg, look_at};
use super::near_files::{files_corner, files_near, icons_near};
use super::near_title::{address_near, title_corner, title_near};
use super::near_toolbar::{toolbar_corner, toolbar_near};
use super::near_window::window_near;
use super::small::bare;
use super::words::words_in;
use crate::making::drawn::maker::Use;
use crate::making::poster::look::Look as Drawn;
use crate::making::poster::tests::{compare, print_of, theme_in};
use crate::making::seen::seen_of;
use crate::making::theme::{drawings_of, is_same, plain, style_of, with_style};
use crate::pages::begun::begun;
use crate::pages::studio::Tab;
use crate::sdk::now::{App, set_app};
use crate::sdk::test::{Look, Page, Window};
use serde_json::{Value as Json, json};

const GOLD: &str = include_str!("../../making/gold/near_windows.txt");

#[test]
fn the_window_from_close_by_is_the_one_of_the_script() {
    compare(GOLD, |_, asked| {
        let (theme, is_dark) = theme_in(asked);
        set_app(App {
            is_right_to_left: asked[2] == true,
            ..App::default()
        });
        let seen = seen_of(theme, is_dark);
        let drawn = |draws: fn(&Drawn) -> String| {
            let look = look_at(theme, &seen);
            print_of(&as_svg(&look, &draws(&look)))
        };
        let look = look_at(theme, &seen);
        json!({
            "files": drawn(files_near),
            "icons": drawn(icons_near),
            "toolbar": drawn(toolbar_near),
            "title": drawn(title_near),
            "address": drawn(address_near),
            "window": drawn(window_near),
            "corners": [files_corner(&look), toolbar_corner(&look), title_corner(&look)],
            "words": print_of(&words_in(theme, &seen)),
        })
    });
    set_app(App::default());
}

/// The studio with the second drawing for the window on it, and the tab behind the page of that drawing.
struct WithDrawing {
    window: Window,
    page: Page,
    title: String,
    drawing: Json,
}

fn with_drawing() -> WithDrawing {
    let (window, page) = begun(Look::default(), Some(Tab::Background));
    page.list_of("makers-scene").tick(1);
    let (title, drawing) = (page.title(), window.at("/style/drawings/scene"));
    page.press("Back");
    WithDrawing {
        window,
        page,
        title,
        drawing,
    }
}

#[test]
fn a_drawing_goes_on_where_it_is_for_and_can_be_taken_back() {
    let (window, page) = begun(Look::default(), Some(Tab::Background));
    for (label, what) in [("Window", "scene"), ("Pattern", "pattern"), ("Header", "head")] {
        page.tab(label);
        let (before, list) = (window.theme(), format!("makers-{what}"));
        page.list_of(&list).tick(0);
        let drawing = window.at(&format!("/style/drawings/{what}"));
        assert!(drawing.as_str().is_some_and(|svg| svg.starts_with("<svg")), "{label}");
        page.press("Back");
        assert_eq!(page.list_of(&list).ticked(), [0], "{label}");
        page.press("Undo");
        assert!(is_same(&window.theme(), &before), "{label}");
    }
}

#[test]
fn a_drawing_that_was_taken_back_is_not_ticked_any_more_and_no_other_press_puts_it_on_again() {
    let (window, page) = begun(Look::default(), Some(Tab::Background));
    page.list_of("makers-scene").tick(1);
    page.press("Undo");
    page.press("Back");
    assert_eq!(page.list_of("makers-scene").ticked(), [0; 0]);
    page.press("Show all");
    assert_eq!(window.at("/style/drawings"), Json::Null);
}

#[test]
fn the_sliders_of_a_drawing_are_there_again_for_as_long_as_it_is_on() {
    let WithDrawing {
        window,
        page,
        title,
        drawing,
    } = with_drawing();
    page.press("Adjust the drawing");
    assert_eq!(page.title(), title);
    page.press("Back");
    window.wear(&with_style(&window.theme(), [("corners", Some(json!("round")))]), None);
    assert!(page.has("Adjust the drawing"));
    let other = [
        ("scene", Some(json!("own"))),
        ("drawings", Some(json!({ "scene": "<svg/>" }))),
    ];
    window.wear(&with_style(&plain(""), other), None);
    assert!(!page.has("Adjust the drawing"));
    page.press("Undo");
    assert_eq!(window.at("/style/drawings/scene"), drawing);
    assert!(page.has("Adjust the drawing"));
}

#[test]
fn a_tile_shows_what_is_behind_the_window_or_behind_the_name_where_it_is_for_that() {
    let drawings = json!({ "header": "<svg/>", "scene": "<svg/>", "head": "<svg/>", "head-dark": "<svg/>" });
    let theme = with_style(
        &plain(""),
        [("headCover", Some(json!("scene"))), ("drawings", Some(drawings))],
    );
    let scene = bare(&theme, Use::Scene);
    assert_eq!(style_of(&scene)["headCover"], "none");
    assert_eq!(
        json!(drawings_of(&scene)),
        json!({ "header": "<svg/>", "scene": "<svg/>" })
    );
    assert_eq!(drawings_of(&bare(&theme, Use::Head))["head"], "<svg/>");
}

#[test]
fn there_are_more_kinds_of_drawings_than_are_seen_at_first() {
    let (_window, page) = begun(Look::default(), Some(Tab::Background));
    let count = || page.list_of("makers-scene").tiles().len();
    let few = count();
    page.press("Show all");
    assert!(count() > few);
    page.press("Show fewer");
    assert_eq!(count(), few);
}
