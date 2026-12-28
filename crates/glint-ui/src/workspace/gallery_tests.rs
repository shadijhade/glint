//! Tests of the window while the gallery of themes is open, and while one of them is tried on.

use super::Workspace;
use super::look_tests::{installs_studio, parts_of, runs_studio, studio, toggles};
use super::pane_tests::open_workspace;
use crate::components::settings::tests::{self as settings, Fake, lock};
use crate::components::shown::shown_in;
use crate::explorer::{self, ExplorerEvent};
use crate::kit::parts::Part;
use crate::kit::prelude::*;
use crate::platform::secondary;
use crate::testing::{self, bounds_of, by_id, frames, has, has_id, press};
use crate::{actions, core_bridge, persistence, state, theme};
use glint_core::queue::{JobState, JobView};
use glint_model::store::Theme;
use glint_model::style::{BarEdge, Color, Listed, Palette, SheetShape, Style, TabsAt, ThemeFile};
use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

/// The gallery, and the bar of a theme that is tried on.
const GALLERY: &str = "theme-gallery";
const BAR: &str = "theme-trial";

/// A theme of the community for the dark, whose window is of `color`.
fn listed(name: &str, color: [u8; 3], style: Style) -> Listed {
    Listed {
        file: format!("{}.json", name.to_lowercase()),
        theme: ThemeFile {
            name: name.to_owned(),
            mode: Some(Theme::Dark),
            style: Style {
                dark: Palette {
                    window: Some(Color(color).into()),
                    ..Palette::default()
                },
                ..style
            },
            ..ThemeFile::default()
        },
        ..Listed::default()
    }
}

/// The two themes there are.
fn community() -> Vec<Listed> {
    vec![
        listed("Harbor", [12, 24, 96], Style::default()),
        listed("Ember", [120, 12, 12], Style::default()),
    ]
}

/// A window whose community has `themes`.
struct Shown {
    visual: VisualTestContext,
    workspace: Entity<Workspace>,
    fake: Arc<Fake>,
}

fn open(cx: &mut TestAppContext, themes: Vec<Listed>) -> Shown {
    let (mut visual, workspace) = open_workspace(cx);
    let fake = Arc::new(Fake::new());
    lock(&fake.kept_themes).clone_from(&themes);
    *lock(&fake.community) = Some(themes);
    visual.update(|_, cx| settings::stand_in(cx, &fake));
    installs_studio(&mut visual);
    visual.simulate_resize(size(px(1400.), px(900.)));
    // The folder is read, and what it brings is in its place.
    let mut last = None;
    testing::settle(&mut visual, "the folder is there", |visual| {
        let parts = parts_of(visual);
        let is_there = parts.contains_key(&Part::Preview) && last.as_ref() == Some(&parts);
        last = Some(parts);
        is_there
    });
    Shown {
        visual,
        workspace,
        fake,
    }
}

impl Shown {
    fn tells(&mut self, action: impl Action) {
        self.visual.dispatch_action(action);
        frames(&mut self.visual);
    }

    fn press(&mut self, key: &str) {
        press(&mut self.visual, key);
        frames(&mut self.visual);
    }

    fn has_id(&mut self, id: &'static str) -> bool {
        has_id(&mut self.visual, id)
    }

    /// Presses what is called `id` in Settings, or in the window.
    fn click(&mut self, id: &str) {
        settings::click(&mut self.visual, id);
        frames(&mut self.visual);
    }

    /// Opens the gallery and tries on the theme the keyboard is on. Gives the color of its window.
    fn tries_one(&mut self) -> Color {
        self.tells(actions::OpenThemes);
        self.press("space");
        let name = by_id(&mut self.visual, "trial-name");
        let name = name.label().expect("the bar says what it is");
        let listed = lock(&self.fake.community).clone().unwrap_or_default();
        let theme = listed.into_iter().find(|listed| listed.theme.name == name);
        let window = theme.and_then(|listed| listed.theme.style.dark.window);
        window.expect("it is the community's").middle()
    }

    /// The color of the window.
    fn window(&mut self) -> Color {
        self.visual.update(|_, cx| theme::as_color(theme::tokens(cx).chrome))
    }

    fn style(&mut self) -> Style {
        self.visual.update(|_, cx| state::settings(cx).style.clone())
    }

