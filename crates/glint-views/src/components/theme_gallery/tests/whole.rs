//! Tests of the drawings that the community's list leaves out of its themes.

use super::*;
use glint_model::style::{Fill, Part};

/// The color of Harbor's window, in [`community`].
const HARBOR: Color = Color([12, 24, 96]);
/// How the backend is asked for its drawing.
const HARBORS: &str = "whole_theme harbor.json";

/// [`community`], where Harbor is listed without its drawing, and Harbor with it.
fn with_drawings_left_out() -> (Vec<Listed>, ThemeFile) {
    let mut themes = community();
    themes[0].partial = true;
    let mut whole = themes[0].theme.clone();
    let svg = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 9 9\"><path d=\"M0 0h9v9H0z\"/></svg>";
    let drawing = Drawing::read(svg).expect("it reads");
    whole.style.drawings = Drawings::default().with(Drawings::SCENE, Some(drawing));
    (themes, whole)
}

/// Opens the gallery over [`with_drawings_left_out`]. The drawing is on its way until what this gives too is dropped.
fn open_with_a_drawing_on_its_way(cx: &mut TestAppContext) -> (Shown, async_channel::Sender<()>) {
    let (themes, whole) = with_drawings_left_out();
    let fake = Fake::new();
    let (sender, held) = async_channel::bounded(1);
    *lock(&fake.community) = Some(themes);
    *lock(&fake.whole_themes) = vec![("harbor.json".to_owned(), whole)];
    *lock(&fake.holds_whole_themes) = Some(held);
    let shown = open_over(cx, fake, AppState::default(), |_| {});
    assert_eq!(shown.asked(HARBORS), 1);
    (shown, sender)
}

/// Opens the gallery over [`with_drawings_left_out`]. The drawing can't be had yet.
fn open_with_drawings_that_are_hidden(cx: &mut TestAppContext) -> Shown {
    let (themes, whole) = with_drawings_left_out();
    let fake = Fake::new();
    *lock(&fake.community) = Some(themes);
    *lock(&fake.whole_themes) = vec![("harbor.json".to_owned(), whole)];
    *lock(&fake.hides_whole_themes) = true;
    open_over(cx, fake, AppState::default(), |_| {})
}

/// The drawing can be had from here on, but it comes only once what this gives is dropped.
fn held_back(shown: &Shown) -> async_channel::Sender<()> {
    let (sender, held) = async_channel::bounded(1);
    *lock(&shown.fake.hides_whole_themes) = false;
    *lock(&shown.fake.holds_whole_themes) = Some(held);
    sender
}

/// What was held back is here.
fn comes(shown: &mut Shown, held: async_channel::Sender<()>) {
    *lock(&shown.fake.holds_whole_themes) = None;
    drop(held);
    frames(&mut shown.visual);
}

/// How many drawings the look there is now has.
fn drawings(shown: &mut Shown) -> usize {
    shown.settings().style.drawings.iter().count()
}

/// Tries the `nth` theme on, from the wall.
fn tries(shown: &mut Shown, nth: usize) {
    shown.gallery(|gallery, window, cx| {
        let work = Work::listed(gallery.shelf.themes(), nth);
        gallery.try_on(&work, window, cx);
    });
    frames(&mut shown.visual);
}

/// Has that `part` be Harbor's, of the theme in whose room one is.
fn mixes(shown: &mut Shown, part: Part) {
    shown.gallery(|gallery, _, cx| {
        let harbor = Work::listed(gallery.shelf.themes(), 0);
        gallery.change_mix(cx, |mix| mix.take_from(part, harbor));
    });
    frames(&mut shown.visual);
}

/// Harbor's color as the gallery has it, and how many drawings.
fn harbor_there(shown: &mut Shown) -> (Option<Color>, usize) {
    shown.gallery(|gallery, _, _| {
        let harbor = gallery.shelf.place("harbor.json").expect("it is listed");
        let harbor = gallery.looks.theme(&Work::listed(gallery.shelf.themes(), harbor));
        let color = harbor.style.dark.window.map(Fill::middle);
        (color, harbor.style.drawings.iter().count())
    })
}

/// Whether a theme is tried on.
fn is_tried(shown: &Shown) -> bool {
    shown.window.read_with(&shown.visual, |shows, _| shows.trial.is_some())
}

