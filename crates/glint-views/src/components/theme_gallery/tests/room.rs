//! Tests of a theme's own room: what is taken of the theme, and how it is looked at.

use super::*;
use crate::components::style::keep::Kept;
use glint_model::format::format_day_text;
use glint_model::style::{Density, Fill, Part};

/// Goes into the room of the theme in that `file`.
fn enter(shown: &mut Shown, file: &str) {
    shown.click(&format!("gallery-poster-{file}"));
}

/// What a room says of a theme that came to the list on that `day`. The date is as Windows' region writes it: "Nov 2, 2026",
/// or "2 Kas 2026" on a Turkish PC.
fn added(day: &str) -> String {
    format!("added {}", format_day_text(day, i18n::language()))
}

/// The color of the window in the dark, of what is seen in the room.
fn color_seen(shown: &mut Shown) -> Option<Color> {
    shown.gallery(|gallery, _, _| {
        let work = gallery.room.as_ref()?.work()?;
        gallery.looks.theme(work).style.dark.window.map(Fill::middle)
    })
}

/// The color of Harbor's window in the list that [`brings_another_harbor`].
const NEWER: Color = Color([90, 10, 60]);

/// The community's list is asked for again, and Harbor is another theme in it.
fn brings_another_harbor(shown: &mut Shown) {
    let mut newer = community();
    newer[0] = listed(
        theme("Harbor", Some(Theme::Dark), [90, 10, 60]),
        (121, 11),
        "2026-12-01",
    );
    *lock(&shown.fake.community) = Some(newer);
    shown.press("f5");
}

/// Has that `part` be Harbor's, of the theme in whose room one is.
fn takes_from_harbor(shown: &mut Shown, part: Part) {
    shown.gallery(|gallery, _, cx| {
        let harbor = Work::listed(gallery.shelf.themes(), 0);
        gallery.change_mix(cx, |mix| mix.take_from(part, harbor));
    });
    frames(&mut shown.visual);
}

/// Another window takes the theme called `name` away from those that are saved here.
fn deletes(shown: &mut Shown, name: &str) {
    shown
        .visual
        .update(|_, cx| state::update(cx, |s| s.themes.retain(|theme| theme.name != name)));
    frames(&mut shown.visual);
}

#[gpui_kit::test]
fn a_room_says_how_many_have_the_theme(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut themes = community();
    (themes[1].downloads, themes[1].week) = (1, 0);
    themes[2].downloads = 0;
    let ember = added(&themes[2].added);
    let mut shown = open(cx, themes);
    enter(&mut shown, "harbor.json");
    for _ in 0..4 {
        let said = match shown.room().as_deref() {
            Some("Harbor") => ", 120 downloads, 10 this week",
            Some("Meadow") => ", 1 download",
            Some("Ember") => &ember,
            _ => ", 90 downloads, 5 this week",
        };
        let name = by_id(&mut shown.visual, "room-name").label().map(str::to_owned);
        assert!(name.as_ref().is_some_and(|name| name.ends_with(said)), "{name:?}");
        shown.press("right");
    }
    assert_eq!(shown.room().as_deref(), Some("Harbor"), "it was all of them");
}

#[gpui_kit::test]
fn a_part_of_a_theme_stays_as_it_is_once_its_box_is_cleared(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open(cx, community());
    shown.click("gallery-dark");
    enter(&mut shown, "harbor.json");
    assert_eq!(color_seen(&mut shown), Some(Color([12, 24, 96])));
    // Beside the box is as good as on it: nobody hits so small a thing every time.
    let at = shown.middle("room-takes-colors") + point(px(11.), px(9.));
    testing::press_at(&mut shown.visual, at, 1);
    frames(&mut shown.visual);
    let (takes, opened) = shown.gallery(|gallery, _, _| {
        let room = gallery.room.as_ref().expect("one is in a room");
        (room.mix.takes(Part::Colors), room.opened)
    });
    assert!(!takes, "the box is cleared");
    assert_eq!(opened, None, "and the row is no larger");
    assert!(shown.has("Colors, Stays as you have it"));
    assert_eq!(color_seen(&mut shown), None, "the window has the colors there are now");
    shown.click("settings-button-room-all");
    assert_eq!(color_seen(&mut shown), Some(Color([12, 24, 96])));
    assert!(!shown.has_id("settings-button-room-all"));
}