    /// Has the files take the keyboard, as they do of themselves.
    fn go_to_files(&mut self) {
        let workspace = self.workspace.clone();
        self.visual
            .update(|window, cx| workspace.update(cx, |workspace, cx| workspace.focus_files(window, cx)));
        frames(&mut self.visual);
    }

    /// Whether a dialog is over the window.
    fn is_under_a_dialog(&mut self) -> bool {
        self.visual.update(WindowExt::has_active_dialog)
    }

    /// Whether the files have the keyboard.
    fn is_on_the_files(&mut self) -> bool {
        let workspace = self.workspace.clone();
        self.visual.update(|window, cx| {
            window.render_frame(cx);
            workspace.read(cx).view_focused(0, shown_in(0, cx), window, cx)
        })
    }
}

#[gpui_kit::test]
fn the_gallery_has_all_of_the_window_and_gives_it_back(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open(cx, community());
    // Once before it counts: the panes came while the window was smaller, and have kept the width they had then.
    shown.tells(actions::OpenThemes);
    shown.press("escape");
    let before = parts_of(&mut shown.visual);
    shown.tells(actions::OpenThemes);
    let gallery = bounds_of(&mut shown.visual, GALLERY);
    assert_eq!(gallery.size, size(px(1400.), px(900.)));
    assert!(parts_of(&mut shown.visual).is_empty(), "nothing else is there");
    // What would give the files the keyboard, another tab that comes to the front say, leaves it with the gallery.
    shown.go_to_files();
    shown.press("escape");
    assert!(!shown.has_id(GALLERY));
    assert_eq!(parts_of(&mut shown.visual), before);
    assert!(shown.is_on_the_files());
}

#[gpui_kit::test]
fn what_the_gallery_drew_is_let_go_of_once_it_is_closed(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open(cx, community());
    shown.tells(actions::OpenThemes);
    assert!(!crate::art::lets_go());
    let workspace = shown.workspace.clone();
    let waits = shown.visual.update(|window, cx| {
        workspace.update(cx, |workspace, cx| workspace.uncover_files(window, cx));
        crate::art::lets_go()
    });
    assert!(waits, "its pictures may be on the screen yet");
    // The window asks for the frames by itself: nobody moves anything.
    shown.visual.run_until_parked();
    for _ in 0..2 {
        shown.visual.update(Window::simulate_next_frame);
        shown.visual.run_until_parked();
    }
    assert!(!crate::art::lets_go());
    assert!(!shown.has_id(GALLERY));
}

#[gpui_kit::test]
fn a_theme_that_is_tried_on_is_on_the_window_over_a_bar(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open(cx, community());
    let (own, before) = (shown.window(), parts_of(&mut shown.visual));
    let color = shown.tries_one();
    assert_eq!((shown.window(), shown.has_id(GALLERY)), (color, false));
    let bar = bounds_of(&mut shown.visual, BAR);
    assert!(
        bar.bottom() >= px(899.) && bar.size.width == px(1400.),
        "it is docked: {bar:?}"
    );
    let mut parts = parts_of(&mut shown.visual);
    assert_eq!(parts.len(), before.len());
    parts.remove(&Part::Window);
    for (part, place) in parts {
        assert!(place.bottom() <= bar.top() + px(1.), "{part:?} {place:?} over {bar:?}");
    }
    let is_held = shown.visual.update(|_, cx| persistence::held_look(cx).is_some());
    assert!(is_held, "what is saved is the look from before");
    // The command that opened the gallery takes the theme off again, and Escape does so too, wherever the keyboard is.
    shown.tells(actions::OpenThemes);
    assert_eq!((shown.window(), shown.has_id(GALLERY)), (own, true));
    shown.press("space");
    shown.go_to_files();
    assert!(shown.has_id(BAR) && shown.is_on_the_files());
    shown.press("escape");
    assert_eq!((shown.window(), shown.has_id(GALLERY)), (own, true));
    assert_eq!(shown.style(), Style::default());
}

