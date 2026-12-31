//! A look becomes a theme with all that is said of it, for the side that it is good on, and others get just that.

use crate::making::theme::{Theme, plain, with_colors};
use crate::pages::begun::{begun, called};
use crate::pages::studio::Tab;
use crate::sdk::test::{Look, Page, Window};
use serde_json::{Value as Json, json};
use std::collections::HashSet;

fn light(accent: &str, window: &str) -> Theme {
    let colors = [("accent", accent), ("window", window)];
    with_colors(
        &plain(""),
        false,
        colors.map(|(key, color)| (key, Some(color.to_owned()))),
    )
}

fn sea() -> Theme {
    light("#1f5f8a", "#e4eef4")
}

fn sand() -> Theme {
    light("#8a5a1f", "#f4ece0")
}

/// What stands below a field.
fn hint_of(page: &Page, field: &str) -> Json {
    page.field(field)["hint"].clone()
}

fn is_off(page: &Page, button: &str) -> bool {
    page.has(button) && !page.can(button)
}

/// The names of the saved themes, each with its accent.
fn saved(window: &Window) -> Vec<(String, String)> {
    let look = window.around.look.borrow();
    let text = |value: Option<&Json>| value.and_then(Json::as_str).unwrap_or_default().to_owned();
    let of = |theme: &Theme| {
        let accent = json!(theme).pointer("/style/light/accent").cloned();
        (text(theme.get("name")), text(accent.as_ref()))
    };
    look.saved.iter().map(of).collect()
}

fn names(window: &Window) -> Vec<String> {
    saved(window).into_iter().map(|(name, _)| name).collect()
}

fn pairs(all: &[(&str, &str)]) -> Vec<(String, String)> {
    let all = all.iter();
    all.map(|(name, accent)| ((*name).to_owned(), (*accent).to_owned()))
        .collect()
}

#[test]
fn a_look_is_saved_with_what_is_said_of_it_and_over_the_theme_of_its_name_after_that() {
    let (window, page) = begun(Look::of(sea()), Some(Tab::Finish));
    page.fill("Name", "Low Tide");
    page.fill("Made by", "Ada");
    page.fill("About it", "Cold water, early");
    page.press("calm");
    assert_eq!(hint_of(&page, "Name"), "It becomes a new theme of yours");
    page.press("Save");
    assert_eq!(saved(&window), pairs(&[("Low Tide", "#1f5f8a")]));
    let theme = window.around.look.borrow().saved.first().cloned().unwrap();
    assert_eq!(theme["author"], "Ada");
    assert_eq!(theme["about"], "Cold water, early");
    assert_eq!(theme["tags"], json!(["calm"]));
    assert!(page.has("Saved"));

    window.wear(&sand(), None);
    assert_eq!(hint_of(&page, "Name"), "It replaces your “Low Tide”");
    page.press("Save");
    assert_eq!(saved(&window), pairs(&[("Low Tide", "#8a5a1f")]));
    page.fill("Name", "High Tide");
    page.press("Save");
    assert_eq!(saved(&window).len(), 2);
}

#[test]
fn the_next_look_that_is_saved_leaves_the_one_before_it_as_it_is() {
    let (window, page) = begun(Look::default(), Some(Tab::Start));
    for color in ["#2e7d32", "#c62828"] {
        page.press("One color");
        page.fill("color", color);
        page.press("Back");
        page.press("Save…");
        assert_eq!(hint_of(&page, "Name"), "It becomes a new theme of yours");
        page.press("Save");
        page.tab("Begin");
    }
    let [(green, one), (red, other)] = &*saved(&window) else {
        panic!("there are two");
    };
    assert_ne!(green, red);
    assert_ne!(one, other);
}

#[test]
fn a_look_that_has_the_name_of_another_theme_can_stay_beside_it() {
    let look = Look {
        saved: ["Low Tide", "Low Tide 2"].map(|name| called(name, &sand())).to_vec(),
        ..Look::of(called("Low Tide", &sea()))
    };
    let (window, page) = begun(look, Some(Tab::Finish));
    page.press("Keep both");
    let all = [
        ("Low Tide", "#8a5a1f"),
        ("Low Tide 2", "#8a5a1f"),
        ("Low Tide 3", "#1f5f8a"),
    ];
    assert_eq!(saved(&window), pairs(&all));
    assert_eq!(page.held("Name"), "Low Tide 3");
    assert!(page.has("Saved") && !page.has("Keep both"));
}

