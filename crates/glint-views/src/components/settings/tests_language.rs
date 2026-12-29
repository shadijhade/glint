//! Tests of the list that Glint's language is chosen from.

use super::tests::*;
use super::*;
use crate::{i18n, testing};
use glint_model::i18n::Language;
use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{ElementId, TestAppContext, VisualTestContext};
use std::sync::Arc;

/// Opens the list `slot` and goes from the line chosen to the one of `language` with the arrows.
#[track_caller]
fn choose(cx: &mut VisualTestContext, slot: &str, language: Option<Language>) {
    let line = |language: Option<Language>| {
        let at = Language::OFFERED.iter().position(|one| Some(*one) == language);
        at.map_or(0, |at| at + 1)
    };
    let (from, to) = (line(settings(cx).language), line(language));
    click(cx, slot);
    let arrow = if to > from { "down" } else { "up" };
    for _ in 0..to.abs_diff(from) {
        cx.simulate_keystrokes(arrow);
    }
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    frame(cx);
}

/// Whether the list `slot` is in the left half of its `row`.
fn is_at_the_left(cx: &mut VisualTestContext, slot: &'static str, row: impl Into<ElementId>) -> bool {
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.find(slot).bounds().center().x < window.find(row).bounds().center().x
    })
}

/// What the closed list `slot` says.
fn says(cx: &mut VisualTestContext, slot: &str) -> Option<String> {
    let slot = SharedString::from(slot.to_string());
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.find(slot).value().map(str::to_string)
    })
}

#[gpui_kit::test]
fn a_language_is_chosen_by_its_own_name_and_spoken_at_once(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Arc::new(Fake::new());
    let (mut visual, _) = open_settings(cx, &fake, None);
    assert_eq!(
        says(&mut visual, "overview-language").as_deref(),
        Some("System (English)")
    );
    choose(&mut visual, "overview-language", Some(Language::De));
    assert_eq!(settings(&mut visual).language, Some(Language::De));
    assert_eq!(i18n::language(), Language::De);
    assert!(has(&mut visual, "Übersicht") && !has(&mut visual, "Overview"));
    assert_eq!(says(&mut visual, "overview-language").as_deref(), Some("Deutsch"));
    let row = "settings-tile-language";
    assert!(!is_at_the_left(&mut visual, "overview-language", row));
    choose(&mut visual, "overview-language", Some(Language::Ar));
    assert!(is_at_the_left(&mut visual, "overview-language", row), "mirrored");

    // The other page has the same choice, and the way back.
    go_to(&mut visual, "appearance");
    assert_eq!(says(&mut visual, "settings-language").as_deref(), Some("العربية"));
    let row = widgets::id(&["settings-row", &language::label()]);
    assert!(is_at_the_left(&mut visual, "settings-language", row));
    choose(&mut visual, "settings-language", None);
    assert_eq!(settings(&mut visual).language, None);
    assert_eq!(i18n::language(), Language::En);
    assert!(has(&mut visual, "Overview"));
}

#[gpui_kit::test]
fn the_list_has_every_language_and_follows_a_change_from_elsewhere(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Arc::new(Fake::new());
    let (mut visual, _) = open_settings(cx, &fake, None);
    for language in Language::OFFERED {
        visual.update(|_, cx| state::update(cx, |s| s.language = Some(language)));
        visual.run_until_parked();
        assert_eq!(
            says(&mut visual, "overview-language").as_deref(),
            Some(language.own_name())
        );
        let example = i18n::translate("Search settings");
        let boxes = visual.update(|window, _| window.elements());
        assert!(
            boxes.iter().any(|one| one.placeholder() == Some(&*example)),
            "the boxes follow too: {example}"
        );
    }
    visual.update(|_, cx| state::update(cx, |s| s.language = None));
    assert_eq!(i18n::language(), Language::En);
}

/// It said "List" at every press of an arrow, whatever language that went to.
#[gpui_kit::test]
fn a_screen_reader_says_the_line_that_the_arrows_are_on(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _) = open_settings(cx, &Arc::new(Fake::new()), None);
    click(&mut visual, "overview-language");
    let open = visual.update(|window, _| window.find_all_by_label("Interface language"));
    assert!(open.iter().any(|one| one.role() == Some(Role::List)), "as its box is");
    let last = Language::OFFERED.len();
    let names: Vec<&str> = std::iter::once("System (English)")
        .chain(Language::OFFERED.map(Language::own_name))
        .collect();
    let line = |at: usize| format!("{}, ListItem, selected, {} of {}", names[at], at + 1, last + 1);
    assert_eq!(testing::heard(&mut visual), line(0));
    for (key, at) in [("down", 1), ("down", 2), ("up", 1), ("up", 0), ("up", last)] {
        visual.simulate_keystrokes(key);
        assert_eq!(testing::heard(&mut visual), line(at), "{key}");
    }
    visual.simulate_keystrokes("escape");
    assert_eq!(testing::heard(&mut visual), "Interface language, ComboBox");
}

#[test]
fn search_finds_the_language_by_what_each_calls_itself() {
    for words in Language::OFFERED
        .map(Language::own_name)
        .into_iter()
        .chain(["language", "translation"])
    {
        let words = words.split(['(', ')']).next().unwrap_or_default().trim();
        assert!(
            pages::find(words)
                .iter()
                .any(|entry| entry.label == "Interface language"),
            "{words}"
        );
    }
}
