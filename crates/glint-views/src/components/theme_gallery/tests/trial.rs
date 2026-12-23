//! Tests of a theme that is tried on: it is on the window, nothing of it is saved, and it goes again unless it is kept.

use super::*;
use crate::components::preview::is_covered;
use glint_model::store::Backdrop;
use glint_model::style::{Fill, Part};

/// Longer than one stays at a theme before the window turns to it.
const STOPPED: Duration = Duration::from_millis(400);

/// The bar, while a theme is tried on.
fn bar(shown: &Shown) -> Option<Entity<Trial>> {
    shown.window.read_with(&shown.visual, |shows, _| shows.trial.clone())
}

/// The color of the window in the dark.
fn window_color(settings: &Settings) -> Option<Color> {
    settings.style.dark.window.map(Fill::middle)
}

/// The color of the window in the theme of the community that is called `name`.
fn color_of(name: &str) -> Color {
    let listed = community().into_iter().find(|listed| listed.theme.name == name);
    let window = listed.and_then(|listed| listed.theme.style.dark.window);
    window.map(Fill::middle).expect("each has one")
}

/// The names of the themes for the dark, the first of which is tried on.
fn tries_the_first(shown: &mut Shown) -> Vec<String> {
    let names = dark_ones(shown);
    shown.press("space");
    assert!(bar(shown).is_some(), "it is tried on");
    names
}

/// Tries on the `nth` theme of [`community`].
fn tries(shown: &mut Shown, nth: usize) {
    shown.gallery(|gallery, window, cx| {
        let work = Work::listed(gallery.shelf.themes(), nth);
        gallery.try_on(&work, window, cx);
    });
    frames(&mut shown.visual);
}

/// Whether the look that is saved is another than the one that is seen.
fn is_held(shown: &mut Shown) -> bool {
    shown.visual.update(|_, cx| persistence::held_look(cx).is_some())
}

/// Presses `key` once more by holding it down.
fn holds(shown: &mut Shown, key: &'static str) {
    shown.visual.simulate_event(KeyDownEvent {
        keystroke: Keystroke::parse(key).expect("a key"),
        is_held: true,
        prefer_character_input: false,
    });
    frames(&mut shown.visual);
}

/// The names of the themes that are saved here.
fn saved(shown: &mut Shown) -> Vec<String> {
    let themes = shown.settings().themes;
    themes.into_iter().map(|theme| theme.name).collect()
}

/// A look of somebody's own that is saved nowhere.
fn own_look() -> AppState {
    AppState {
        settings: Settings {
            style: theme("", None, PLUM).style,
            ..Settings::default()
        },
        ..AppState::default()
    }
}

/// The color of its window.
const PLUM: [u8; 3] = [70, 20, 90];

/// Whether nobody was asked for a theme's file.
fn asked_for_none(shown: &Shown) -> bool {
    !shown.asked_for_one()
}

#[gpui_kit::test]
fn a_theme_that_is_tried_on_dresses_the_window_until_it_is_taken_off(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open(cx, community());
    let (before, remembered) = (shown.settings(), shown.memory());
    let names = tries_the_first(&mut shown);
    assert_eq!(window_color(&shown.settings()), Some(color_of(&names[0])));
    assert!(is_held(&mut shown), "what is saved is the look from before");
    assert_eq!(
        by_id(&mut shown.visual, "trial-name").label(),
        names.first().map(String::as_str)
    );
    shown.press("escape");
    assert_eq!(shown.settings(), before);
    assert!(bar(&shown).is_none() && !is_held(&mut shown));
    // The gallery is there again, with the keyboard on the theme.
    assert_eq!(shown.at().as_ref(), names.first());
    assert_eq!(shown.memory(), remembered);
    assert!(asked_for_none(&shown), "nobody counts it");
}

