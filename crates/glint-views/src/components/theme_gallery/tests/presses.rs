//! Tests of where a press goes: the second one of a double click to nothing that is under the pointer only since the
//! first, and each to what it is meant for, whatever has the keyboard.

use super::*;
use glint_model::style::Part;

/// All that a press can change, in words.
fn state_of(shown: &mut Shown) -> String {
    let (said, has_menu) = (shown.said(), shown.has_menu());
    shown.gallery(|gallery, _, _| {
        let room = gallery.room.as_ref();
        let room = room.map(|room| (room.key(), room.opened, room.work().map(Work::key)));
        let wall = (gallery.section, gallery.order, &gallery.sought, &gallery.liked);
        format!("{:?}", (wall, has_menu, room, said))
    })
}

/// Double-clicks the place `at`. The first press does something after which something else is there: with that the
/// second one does nothing, as the next one would.
fn is_heard_once(shown: &mut Shown, at: Point<Pixels>) {
    let before = state_of(shown);
    shown.press_place(at, 1);
    let after = state_of(shown);
    assert_ne!(after, before, "it is pressed");
    shown.press_place(at, 2);
    assert_eq!(state_of(shown), after);
    shown.press_place(at, 1);
    assert_ne!(state_of(shown), after, "something else is there");
}

#[gpui_kit::test]
fn an_entry_of_a_menu_is_chosen_once(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open(cx, many(60));
    shown.click("gallery-order");
    let order = shown.entry(1);
    is_heard_once(&mut shown, order);
    shown.press("escape");
    // To like a theme, in its menu.
    let poster = shown.middle("gallery-poster-theme-7.json");
    shown.press_other(poster, 1);
    let like = shown.entry(1);
    is_heard_once(&mut shown, like);
}

#[gpui_kit::test]
fn what_moves_the_wall_is_pressed_once(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open(cx, many(60));
    shown.click("gallery-dark");
    let clear = shown.middle("settings-button-gallery-clear");
    is_heard_once(&mut shown, clear);
    shown.press("escape");
    // The words go too where the keyboard goes to the wall, which it does with a press beside them or between two posters.
    let second = SharedString::from(poster_of(&shown.hang()[1]));
    let place = |shown: &mut Shown, is_beside: bool| {
        if is_beside {
            return shown.middle("gallery-word-warm") + point(px(400.), px(0.));
        }
        let poster = by_id(&mut shown.visual, second.clone()).bounds();
        point(poster.center().x, poster.bottom() + px(4.))
    };
    for is_beside in [true, false] {
        for other in [false, true] {
            shown.press("ctrl-f");
            let at = place(&mut shown, is_beside);
            for clicks in [1, 2] {
                if other {
                    shown.press_other(at, clicks);
                } else {
                    shown.press_place(at, clicks);
                }
                assert!(!shown.has_id("gallery-word-warm"));
                assert_eq!((shown.room(), shown.has_menu()), (None, false));
            }
            shown.press_place(at, 1);
            assert!(shown.room().is_some(), "there is a poster");
            shown.press("escape");
        }
    }
}

#[gpui_kit::test]
fn the_poster_that_leads_to_ideas_is_pressed_once(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open(cx, community());
    let at = shown.middle("gallery-poster-made:invite-");
    is_heard_once(&mut shown, at);
}

#[gpui_kit::test]
fn what_is_pressed_in_a_room_is_pressed_once(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open(cx, many(60));
    shown.press("enter");
    // A part opens, and the one that was open over it closes.
    shown.click("room-part-colors");
    let row = shown.middle("room-part-background");
    is_heard_once(&mut shown, row);
    // The colors are another theme's, and what was said of the theme's own goes from over them.
    shown.press("escape");
    shown.press("enter");
    shown.click("room-part-colors");
    let other = by_id(&mut shown.visual, ("room-other-colors", 9_usize))
        .bounds()
        .center();
    is_heard_once(&mut shown, other);
    // A theme that is like it.
    shown.press("escape");
    shown.press("enter");
    shown.press("end");
    let like = shown.gallery(|gallery, _, _| gallery.room.as_ref()?.alike.first().map(Work::key));
    let like = shown.middle(&format!("room-like-{}", like.expect("some are like it")));
    is_heard_once(&mut shown, like);
}

#[gpui_kit::test]
fn a_look_of_ones_own_is_saved_once(cx: &mut TestAppContext) {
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
    // At the button's foot, where the one under it moves to.
    let at = shown.middle("settings-button-gallery-save") + point(px(0.), px(8.));
    for clicks in [1, 2] {
        shown.press_place(at, clicks);
        assert_eq!((shown.settings().themes.len(), shown.said()), (1, Vec::new()));
    }
    shown.press_place(at, 1);
    assert_eq!(shown.said(), ["studio"]);
}

#[gpui_kit::test]
fn a_favorite_that_goes_from_the_wall_leaves_the_next_one(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let saved = AppState {
        theme_memory: ThemeMemory {
            favorites: ["tide", "harbor", "ember"].map(|name| format!("{name}.json")).to_vec(),
            ..ThemeMemory::default()
        },
        ..AppState::default()
    };
    let mut shown = open_with(cx, community(), saved);
    shown.show(Section::Yours);
    let poster = shown.middle("gallery-poster-tide.json");
    shown.visual.simulate_mouse_move(poster, None, Modifiers::default());
    frames(&mut shown.visual);
    let heart = shown.middle("gallery-like");
    is_heard_once(&mut shown, heart);
    // On the other walls it stays, and each press is meant for it.
    shown.show(Section::Community);
    shown.click("gallery-dark");
    let poster = shown.middle("gallery-poster-tide.json");
    shown.visual.simulate_mouse_move(poster, None, Modifiers::default());
    frames(&mut shown.visual);
    let heart = shown.middle("gallery-like");
    let liked = shown.memory().favorites;
    for clicks in [1, 2] {
        shown.press_place(heart, clicks);
    }
    assert_eq!(shown.memory().favorites, liked);
}

