//! Tests of the pages a look is made on: Themes, the colors and the light of Appearance, and Layout.

use super::tests::{Fake, click, go_to, has, label_of, open_settings, reveal, settings};
use super::{Page, pages, widgets};
use crate::kit::prelude::*;
use crate::state;
use crate::testing;
use glint_model::store::{GroupTitles, Settings, StatusCounts, Theme};
use glint_model::style::{
    BarAlign, BarEdge, BarPart, BarShape, BarWords, Color, Corners, Density, GlowFrom, Head, HeadSize, Palette,
    SidebarAt, Style, TabsAt, ThemeFile,
};
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{Modifiers, TestAppContext, VisualTestContext};
use std::sync::Arc;

#[gpui_kit::test]
fn the_layouts_choices_write_their_settings_and_each_section_resets_its_own(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _) = open_settings(cx, &Arc::new(Fake::new()), None);
    go_to(&mut visual, "layout");
    for choice in ["tabs-1", "sidebar-side-1", "density-0"] {
        click(&mut visual, &format!("settings-choice-{choice}"));
    }
    go_to(&mut visual, "corners");
    click(&mut visual, "settings-choice-corners-4");
    go_to(&mut visual, "folder-header");
    click(&mut visual, "settings-choice-head-size-3");
    click(&mut visual, "settings-switch-head-picture");
    go_to(&mut visual, "toolbar");
    for choice in ["bar-edge-0", "bar-align-2", "bar-shape-1", "bar-words-1"] {
        click(&mut visual, &format!("settings-choice-{choice}"));
    }
    click(&mut visual, "settings-button-bar-part-tools");
    let style = settings(&mut visual).style;
    assert_eq!(
        (style.tabs, style.sidebar, style.density, style.corners),
        (TabsAt::Top, SidebarAt::End, Density::Compact, Corners::Full)
    );
    assert_eq!((style.head.size, style.head.picture), (HeadSize::Large, false));
    let bar = style.bar;
    assert_eq!((bar.edge, bar.align), (BarEdge::Top, BarAlign::End));
    assert_eq!((bar.shape, bar.words), (BarShape::Flat, BarWords::Icons));
    assert!(bar.hides.has(BarPart::Tools) && !bar.hides.has(BarPart::New));
    // A second press brings the button back.
    click(&mut visual, "settings-button-bar-part-tools");
    assert!(!settings(&mut visual).style.bar.hides.has(BarPart::Tools));
    // No head, nothing to say of what is in it.
    go_to(&mut visual, "folder-header");
    assert!(has(&mut visual, "Folder facts"));
    click(&mut visual, "settings-choice-head-size-0");
    assert!(!has(&mut visual, "Folder facts"));

    go_to(&mut visual, "folder-header");
    click(&mut visual, "settings-button-folder-header-reset");
    let style = settings(&mut visual).style;
    assert_eq!(style.head, Head::default());
    assert_eq!(style.tabs, TabsAt::Top, "the others stay");
    go_to(&mut visual, "toolbar");
    click(&mut visual, "settings-button-toolbar-reset");
    for section in ["layout", "corners"] {
        go_to(&mut visual, section);
        click(&mut visual, &format!("settings-button-{section}-reset"));
    }
    assert_eq!(settings(&mut visual).style, Style::default());
}

/// Issue #114: the header and the heads can go, whatever the theme, and then there is nothing to choose about them.
#[gpui_kit::test]
fn parts_of_the_window_can_be_hidden_and_a_theme_leaves_them_so(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _) = open_settings(cx, &Arc::new(Fake::new()), None);
    go_to(&mut visual, "hidden-parts");
    let about_them = |visual: &mut VisualTestContext| ["Header size", "Toolbar position"].map(|name| has(visual, name));
    assert_eq!(about_them(&mut visual), [true; 2]);
    for switch in ["hide-head", "hide-column-heads", "hide-toolbar"] {
        click(&mut visual, &format!("settings-switch-{switch}"));
    }
    let kept = settings(&mut visual);
    assert!(kept.hides.head && kept.hides.column_heads && kept.hides.toolbar);
    assert_eq!(kept.style, Style::default(), "it is no part of the look");
    assert_eq!(about_them(&mut visual), [false; 2]);
    visual.update(|_, cx| {
        state::update(cx, |s| ThemeFile::of(&Settings::default(), "Plain").put_on(s));
    });
    assert_eq!(settings(&mut visual).hides, kept.hides);
    click(&mut visual, "settings-switch-hide-head");
    assert_eq!(about_them(&mut visual), [true, false]);
}