#[gpui_kit::test]
fn a_theme_that_is_kept_stays_and_is_counted_once(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open(cx, community());
    let before = shown.settings();
    let names = tries_the_first(&mut shown);
    shown.press("enter");
    assert_eq!(shown.said(), ["kept"]);
    assert!(!is_held(&mut shown), "it is saved from now on");
    assert_eq!(
        shown.asked(&format!("community_theme {}.json", names[0].to_lowercase())),
        1
    );
    let last = shown.memory().worn.first().map(|worn| worn.name.clone());
    assert_eq!(last.as_ref(), names.first());
    assert_eq!(window_color(&shown.settings()), Some(color_of(&names[0])));
    // One press puts it all back.
    press_notice(&mut shown.visual, "trial-undo");
    assert_eq!(shown.settings(), before);
    assert_eq!(shown.memory().worn, Vec::new());
}

/// The theme that was on since that day was forgotten as one that was only tried.
#[gpui_kit::test]
fn what_was_worn_lately_is_as_it_was_with_the_look(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open(cx, community());
    let worn = |shown: &mut Shown| {
        let worn = shown.memory().worn.into_iter();
        worn.map(|worn| worn.name).collect::<Vec<_>>()
    };
    let names = tries_the_first(&mut shown);
    shown.press("enter");
    // The notice of that one goes.
    shown.visual.executor().advance_clock(Duration::from_secs(60));
    frames(&mut shown.visual);
    tries(&mut shown, 1);
    shown.press("enter");
    assert_eq!(worn(&mut shown), ["Meadow"]);
    press_notice(&mut shown.visual, "trial-undo");
    assert_eq!(window_color(&shown.settings()), Some(color_of(&names[0])));
    assert_eq!(worn(&mut shown), names[..1]);
}

#[gpui_kit::test]
fn the_arrows_put_on_what_hangs_beside_it_once_one_stops(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open(cx, community());
    let names = tries_the_first(&mut shown);
    shown.press("right");
    assert_eq!(
        window_color(&shown.settings()),
        Some(color_of(&names[0])),
        "one may be on the way to the next"
    );
    shown.press("right");
    shown.waits(STOPPED);
    assert_eq!(window_color(&shown.settings()), Some(color_of(&names[2])));
    // Round to the first again and on, and the gallery is back at the one that was seen last.
    shown.press("right");
    shown.press("right");
    shown.waits(STOPPED);
    shown.press("escape");
    assert_eq!(shown.at().as_ref(), names.get(1));
}

#[gpui_kit::test]
fn a_theme_that_is_kept_before_the_window_turns_to_it_is_the_one_that_is_on(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open(cx, community());
    let names = tries_the_first(&mut shown);
    shown.press("right");
    shown.press("enter");
    shown.waits(STOPPED);
    assert_eq!(window_color(&shown.settings()), Some(color_of(&names[1])));
    let last = shown.memory().worn.first().map(|worn| worn.name.clone());
    assert_eq!(last.as_ref(), names.get(1));
}

#[gpui_kit::test]
fn how_it_was_is_seen_in_between(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open(cx, community());
    let before = shown.settings();
    let names = tries_the_first(&mut shown);
    shown.click("trial-how-it-was");
    assert_eq!(shown.settings(), before);
    assert_eq!(
        by_id(&mut shown.visual, "trial-name").label(),
        Some("How it was before")
    );
    // What is kept is the theme, whatever is seen just then.
    shown.click("trial-keep");
    assert_eq!(window_color(&shown.settings()), Some(color_of(&names[0])));
}

