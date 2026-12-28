//! Tests of the dialog that sends a theme to the gallery, over a gallery that is played.

use super::*;
use crate::components::settings::tests::{Fake, lock, stand_in};
use crate::testing::{self, Host, by_id, click, has, has_id, press, type_into};
use glint_model::store::{AppState, ThemeMemory};
use glint_model::style::{Drawing, Drawings};
use gpui_kit::{TestAppContext, VisualTestContext};
use std::sync::Arc;

/// A window, and what was sent from it.
struct World {
    visual: VisualTestContext,
    fake: Arc<Fake>,
}

/// A theme for the light and the dark, with a drawing of its own.
fn cabin() -> ThemeFile {
    let drawing = Drawing::read(r##"<svg viewBox="0 0 8 8"><path fill="#c33" d="M0 0h8v8H0z"/></svg>"##);
    let mut theme = ThemeFile {
        name: "Cabin".to_owned(),
        about: "Snow behind the window".to_owned(),
        tags: vec!["calm".to_owned(), "deep snow".to_owned()],
        ..ThemeFile::default()
    };
    theme.style.drawings = Drawings::default().with(Drawings::SCENE, Some(drawing.expect("a drawing")));
    theme
}

/// A window in which [`cabin`] and one of somebody called Mara are saved, and the dialog for the first over it.
fn world(cx: &mut TestAppContext, memory: ThemeMemory) -> World {
    let fake = Arc::new(Fake::new());
    cx.update(|cx| {
        testing::init(cx);
        let mut app = AppState {
            theme_memory: memory,
            ..AppState::default()
        };
        let attic = ThemeFile::default().labeled("Attic", "Mara", "", "");
        app.settings.themes = vec![cabin(), attic];
        persistence::init_with(cx, app);
        stand_in(cx, &fake);
    });
    let (mut visual, _) = testing::open_window(cx, |_, cx| cx.new(|_| Host));
    visual.update(|window, cx| {
        window.activate_window();
        open(&cabin(), window, cx);
    });
    World { visual, fake }
}

impl World {
    /// Has the gallery answer so the next time.
    fn answers(&self, answer: Result<u64, OfferError>) {
        lock(&self.fake.offers).push_back(answer);
    }

    /// The themes that were sent, and with which keys.
    fn sent(&self) -> Vec<(ThemeFile, String)> {
        let offered = lock(&self.fake.offered).clone();
        let read = |(text, key): (String, String)| (ThemeFile::parse(&text).expect("a theme"), key);
        offered.into_iter().map(read).collect()
    }

    fn view(&mut self) -> Entity<Submit> {
        let open = self.visual.update(|_, cx| cx.global::<Open>().0.upgrade());
        open.expect("the dialog is open")
    }

    /// Types `text` into the box for the name.
    fn name(&mut self, text: &str) {
        let view = self.view();
        let name = view.read_with(&self.visual, |view, _| view.name.clone());
        type_into(&mut self.visual, &name, text);
    }

    fn send(&mut self) {
        click(&mut self.visual, "submit-theme-go");
    }

    fn memory(&mut self) -> ThemeMemory {
        self.visual.update(|_, cx| persistence::theme_memory(cx))
    }
}

#[gpui_kit::test]
fn a_theme_goes_out_whole_once_the_person_says_whose_it_is(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx, ThemeMemory::default());
    w.send();
    press(&mut w.visual, "enter");
    assert!(w.sent().is_empty(), "nobody has said yet that it is theirs");
    click(&mut w.visual, "submit-theme-theirs");
    w.name("  ");
    w.send();
    assert!(w.sent().is_empty(), "it has no name");
    w.name("Cabin in the snow");
    w.send();
    // Whoever made the last one has made this one, and a tag of two words stays one.
    let theme = ThemeFile {
        name: "Cabin in the snow".to_owned(),
        author: "Mara".to_owned(),
        ..cabin()
    };
    let (sent, key) = w.sent().pop().expect("it was sent");
    assert_eq!(sent, theme);
    let memory = w.memory();
    assert_eq!((memory.key.len(), &memory.key), (64, &key));
    assert_eq!(memory.sent_as("Cabin in the snow").map(|sent| sent.number), Some(7));
    // It has that name here too, or the next one sent would be another.
    let saved = w.visual.update(|_, cx| state::settings(cx).themes.clone());
    assert_eq!(saved[0], theme);
    assert_eq!(saved[1].name, "Attic");
    assert!(has(&mut w.visual, "The theme is sent"));
    click(&mut w.visual, "submit-theme-see");
    let page = "https://github.com/shadijhade/glint-themes/pull/7";
    assert_eq!(w.visual.opened_url().as_deref(), Some(page));
    press(&mut w.visual, "enter");
    assert!(!has_id(&mut w.visual, "submit-theme"), "Enter is done with it");
}