#[gpui_kit::test]
fn a_theme_without_its_drawings_is_given_away_with_them_or_not_at_all(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let dir = Scratch::new("theme-files");
    let out = dir.join("harbor.json");
    let (themes, whole) = with_drawings_left_out();
    let mut shown = open(cx, themes);
    shown.click("gallery-dark");
    // They can't be had.
    let said = testing::notices(&mut shown.visual);
    shown.menu("gallery-poster-harbor.json", "Export");
    assert_eq!(testing::notices(&mut shown.visual), said + 1);
    shown.menu("gallery-poster-harbor.json", "Change it in the Studio");
    assert_eq!((shown.said(), shown.settings().style), (Vec::new(), Style::default()));
    shown.visual.update(WindowExt::clear_notifications);
    testing::settle_notifications(&mut shown.visual);
    *lock(&shown.fake.whole_themes) = vec![("harbor.json".to_owned(), whole.clone())];
    fake::answer_with(vec![Ok(vec![out.display().to_string()])]);
    shown.menu("gallery-poster-harbor.json", "Export");
    testing::settle(&mut shown.visual, "the file is written", |_| out.exists());
    let written = std::fs::read_to_string(&out).expect("a file");
    assert_eq!(ThemeFile::parse(&written), Ok(whole));
}

#[gpui_kit::test]
fn a_theme_that_is_listed_without_its_drawings_gets_them_and_nobody_counts_that(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (themes, whole) = with_drawings_left_out();
    let mut shown = open(cx, themes);
    shown.click("gallery-dark");
    let drawings = |shown: &mut Shown| {
        shown.gallery(|gallery, _, cx| {
            let works = gallery.works(cx);
            let harbor = works
                .iter()
                .find(|work| work.file() == "harbor.json")
                .expect("it hangs");
            gallery.looks.theme(harbor).style.drawings.iter().count()
        })
    };
    // They can't be had at first. Who asks for the list again asks for them again too.
    assert_eq!((drawings(&mut shown), shown.asked("whole_theme harbor.json")), (0, 1));
    *lock(&shown.fake.whole_themes) = vec![("harbor.json".to_owned(), whole.clone())];
    shown.press("f5");
    assert_eq!((drawings(&mut shown), shown.asked("whole_theme harbor.json")), (1, 2));
    shown.press("f5");
    assert_eq!(shown.asked("whole_theme harbor.json"), 2, "they are here");
    assert_eq!(shown.asked("community_theme harbor.json"), 0);
    // It is known as the one that is on, though the list doesn't have all of it.
    shown.visual.update(|_, cx| keep::put_on(&whole, cx));
    frames(&mut shown.visual);
    assert!(shown.has("Harbor by Mara, On now"));
    shown.show(Section::Yours);
    assert_eq!(shown.hang().first().map(String::as_str), Some("Harbor"));
}

#[gpui_kit::test]
fn a_theme_that_is_kept_before_its_drawings_are_here_gets_them(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open_with_drawings_that_are_hidden(cx);
    tries(&mut shown, 0);
    let color = shown.settings().style.dark.window.map(Fill::middle);
    assert_eq!((color, drawings(&mut shown)), (Some(HARBOR), 0));
    shown.press("enter");
    assert_eq!(shown.asked("community_theme harbor.json"), 1);
    assert_eq!((drawings(&mut shown), shown.settings().theme), (1, Theme::Dark));
}

/// Asks for Harbor in the Studio, with the menu that is there or that of its poster. It waits for the drawing, which isn't
/// here any more and comes once what this gives is dropped.
fn asks_for_the_studio(shown: &mut Shown) -> async_channel::Sender<()> {
    let held = held_back(shown);
    shown.gallery(|gallery, _, _| gallery.looks = Looks::default());
    if shown.has_menu() {
        shown.choose("Change it in the Studio");
    } else {
        shown.menu("gallery-poster-harbor.json", "Change it in the Studio");
    }
    let waits = by_id(&mut shown.visual, "gallery-waits");
    assert_eq!(
        (waits.role(), waits.live(), waits.label()),
        (Some(Role::Status), Some(Live::Polite), Some("Getting its drawings…"))
    );
    assert_eq!(shown.said(), Vec::<&str>::new());
    held
}

/// Somebody has gone on to something else: what waited isn't done once the drawing comes.
fn went_on(shown: &mut Shown, held: async_channel::Sender<()>) {
    assert!(!shown.has_id("gallery-waits"));
    comes(shown, held);
    assert_eq!((shown.said(), shown.settings().style), (Vec::new(), Style::default()));
    assert_eq!(harbor_there(shown), (Some(HARBOR), 1));
}