#[gpui_kit::test]
fn a_theme_for_both_modes_is_worn_in_the_one_that_was_chosen(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open(cx, community());
    assert_eq!(shown.settings().theme, Theme::System);
    // Harbor is for the dark alone, and brings that along.
    tries(&mut shown, 0);
    assert!(!shown.has_id("trial-over"));
    shown.press("enter");
    assert_eq!(shown.settings().theme, Theme::Dark);
    // Tide is for both: what somebody chose is what there is again.
    tries(&mut shown, 3);
    assert_eq!(shown.settings().theme, Theme::System);
    let is_dark = |shown: &mut Shown| shown.visual.update(|_, cx| theme::is_dark(cx));
    let was = is_dark(&mut shown);
    shown.click("trial-over");
    assert_ne!(is_dark(&mut shown), was, "it is seen in the other one too");
    shown.click("trial-over");
    assert_eq!((is_dark(&mut shown), shown.settings().theme), (was, Theme::System));
    shown.press("enter");
    // Put back as it was, the dark is still Harbor's and nobody's choice.
    testing::settle_notifications(&mut shown.visual);
    let undo = shown.visual.update(|window, cx| {
        window.render_frame(cx);
        let all = window.find_all("trial-undo");
        all.iter().map(|undo| undo.bounds().center()).next_back()
    });
    testing::press_at(&mut shown.visual, undo.expect("there is a way back"), 1);
    frames(&mut shown.visual);
    assert_eq!(window_color(&shown.settings()), Some(color_of("Harbor")));
    assert_eq!(shown.settings().theme, Theme::Dark);
    tries(&mut shown, 3);
    assert_eq!(shown.settings().theme, Theme::System);
}

#[gpui_kit::test]
fn a_look_that_is_changed_while_a_theme_is_tried_on_is_ones_own(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open(cx, community());
    let names = tries_the_first(&mut shown);
    // As the Studio does before it changes anything.
    shown.visual.update(|_, cx| keep::settle(cx));
    frames(&mut shown.visual);
    assert_eq!((shown.said(), bar(&shown).is_none()), (vec!["kept"], true));
    assert_eq!(window_color(&shown.settings()), Some(color_of(&names[0])));
    assert!(!is_held(&mut shown));
    assert!(asked_for_none(&shown), "it isn't the theme any more");
}

#[gpui_kit::test]
fn a_theme_that_was_only_tried_goes_with_the_bar(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open(cx, community());
    let before = shown.settings();
    tries_the_first(&mut shown);
    // Its window closes, say.
    let window = shown.window.clone();
    window.update(&mut shown.visual, |shows, cx| {
        shows.trial = None;
        cx.notify();
    });
    frames(&mut shown.visual);
    assert_eq!(shown.settings(), before);
    assert!(!is_held(&mut shown));
}

#[gpui_kit::test]
fn the_wall_goes_along_to_the_theme_that_was_tried_last(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open(cx, many(60));
    let names = shown.hang();
    shown.press("space");
    for _ in 0..40 {
        shown.press("right");
    }
    shown.waits(STOPPED);
    shown.press("escape");
    assert_eq!(shown.at().as_ref(), names.get(40));
    assert!(shown.went_to(&names[40]));
}

#[gpui_kit::test]
fn a_double_click_on_a_poster_in_the_bar_goes_to_that_one(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open(cx, many(20));
    let names = shown.hang();
    shown.press("space");
    let at = by_id(&mut shown.visual, ("trial-poster", 6_usize)).bounds().center();
    // The posters have moved on by the second press, and the next one goes to the one that is there by then.
    for (clicks, nth) in [(1, 6), (2, 6), (1, 8)] {
        shown.press_place(at, clicks);
        let name = by_id(&mut shown.visual, "trial-name").label().map(str::to_owned);
        assert_eq!(name.as_ref(), names.get(nth), "{clicks}");
    }
}

#[gpui_kit::test]
fn the_second_press_of_a_double_click_on_the_bar_does_nothing_in_the_gallery(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open(cx, community());
    tries_the_first(&mut shown);
    let at = shown.middle("trial-off");
    shown.press_place(at, 1);
    assert!(bar(&shown).is_none());
    // The orders are chosen at that place by now.
    shown.press_place(at, 2);
    assert!(!shown.has_menu());
    shown.press_place(at, 1);
    assert!(shown.has_menu());
}

