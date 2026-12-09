//! Settings' tests that need its About card, which this crate makes: the card's Reset button, and the search index's
//! rows on the About page.

use crate::components::settings::pages;
use crate::components::settings::tests::{Fake, click, go_to, has, open_settings, settings, settle};
use crate::kit::prelude::*;
use crate::{state, testing};
use glint_model::store::Theme;
use gpui_kit::TestAppContext;
use gpui_kit::test::TestWindowExt as _;
use std::sync::Arc;

#[gpui_kit::test]
fn reset_asks_first_and_only_a_yes_restores_the_defaults(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Arc::new(Fake::new());
    let (mut visual, _) = open_settings(cx, &fake, None);
    visual.update(|_, cx| {
        state::update(cx, |s| {
            s.theme = Theme::Dark;
            s.show_hidden = true;
        });
    });
    go_to(&mut visual, "about");
    click(&mut visual, "settings-button-about-reset");
    let asked = visual.update(|window, cx| {
        window.render_frame(cx);
        let question = window.find("confirm");
        (
            question.role(),
            question.label().map(str::to_string),
            question.description().map(str::to_string),
        )
    });
    assert_eq!(asked.0, Some(Role::Group));
    assert_eq!(asked.1.as_deref(), Some("Reset settings"));
    assert_eq!(
        asked.2.as_deref(),
        Some("Reset all settings to their defaults? Your search history is kept.")
    );
    // Cancel changes nothing.
    click(&mut visual, "confirm-cancel");
    assert_eq!(settings(&mut visual).theme, Theme::Dark);
    click(&mut visual, "settings-button-about-reset");
    click(&mut visual, "confirm-ok");
    let s = settings(&mut visual);
    assert_eq!((s.theme, s.show_hidden), (Theme::System, false));
    // The dialog under it is still Settings.
    visual.update(|window, cx| assert!(window.has_active_dialog(cx)));
}

#[gpui_kit::test]
fn the_search_index_names_rows_that_are_drawn(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Arc::new(Fake::new());
    let (mut visual, view) = open_settings(cx, &fake, None);
    for entry in pages::SEARCH {
        visual.update(|window, cx| view.update(cx, |v, cx| v.show_page(entry.page, window, cx)));
        settle(&mut visual, |_| true);
        assert!(
            has(&mut visual, entry.label) || entry.label == entry.page.name().as_ref(),
            "search names “{}” on {:?}, which doesn't draw it",
            entry.label,
            entry.page
        );
    }
}