/// Issue #144.
#[gpui_kit::test]
fn the_times_can_be_hidden_beside_the_parts(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _) = open_settings(cx, &Arc::new(Fake::new()), None);
    go_to(&mut visual, "hidden-parts");
    click(&mut visual, "settings-switch-hide-times");
    assert!(settings(&mut visual).status.hide_times);
}

/// Issues #187 and #209.
#[gpui_kit::test]
fn the_status_bar_says_each_date_once_that_is_chosen(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _) = open_settings(cx, &Arc::new(Fake::new()), None);
    go_to(&mut visual, "status-bar");
    let mut dates_after = |date: &'static str| {
        click(&mut visual, date);
        let dates = settings(&mut visual).status.dates;
        (dates.created, dates.modified)
    };
    assert_eq!(dates_after("settings-button-status-modified"), (false, true));
    assert_eq!(dates_after("settings-button-status-created"), (true, true));
    assert_eq!(dates_after("settings-button-status-modified"), (true, false));
}

/// Issue #208.
#[gpui_kit::test]
fn the_status_bars_buttons_can_be_hidden(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _) = open_settings(cx, &Arc::new(Fake::new()), None);
    go_to(&mut visual, "hidden-parts");
    click(&mut visual, "settings-switch-hide-status-buttons");
    assert!(settings(&mut visual).status.hide_buttons);
}

/// Issue #229.
#[gpui_kit::test]
fn the_status_bar_counts_in_numbers_once_that_is_chosen(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _) = open_settings(cx, &Arc::new(Fake::new()), None);
    go_to(&mut visual, "status-bar");
    for (answer, counts) in [
        ("12 / 56 / 1", StatusCounts::Numbers),
        ("In words", StatusCounts::Words),
    ] {
        testing::click_label(&mut visual, answer);
        assert_eq!(settings(&mut visual).status.counts, counts);
    }
}

/// Issue #232.
#[gpui_kit::test]
fn the_views_buttons_and_what_the_wheel_changes_can_be_chosen(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _) = open_settings(cx, &Arc::new(Fake::new()), None);
    go_to(&mut visual, "status-bar");
    click(&mut visual, "settings-switch-status-views");
    assert!(settings(&mut visual).status.view_buttons);
    go_to(&mut visual, "grid");
    for (answer, keeps) in [("Only the size", true), ("The size, then the view", false)] {
        testing::click_label(&mut visual, answer);
        assert_eq!(settings(&mut visual).grid.zoom_keeps_view, keeps);
    }
}

/// Issues #222 and #231.
#[gpui_kit::test]
fn the_titles_of_groups_can_stand_out_and_a_button_held_down_open(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _) = open_settings(cx, &Arc::new(Fake::new()), None);
    go_to(&mut visual, "listing");
    click(&mut visual, "settings-switch-hold-opens");
    assert!(settings(&mut visual).list.hold_opens);
    for (answer, look) in [("In color", GroupTitles::Accent), ("On a band", GroupTitles::Band)] {
        testing::click_label(&mut visual, answer);
        assert_eq!(settings(&mut visual).list.group_titles, look);
    }
}

/// Issue #193.
#[gpui_kit::test]
fn notices_go_to_the_status_bar_once_that_is_chosen(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, view) = open_settings(cx, &Arc::new(Fake::new()), None);
    go_to(&mut visual, "status-bar");
    reveal(&mut visual, &view, "settings-choice-notices-1");
    assert!(!settings(&mut visual).status.notices);
    testing::click_label(&mut visual, "In the status bar");
    assert!(settings(&mut visual).status.notices);
    testing::click_label(&mut visual, "Over the files");
    assert!(!settings(&mut visual).status.notices);
}

/// Search still finds what there is to choose about a hidden part, which has no row then.
#[gpui_kit::test]
fn search_marks_the_switch_that_hides_what_it_found(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, view) = open_settings(cx, &Arc::new(Fake::new()), None);
    let position = pages::SEARCH.iter().find(|found| found.label == "Toolbar position");
    let position = position.expect("it can be found");
    for (hides, marked) in [(false, "Toolbar position"), (true, "Hide the toolbar")] {
        visual.update(|window, cx| {
            state::update(cx, |s| s.hides.toolbar = hides);
            view.update(cx, |view, cx| view.open_found(position, window, cx));
        });
        visual.run_until_parked();
        assert!(has(&mut visual, marked));
        assert!(widgets::marked(marked) && widgets::marked_at().is_some(), "{marked}");
    }
}