#[gpui_kit::test]
fn the_look_there_is_now_stays_itself_in_its_room_while_a_theme_is_tried_on(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open_with(cx, community(), own_look());
    shown.show(Section::Yours);
    shown.press("enter");
    shown.gallery(|gallery, _, cx| {
        let harbor = Work::listed(gallery.shelf.themes(), 0);
        gallery.change_mix(cx, |mix| mix.take_from(Part::Colors, harbor));
    });
    shown.press("space");
    assert_eq!(window_color(&shown.settings()), Some(color_of("Harbor")));
    let own = |shown: &mut Shown| {
        shown.gallery(|gallery, _, _| {
            let own = gallery.room.as_ref().and_then(Room::own).expect("one is in a room");
            own.theme().style.dark.window.map(Fill::middle)
        })
    };
    // Another list comes meanwhile.
    let mut newer = community();
    newer[0].downloads += 1;
    shown.gallery(|gallery, window, cx| gallery.hang(newer.into(), window, cx));
    assert_eq!(own(&mut shown), Some(Color(PLUM)));
    shown.press("escape");
    assert_eq!(own(&mut shown), Some(Color(PLUM)));
}

#[gpui_kit::test]
fn the_bar_has_room_for_what_there_is_to_do_in_any_window(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open(cx, community());
    tries_the_first(&mut shown);
    let bar = bar(&shown).expect("a theme is tried on");
    for wide in [1400., 900., 700., 520.] {
        shown.visual.simulate_resize(size(px(wide), px(500.)));
        // As large as it is, and small.
        for _ in 0..2 {
            frames(&mut shown.visual);
            let mut last = px(0.);
            for id in [
                "trial-before",
                "trial-after",
                "trial-how-it-was",
                "trial-fold",
                "trial-off",
                "trial-keep",
            ] {
                let bounds = by_id(&mut shown.visual, id).bounds();
                assert!(
                    bounds.left() >= last && bounds.right() <= px(wide),
                    "{wide}: {id} {bounds:?}"
                );
                last = bounds.right();
            }
            shown.visual.update(|_, cx| bar.update(cx, Trial::fold));
        }
    }
}

#[gpui_kit::test]
fn a_key_that_is_held_down_keeps_nothing_nobody_has_seen(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open(cx, community());
    dark_ones(&mut shown);
    shown.press("enter");
    for _ in 0..6 {
        holds(&mut shown, "enter");
    }
    assert!(bar(&shown).is_some(), "it is tried on, and that is all");
    assert_eq!((shown.said(), asked_for_none(&shown)), (Vec::new(), true));
    shown.press("enter");
    assert_eq!(shown.said(), ["kept"]);
}

#[gpui_kit::test]
fn a_theme_that_names_no_material_is_worn_over_the_persons_own(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut themes = community();
    themes[0].theme.backdrop = Some(Backdrop::Solid);
    let mut own = own_look();
    own.settings.backdrop = Backdrop::Mica;
    let mut shown = open_with(cx, themes, own);
    tries(&mut shown, 0);
    assert_eq!(shown.settings().backdrop, Backdrop::Solid);
    shown.press("right");
    shown.waits(STOPPED);
    assert_ne!(window_color(&shown.settings()), Some(color_of("Harbor")));
    assert_eq!(shown.settings().backdrop, Backdrop::Mica);
}

#[gpui_kit::test]
fn a_theme_that_glint_thought_of_is_saved_once_it_is_kept(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open(cx, community());
    let before = shown.settings();
    shown.show(Section::Ideas);
    let first = shown.hang().remove(0);
    shown.press("space");
    shown.press("enter");
    assert_eq!((shown.said(), saved(&mut shown)), (vec!["kept"], vec![first.clone()]));
    assert_eq!(shown.memory().worn.first().map(|worn| worn.name.clone()), Some(first));
    assert!(asked_for_none(&shown));
    // It goes again with the press that puts all back.
    press_notice(&mut shown.visual, "trial-undo");
    assert_eq!(shown.settings(), before);
    assert_eq!(shown.memory().worn, Vec::new());
}

