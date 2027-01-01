//! Looks from colors: the command on a picture, the dot that is dragged on it, one color alone, and the wallpaper.

use crate::making::color::distance;
use crate::making::theme::{Theme, is_same, plain, side_of, with_style};
use crate::pages::begun::begun;
use crate::sdk::test::{File, Look, Page, Pixels, Window};
use serde_json::{Value as Json, json};

const BOAT: &str = "C:\\Pictures\\boat-at-sea.png";
const HILL: &str = "C:\\Pictures\\hill.jpg";

fn round() -> Theme {
    with_style(&plain(""), [("corners", Some(json!("round")))])
}

/// The pixels of a picture that is red on its left half and blue on its right one.
fn halves(width: u32, height: u32) -> Vec<u8> {
    let part = |x: u32| {
        if x * 2 < width {
            [200, 40, 30, 255]
        } else {
            [30, 90, 200, 255]
        }
    };
    (0..height).flat_map(|_| (0..width).flat_map(part)).collect()
}

/// Glint, and the page of a picture that somebody has chosen the command for. There is a second one beside it.
fn begins(pixels: Pixels) -> (Window, Page) {
    let window = Window::new(crate::plugin(), Look::of(round()), json!({}));
    for path in [BOAT, HILL] {
        let mut files = window.around.files.borrow_mut();
        files.add(path, File::picture(640, 480, pixels));
    }
    let page = window.begin("picture", &[BOAT]);
    (window, page)
}

fn chosen() -> (Window, Page) {
    let (window, page) = begins(halves);
    page.checks(page.number);
    (window, page)
}

/// How far the accent on this side is from a color.
fn far_from(color: &str, theme: &Theme, is_dark: bool) -> f64 {
    let accent = side_of(theme, is_dark).get("accent").and_then(Json::as_str);
    distance(color, accent.unwrap_or("#000000"))
}

#[test]
fn a_picture_is_a_theme_at_once_which_can_be_taken_back() {
    let (window, page) = chosen();
    assert_eq!(page.title(), "boat-at-sea.png");
    let theme = window.theme();
    assert_eq!(theme["name"], "Boat at sea");
    assert!(!side_of(&theme, false).is_empty() && !side_of(&theme, true).is_empty());
    page.press("Undo");
    assert!(is_same(&window.theme(), &round()));
    page.press("Redo");
    assert!(is_same(&window.theme(), &theme));
    page.press("Back");
    assert_eq!(page.open_tab(), "Begin");
}

#[test]
fn the_window_has_the_color_that_the_dot_is_dragged_to_and_all_of_it_is_one_step() {
    let (window, page) = chosen();
    let (theme, is_dark) = (window.theme(), window.is_dark());
    page.move_to(0, 0.2, 0.5);
    let in_red = window.theme();
    for across in [0.4, 0.6, 0.8] {
        page.move_to(0, across, 0.5);
    }
    let in_blue = window.theme();
    let blue = "#1e5ac8";
    assert!(far_from(blue, &in_blue, is_dark) < far_from(blue, &in_red, is_dark));
    page.press("Undo");
    assert!(is_same(&window.theme(), &theme));
    assert_eq!(page.list("colors").ticked(), [0]);
}

#[test]
fn the_small_windows_have_the_color_under_the_dot_once_the_hand_rests() {
    let (window, page) = chosen();
    let seen = page.pictures();
    page.move_to(0, 0.8, 0.5);
    window.pass(299.0);
    let before = page.list("ways").tiles();
    window.pass(1.0);
    assert_ne!(page.list("ways").tiles(), before);
    // The picture itself is as it was.
    assert_eq!(page.pictures()[..64], seen[..64]);
}

#[test]
fn another_color_has_the_reading_that_was_chosen_and_undo_brings_back_both() {
    let (window, page) = chosen();
    let bold = page.list("ways").number("Vivid");
    page.list("ways").tick(bold);
    let theme = window.theme();
    page.list("colors").tick(2);
    assert!(!is_same(&window.theme(), &theme));
    assert_eq!(page.list("ways").ticked(), [bold]);
    page.press("Undo");
    assert!(is_same(&window.theme(), &theme));
    assert_eq!(page.list("colors").ticked(), [0]);
    assert_eq!(page.list("ways").ticked(), [bold]);
}

#[test]
fn a_picture_that_is_dropped_on_the_studio_takes_the_place_of_the_one_before() {
    let (window, page) = chosen();
    page.drop(&[HILL]);
    assert_eq!(page.title(), "hill.jpg");
    assert_eq!(window.theme()["name"], "Hill");
    page.press("Back");
    page.press("Undo");
    assert_eq!(window.theme()["name"], "Boat at sea");
    page.drop(&[HILL]);
    assert_eq!(window.theme()["name"], "Hill");
}

#[test]
fn a_picture_that_is_seen_through_says_so() {
    let (_, page) = begins(|width, height| (0..width * height * 4).map(|_| 0).collect());
    assert_eq!(page.failed(page.number), "There are no colors in it");
}

#[test]
fn one_color_is_a_theme_once_it_is_chosen_and_the_wallpapers_are_one_at_once() {
    let look = Look {
        wallpaper: vec!["#264653", "#e76f51"],
        ..Look::of(round())
    };
    let (window, page) = begun(look, None);
    page.press("One color");
    assert!(is_same(&window.theme(), &round()));
    page.fill("color", "#2e7d32");
    let theme = window.theme();
    assert!(far_from("#2e7d32", &theme, false) < far_from("#c81e1e", &theme, false));
    page.press("Back");
    let green = window.theme();
    page.press("The wallpaper");
    assert!(!is_same(&window.theme(), &green));
    // It gets a name of its own once it is saved: the wallpaper of tomorrow is another one.
    assert_eq!(window.theme()["name"], "");
}

#[test]
fn without_a_wallpaper_the_page_of_its_colors_does_not_open() {
    let (window, page) = begun(Look::of(round()), None);
    assert_eq!(page.fails("The wallpaper"), "There is no picture behind your windows");
    assert_eq!(page.open_tab(), "Begin");
    assert!(is_same(&window.theme(), &round()));
}
