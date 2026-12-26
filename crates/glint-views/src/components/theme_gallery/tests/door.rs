//! Tests of the way from Settings into the gallery.

use super::*;
use crate::components::settings::{
    self,
    tests::{click, go_to, label_of, open_settings},
};
use crate::components::theme_gallery::works::WORN;
use std::path::Path;

/// What brings back the look from before.
const BACK: &str = "settings-button-theme-back";

/// Where in the gallery a press leads: to the room of a theme on one of the walls. `None` where that is the gallery itself.
type To = Option<(Section, String)>;

/// Settings on its page of themes.
struct Page {
    visual: VisualTestContext,
    fake: Arc<Fake>,
    /// Where each press led.
    went: Rc<RefCell<Vec<To>>>,
}

/// Opens it for somebody who has `settings`, and whose Glint knows the themes that were `kept` the last time.
fn open_page(cx: &mut TestAppContext, kept: Vec<Listed>, settings: Settings) -> Page {
    let fake = Fake::new();
    *lock(&fake.kept_themes) = kept;
    let fake = Arc::new(fake);
    let (mut visual, _) = open_settings(cx, &fake, None);
    let went = Rc::<RefCell<Vec<To>>>::default();
    visual.update(|_, cx| {
        state::update(cx, |s| *s = settings);
        let went = went.clone();
        cx.on_action(move |_: &actions::OpenThemes, cx| {
            let to = cx.try_global::<Begins>().and_then(|begins| begins.0.clone());
            went.borrow_mut()
                .push(to.map(|(section, key)| (section, key.to_string())));
        });
    });
    go_to(&mut visual, "themes");
    Page { visual, fake, went }
}

impl Page {
    /// Presses what is called `id`, and gives where that led. Settings is opened again where the last press closed it.
    fn leads(&mut self, id: &str) -> To {
        let backend: Arc<dyn Backend> = self.fake.clone();
        self.visual.update(|window, cx| {
            if !window.has_active_dialog(cx) {
                settings::open_with(window, cx, backend, false, Some("themes"));
            }
        });
        frames(&mut self.visual);
        click(&mut self.visual, id);
        frames(&mut self.visual);
        let is_open = self.visual.update(WindowExt::has_active_dialog);
        assert!(!is_open, "Settings gives way to it: {id}");
        self.went.borrow_mut().pop().expect("the gallery opens")
    }

    fn has_id(&mut self, id: &'static str) -> bool {
        has_id(&mut self.visual, id)
    }

    fn settings(&mut self) -> Settings {
        self.visual.update(|_, cx| state::settings(cx).clone())
    }
}

#[gpui_kit::test]
fn settings_shows_the_look_there_is_and_leads_to_where_one_presses(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut page = open_page(cx, community(), with_two_saved());
    let look = label_of(&mut page.visual, "settings-look");
    assert_eq!(look.as_deref(), Some("On now, Glint"));
    assert!(has(&mut page.visual, "See all 4"));
    let to = |section, key: &str| Some((section, key.to_owned()));
    for (id, led) in [
        ("settings-button-themes-open", None),
        ("settings-button-themes-all", None),
        ("settings-look", to(Section::Yours, WORN)),
        ("settings-button-theme-save", to(Section::Yours, WORN)),
        ("settings-poster-harbor.json", to(Section::Community, "harbor.json")),
        ("settings-poster-saved:Attic", to(Section::Yours, "saved:Attic")),
    ] {
        assert_eq!(page.leads(id), led, "{id}");
    }
    let asked = page.fake.calls().iter().any(|call| call == "community_themes");
    assert!(!asked, "Settings shows what is known here");
    // The gallery knows them too then, and so what the look is called.
    let known = page
        .visual
        .update(|_, cx| Some(cx.try_global::<Kept>()?.community.as_ref()?.len()));
    assert_eq!(known, Some(4));
}