#[gpui_kit::test]
fn a_part_can_be_another_themes_and_what_is_mixed_is_no_download(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open(cx, community());
    shown.click("gallery-dark");
    enter(&mut shown, "harbor.json");
    shown.click("room-part-colors");
    // After the theme's own and what there is now come those of the others.
    let id = ElementId::from((SharedString::from("room-other-colors"), 2));
    let at = by_id(&mut shown.visual, id).bounds().center();
    testing::press_at(&mut shown.visual, at, 1);
    frames(&mut shown.visual);
    // What it is made of is said to who doesn't see it, and which color is what to who doesn't point at it.
    shown.click("room-part-colors");
    shown.click("room-part-background");
    let from = shown.gallery(|gallery, _, _| {
        let room = gallery.room.as_ref()?;
        Some(room.mix.from(Part::Colors)?.theme().clone())
    });
    let from = from.expect("another theme's colors are taken");
    assert_ne!(from.name, "Harbor");
    let color = from.style.dark.window.map(Fill::middle);
    assert_eq!(color_seen(&mut shown), color);
    assert_eq!(shown.room().as_deref(), Some("Harbor"), "it is still that theme");
    // What is seen is what is tried on, and what is kept.
    shown.press("enter");
    assert_eq!(shown.settings().style.dark.window.map(Fill::middle), color);
    shown.press("enter");
    assert_eq!(shown.said(), ["kept"]);
    assert_eq!(shown.asked("community_theme harbor.json"), 0);
    let last = shown.memory().worn.first().map(|worn| worn.name.clone());
    assert_eq!(last.as_deref(), Some("Harbor"));
}

#[gpui_kit::test]
fn all_of_the_next_theme_is_seen_whatever_was_chosen_of_the_last(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open(cx, community());
    shown.click("gallery-dark");
    enter(&mut shown, "harbor.json");
    shown.click("room-takes-colors");
    shown.press("right");
    assert_ne!(shown.room().as_deref(), Some("Harbor"));
    let is_all = shown.gallery(|gallery, _, _| gallery.room.as_ref().is_some_and(|room| room.mix.is_all()));
    assert!(is_all);
}

/// The second Enter put the theme on, and the third kept it.
#[gpui_kit::test]
fn each_enter_on_the_next_theme_is_one_more_step(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open(cx, community());
    shown.click("gallery-dark");
    let themes = shown.hang();
    assert_eq!(themes.len(), 3);
    enter(&mut shown, "harbor.json");
    let mut at = themes
        .iter()
        .position(|name| name == "Harbor")
        .expect("it is for the dark");
    let has_keyboard = |shown: &mut Shown, id: &'static str| by_id(&mut shown.visual, id).focused();
    for (button, on) in [("room-after", 1), ("room-before", 2)] {
        assert!(shown.tabs_to(button), "{button}");
        for key in ["enter", "space", "enter"] {
            shown.press(key);
            at = (at + on) % themes.len();
            assert_eq!(shown.room().as_ref(), Some(&themes[at]), "{button}");
            assert_eq!(has_keyboard(&mut shown, button), Some(true));
        }
    }
    // After a press of the pointer the arrows go on.
    shown.click("room-after");
    shown.press("right");
    assert_eq!(shown.room().as_ref(), Some(&themes[(at + 2) % themes.len()]));
}

/// Tab led to themes under the window's edge.
#[gpui_kit::test]
fn what_has_the_keyboard_in_the_panel_is_seen(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open(cx, many(60));
    for width in [1000., 560.] {
        shown.visual.simulate_resize(size(px(width), px(480.)));
        shown.press("enter");
        for button in ["settings-button-room-page", "room-more", "settings-button-room-page"] {
            assert!(shown.tabs_to(button), "{button}");
            let button = by_id(&mut shown.visual, button).bounds();
            assert!(
                button.top() > px(48.) && button.bottom() < px(480.),
                "{width}: {button:?}"
            );
        }
        shown.press("escape");
    }
}

#[gpui_kit::test]
fn a_look_without_a_name_is_exported_with_one(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let dir = Scratch::new("look-files");
    let out = dir.join("look.json");
    let mut own = AppState::default();
    own.settings.style = theme("", None, [70, 20, 90]).style;
    let mut shown = open_with(cx, community(), own);
    shown.show(Section::Yours);
    shown.press("enter");
    shown.click("room-more");
    fake::answer_with(vec![Ok(vec![out.display().to_string()])]);
    shown.choose("Export");
    testing::settle(&mut shown.visual, "the file is written", |_| out.exists());
    let written = std::fs::read_to_string(&out).expect("a file");
    let name = ThemeFile::parse(&written).map(|theme| theme.name);
    assert_eq!(name, Ok("My theme".to_owned()));
}