#[gpui_kit::test]
fn what_waits_for_drawings_is_done_once_they_are_here_unless_one_goes_on(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open_with_drawings_that_are_hidden(cx);
    shown.click("gallery-dark");
    // Escape takes it back, and nothing else.
    let held = asks_for_the_studio(&mut shown);
    shown.press("escape");
    assert_eq!(shown.hang_sorted(), ["Ember", "Harbor", "Tide"]);
    went_on(&mut shown, held);
    // Who goes elsewhere doesn't want it any more: into a room and out of it, to other themes, or to one that is tried on.
    let held = asks_for_the_studio(&mut shown);
    shown.click("gallery-poster-ember.json");
    assert_eq!(shown.room().as_deref(), Some("Ember"));
    went_on(&mut shown, held);
    shown.click("gallery-back");
    shown.click("gallery-poster-harbor.json");
    shown.click("room-more");
    let held = asks_for_the_studio(&mut shown);
    shown.click("gallery-back");
    went_on(&mut shown, held);
    let held = asks_for_the_studio(&mut shown);
    shown.click("gallery-moves");
    went_on(&mut shown, held);
    shown.click("gallery-moves");
    let held = asks_for_the_studio(&mut shown);
    tries(&mut shown, 2);
    shown.press("escape");
    went_on(&mut shown, held);
    let held = asks_for_the_studio(&mut shown);
    comes(&mut shown, held);
    assert_eq!((shown.said(), drawings(&mut shown)), (vec!["studio"], 1));
    assert!(!shown.has_id("gallery-waits"));
}

#[gpui_kit::test]
fn what_waits_on_a_wall_is_left_with_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open_with_drawings_that_are_hidden(cx);
    shown.gallery(|gallery, _, cx| {
        let harbor = Work::listed(gallery.shelf.themes(), 0);
        gallery.like(&harbor, cx);
    });
    let held = asks_for_the_studio(&mut shown);
    shown.click("gallery-section-2");
    went_on(&mut shown, held);
    // Harbor is among one's own as a favorite. Of those there are other kinds.
    let held = asks_for_the_studio(&mut shown);
    shown.click("gallery-kind-1");
    went_on(&mut shown, held);
}

#[gpui_kit::test]
fn what_is_asked_for_more_than_once_while_it_waits_is_done_once(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut shown, held) = open_with_a_drawing_on_its_way(cx);
    shown.click("gallery-dark");
    for _ in 0..3 {
        shown.menu("gallery-poster-harbor.json", "Change it in the Studio");
        assert!(shown.has_id("gallery-waits"));
    }
    comes(&mut shown, held);
    assert_eq!((shown.said(), drawings(&mut shown)), (vec!["studio"], 1));
    assert_eq!(shown.asked(HARBORS), 1, "it was on its way already");
}

#[gpui_kit::test]
fn the_drawings_of_the_theme_that_was_in_that_file_before_are_not_its_own(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut shown, held) = open_with_a_drawing_on_its_way(cx);
    let newer = Color([90, 10, 60]);
    let (mut themes, _) = with_drawings_left_out();
    themes[0].theme.style.dark.window = Some(newer.into());
    let mut whole = themes[0].theme.clone();
    whole.style.drawings = with_drawings_left_out().1.style.drawings;
    *lock(&shown.fake.community) = Some(themes);
    *lock(&shown.fake.whole_themes) = vec![("harbor.json".to_owned(), whole)];
    shown.press("f5");
    assert_eq!(harbor_there(&mut shown), (Some(newer), 0));
    comes(&mut shown, held);
    assert_eq!(harbor_there(&mut shown), (Some(newer), 1));
    assert_eq!(shown.asked(HARBORS), 2);
}

#[gpui_kit::test]
fn a_mix_has_the_drawings_of_the_themes_it_is_of(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open_with_drawings_that_are_hidden(cx);
    shown.click("gallery-dark");
    // Ember with what is behind Harbor's window, which is a drawing.
    shown.click("gallery-poster-ember.json");
    mixes(&mut shown, Part::Background);
    let said = testing::notices(&mut shown.visual);
    shown.press("enter");
    assert!(!is_tried(&shown), "it isn't all there");
    assert_eq!(testing::notices(&mut shown.visual), said + 1);
    let held = held_back(&shown);
    shown.press("enter");
    assert!(shown.has_id("gallery-waits") && !is_tried(&shown));
    // It is another mix by the time they are here.
    mixes(&mut shown, Part::Colors);
    comes(&mut shown, held);
    assert!(!is_tried(&shown));
    shown.press("enter");
    assert!(is_tried(&shown));
    let color = shown.settings().style.dark.window.map(Fill::middle);
    assert_eq!((color, drawings(&mut shown)), (Some(HARBOR), 1));
}