#[gpui_kit::test]
fn in_arabic_the_sides_have_the_names_they_are_seen_by(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _) = open_settings(cx, &Arc::new(Fake::new()), None);
    go_to(&mut visual, "layout");
    let first = |visual: &mut VisualTestContext| label_of(visual, "settings-choice-sidebar-side-0");
    let english = first(&mut visual);
    testing::set_rtl(true);
    let names = super::side_names(SidebarAt::ALL, SidebarAt::name);
    testing::set_rtl(false);
    assert_eq!(english.as_deref(), Some("Left"));
    assert_eq!(names[0].0, SidebarAt::Start);
    assert_eq!(names[0].1, "Right", "where a line starts");
}

#[gpui_kit::test]
fn a_color_is_mixed_typed_and_reset_for_the_mode_that_is_on(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _) = open_settings(cx, &Arc::new(Fake::new()), None);
    visual.update(|_, cx| state::update(cx, |s| s.theme = Theme::Dark));
    go_to(&mut visual, "colors");
    assert_eq!(
        label_of(&mut visual, "settings-color-window").as_deref(),
        Some("Window color: Automatic")
    );
    click(&mut visual, "settings-color-window");
    // Its field: full and bright in the corner, and the arrows go over it.
    let field = visual.update(|window, cx| {
        window.render_frame(cx);
        window.find("settings-mixer-field").bounds()
    });
    let corner = point(field.right() - px(1.), field.top() + px(1.));
    visual.simulate_mouse_down(corner, MouseButton::Left, Modifiers::default());
    visual.simulate_mouse_move(
        point(field.right() + px(90.), field.top() - px(60.)),
        Some(MouseButton::Left),
        Modifiers::default(),
    );
    visual.simulate_mouse_up(corner, MouseButton::Left, Modifiers::default());
    let chosen = |visual: &mut VisualTestContext| settings(visual).style.dark.window;
    let full = chosen(&mut visual).expect("a color was mixed");
    assert_eq!(full.first().0.iter().max(), Some(&255), "{full:?}");
    assert_eq!(full.first().0.iter().min(), Some(&0), "{full:?}");
    visual.simulate_keystrokes("shift-down");
    let darker = chosen(&mut visual).expect("still one");
    assert_eq!(darker.first().0.iter().max(), Some(&230), "{darker:?}");
    // Black and back: the hue is where it was.
    for _ in 0..9 {
        visual.simulate_keystrokes("shift-down");
    }
    assert_eq!(chosen(&mut visual), Some(Color::BLACK.into()));
    for _ in 0..9 {
        visual.simulate_keystrokes("shift-up");
    }
    assert_eq!(chosen(&mut visual), Some(darker));
    assert_eq!(
        settings(&mut visual).style.light,
        Palette::default(),
        "the other mode's stay"
    );

    // Set from elsewhere, the mixer follows, and its row's button takes the color back.
    visual.update(|_, cx| state::update(cx, |s| s.style.dark.window = Some(Color([0, 128, 255]).into())));
    visual.run_until_parked();
    assert!(has(&mut visual, "Window color: #0080ff"));
    click(&mut visual, "settings-button-color-window-reset");
    assert_eq!(chosen(&mut visual), None);

    // The other mode has its own, and the mixer closes on the way.
    visual.update(|_, cx| state::update(cx, |s| s.theme = Theme::Light));
    visual.run_until_parked();
    assert!(has(&mut visual, "Colors of the light theme"));
    let open = visual.update(|window, cx| {
        window.render_frame(cx);
        window.try_find("settings-mixer-field").is_some()
    });
    assert!(!open);
}

#[gpui_kit::test]
fn the_light_takes_the_accents_color_and_resets(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _) = open_settings(cx, &Arc::new(Fake::new()), None);
    go_to(&mut visual, "glow");
    click(&mut visual, "settings-choice-glow-from-1");
    click(&mut visual, "settings-level-glow");
    visual.simulate_keystrokes("home");
    let glow = settings(&mut visual).style.glow;
    assert_eq!((glow.from, glow.strength.get()), (GlowFrom::Accent, 0));
    click(&mut visual, "settings-button-glow-reset");
    assert_eq!(settings(&mut visual).style, Style::default());
}

#[gpui_kit::test]
fn the_new_pages_are_found_by_their_words(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, view) = open_settings(cx, &Arc::new(Fake::new()), None);
    visual.update(|window, cx| {
        let search = view.read(cx).search.clone();
        search.update(cx, |input, cx| input.set_value("toolbar position", window, cx));
    });
    visual.run_until_parked();
    click(&mut visual, "settings-found-0");
    assert_eq!(view.read_with(&visual, |view, _| view.page()), Page::Layout);
}