/// Otherwise the agent would go on with the look of the window, over the theme that is tried on.
#[gpui_kit::test]
fn an_agent_in_the_studio_is_stopped_when_a_theme_is_tried_on(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open(cx, community());
    let agent = runs_studio(&mut shown.visual);
    *lock(&agent) = Some("Claude Code");
    for is_in_sight in [true, false] {
        toggles(&mut shown.visual);
        assert!(studio(&mut shown.visual).is_some());
        if !is_in_sight {
            toggles(&mut shown.visual);
        }
        shown.tries_one();
        testing::settle_notifications(&mut shown.visual);
        let aside = shown.workspace.read_with(&shown.visual, |window, _| window.aside.len());
        assert_eq!((studio(&mut shown.visual), aside), (None, 0));
        assert_eq!(testing::notices(&mut shown.visual), 1, "one that says so");
        assert!(has(&mut shown.visual, "Show") && !has(&mut shown.visual, "Stop"));
        shown.press("escape");
        shown.press("escape");
    }
}

#[gpui_kit::test]
fn the_bars_keys_are_the_windows_while_somebody_goes_on_with_the_files(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open(cx, community());
    let own = shown.window();
    let color = shown.tries_one();
    shown.go_to_files();
    shown.press("f8");
    assert_eq!(shown.window(), own, "as it was before");
    shown.press("f8");
    assert_eq!(shown.window(), color);
    let (bar, files) = (
        bounds_of(&mut shown.visual, BAR),
        parts_of(&mut shown.visual)[&Part::Files],
    );
    shown.press("f9");
    let folded = bounds_of(&mut shown.visual, BAR);
    let more = parts_of(&mut shown.visual)[&Part::Files];
    assert!(folded.size.height < bar.size.height && more.size.height > files.size.height);
    assert!(shown.is_on_the_files());
}

#[gpui_kit::test]
fn a_theme_that_is_kept_leaves_one_in_the_files(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open(cx, community());
    let color = shown.tries_one();
    shown.press("enter");
    assert!(!shown.has_id(BAR) && !shown.has_id(GALLERY));
    assert_eq!(shown.window(), color);
    assert!(shown.is_on_the_files());
    let is_held = shown.visual.update(|_, cx| persistence::held_look(cx).is_some());
    assert!(!is_held, "it is saved");
}

#[gpui_kit::test]
fn settings_leads_into_the_gallery_and_into_the_studio(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open(cx, community());
    shown.tells(actions::OpenSettings);
    shown.click("settings-button-themes-open");
    assert!(
        shown.has_id(GALLERY),
        "it is heard, though a dialog was over the window"
    );
    shown.press("escape");
    // To the room of a theme, also while another is tried on.
    let own = shown.window();
    let _ = shown.tries_one();
    shown.tells(actions::OpenSettings);
    shown.click("settings-poster-ember.json");
    assert!(shown.has_id("settings-button-room-try") && !shown.has_id(BAR));
    assert_eq!(shown.window(), own, "what was tried is off");
    shown.press("escape");
    shown.press("escape");
    assert!(!shown.has_id(GALLERY));
    // The Studio opens too, and stays where it was open already.
    for _ in 0..2 {
        shown.tells(actions::OpenSettings);
        shown.click("settings-button-theme-change");
        assert!(studio(&mut shown.visual).is_some());
    }
    shown.tells(actions::OpenStudio);
    assert_eq!(studio(&mut shown.visual), None, "its own command closes it");
}

/// Glint's own menu and the box that a path is typed in are gone by the time Settings closes, and what had the keyboard
/// with them.
#[gpui_kit::test]
fn settings_leads_into_the_gallery_wherever_it_was_opened_from(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open(cx, community());
    let from_the_menu = |shown: &mut Shown| {
        testing::click(&mut shown.visual, "glint-mark");
        // The sidebar has a button for them too.
        let item = shown.visual.update(|window, cx| {
            window.render_frame(cx);
            let named = window.find_all_by_label("Settings");
            let item = named.iter().find(|named| named.role() == Some(Role::MenuItem));
            item.expect("Settings in the menu").bounds().center()
        });
        shown.visual.simulate_click(item, Modifiers::default());
        frames(&mut shown.visual);
    };
    let from_the_address = |shown: &mut Shown| {
        shown.press("f4");
        shown.press("ctrl-,");
    };
    for opens in [from_the_menu, from_the_address] {
        opens(&mut shown);
        shown.click("settings-button-themes-open");
        assert!(shown.has_id(GALLERY));
        shown.press("escape");
        assert!(!shown.has_id(GALLERY) && shown.is_on_the_files());
    }
}

