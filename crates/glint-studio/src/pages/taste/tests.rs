//! "This or that?" as somebody uses it: the look that is taken is on the window, and the taste is known the next time.

use crate::making::taste::Taste;
use crate::making::theme::{Theme, is_same, plain, with_colors};
use crate::pages::begun::{begun, called};
use crate::sdk::test::Look;
use serde_json::{Value as Json, json};

fn red() -> Theme {
    called(
        "Red",
        &with_colors(&plain(""), false, [("accent", Some("#c81e1e".into()))]),
    )
}

#[test]
fn the_window_has_the_look_that_is_taken_and_in_the_end_one_that_is_made_for_the_taste() {
    let (window, page) = begun(Look::of(red()), None);
    page.press("This or that?");
    let two = page.list("two").titles();
    page.list("two").tick(1);
    assert_eq!(window.theme()["name"], two[1].as_str());
    assert!(!page.list("two").titles().iter().any(|title| two.contains(title)));
    for _ in 1..7 {
        page.list("two").tick(0);
    }
    page.press("Neither of them");
    let best = page.list("best").titles();
    assert_eq!(best.len(), 6);
    assert_eq!(page.list("best").ticked(), [0]);
    assert_eq!(window.theme()["name"], best[0].as_str());
    page.press("Back");
    // Seven were taken. The best can be the last of them, which is on already and no step of its own.
    for _ in 0..8 {
        if !is_same(&window.theme(), &red()) {
            page.press("Undo");
        }
    }
    assert!(is_same(&window.theme(), &red()));
}

#[test]
fn the_taste_is_known_the_next_time_until_it_is_to_be_forgotten() {
    let (window, page) = begun(Look::of(red()), None);
    page.press("This or that?");
    for _ in 0..3 {
        page.list("two").tick(0);
    }
    page.press("That's enough");
    page.close();
    let theme = window.theme();
    let again = window.place("studio");
    again.press("This or that?");
    assert_eq!(again.list("best").tiles().len(), 6);
    assert!(is_same(&window.theme(), &theme));
    again.press("Forget my taste");
    assert_eq!(again.list("two").tiles().len(), 2);
    assert_eq!(window.kept("taste"), Json::Null);
}

#[test]
fn a_taste_that_was_kept_is_the_same_one_and_what_is_no_taste_is_none() {
    let kept = json!({ "likes": { "calm": 0.25, "accent": -1 }, "asked": { "calm": 2 }, "answers": 3 });
    let taste = Taste::of_json(&kept);
    assert_eq!(taste.answers, 3);
    assert_eq!(taste.to_json(), kept);
    for other in [Json::Null, json!([]), json!({ "likes": 4, "answers": -1 })] {
        assert_eq!(Taste::of_json(&other), Taste::default());
    }
}
