//! Tests of the pages a look is made on: Themes, the colors and the light of Appearance, and Layout.

use super::Page;
use super::tests::{Fake, click, go_to, has, label_of, lock, open_settings, settings};
use crate::kit::prelude::*;
use crate::platform::pickers::fake;
use crate::testing::{self, Scratch};
use crate::{state, theme};
use glint_model::store::Theme;
use glint_model::style::{
    BarAlign, BarEdge, BarPart, BarShape, BarWords, Color, Corners, Density, GlowFrom, Head, HeadSize, Listed, Palette,
    SidebarAt, Style, TabsAt, ThemeFile,
};
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{Modifiers, TestAppContext, VisualTestContext};
use std::sync::Arc;

/// A theme with a color and a layout of its own.
fn harbor() -> ThemeFile {
    ThemeFile {
        name: "Harbor".into(),
        author: "Mara".into(),
        about: "Fog and brass".into(),
        mode: Some(Theme::Dark),
        style: Style {
            dark: Palette {
                window: Some(Color([12, 24, 36]).into()),
                ..Palette::default()
            },
            tabs: TabsAt::Top,
            ..Style::default()
        },
        ..ThemeFile::default()
    }
}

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
    assert_eq!(full.first.0.iter().max(), Some(&255), "{full:?}");
    assert_eq!(full.first.0.iter().min(), Some(&0), "{full:?}");
    visual.simulate_keystrokes("shift-down");
    let darker = chosen(&mut visual).expect("still one");
    assert_eq!(darker.first.0.iter().max(), Some(&230), "{darker:?}");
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
fn a_look_is_saved_put_on_again_saved_over_and_deleted(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _) = open_settings(cx, &Arc::new(Fake::new()), None);
    visual.update(|_, cx| state::update(cx, |s| s.style.corners = Corners::Square));
    go_to(&mut visual, "themes");
    // The keyboard is in the box for the name at once.
    click(&mut visual, "settings-button-theme-name");
    visual.simulate_input("Blocks");
    visual.simulate_keystrokes("enter");
    let saved = settings(&mut visual).themes;
    assert_eq!(saved.len(), 1);
    assert_eq!(
        (saved[0].name.as_str(), saved[0].style.corners),
        ("Blocks", Corners::Square)
    );
    // Glint's own, and back.
    click(&mut visual, "settings-theme-glint-0");
    assert_eq!(settings(&mut visual).style, Style::default());
    assert!(!has(&mut visual, "Bring it back"), "the look before is saved");
    click(&mut visual, "settings-theme-mine-0");
    assert_eq!(settings(&mut visual).style.corners, Corners::Square);
    // It is changed, and its name is still in the box: saving goes over it.
    visual.update(|_, cx| state::update(cx, |s| s.style.density = Density::Roomy));
    assert!(has(&mut visual, "Save over it"));
    click(&mut visual, "settings-button-theme-save");
    let saved = settings(&mut visual).themes;
    assert_eq!((saved.len(), saved[0].style.density), (1, Density::Roomy));
    click(&mut visual, "settings-button-theme-delete");
    assert_eq!(settings(&mut visual).themes, []);
    assert_eq!(
        settings(&mut visual).style.density,
        Density::Roomy,
        "what is on stays on"
    );
}