#[gpui_kit::test]
fn the_line_between_the_light_and_the_dark_goes_by_the_keyboard_too(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open(cx, community());
    shown.click("gallery-light");
    enter(&mut shown, "tide.json");
    assert_eq!(shown.room().as_deref(), Some("Tide"));
    let line = |shown: &mut Shown| by_id(&mut shown.visual, "room-line");
    let middle = line(&mut shown).bounds().center().x;
    let gets_there = (0..60).any(|_| {
        press(&mut shown.visual, "tab");
        press(&mut shown.visual, "right");
        line(&mut shown).bounds().center().x > middle
    });
    assert!(gets_there, "Tab gets to it, and the arrows move it");
    shown.press("right");
    let moved = line(&mut shown).bounds().center();
    assert!(moved.x > middle + px(20.), "{middle} {moved:?}");
    assert_eq!(
        shown.room().as_deref(),
        Some("Tide"),
        "the arrows are the line's meanwhile"
    );
    // Held by the pointer it is where that is, and stays there once it is let go of.
    let none = Modifiers::default();
    let to = moved - point(px(150.), px(0.));
    shown.visual.simulate_mouse_down(moved, MouseButton::Left, none);
    frames(&mut shown.visual);
    shown.visual.simulate_mouse_move(to, MouseButton::Left, none);
    frames(&mut shown.visual);
    shown.visual.simulate_mouse_up(to, MouseButton::Left, none);
    shown
        .visual
        .simulate_mouse_move(to + point(px(300.), px(0.)), None, none);
    frames(&mut shown.visual);
    let dropped = line(&mut shown).bounds().center().x;
    assert!((dropped - to.x).abs() < px(2.), "{dropped} {}", to.x);
}

#[gpui_kit::test]
fn the_keys_that_go_up_and_down_do_so_whatever_has_the_keyboard(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open(cx, community());
    shown.click("gallery-dark");
    enter(&mut shown, "harbor.json");
    let has_keyboard = |shown: &mut Shown| shown.visual.update(|window, cx| window.focused(cx));
    shown.press("tab");
    let button = has_keyboard(&mut shown);
    assert_ne!(button, Some(shown.gallery(|gallery, _, _| gallery.focus.clone())));
    let scrolled = |shown: &mut Shown| {
        shown.gallery(|gallery, _, _| {
            let room = gallery.room.as_ref().expect("one is in a room");
            (-room.scroll.offset().y, room.scroll.max_offset().y)
        })
    };
    let (_, most) = scrolled(&mut shown);
    assert!(most > px(100.), "{most}");
    shown.press("down");
    let (first, _) = scrolled(&mut shown);
    assert!(first > px(0.));
    shown.press("up");
    assert_eq!(scrolled(&mut shown).0, px(0.));
    shown.press("pagedown");
    assert!(scrolled(&mut shown).0 > first);
    shown.press("end");
    assert_eq!(scrolled(&mut shown).0, most);
    shown.press("home");
    assert_eq!(scrolled(&mut shown).0, px(0.));
    assert_eq!(has_keyboard(&mut shown), button);
}

#[gpui_kit::test]
fn the_second_press_of_a_double_click_on_a_poster_does_nothing_in_its_room(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open(cx, community());
    shown.click("gallery-dark");
    enter(&mut shown, "harbor.json");
    let (tries, on) = (shown.middle("settings-button-room-try"), shown.middle("room-after"));
    // Two presses in a row that are both meant for a button in it are two.
    shown.press_place(on, 1);
    shown.press_place(on, 2);
    let third = shown.room();
    shown.press("left");
    shown.press("left");
    assert_eq!(shown.room().as_deref(), Some("Harbor"));
    assert_ne!(third.as_deref(), Some("Harbor"));
    shown.press("escape");
    enter(&mut shown, "harbor.json");
    shown.press_place(tries, 2);
    assert_eq!(
        (shown.room().as_deref(), shown.settings().style),
        (Some("Harbor"), Style::default())
    );
    shown.press_place(tries, 1);
    assert_ne!(shown.settings().style, Style::default());
}

#[gpui_kit::test]
fn a_room_goes_with_a_newer_list(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open(cx, community());
    shown.click("gallery-dark");
    enter(&mut shown, "harbor.json");
    brings_another_harbor(&mut shown);
    assert_eq!(shown.room().as_deref(), Some("Harbor"));
    assert_eq!(color_seen(&mut shown), Some(NEWER));
    let said = format!("Harbor, by Mara · {}, 121 downloads, 11 this week", added("2026-12-01"));
    assert!(shown.has(&said), "{said}");
}

