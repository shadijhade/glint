//! Settings' tests that need its About card, which this crate makes: the card's Reset button, and the search index's
//! rows on the About page.

use crate::components::settings::pages;
use crate::components::settings::tests::{Fake, click, go_to, has, open_settings, press_notice, settings, settle};
use crate::kit::prelude::*;
use crate::{persistence, state, testing};
use glint_model::location::Location;
use glint_model::store::{Settings, Theme};
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{TestAppContext, VisualTestContext};
use std::sync::Arc;

#[gpui_kit::test]
fn reset_asks_first_restores_the_defaults_on_a_yes_and_can_be_undone(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Arc::new(Fake::new());
    let (mut visual, _) = open_settings(cx, &fake, None);
    visual.update(|_, cx| {
        state::update(cx, |s| {
            s.theme = Theme::Dark;
            s.show_hidden = true;
            s.exclusions = vec!["*.mine".to_string()];
            s.labels.truncate(1);
        });
    });
    let mine = settings(&mut visual);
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
        Some(
            "Reset all settings to their defaults? Themes, labels, right-click commands and lists you made go too. Your search history and what File Explorer opens in Glint stay."
        )
    );
    // Cancel changes nothing.
    click(&mut visual, "confirm-cancel");
    assert_eq!(settings(&mut visual), mine);
    click(&mut visual, "settings-button-about-reset");
    click(&mut visual, "confirm-ok");
    assert_eq!(settings(&mut visual), persistence::first_settings());
    // The dialog under it is still Settings.
    visual.update(|window, cx| assert!(window.has_active_dialog(cx)));
    press_notice(&mut visual, "settings-undo-reset");
    assert_eq!(settings(&mut visual), mine);
    testing::settle_notifications(&mut visual);

    // Bug: what was changed after it went as well.
    click(&mut visual, "settings-button-about-reset");
    click(&mut visual, "confirm-ok");
    let theme = Theme::Light;
    visual.update(|_, cx| state::update(cx, |s| s.theme = theme));
    press_notice(&mut visual, "settings-undo-reset");
    assert_eq!(settings(&mut visual), Settings { theme, ..mine });
}

/// Bug: the question says that they stay, and the next search left the thousand that are kept by default.
#[gpui_kit::test]
fn reset_leaves_the_searches_however_many_were_kept(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _) = open_settings(cx, &Arc::new(Fake::new()), None);
    let search = |visual: &mut VisualTestContext, searches: std::ops::Range<i64>| {
        visual.update(|_, cx| {
            persistence::update_app(cx, |app| {
                for i in searches {
                    app.add_to_history(&format!("report {i}"), &Location::parse("C:\\a"), i);
                }
            });
            persistence::app(cx).map(|app| app.history.len())
        })
    };
    visual.update(|_, cx| state::update(cx, |s| s.max_history_items = 5_000));
    assert_eq!(search(&mut visual, 0..1_500), Some(1_500));
    go_to(&mut visual, "about");
    click(&mut visual, "settings-button-about-reset");
    click(&mut visual, "confirm-ok");
    assert_eq!(search(&mut visual, 1_500..1_501), Some(1_501));
}

#[gpui_kit::test]
fn the_search_index_names_rows_that_are_drawn(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Arc::new(Fake::new());
    let (mut visual, view) = open_settings(cx, &fake, None);
    let mut is_drawn = |entry: &pages::Entry| {
        visual.update(|window, cx| view.update(cx, |v, cx| v.show_page(entry.page, window, cx)));
        settle(&mut visual, |_| true);
        assert!(
            has(&mut visual, entry.label) || entry.label == entry.page.name().as_ref(),
            "search names “{}” on {:?}, which doesn't draw it",
            entry.label,
            entry.page
        );
    };
    pages::searched().for_each(&mut is_drawn);
    // About has a row more in a portable copy.
    let _pretended = glint_core::portable::testing::as_portable(r"E:\Glint");
    pages::searched()
        .filter(|entry| entry.page == pages::Page::About)
        .for_each(is_drawn);
}