#[gpui_kit::test]
fn a_look_that_settings_puts_on_ends_the_trial_and_leaves_the_keyboard_there(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open(cx, community());
    let _ = shown.tries_one();
    shown.go_to_files();
    shown.tells(actions::OpenSettings);
    shown.click("settings-button-theme-surprise");
    assert!(!shown.has_id(BAR) && shown.is_under_a_dialog());
    assert!(!shown.is_on_the_files(), "a key would be for what is behind Settings");
}

#[gpui_kit::test]
fn the_title_bars_switch_shows_the_other_side_of_a_theme_that_stays_tried_on(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut tide = listed("Tide", [12, 96, 60], Style::default());
    tide.theme.mode = None;
    tide.theme.style.light.window = Some(Color([200, 240, 220]).into());
    let mut shown = open(cx, vec![tide, listed("Harbor", [12, 24, 96], Style::default())]);
    shown
        .visual
        .update(|_, cx| state::update(cx, |s| s.title_bar.mode_switch = true));
    frames(&mut shown.visual);
    let own = shown.window();
    shown.tells(actions::OpenThemes);
    let mut turns = Vec::new();
    for _ in 0..2 {
        shown.press("space");
        let name = by_id(&mut shown.visual, "trial-name")
            .label()
            .unwrap_or_default()
            .to_owned();
        let before = shown.window();
        shown.click("mode-switch");
        let is_other = shown.window() != before;
        shown.click("mode-switch");
        assert_eq!(shown.window(), before, "{name} is back");
        turns.push((name, is_other));
        let is_held = shown.visual.update(|_, cx| persistence::held_look(cx).is_some());
        assert!(is_held && shown.has_id(BAR), "nobody has said that it stays");
        // Off again, and to the other one.
        shown.press("escape");
        assert_eq!(shown.window(), own);
        shown.press("right");
    }
    turns.sort_unstable();
    let named = |name: &str, turns: bool| (name.to_owned(), turns);
    assert_eq!(
        turns,
        [named("Harbor", false), named("Tide", true)],
        "one is for the dark alone"
    );
}

#[gpui_kit::test]
fn the_studio_goes_on_from_the_theme_that_is_tried_on(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open(cx, community());
    // One that is open already goes: what is changed in it would go with the theme.
    shown.tells(actions::OpenStudio);
    let color = shown.tries_one();
    assert_eq!(studio(&mut shown.visual), None);
    shown.tells(actions::OpenStudio);
    assert!(studio(&mut shown.visual).is_some() && !shown.has_id(BAR));
    assert_eq!(shown.window(), color);
    assert!(!shown.is_on_the_files(), "Ctrl+Z is for the look, and for no file");
    let is_held = shown.visual.update(|_, cx| persistence::held_look(cx).is_some());
    assert!(!is_held, "the look is theirs now");
}

/// Another window can have this one open its Settings while the gallery is there.
#[gpui_kit::test]
fn what_settings_asks_for_over_the_gallery_is_heard(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open(cx, community());
    let over_it = |shown: &mut Shown| {
        shown.tells(actions::OpenThemes);
        assert!(shown.has_id(GALLERY));
        let workspace = shown.workspace.clone();
        shown.visual.update(|window, cx| {
            workspace.update(cx, |_, cx| Workspace::open_settings_at(Some("themes"), window, cx));
        });
        frames(&mut shown.visual);
    };
    over_it(&mut shown);
    shown.click("settings-poster-ember.json");
    assert!(shown.has_id("settings-button-room-try"), "the room of that theme");
    shown.press("escape");
    shown.press("escape");
    over_it(&mut shown);
    shown.click("settings-button-themes-open");
    assert!(shown.has_id(GALLERY), "it is there already, and stays");
    shown.press("escape");
    over_it(&mut shown);
    shown.click("settings-button-theme-change");
    assert!(studio(&mut shown.visual).is_some() && !shown.has_id(GALLERY));
    shown.tells(actions::OpenThemes);
    shown.tells(actions::ShowShortcuts);
    assert!(shown.is_under_a_dialog() && shown.has_id(GALLERY));
    shown.press("escape");
    shown.tells(actions::EditSidebar);
    assert!(shown.has_id("sidebar-edit-done") && !shown.has_id(GALLERY));
}