#[gpui_kit::test]
fn what_a_room_has_of_other_themes_goes_with_a_newer_list(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open(cx, community());
    shown.click("gallery-dark");
    enter(&mut shown, "ember.json");
    takes_from_harbor(&mut shown, Part::Colors);
    assert_eq!(color_seen(&mut shown), Some(Color([12, 24, 96])));
    brings_another_harbor(&mut shown);
    assert_eq!(color_seen(&mut shown), Some(NEWER));
    // Harbor is among those that are like it too.
    let alike = shown.gallery(|gallery, _, _| {
        let mut alike = gallery.room.as_ref()?.alike.iter();
        let harbor = alike.find(|work| work.file() == "harbor.json")?;
        harbor.theme().style.dark.window.map(Fill::middle)
    });
    assert_eq!(alike, Some(NEWER));
}

#[gpui_kit::test]
fn a_theme_for_one_mode_has_no_line_but_for_the_one_beside_ones_own(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open(cx, community());
    shown.click("gallery-dark");
    enter(&mut shown, "harbor.json");
    assert!(!shown.has_id("room-line") && !shown.has_id("room-mode"));
    shown.click("room-beside");
    assert!(shown.has_id("room-line"));
    shown.click("room-beside");
    assert!(!shown.has_id("room-line"));
}

#[gpui_kit::test]
fn what_one_looks_at_is_what_is_tried_on(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open(cx, community());
    shown.click("gallery-light");
    enter(&mut shown, "tide.json");
    let sees = |shown: &mut Shown, seen: stage::Seen| {
        shown.gallery(|gallery, _, _| {
            if let Some(room) = &mut gallery.room {
                room.choose(stage::Choice::Seen(seen));
            }
        });
    };
    sees(&mut shown, stage::Seen::Dark);
    shown.press("enter");
    let is_dark = |shown: &mut Shown| shown.visual.update(|_, cx| theme::is_dark(cx));
    assert!(is_dark(&mut shown));
    shown.press("escape");
    assert_eq!(shown.settings().theme, Theme::System);
    assert_eq!(shown.room().as_deref(), Some("Tide"), "one is where one was");
    sees(&mut shown, stage::Seen::Light);
    shown.press("space");
    assert!(!is_dark(&mut shown));
}

#[gpui_kit::test]
fn a_word_of_a_theme_leads_to_all_that_have_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut themes = community();
    themes[3].theme.tags = vec!["warm".to_owned(), "calm".to_owned()];
    let mut shown = open(cx, themes);
    shown.click("gallery-dark");
    enter(&mut shown, "ember.json");
    shown.click("room-tag-warm");
    let mut names = shown.hang();
    names.sort();
    assert_eq!(
        (shown.room(), names),
        (None, vec!["Ember".to_owned(), "Tide".to_owned()])
    );
    // The word is the first of those over the wall, and lets go of them again.
    shown.click("gallery-word-warm");
    assert_eq!(shown.hang().len(), 4);
}

#[gpui_kit::test]
fn the_look_there_is_now_is_saved_in_its_room(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let saved = AppState {
        settings: Settings {
            style: theme("", None, [70, 20, 90]).style,
            ..Settings::default()
        },
        ..AppState::default()
    };
    let mut shown = open_with(cx, community(), saved);
    shown.show(Section::Yours);
    shown.press("enter");
    let is_written_in = shown.gallery(|gallery, _, _| gallery.room.as_ref().is_some_and(Room::has_boxes));
    assert!(is_written_in);
    // What is typed in its box is its name, and nothing that is sought.
    let name = testing::element(&mut shown.visual, "Name of the theme").expect("there is a box for it");
    testing::press_at(&mut shown.visual, name.bounds().center(), 1);
    shown.press("ctrl-a");
    shown.types("Plum");
    assert_eq!(
        shown.gallery(|gallery, _, _| (gallery.sought.typed.clone(), gallery.room.is_some())),
        (String::new(), true)
    );
    shown.click("settings-button-theme-save");
    let names: Vec<String> = shown.settings().themes.into_iter().map(|theme| theme.name).collect();
    assert_eq!(names, ["Plum"]);
    assert_eq!(shown.room().as_deref(), Some("Plum"), "it is called so from now on");
    // It is changed, and its name is still in the box: it is saved over.
    shown
        .visual
        .update(|_, cx| state::update(cx, |s| s.style.density = Density::Roomy));
    frames(&mut shown.visual);
    assert!(shown.has("Save over it"));
    shown.click("settings-button-theme-save");
    let saved = shown.settings().themes;
    assert_eq!((saved.len(), saved[0].style.density), (1, Density::Roomy));
    // It is on already: what there is to do with it is to change it.
    shown.click("settings-button-room-try");
    assert_eq!(shown.said(), ["studio"]);
}

