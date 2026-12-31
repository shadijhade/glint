//! The page of an hour: the window has the one that the sun is dragged to, and "Undo" brings back the moment and the
//! place with the look.

use super::*;
use crate::making::theme::{plain, with_style};
use crate::pages::begun::begun;
use crate::sdk::now::{App, set_app};
use crate::sdk::test::Look;
use serde_json::json;

#[test]
fn the_window_has_the_hour_that_the_sun_is_dragged_to_and_all_of_it_is_one_step() {
    let round = with_style(&plain(""), [("corners", Some(json!("round")))]);
    let (window, page) = begun(Look::of(round), None);
    page.press("An hour of the day");
    page.fill("month", 7);
    let before = window.theme();
    let said = page.texts();
    for across in [0.3, 0.7, 13.0 / 24.0] {
        page.move_to(0, across, 0.5);
    }
    assert!(!window.is_dark());
    assert_eq!(window.theme()["name"], name_of(Moment { hour: 13.0, month: 6 }));
    assert!(page.texts()[0].contains(&format_minute_of_day(13 * 60)));
    page.move_to(0, 1.0 / 48.0, 0.5);
    assert!(window.is_dark());
    page.press("Undo");
    assert!(is_same(&window.theme(), &before));
    assert_eq!(page.texts(), said);
}

#[test]
fn another_place_and_an_hour_that_is_offered_are_steps_of_their_own() {
    let (window, page) = begun(Look::default(), None);
    page.press("An hour of the day");
    // At night it can be this hour's look already, and its tile is ticked.
    page.move_to(0, 13.0 / 24.0, 0.5);
    let theme = window.theme();
    page.press("Another place");
    let elsewhere = window.theme();
    let said = page.texts();
    page.list("best").tick(5);
    assert!(page.texts()[0].contains(&format_minute_of_day(23 * 60 + 30)));
    page.press("Undo");
    assert!(is_same(&window.theme(), &elsewhere));
    assert_eq!(page.texts(), said);
    page.press("Undo");
    assert!(is_same(&window.theme(), &theme));
}

#[test]
fn a_day_goes_by_until_it_is_stopped() {
    let (window, page) = begun(Look::default(), None);
    page.press("An hour of the day");
    page.move_to(0, 0.25, 0.5);
    let before = page.texts();
    let day = page.starts("Play the day");
    window.pass(3_000.0);
    let hour = page.texts();
    assert_ne!(hour, before);
    window.glint.tell("cancel", json!({ "id": day }));
    window.pass(3_000.0);
    assert_eq!(page.texts(), hour);
}

#[test]
fn a_year_of_the_south_is_the_other_way_round() {
    assert_eq!(turned(1), 1);
    for (region, month) in [("en-AU", 7), ("pt-BR", 7), ("de-DE", 1), ("nb", 1)] {
        set_app(App {
            region: region.into(),
            ..App::default()
        });
        assert_eq!(turned(1), month, "{region}");
    }
    set_app(App::default());
}
