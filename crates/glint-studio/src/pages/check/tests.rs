//! What is hard to read in a look is shown for the sides that it is made for, and one press mends it, which can be taken
//! back. Where all of it can be read, that is all there is to say.

use crate::making::check::faults;
use crate::making::seen::seen_of;
use crate::making::theme::{Theme, plain, with_colors, with_style};
use crate::pages::begun::begun;
use crate::pages::studio::Tab;
use crate::sdk::test::{Look, Page};
use glint_model::format::format_minute_of_day;
use serde_json::json;

const GOOD: &str = "Everything is easy to read";

/// A light look with these colors.
fn light(name: &str, colors: &[(&str, &str)]) -> Theme {
    let colors = colors.iter().map(|(key, color)| (*key, Some((*color).to_owned())));
    with_colors(&plain(name), false, colors)
}

/// Gray words on white, and folders that are nearly white.
fn fog() -> Theme {
    light(
        "Fog",
        &[("sheet", "#ffffff"), ("text", "#a0a0a0"), ("folder", "#f6f2ea")],
    )
}

/// The button that says how many things are hard to read.
fn warning(page: &Page) -> Option<String> {
    let mut buttons = page.buttons().into_iter();
    buttons.find(|label| label.contains("hard to read"))
}

fn count(page: &Page, kind: &str) -> usize {
    page.blocks().iter().filter(|block| !block[kind].is_null()).count()
}

#[test]
fn what_is_hard_to_read_is_mended_with_one_press_and_as_it_was_with_another() {
    let (window, page) = begun(Look::of(fog()), Some(Tab::Finish));
    page.press(&warning(&page).unwrap());
    assert_eq!(page.title(), "How well it reads");
    assert!(!page.says(GOOD));
    page.press("Make it readable");
    assert_eq!(faults(&seen_of(&window.theme(), false), "sheet"), []);
    assert!(page.says(GOOD));
    assert_eq!(count(&page, "compare"), 1);
    page.press("Undo");
    assert_eq!(window.at("/style/light/text"), "#a0a0a0");
    assert!(page.has("Make it readable"));
}

#[test]
fn what_is_hard_to_read_at_one_time_of_the_day_or_in_one_place_is_said_and_mended_there() {
    let theme = with_style(
        &light(
            "Day",
            &[("sheet", "#ffffff"), ("text", "#101820"), ("accent", "#0066cc")],
        ),
        [
            (
                "cycle",
                Some(json!({ "stops": [{ "hour": 6 }, { "hour": 18, "light": { "accent": "#ffee88" } }] })),
            ),
            ("moods", Some(json!({ "music": { "accent": "#ffff66" } }))),
        ],
    );
    let (window, page) = begun(Look::of(theme), Some(Tab::Finish));
    page.fill("Made for", "light");
    assert_eq!(warning(&page).as_deref(), Some("2 things are hard to read"));
    page.press(&warning(&page).expect("a door"));
    let said = page.texts().join("\n").replace('\\', "");
    let at_six = format_minute_of_day(18 * 60);
    assert!(
        said.contains(&format!("{at_six}, in the light: The accent on the files")),
        "{said}"
    );
    assert!(said.contains("Music, in the light: The accent on the files"), "{said}");
    page.press("Make it readable");
    assert!(page.says(GOOD), "{:?}", page.texts());
    assert_ne!(window.at("/style/cycle/stops/1/light/accent"), json!("#ffee88"));
    assert_ne!(window.at("/style/moods/music/accent"), json!("#ffff66"));
    assert_eq!(
        window.at("/style/light/accent"),
        json!("#0066cc"),
        "it can mostly be read"
    );
    page.press("Undo");
    assert!(page.has("Make it readable"));
}

#[test]
fn only_the_sides_that_a_theme_is_made_for_are_looked_at() {
    let (_window, page) = begun(Look::of(fog()), Some(Tab::Finish));
    page.fill("Made for", "dark");
    assert_eq!(warning(&page), None);
    assert!(page.says(GOOD));
    page.fill("Made for", "light");
    assert!(warning(&page).is_some());
}

#[test]
fn signs_that_look_alike_to_other_eyes_are_shown_for_those_eyes_alone_and_the_look_stays() {
    let theme = light(
        "Moss",
        &[("sheet", "#ffffff"), ("red", "#b06a4c"), ("green", "#8a7a4c")],
    );
    let (window, page) = begun(Look::of(theme.clone()), Some(Tab::Finish));
    page.press("Through other eyes");
    assert!(page.says("What looks alike this way"));
    page.tab("Without blue");
    assert!(page.says("The icons can still be told apart"));
    page.tab("Blurred");
    assert_eq!(count(&page, "compare"), 1);
    assert_eq!(window.theme(), theme);
}