#[gpui_kit::test]
fn a_saved_theme_that_is_deleted_in_its_room_leaves_one_at_the_wall(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let saved = AppState {
        settings: with_two_saved(),
        ..AppState::default()
    };
    let mut shown = open_with(cx, community(), saved);
    shown.show(Section::Yours);
    shown.click("gallery-poster-saved:Cabin");
    assert_eq!(shown.room().as_deref(), Some("Cabin"));
    shown.click("room-more");
    shown.choose("Delete");
    assert_eq!(
        (shown.room(), shown.hang()),
        (None, vec!["Glint".to_owned(), "Attic".to_owned()])
    );
}

#[gpui_kit::test]
fn a_saved_theme_that_is_deleted_elsewhere_hangs_beside_no_other(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let saved = AppState {
        settings: with_two_saved(),
        ..AppState::default()
    };
    let mut shown = open_with(cx, community(), saved);
    shown.show(Section::Yours);
    shown.click("gallery-poster-saved:Attic");
    deletes(&mut shown, "Cabin");
    assert_eq!(shown.room().as_deref(), Some("Attic"));
    shown.press("left");
    assert_eq!(shown.room().as_deref(), Some("Glint"));
    shown.press("right");
    assert_eq!(shown.room().as_deref(), Some("Attic"));
    // Without the theme there is no room of it, and the keys go over the wall.
    deletes(&mut shown, "Attic");
    assert_eq!((shown.room(), shown.hang()), (None, vec!["Glint".to_owned()]));
    shown.press("enter");
    assert_eq!(shown.room().as_deref(), Some("Glint"));
}

#[gpui_kit::test]
fn the_wall_goes_along_to_the_theme_that_was_looked_at_last(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open(cx, many(60));
    let names = shown.hang();
    let community = "gallery-section-0";
    let back: [fn(&mut Shown); 2] = [|shown| shown.press("escape"), |shown| shown.click("gallery-section-0")];
    for (nth, goes_back) in back.into_iter().enumerate() {
        shown.gallery(|gallery, _, _| gallery.at = None);
        shown.press("home");
        shown.press("enter");
        for _ in 0..40 + nth {
            shown.press("right");
        }
        assert!(shown.has_id(community));
        goes_back(&mut shown);
        assert_eq!((shown.room(), shown.at().as_ref()), (None, names.get(40 + nth)));
        assert!(shown.went_to(&names[40 + nth]));
    }
}

#[gpui_kit::test]
fn a_saved_theme_that_is_changed_is_seen_so_in_its_room(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let saved = AppState {
        settings: with_two_saved(),
        ..AppState::default()
    };
    let mut shown = open_with(cx, community(), saved);
    shown.show(Section::Yours);
    shown.click("gallery-poster-saved:Attic");
    let changed = theme("Attic", None, [10, 90, 70]);
    shown
        .visual
        .update(|_, cx| state::update(cx, |s| s.themes[1] = changed));
    frames(&mut shown.visual);
    assert_eq!(shown.room().as_deref(), Some("Attic"));
    assert_eq!(color_seen(&mut shown), Some(Color([10, 90, 70])));
}

#[gpui_kit::test]
fn the_look_there_is_now_has_nothing_beside_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let saved = AppState {
        settings: with_two_saved(),
        ..AppState::default()
    };
    let mut shown = open_with(cx, community(), saved);
    shown.show(Section::Yours);
    shown.click("gallery-poster-saved:Cabin");
    shown.gallery(|gallery, _, _| {
        if let Some(room) = &mut gallery.room {
            room.choose(stage::Choice::Seen(stage::Seen::Light));
        }
    });
    shown.click("room-beside");
    assert!(shown.has_id("room-line"));
    shown.press("left");
    assert_eq!(shown.room().as_deref(), Some("Glint"));
    assert!(!shown.has_id("room-line"));
    // What is changed of it is another look.
    takes_from_harbor(&mut shown, Part::Colors);
    assert!(shown.has_id("room-line"));
}