/// What stands in the window's corner is under the pointer once the gallery or the bar is gone. The second press of a
/// double click on what led out of them isn't meant for it.
#[gpui_kit::test]
fn a_double_click_on_what_leads_out_of_the_gallery_presses_nothing_in_the_window(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open(cx, community());
    let mark = bounds_of(&mut shown.visual, "glint-mark");
    let has_menu = |shown: &mut Shown| {
        let workspace = shown.workspace.clone();
        shown
            .visual
            .update(|_, cx| workspace.update(cx, |workspace, _| workspace.mark_menu.is_some()))
    };
    let close_menu = |shown: &mut Shown| shown.press("escape");
    // The way back is over it.
    shown.tells(actions::OpenThemes);
    let back = bounds_of(&mut shown.visual, "gallery-back").center();
    assert!(mark.contains(&back), "{mark:?} {back:?}");
    let press = |shown: &mut Shown, clicks: usize| {
        testing::press_at(&mut shown.visual, back, clicks);
        frames(&mut shown.visual);
    };
    press(&mut shown, 1);
    assert!(!shown.has_id(GALLERY));
    press(&mut shown, 2);
    assert!(!has_menu(&mut shown));
    press(&mut shown, 1);
    assert!(has_menu(&mut shown), "that one is meant for it");
    close_menu(&mut shown);
    // So it is with a theme that is put on, with one that is kept, and with the Studio.
    shown.tells(actions::OpenThemes);
    shown.press("space");
    press(&mut shown, 2);
    assert!(shown.has_id(BAR) && !has_menu(&mut shown));
    press(&mut shown, 1);
    assert!(has_menu(&mut shown));
    close_menu(&mut shown);
    shown.click("trial-keep");
    press(&mut shown, 2);
    assert!(!shown.has_id(BAR) && !has_menu(&mut shown));
    shown.tells(actions::OpenThemes);
    shown.click("settings-button-gallery-make");
    press(&mut shown, 2);
    assert!(studio(&mut shown.visual).is_some() && !has_menu(&mut shown));
    press(&mut shown, 1);
    assert!(has_menu(&mut shown));
}

#[gpui_kit::test]
fn a_folder_that_is_opened_from_elsewhere_is_seen(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open(cx, community());
    let uncover = |shown: &mut Shown| {
        let workspace = shown.workspace.clone();
        shown
            .visual
            .update(|window, cx| workspace.update(cx, |workspace, cx| workspace.uncover_files(window, cx)));
        frames(&mut shown.visual);
    };
    shown.tells(actions::OpenThemes);
    uncover(&mut shown);
    assert!(!shown.has_id(GALLERY) && shown.is_on_the_files());
    // A theme that is tried on hides nothing.
    let color = shown.tries_one();
    uncover(&mut shown);
    assert!(shown.has_id(BAR));
    assert_eq!(shown.window(), color);
}

#[gpui_kit::test]
fn escape_closes_a_menu_of_the_gallery_before_the_gallery(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open(cx, community());
    let has_menu = |shown: &mut Shown| has_id(&mut shown.visual, ("menu-row", 0_usize));
    shown.tells(actions::OpenThemes);
    shown.click("gallery-order");
    assert!(has_menu(&mut shown));
    shown.press("escape");
    assert!(shown.has_id(GALLERY) && !has_menu(&mut shown));
    shown.press("escape");
    assert!(!shown.has_id(GALLERY) && shown.is_on_the_files());
}

/// Its sign was under the bar, and a copy waited for an answer that nobody knew of.
#[gpui_kit::test]
fn the_copy_queue_stands_on_the_bar(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open(cx, community());
    let asks = JobView {
        id: 1,
        state: JobState::Asking,
        conflict: Some("notes.txt".into()),
        ..JobView::default()
    };
    shown
        .visual
        .update(|_, cx| core_bridge::emit(cx, core_bridge::CoreEvent::CopyQueue(vec![asks])));
    testing::settle(&mut shown.visual, "the queue asks", |visual| {
        has_id(visual, "copy-queue-pill")
    });
    let foot = |shown: &mut Shown, id: &'static str| bounds_of(&mut shown.visual, id).bottom();
    let was = foot(&mut shown, "copy-queue-pill");
    shown.tries_one();
    let bar = bounds_of(&mut shown.visual, BAR);
    assert_eq!(foot(&mut shown, "copy-queue-pill"), was - bar.size.height);
    shown.click("copy-queue-pill");
    assert!(foot(&mut shown, "copy-queue") < bar.top());
}