#[gpui_kit::test]
fn a_name_that_somebody_has_is_given_anew(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx, ThemeMemory::default());
    w.answers(Err(OfferError::Waits));
    w.answers(Ok(9));
    click(&mut w.visual, "submit-theme-words");
    w.send();
    assert!(has_id(&mut w.visual, "submit-theme-name"));
    let view = w.view();
    let is_in_name = |w: &mut World| {
        let name = view.read_with(&w.visual, |view, _| view.name.clone());
        w.visual.update(|window, cx| name.focus_handle(cx).is_focused(window))
    };
    assert!(is_in_name(&mut w), "the keyboard is where the name is typed");
    w.name("Attic");
    assert!(
        !has_id(&mut w.visual, "submit-theme-name"),
        "that was said of the other name"
    );
    press(&mut w.visual, "enter");
    let keys: Vec<String> = w.sent().into_iter().map(|(_, key)| key).collect();
    assert_eq!((keys.len(), keys.first()), (2, keys.last()), "the key stays the same");
    assert_eq!(w.memory().sent_as("attic").map(|sent| sent.number), Some(9));
    let names = w.visual.update(|_, cx| {
        let themes = &state::settings(cx).themes;
        themes.iter().map(|theme| theme.name.clone()).collect::<Vec<_>>()
    });
    assert_eq!(names, ["Cabin", "Attic"], "another one is called that here");
}

#[gpui_kit::test]
fn what_has_to_be_changed_is_said_and_another_way_is_offered_where_there_is_one(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx, ThemeMemory::default());
    let problems = (0..12).map(|nth| format!("Nothing shows the drawing \"d{nth}\"."));
    w.answers(Err(OfferError::Rules(problems.collect())));
    w.answers(Err(OfferError::Full));
    click(&mut w.visual, "submit-theme-theirs");
    w.send();
    assert!(has(&mut w.visual, "Something in the theme has to be changed first:"));
    assert!(has(&mut w.visual, "Nothing shows the drawing \"d7\"."));
    assert!(!has(&mut w.visual, "Nothing shows the drawing \"d8\"."));
    assert!(
        !has_id(&mut w.visual, "submit-theme-by-hand"),
        "GitHub wouldn't take it either"
    );
    w.send();
    assert!(!has_id(&mut w.visual, ("submit-theme-problem", 0_usize)));
    assert_eq!(w.memory().sent_as("Cabin"), None);
    click(&mut w.visual, "submit-theme-by-hand");
    assert!(!has_id(&mut w.visual, "submit-theme"));
    let (theme, _) = w.sent().pop().expect("it was sent");
    let copied = testing::clipboard_text(&mut w.visual).expect("a text");
    assert_eq!(ThemeFile::parse(&copied), Ok(theme));
    let opened = w.visual.opened_url().expect("a page");
    assert!(opened.ends_with("/new/master/themes?filename=cabin.json"), "{opened}");
}

#[gpui_kit::test]
fn one_that_was_sent_before_leads_to_where_it_is(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut memory = ThemeMemory::default();
    memory.has_sent("Cabin", 4);
    let mut w = world(cx, memory);
    click(&mut w.visual, "submit-theme-before");
    let page = "https://github.com/shadijhade/glint-themes/pull/4";
    assert_eq!(w.visual.opened_url().as_deref(), Some(page));
    w.name("Harbor");
    assert!(!has_id(&mut w.visual, "submit-theme-before"));
    // A plugin that asks once more doesn't take what is typed away.
    w.visual.update(|window, cx| open(&cabin(), window, cx));
    let view = w.view();
    let typed = view.read_with(&w.visual, |view, cx| view.name.read(cx).value());
    assert_eq!(typed, "Harbor");
    press(&mut w.visual, "escape");
    assert!(!has_id(&mut w.visual, "submit-theme"));
    w.visual.update(|window, cx| open(&cabin(), window, cx));
    assert!(
        has_id(&mut w.visual, "submit-theme-before"),
        "it can be asked for again"
    );
}

#[gpui_kit::test]
fn the_cover_is_before_the_boxes_whichever_way_is_read(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for rtl in [false, true] {
        let mut w = world(cx, ThemeMemory::default());
        testing::mirror(&mut w.visual, rtl);
        let whole = by_id(&mut w.visual, "submit-theme").bounds();
        let words = by_id(&mut w.visual, "submit-theme-words").bounds();
        let tick = by_id(&mut w.visual, "submit-theme-theirs").bounds();
        assert_eq!(tick.left() < words.left(), !rtl);
        assert!(words.right() <= whole.right() && words.left() >= whole.left());
        let buttons = ["submit-theme-cancel", "submit-theme-go"];
        let [cancel, submit] = buttons.map(|id| by_id(&mut w.visual, id).bounds());
        assert_eq!(cancel.left() < submit.left(), !rtl, "the main one is last");
    }
    testing::set_rtl(false);
}