#[gpui_kit::test]
fn a_press_beside_a_menu_is_a_press_of_what_is_there(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open(cx, community());
    shown.click("gallery-order");
    let dark = shown.middle("gallery-dark");
    let is_dark = |shown: &mut Shown| shown.gallery(|gallery, _, _| gallery.sought.dark);
    shown.press_place(dark, 1);
    assert_eq!(is_dark(&mut shown), Some(true));
    shown.press_place(dark, 2);
    assert_eq!(is_dark(&mut shown), None, "both were meant for it");
    // A box has the keyboard from then on.
    shown.show(Section::Yours);
    shown.press("enter");
    shown.click("room-more");
    let name = testing::element(&mut shown.visual, "Name of the theme").expect("there is a box for it");
    // The menu is over the rest of it.
    shown.press_place(name.bounds().left_center() + point(px(12.), px(0.)), 1);
    assert!(!shown.has_menu());
    shown.types("Plum");
    assert_eq!(
        (shown.room().as_deref(), shown.sought()),
        (Some("Glint"), String::new())
    );
}

/// It closed under the press, and the release opened it again.
#[gpui_kit::test]
fn a_button_closes_the_menu_it_opened(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open(cx, community());
    for button in ["gallery-order", "room-more"] {
        if button == "room-more" {
            shown.click("gallery-open");
        }
        let bounds = by_id(&mut shown.visual, button).bounds();
        let edge = point(px(3.), px(3.));
        for place in [bounds.center(), bounds.origin + edge, bounds.bottom_right() - edge] {
            shown.press_place(place, 1);
            assert!(shown.has_menu(), "{button}");
            // It hides nothing of the button.
            shown.press_place(place, 1);
            assert!(!shown.has_menu(), "{button}");
            shown.visual.executor().advance_clock(Duration::from_secs(1));
        }
        assert!(shown.tabs_to(button), "{button}");
        shown.press("enter");
        assert!(shown.has_menu(), "{button}");
        shown.press("escape");
        let focused = by_id(&mut shown.visual, button).focused();
        assert_eq!((shown.has_menu(), focused), (false, Some(true)), "{button}");
    }
    assert_eq!(shown.said(), Vec::<&str>::new());
}

/// The menu that a press closes is only that button's own.
#[gpui_kit::test]
fn a_button_opens_its_menu_while_another_is_there(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open(cx, community());
    let poster = shown.middle("gallery-open");
    shown.press_other(poster, 1);
    assert!(shown.has_menu());
    shown.click("gallery-order");
    let checked = by_id(&mut shown.visual, ("menu-row", 0_usize));
    assert_eq!(checked.label(), Some("Popular"));
}

/// Every other poster had one.
#[gpui_kit::test]
fn the_theme_that_hangs_open_has_a_menu_too(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open(cx, community());
    let day = shown.hang().remove(0);
    let open_one = shown.middle("gallery-open");
    shown.press_other(open_one, 1);
    shown.choose("Try it on");
    let name = by_id(&mut shown.visual, "trial-name").label().map(str::to_owned);
    assert_eq!(name, Some(day));
    shown.press("escape");
    // The look there is now can be changed and exported. There is nothing in what nobody has made yet.
    shown.show(Section::Yours);
    let now = shown.middle("gallery-open");
    shown.press_other(now, 1);
    let first = by_id(&mut shown.visual, ("menu-row", 0_usize));
    assert_eq!(first.label(), Some("Change it in the Studio"));
    shown.press("escape");
    shown.show(Section::Community);
    shown.types("zzz");
    let invites = shown.middle("gallery-open");
    shown.press_other(invites, 1);
    assert!(!shown.has_menu());
}

#[gpui_kit::test]
fn a_poster_is_pressed_while_the_box_has_the_keyboard(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open(cx, community());
    let names = shown.hang();
    let second = poster_of(&names[1]);
    for (id, name) in [("gallery-open", &names[0]), (second.as_str(), &names[1])] {
        shown.press("ctrl-f");
        assert!(shown.has_id("gallery-word-warm"));
        shown.click(id);
        assert_eq!(shown.room().as_ref(), Some(name));
        shown.press("escape");
    }
    shown.press("ctrl-f");
    shown.click("gallery-poster-made:invite-");
    let is_on_the_wall =
        shown.gallery(|gallery, window, _| gallery.section == Section::Ideas && gallery.focus.is_focused(window));
    assert!(is_on_the_wall);
}

#[gpui_kit::test]
fn the_parts_of_a_theme_open_and_close(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open(cx, community());
    shown.press("enter");
    let opened = |shown: &mut Shown| shown.gallery(|gallery, _, _| gallery.room.as_ref()?.opened);
    for (part, is_open) in [("colors", true), ("shapes", true), ("shapes", false)] {
        shown.click(&format!("room-part-{part}"));
        assert_eq!(opened(&mut shown).is_some(), is_open, "{part}");
    }
    shown.click("room-part-files");
    assert_eq!(opened(&mut shown), Some(Part::Files));
}