/// Bug: Settings read the whole list when it opened, on whichever page: most of what its opening cost.
#[gpui_kit::test]
fn the_list_that_was_kept_is_read_once_when_the_page_of_themes_is_first_drawn(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Fake::new();
    *lock(&fake.kept_themes) = community();
    let fake = Arc::new(fake);
    let (mut visual, _) = open_settings(cx, &fake, None);
    let read = |fake: &Fake| fake.calls().iter().filter(|call| *call == "kept_themes").count();
    assert_eq!(read(&fake), 0, "another page shows nothing of it");
    let known = visual.update(|_, cx| cx.try_global::<Kept>().is_some_and(|kept| kept.community.is_some()));
    assert!(!known);
    go_to(&mut visual, "themes");
    assert!(has_id(&mut visual, "settings-poster-harbor.json"));
    go_to(&mut visual, "general");
    go_to(&mut visual, "themes");
    assert!(has_id(&mut visual, "settings-poster-harbor.json"));
    assert_eq!(read(&fake), 1);
}

#[gpui_kit::test]
fn nothing_is_asked_for_until_somebody_wants_to_see_the_communitys(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut page = open_page(cx, Vec::new(), Settings::default());
    assert!(!page.has_id("settings-button-themes-all"));
    assert!(!page.fake.calls().iter().any(|call| call == "community_themes"));
    assert_eq!(page.leads("settings-button-themes-ask"), None);
}

#[gpui_kit::test]
fn the_look_from_before_is_brought_back_in_settings_too(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let own = Settings {
        theme: Theme::Light,
        style: theme("", None, [70, 20, 90]).style,
        ..Settings::default()
    };
    let mut page = open_page(cx, community(), own.clone());
    assert!(!page.has_id(BACK), "there is none yet");
    page.visual
        .update(|_, cx| keep::put_on(&community().remove(0).theme, cx));
    frames(&mut page.visual);
    assert_eq!(page.settings().theme, Theme::Dark);
    let look = label_of(&mut page.visual, "settings-look");
    assert_eq!(look.as_deref(), Some("On now, Harbor"));
    click(&mut page.visual, BACK);
    let s = page.settings();
    assert_eq!((s.theme, s.style), (own.theme, own.style));
    assert!(!page.has_id(BACK));
}

#[gpui_kit::test]
fn a_theme_is_taken_in_from_a_file(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let dir = Scratch::new("theme-files");
    let (good, bad) = (dir.join("harbor.json"), dir.join("bad.json"));
    let harbor = community().remove(0).theme;
    std::fs::write(&good, harbor.text().expect("it can be written")).expect("written");
    std::fs::write(&bad, "[1, 2]").expect("written");
    let saved = Settings {
        themes: vec![harbor.clone()],
        ..Settings::default()
    };
    let mut page = open_page(cx, Vec::new(), saved);
    let file = |path: &Path| Ok(vec![path.display().to_string()]);
    fake::answer_with(vec![file(&bad), file(&good)]);
    // One that isn't a theme changes nothing.
    let said = testing::notices(&mut page.visual);
    click(&mut page.visual, "settings-button-theme-import");
    testing::settle(&mut page.visual, "it is said", |cx| testing::notices(cx) > said);
    assert_eq!(page.settings().themes.len(), 1);
    // What is said of it lies over the button for a while.
    page.visual.update(WindowExt::clear_notifications);
    testing::settle_notifications(&mut page.visual);
    // One of a name that is taken gets a number.
    click(&mut page.visual, "settings-button-theme-import");
    let kept = |cx: &mut VisualTestContext| cx.update(|_, cx| state::settings(cx).themes.len() == 2);
    testing::settle(&mut page.visual, "it is kept", kept);
    let s = page.settings();
    assert_eq!((s.themes[1].name.as_str(), s.style), ("Harbor 2", harbor.style));
}

#[gpui_kit::test]
fn a_narrow_settings_shows_fewer_posters(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut page = open_page(cx, community(), Settings::default());
    let posters = |page: &mut Page| {
        let ids = ["harbor", "meadow", "ember", "tide"].map(|name| format!("settings-poster-{name}.json"));
        let there = ids
            .into_iter()
            .filter(|id| has_id(&mut page.visual, SharedString::from(id.clone())));
        there.count()
    };
    assert_eq!(posters(&mut page), 4);
    page.visual.simulate_resize(size(px(640.), px(700.)));
    frames(&mut page.visual);
    assert_eq!(posters(&mut page), 3);
}
