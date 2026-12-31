//! The tab "Effects": what a press and a drag make of the look, how it is taken off and taken back, and that nothing is
//! lost that was changed elsewhere meanwhile.

use crate::making::theme::{Theme, is_same, plain, with_colors, with_style};
use crate::pages::begun::begun;
use crate::pages::studio::Tab;
use crate::sdk::test::{Look, Page, Window};
use serde_json::json;

fn red() -> Theme {
    with_colors(&plain(""), false, [("accent", Some("#c81e1e".into()))])
}

/// The page with "At dusk" on it, and "Cooler" from the next group.
fn with_two() -> (Window, Page, Theme) {
    let (window, page) = begun(Look::of(red()), Some(Tab::Effects));
    page.list("effects").tick(0);
    let first = window.theme();
    page.tab("Mood");
    page.list("effects").tick(1);
    (window, page, first)
}

/// How much there is of each of these two effects, where its slider is there.
fn strengths(page: &Page) -> [Option<f64>; 2] {
    ["at-dusk", "cooler"].map(|id| page.asks(id).then(|| page.held(id).as_f64()).flatten())
}

#[test]
fn effects_go_on_one_after_another_and_each_can_be_taken_off() {
    let (window, page, first) = with_two();
    let both = window.theme();
    assert!(!is_same(&first, &red()) && !is_same(&both, &first));
    assert_eq!(strengths(&page), [Some(100.0), Some(100.0)]);
    assert_eq!(page.list("effects").ticked(), [1]);
    page.list("effects").untick(1);
    assert!(is_same(&window.theme(), &first));
    page.press("Undo");
    assert!(is_same(&window.theme(), &both));
    page.press("At dusk");
    assert_eq!(strengths(&page), [None, Some(100.0)]);
    page.press("Undo");
    page.press("Take all off");
    assert!(is_same(&window.theme(), &red()));
}

#[test]
fn a_slider_says_how_much_of_an_effect_there_is_down_to_none() {
    let (window, page, first) = with_two();
    page.fill("cooler", 40);
    assert!(!is_same(&window.theme(), &first));
    page.fill("cooler", 0);
    assert!(is_same(&window.theme(), &first));
    page.press("Undo");
    assert_eq!(strengths(&page), [Some(100.0), Some(100.0)]);
}

#[test]
fn what_is_kept_is_the_look_that_the_next_effects_are_put_on() {
    let (window, page, _) = with_two();
    let kept = window.theme();
    page.press("Keep it like this");
    assert_eq!(page.list("effects").ticked(), [0; 0]);
    page.list("effects").tick(1);
    page.press("Cooler");
    assert!(is_same(&window.theme(), &kept));
}

#[test]
fn what_is_changed_elsewhere_stays_when_effects_change_after_it() {
    let (window, page, _) = with_two();
    window.wear(&with_style(&window.theme(), [("corners", Some(json!("round")))]), None);
    assert_eq!(page.list("effects").ticked(), [0; 0]);
    page.list("effects").tick(1);
    page.press("Cooler");
    assert_eq!(window.at("/style/corners"), "round");
}
