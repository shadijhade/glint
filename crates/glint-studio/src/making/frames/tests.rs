//! Tests of the ready frames.

use super::*;
use crate::making::agent::drawing::checked;
use crate::making::theme::{is_same, plain};
use glint_model::style::{Drawing, Style};
use serde_json::json;
use std::collections::BTreeSet;

/// The style of a theme as Glint reads it.
fn read(theme: &Theme) -> Style {
    serde_json::from_value(Json::Object(style_of(theme).clone())).expect("a style")
}

#[test]
fn every_frame_is_a_drawing_that_glint_reads_with_a_middle() {
    let mut names = BTreeSet::new();
    for ready in &FRAMES {
        assert!(names.insert(ready.id) && names.insert(ready.label), "{}", ready.id);
        for part in PARTS {
            let Some(svg) = ready.drawing(part) else {
                assert!(part.is_low() && ready.small.is_none());
                continue;
            };
            let checked = checked(&svg);
            assert_eq!(checked.wrong, [""; 0], "{} {part:?}", ready.id);
            assert_eq!(checked.notes, [""; 0], "{} {part:?}", ready.id);
            let slice = Drawing::read(&svg).expect("a drawing").slice().expect("a middle");
            assert_eq!(
                (slice.start, slice.top),
                (slice.end, slice.bottom),
                "all corners are alike"
            );
            assert_eq!(slice.tiles, svg.contains("data-repeat"));
            let most = if part.is_low() { 12.0 } else { 28.0 };
            let side = if part.is_low() {
                ready.small.unwrap()
            } else {
                ready.large
            };
            assert!(
                side.begins <= most && (side.side - 2.0 * side.begins) % side.along.map_or(1.0, |one| one.1) == 0.0
            );
        }
    }
    assert!(ready_for(Part::Sheet).count() > ready_for(Part::Bar).count());
    assert!(ready_for(Part::Bar).count() >= 12);
}

#[test]
fn what_is_selected_has_a_ground_under_its_frame() {
    for ready in ready_for(Part::Selected) {
        let svg = ready.drawing(Part::Selected).expect("a drawing");
        assert!(svg.contains("fill-opacity='0.16'"), "{}", ready.id);
        assert_ne!(ready.drawing(Part::Bar), Some(svg));
    }
}

#[test]
fn a_frame_is_put_on_with_what_shows_it_and_taken_away_with_all_that() {
    let theme = plain("Mine");
    for part in PARTS {
        for ready in ready_for(part) {
            let made = ready.on(&theme, part, part.drawing());
            assert_eq!(ready_in(&made, part, part.drawing()), Some(ready));
            // Glint writes a drawing in a way of its own.
            let style = json!(read(&made));
            let mut again = made.clone();
            again.insert("style".to_owned(), style);
            assert_eq!(ready_in(&again, part, part.drawing()), Some(ready));
            if let Some(key) = part.corners() {
                assert_eq!(style_of(&made).get(key), Some(&json!(ready.corners)));
            }
            let back = without(&made, part, part.drawing());
            assert_eq!(drawings_of(&back).len(), 0);
            assert!(part.corners().is_none_or(|key| !style_of(&back).contains_key(key)));
        }
    }
    let ready = &FRAMES[0];
    let selected = ready.on(&theme, Part::Selected, "frame-selected");
    assert_eq!(style_of(&selected).get("marks"), Some(&json!("frame")));
    assert!(is_same(&without(&selected, Part::Selected, "frame-selected"), &theme));
}

#[test]
fn corners_that_were_changed_since_stay() {
    let made = FRAMES[0].on(&plain("Mine"), Part::Sheet, "frame-sheet");
    let round = with_style(&made, [("cornerSheet", Some(json!("round")))]);
    let back = without(&round, Part::Sheet, "frame-sheet");
    assert_eq!(style_of(&back).get("cornerSheet"), Some(&json!("round")));
}