#[gpui_kit::test]
fn the_communitys_themes_come_on_a_press_and_the_look_before_one_can_be_brought_back(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Arc::new(Fake::new());
    let (mut visual, _) = open_settings(cx, &fake, None);
    visual.update(|_, cx| {
        state::update(cx, |s| {
            s.theme = Theme::Light;
            s.style.corners = Corners::Full;
        });
    });
    go_to(&mut visual, "themes");
    assert!(
        !fake.calls().contains(&"community_themes".to_string()),
        "nothing is asked for by itself"
    );
    // It fails, and says so; the button asks again.
    click(&mut visual, "settings-button-themes-ask");
    assert!(has(&mut visual, "That isn't a Glint theme"));
    *lock(&fake.community) = Some(vec![Listed {
        theme: harbor(),
        file: "harbor.json".to_string(),
        downloads: 1204,
        week: 37,
        added: "2026-12-22".to_string(),
        partial: false,
    }]);
    click(&mut visual, "settings-button-themes-ask");
    assert!(!has(&mut visual, "That isn't a Glint theme"));
    assert_eq!(
        label_of(&mut visual, "settings-theme-community-0").as_deref(),
        Some("Harbor, by Mara, 1,204 downloads, 37 this week")
    );
    click(&mut visual, "settings-theme-community-0");
    let s = settings(&mut visual);
    assert_eq!((s.theme, s.style), (Theme::Dark, harbor().style));
    visual.update(|_, cx| assert_eq!(theme::as_color(theme::tokens(cx).chrome), Color([12, 24, 36])));
    // Kept among one's own, once: its file is what comes.
    assert!(!fake.calls().contains(&"community_theme harbor.json".to_string()));
    click(&mut visual, "settings-button-theme-get-0");
    assert_eq!(settings(&mut visual).themes, [harbor()]);
    assert!(fake.calls().contains(&"community_theme harbor.json".to_string()));
    assert_eq!(
        label_of(&mut visual, "settings-button-theme-get-0").as_deref(),
        Some("Harbor is yours")
    );
    // What was on before was saved nowhere.
    click(&mut visual, "settings-button-theme-back");
    let s = settings(&mut visual);
    assert_eq!(
        (s.theme, s.style.corners, s.style.tabs),
        (Theme::Light, Corners::Full, TabsAt::Sidebar)
    );
    assert!(!has(&mut visual, "Bring it back"));
}

#[gpui_kit::test]
fn a_theme_is_written_to_a_file_read_from_one_and_shared(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _) = open_settings(cx, &Arc::new(Fake::new()), None);
    let dir = Scratch::new("theme-files");
    let (out, bad) = (dir.join("harbor.json"), dir.join("bad.json"));
    std::fs::write(&bad, "[1, 2]").expect("written");
    visual.update(|_, cx| {
        state::update(cx, |s| {
            harbor().put_on(s);
            s.themes.push(harbor());
        });
    });
    go_to(&mut visual, "themes");
    let file = |path: &std::path::Path| Ok(vec![path.display().to_string()]);
    fake::answer_with(vec![file(&out), file(&bad), file(&out)]);
    click(&mut visual, "settings-button-theme-mine-export");
    testing::settle(&mut visual, "the file is written", |_| out.exists());
    let written = std::fs::read_to_string(&out).expect("a file");
    assert_eq!(ThemeFile::parse(&written), Ok(harbor()));

    // What is said of the file lies over the button for a while.
    visual.update(WindowExt::clear_notifications);
    testing::settle_notifications(&mut visual);
    click(&mut visual, "settings-button-theme-mine-share");
    assert_eq!(testing::clipboard_text(&mut visual), Some(written));
    assert_eq!(
        visual.opened_url().as_deref(),
        Some("https://github.com/shadijhade/glint-themes/new/master/themes?filename=harbor.json")
    );

    // One that isn't a theme changes nothing; one of a name that is taken gets a number.
    visual.update(|_, cx| state::update(cx, |s| s.style = Style::default()));
    go_to(&mut visual, "themes");
    testing::settle_notifications(&mut visual);
    let said = testing::notices(&mut visual);
    click(&mut visual, "settings-button-theme-import");
    testing::settle(&mut visual, "it is said", |cx| testing::notices(cx) > said);
    assert_eq!(settings(&mut visual).themes.len(), 1);
    click(&mut visual, "settings-button-theme-import");
    testing::settle(&mut visual, "it is kept", |cx| settings(cx).themes.len() == 2);
    let s = settings(&mut visual);
    assert_eq!((s.themes[1].name.as_str(), s.style), ("Harbor 2", harbor().style));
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