/// Bug: with the copy queue open the notices over the gallery stood high up in it, over a panel that wasn't there.
#[gpui_kit::test]
fn notices_over_the_gallery_stand_at_its_foot(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open(cx, community());
    let foot = |shown: &mut Shown| {
        frames(&mut shown.visual);
        let theme = |_: &mut Window, cx: &mut App| component::Theme::global(cx).notification.margins.bottom;
        shown.visual.update(theme)
    };
    let at_rest = foot(&mut shown);
    let copies = JobView {
        id: 1,
        state: JobState::Copying,
        ..JobView::default()
    };
    shown.visual.update(|_, cx| {
        core_bridge::emit(cx, core_bridge::CoreEvent::CopyQueue(vec![copies]));
        explorer::explorer(cx).update(cx, |_, cx| cx.emit(ExplorerEvent::QueueOpened));
    });
    testing::settle(&mut shown.visual, "the queue is open", |visual| {
        has_id(visual, "copy-queue")
    });
    assert!(foot(&mut shown) > at_rest);
    shown.tells(actions::OpenThemes);
    assert_eq!(foot(&mut shown), at_rest);
    shown.tells(actions::OpenThemes);
    assert!(foot(&mut shown) > at_rest);
}

#[gpui_kit::test]
fn the_studio_takes_the_gallerys_place(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open(cx, community());
    shown.tells(actions::OpenThemes);
    shown.click("settings-button-gallery-make");
    assert!(studio(&mut shown.visual).is_some() && !shown.has_id(GALLERY));
}

#[gpui_kit::test]
fn the_gallery_of_a_secondary_window_is_the_main_ones(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open(cx, community());
    let asked = Arc::<Mutex<Vec<Option<String>>>>::default();
    let seen = asked.clone();
    shown.visual.update(|_, cx| {
        let ask = move |section: Option<String>| {
            seen.lock().unwrap_or_else(PoisonError::into_inner).push(section);
            true
        };
        secondary::use_main_ask(cx, Arc::new(ask));
    });
    let _secondary = secondary::as_secondary(secondary::window_on("C:\\Work"));
    shown.tells(actions::OpenThemes);
    let asked = asked.lock().unwrap_or_else(PoisonError::into_inner).clone();
    assert_eq!((asked, shown.has_id(GALLERY)), (vec![Some("themes".to_owned())], false));
}

#[gpui_kit::test]
fn a_window_of_any_shape_ends_over_the_bar(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shapes = Vec::new();
    for &tabs in TabsAt::ALL {
        for &sheet in SheetShape::ALL {
            for edge in [BarEdge::Top, BarEdge::Bottom] {
                let mut style = Style {
                    tabs,
                    sheet,
                    ..Style::default()
                };
                style.bar.edge = edge;
                let name = format!("Shape {}", shapes.len());
                shapes.push(listed(&name, [12, 24, 96], style));
            }
        }
    }
    let many = shapes.len();
    let mut shown = open(cx, shapes);
    let _ = shown.tries_one();
    // With the sidebar as it is, and with one that is a strip until the pointer is on it.
    for opens_on_hover in [false, true] {
        shown
            .visual
            .update(|_, cx| state::update(cx, |s| s.rail.opens_on_hover = opens_on_hover));
        frames(&mut shown.visual);
        let mut worn = Vec::new();
        for _ in 0..many {
            let (style, bar) = (shown.style(), bounds_of(&mut shown.visual, BAR));
            let shape = (style.tabs, style.sheet, style.bar.edge);
            let parts = parts_of(&mut shown.visual);
            for part in [Part::Files, Part::Sidebar, Part::Toolbar] {
                let place = parts[&part];
                let is_over = place.bottom() <= bar.top() + px(1.) && place.size.height > px(20.);
                assert!(is_over, "{part:?} of {shape:?}: {place:?} over {bar:?}");
            }
            assert!(!worn.contains(&shape), "{shape:?} comes once");
            worn.push(shape);
            press(&mut shown.visual, "right");
            shown.visual.executor().advance_clock(Duration::from_millis(400));
            frames(&mut shown.visual);
        }
        assert_eq!(worn.len(), many);
    }
}