#[gpui_kit::test]
fn a_mix_goes_to_the_studio_with_the_drawings_of_the_themes_it_is_of(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut shown, held) = open_with_a_drawing_on_its_way(cx);
    shown.click("gallery-dark");
    shown.click("gallery-poster-ember.json");
    mixes(&mut shown, Part::Background);
    shown.click("room-more");
    shown.choose("Change it in the Studio");
    assert!(shown.has_id("gallery-waits") && shown.said().is_empty());
    comes(&mut shown, held);
    assert_eq!((shown.said(), drawings(&mut shown)), (vec!["studio"], 1));
}

#[gpui_kit::test]
fn a_mix_waits_for_what_a_newer_list_leaves_out_too(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut shown, held) = open_with_a_drawing_on_its_way(cx);
    shown.click("gallery-dark");
    shown.click("gallery-poster-ember.json");
    mixes(&mut shown, Part::Background);
    shown.press("enter");
    assert!(shown.has_id("gallery-waits"));
    // Ember has a folder of its own by now, which that list doesn't have either.
    let (mut themes, harbor) = with_drawings_left_out();
    themes[2].theme.about = "With folders".to_owned();
    themes[2].partial = true;
    let mut ember = themes[2].theme.clone();
    let folder = harbor.style.drawings.iter().next().map(|(_, drawing)| drawing.clone());
    ember.style.drawings = Drawings::default().with(Drawings::FOLDER, folder);
    *lock(&shown.fake.community) = Some(themes);
    lock(&shown.fake.whole_themes).push(("ember.json".to_owned(), ember));
    shown.press("f5");
    assert!(shown.has_id("gallery-waits") && !is_tried(&shown));
    comes(&mut shown, held);
    assert!(is_tried(&shown));
    assert_eq!(drawings(&mut shown), 2);
}

#[gpui_kit::test]
fn a_menu_that_is_open_once_a_theme_is_tried_on_is_gone_after_that(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut shown, held) = open_with_a_drawing_on_its_way(cx);
    shown.click("gallery-dark");
    shown.click("gallery-poster-ember.json");
    mixes(&mut shown, Part::Background);
    shown.press("enter");
    shown.click("room-more");
    assert!(shown.has_menu());
    comes(&mut shown, held);
    assert!(is_tried(&shown));
    shown.press("escape");
    assert!(!is_tried(&shown) && !shown.has_menu());
}

#[gpui_kit::test]
fn a_look_back_at_how_it_was_leaves_the_drawings_on_their_way(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open_with_drawings_that_are_hidden(cx);
    let held = held_back(&shown);
    tries(&mut shown, 0);
    shown.click("trial-how-it-was");
    shown.click("trial-how-it-was");
    assert_eq!(drawings(&mut shown), 0);
    comes(&mut shown, held);
    assert_eq!(drawings(&mut shown), 1);
}

#[gpui_kit::test]
fn the_smallest_window_has_room_for_the_sign_that_drawings_are_on_their_way(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open_with_drawings_that_are_hidden(cx);
    // How many are one's own is said at the top too, and that the list there is isn't the newest.
    shown
        .visual
        .update(|_, cx| state::update(cx, |s| *s = with_two_saved()));
    *lock(&shown.fake.community) = None;
    shown.press("f5");
    shown.click("gallery-dark");
    assert!(shown.has_id("gallery-old"));
    let held = held_back(&shown);
    shown.menu("gallery-poster-harbor.json", "Export");
    has_room_at_the_top(&mut shown, "gallery-waits");
    assert!(!shown.has_id("gallery-old"));
    shown.press("escape");
    has_room_at_the_top(&mut shown, "gallery-old");
    drop(held);
}

/// Looks whether nothing in the bar at the top is over anything else in any window, where that `sign` is there too.
fn has_room_at_the_top(shown: &mut Shown, sign: &'static str) {
    for rtl in [false, true] {
        testing::set_rtl(rtl);
        for wide in [520., 820., 1400.] {
            shown.visual.simulate_resize(size(px(wide), px(360.)));
            frames(&mut shown.visual);
            let of = |id| by_id(&mut shown.visual, id).bounds();
            let mut parts = [
                "gallery-way",
                "gallery-sections",
                sign,
                "gallery-find",
                "window-controls",
            ]
            .map(of);
            parts.sort_by_key(Bounds::left);
            assert!(parts[4].right() <= px(wide), "{wide}: {parts:?}");
            for [one, next] in parts.array_windows() {
                assert!(one.right() <= next.left(), "{wide}: {parts:?}");
            }
        }
    }
    testing::set_rtl(false);
}