#[test]
fn a_number_that_belongs_to_the_name_stays_in_it() {
    let look = Look {
        saved: vec![called("Route 66", &sand())],
        ..Look::of(called("Route 66", &sea()))
    };
    let (window, page) = begun(look, Some(Tab::Finish));
    page.press("Keep both");
    assert_eq!(names(&window), ["Route 66", "Route 66 2"]);
}

#[test]
fn a_saved_look_stays_the_same_theme_while_its_effect_is_changed() {
    let (window, page) = begun(Look::of(sea()), Some(Tab::Effects));
    page.list("effects").tick(0);
    page.tab("Save and share");
    page.fill("Name", "Neon Night");
    page.press("Save");
    page.tab("Effects");
    page.fill("at-dusk", 60);
    page.tab("Save and share");
    assert_eq!(page.held("Name"), "Neon Night");
    page.press("Save");
    assert_eq!(names(&window), ["Neon Night"]);
}

#[test]
fn a_name_that_the_gallery_has_already_isnt_offered_to_everyone() {
    let look = Look {
        shared: vec![called("Orbit", &sand())],
        ..Look::of(sea())
    };
    let (window, page) = begun(look, Some(Tab::Finish));
    page.fill("Name", "orbit");
    assert!(is_off(&page, "Offer it to everyone"));
    page.fill("Name", "Orbiter");
    page.press("Offer it to everyone");
    assert_eq!(window.around.look.borrow().offered.len(), 1);
}

#[test]
fn the_theme_of_somebody_else_gets_another_name_and_the_persons_own() {
    let mut harbor = called("Harbor", &sea());
    harbor.insert("author".into(), json!("Grace"));
    let (window, page) = begun(Look::of(harbor), Some(Tab::Finish));
    assert_ne!(page.held("Name"), "Harbor");
    assert_eq!(page.held("Made by"), "");
    assert_eq!(hint_of(&page, "Made by"), "It began as “Harbor” by Grace");
    page.fill("Made by", "Ada");
    let next = window.place("studio");
    assert_eq!(next.held("Made by"), "Ada");
}

#[test]
fn another_name_is_thought_up_with_each_press() {
    let (_window, page) = begun(Look::of(sea()), Some(Tab::Finish));
    let mut all = HashSet::from([page.held("Name").to_string()]);
    for _ in 0..3 {
        page.press("Think of another name");
        all.insert(page.held("Name").to_string());
    }
    assert_eq!(all.len(), 4);
}

#[test]
fn a_look_that_is_good_in_the_dark_alone_is_made_for_the_dark_unless_the_person_says_otherwise() {
    let colors = [("window", "#10202c"), ("accent", "#7cc4ee")];
    let colors = colors.map(|(key, color)| (key, Some(color.to_owned())));
    let look = Look {
        is_dark: true,
        ..Look::of(with_colors(&plain(""), true, colors))
    };
    let (window, page) = begun(look, Some(Tab::Finish));
    let mode = || window.around.look.borrow().saved[0].get("mode").cloned();
    assert_eq!(page.held("Made for"), "dark");
    page.press("Save");
    assert_eq!(mode(), Some(json!("dark")));
    page.fill("Made for", "both");
    page.press("Save");
    assert_eq!(mode(), None);
}

#[test]
fn a_theme_has_five_tags_at_the_most_and_the_first_to_press_go_with_it() {
    let (_window, page) = begun(Look::of(sea()), Some(Tab::Finish));
    assert!(page.has("light"));
    assert!(!page.has("dark"));
    page.press("More tags");
    for tag in ["light", "cold", "calm", "paper", "space"] {
        page.press(tag);
    }
    assert!(is_off(&page, "retro"));
    page.press("paper");
    assert!(!is_off(&page, "retro"));
}

#[test]
fn others_get_the_theme_as_it_stands_there_once_it_is_one() {
    let (_window, nothing) = begun(Look::default(), Some(Tab::Finish));
    assert!(is_off(&nothing, "Offer it to everyone"));
    let (window, page) = begun(Look::of(sea()), Some(Tab::Finish));
    page.fill("Name", "Low Tide");
    page.fill("About it", "Cold water");
    page.press("Offer it to everyone");
    page.press("Save its file");
    page.press("Copy its text");
    let copied: Json = serde_json::from_str(&window.around.copied.borrow()[0]).unwrap();
    let look = window.around.look.borrow();
    for theme in [json!(look.offered[0]), json!(look.exported[0]), copied] {
        assert_eq!(theme["name"], "Low Tide");
        assert_eq!(theme["about"], "Cold water");
        assert_eq!(theme["style"]["light"]["accent"], "#1f5f8a");
    }
}