#[gpui_kit::test]
fn a_look_without_a_name_is_called_something(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open_with(cx, community(), own_look());
    shown.show(Section::Yours);
    shown.press("enter");
    shown.gallery(|gallery, _, cx| {
        let harbor = Work::listed(gallery.shelf.themes(), 0);
        gallery.change_mix(cx, |mix| mix.take_from(Part::Files, harbor));
    });
    shown.gallery(Gallery::try_on_from_room);
    frames(&mut shown.visual);
    let name = by_id(&mut shown.visual, "trial-name").label().map(str::to_owned);
    assert_eq!(name.as_deref(), Some("A look of your own"));
    shown.press("enter");
    assert_eq!(saved(&mut shown), ["My theme"]);
}

#[gpui_kit::test]
fn windows_previewers_are_there_while_a_theme_is_tried_on(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open(cx, community());
    assert!(is_covered(), "they would be over the gallery");
    tries_the_first(&mut shown);
    assert!(!is_covered());
    shown.press("escape");
    assert!(is_covered());
}

#[gpui_kit::test]
fn a_look_that_is_changed_in_settings_while_it_is_tried_on_stays(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open(cx, community());
    let before = shown.settings();
    let names = tries_the_first(&mut shown);
    shown
        .visual
        .update(|_, cx| state::update(cx, |s| "Consolas".clone_into(&mut s.font)));
    frames(&mut shown.visual);
    assert_eq!((shown.said(), bar(&shown).is_none()), (vec!["kept"], true));
    let s = shown.settings();
    assert_eq!(
        (s.font.as_str(), window_color(&s)),
        ("Consolas", Some(color_of(&names[0])))
    );
    assert!(!is_held(&mut shown), "that is what is saved");
    // Put back as it was, and what was changed isn't lost.
    press_notice(&mut shown.visual, "trial-undo");
    assert_eq!(shown.settings(), before);
    let kept = shown.visual.update(|_, cx| cx.global::<Kept>().before.clone());
    assert_eq!(kept.map(|look| look.font).as_deref(), Some("Consolas"));
}

#[gpui_kit::test]
fn what_changes_nothing_of_the_look_leaves_it_tried_on(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open(cx, community());
    tries_the_first(&mut shown);
    shown.visual.update(|_, cx| {
        state::update(cx, |s| {
            s.show_hidden = !s.show_hidden;
            s.themes.push(theme("Cabin", None, PLUM));
        });
    });
    frames(&mut shown.visual);
    shown.press("f8");
    shown.click("trial-how-it-was");
    shown.click("trial-how-it-was");
    assert!(bar(&shown).is_some() && is_held(&mut shown));
}

#[gpui_kit::test]
fn the_look_from_before_is_brought_back_while_another_theme_is_tried_on(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open_with(cx, community(), own_look());
    shown
        .visual
        .update(|_, cx| keep::put_on(&community().remove(0).theme, cx));
    tries(&mut shown, 2);
    // As the row in Settings does that has it.
    shown.visual.update(|_, cx| keep::go_back(cx));
    frames(&mut shown.visual);
    assert_eq!((shown.said(), bar(&shown).is_none()), (vec!["kept"], true));
    let own = own_look().settings;
    let look = |s: &Settings| (s.theme, s.style.clone());
    assert_eq!(look(&shown.settings()), look(&own));
    let saved = shown
        .visual
        .update(|_, cx| persistence::app(cx).map(|app| app.settings.clone()));
    assert_eq!(saved.as_ref().map(look), Some(look(&own)), "it is what is saved again");
    assert!(!is_held(&mut shown));
}

#[gpui_kit::test]
fn a_theme_that_is_kept_in_its_other_mode_leaves_the_persons_own_to_come_back(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open(cx, community());
    // Tide is for both modes.
    tries(&mut shown, 3);
    shown.click("trial-over");
    let other = shown.settings().theme;
    assert_ne!(other, Theme::System);
    shown.press("enter");
    assert_eq!(shown.settings().theme, other);
    tries(&mut shown, 3);
    assert_eq!(shown.settings().theme, Theme::System);
}