#[gpui_kit::test]
fn the_menu_in_a_room_tries_on_what_is_seen_there(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open(cx, community());
    shown.click("gallery-light");
    enter(&mut shown, "tide.json");
    shown.gallery(|gallery, _, _| {
        if let Some(room) = &mut gallery.room {
            room.choose(stage::Choice::Seen(stage::Seen::Dark));
        }
    });
    shown.click("room-takes-colors");
    shown.click("room-more");
    shown.choose("Try it on");
    let is_dark = shown.visual.update(|_, cx| theme::is_dark(cx));
    let color = shown.settings().style.dark.window.map(Fill::middle);
    assert_eq!((is_dark, color), (true, None), "without its colors, in the dark");
    shown.press("escape");
    // The look there is now is on already, and one goes on with it as it is.
    shown.press("escape");
    shown.show(Section::Yours);
    shown.press("enter");
    shown.click("room-more");
    let first = by_id(&mut shown.visual, ("menu-row", 0_usize));
    assert_eq!(first.label(), Some("Change it in the Studio"));
    shown.press_place(first.bounds().center(), 1);
    let put_on = shown.visual.update(|_, cx| cx.default_global::<Kept>().worn.clone());
    assert_eq!((shown.said(), put_on), (vec!["studio"], None));
}

#[gpui_kit::test]
fn a_mix_is_another_than_the_one_that_was_made_before(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open(cx, community());
    shown.click("gallery-dark");
    let mixed = |shown: &mut Shown, part: &str| {
        enter(shown, "harbor.json");
        shown.click(&format!("room-takes-{part}"));
        let key = shown.gallery(|gallery, _, _| gallery.room.as_ref()?.work().map(Work::key));
        shown.press("escape");
        key
    };
    let first = mixed(&mut shown, "colors");
    assert!(first.is_some());
    assert_ne!(mixed(&mut shown, "shapes"), first);
}

#[gpui_kit::test]
fn a_double_click_on_a_word_of_a_theme_does_nothing_on_the_wall(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open(cx, many(60));
    shown.press("enter");
    let at = shown.middle("room-tag-warm");
    shown.press_place(at, 1);
    assert_eq!((shown.room(), shown.hang().len()), (None, 60));
    shown.press_place(at, 2);
    assert_eq!(shown.room(), None);
    // There is a poster at that place by now.
    shown.press_place(at, 1);
    assert!(shown.room().is_some());
}

#[gpui_kit::test]
fn a_double_click_on_save_chooses_no_tag(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let saved = AppState {
        settings: Settings {
            style: theme("", None, [70, 20, 90]).style,
            ..Settings::default()
        },
        ..AppState::default()
    };
    let mut shown = open_with(cx, community(), saved);
    shown.show(Section::Yours);
    shown.press("enter");
    let writes = |shown: &mut Shown, name: &str, text: &str| {
        let input = testing::element(&mut shown.visual, name).expect("there is a box for it");
        shown.press_place(input.bounds().center(), 1);
        shown.press("ctrl-a");
        shown.types(text);
    };
    writes(&mut shown, "Name of the theme", "Plum");
    writes(&mut shown, "Your name (optional)", "Mara");
    writes(&mut shown, "A line about it (optional)", "What is left of the summer");
    let at = shown.middle("settings-button-theme-save");
    let tags = |shown: &mut Shown| {
        let input = testing::element(&mut shown.visual, "Tags: dark, calm, blue");
        input.and_then(|input| input.value().map(str::to_owned))
    };
    shown.press_place(at, 1);
    let before = tags(&mut shown);
    shown.press_place(at, 2);
    assert_eq!((shown.settings().themes.len(), tags(&mut shown)), (1, before));
}

#[gpui_kit::test]
fn the_themes_that_are_like_one_are_a_press_away(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open(cx, community());
    shown.click("gallery-dark");
    enter(&mut shown, "harbor.json");
    let alike = shown.gallery(|gallery, _, _| {
        let room = gallery.room.as_ref().expect("one is in a room");
        room.alike.iter().map(Work::key).collect::<Vec<_>>()
    });
    let like = alike.first().expect("some are like it").clone();
    // They are under all that is said of it, which the arrows go down.
    for _ in 0..9 {
        shown.press("down");
    }
    shown.click(&format!("room-like-{like}"));
    let now = shown.gallery(|gallery, _, _| gallery.room.as_ref().map(Room::key));
    assert_eq!(now, Some(like));
}
