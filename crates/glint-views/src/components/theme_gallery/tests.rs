//! Tests of the gallery: what hangs on its walls, the words over it ([`words`]), the way in from Settings ([`door`]), a
//! theme's room ([`room`]), a theme that is tried on ([`trial`]), the drawings that come later ([`whole`]), and where a
//! press goes ([`presses`]). A window stands for Glint's own that gives way to a theme that is tried, as the real one does.

mod door;
mod presses;
mod room;
mod trial;
mod whole;
mod words;

use super::*;
use crate::components::settings::tests::{Fake, lock, press_notice, stand_in};
use crate::components::style::{has_studio_from_now_on, keep};
use crate::platform::pickers::fake;
use crate::testing::{self, Scratch, by_id, click, frames, has, has_id, press};
use glint_model::store::{AppState, Settings, Theme, ThemeMemory, Worn};
use glint_model::style::{Color, Drawing, Drawings, Moves, Palette, Shade, Sticker, Style, ThemeFile, Weather};
use gpui_kit::accesskit::Live;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{TestAppContext, VisualTestContext};
use std::cell::RefCell;
use std::time::Duration;

/// What the window has: the gallery, or the bar of a theme that is tried on.
struct Shows {
    gallery: Entity<Gallery>,
    trial: Option<Entity<Trial>>,
    said: Rc<RefCell<Vec<&'static str>>>,
    heard: Vec<Subscription>,
}

impl Render for Shows {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let over = self.trial.is_none().then(|| self.gallery.clone());
        // The bar is at the foot of the window.
        col()
            .size_full()
            .justify_end()
            .children(over)
            .children(self.trial.clone())
    }
}

impl Shows {
    fn new(
        backend: Arc<dyn Backend>,
        said: Rc<RefCell<Vec<&'static str>>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let gallery = cx.new(|cx| Gallery::with(backend, window, cx));
        let heard = cx.subscribe_in(&gallery, window, |this, _, event: &GalleryEvent, window, cx| {
            match event {
                GalleryEvent::Closed => this.said.borrow_mut().push("closed"),
                GalleryEvent::Studio => this.said.borrow_mut().push("studio"),
                GalleryEvent::Tries(bar) => this.tries(bar, window, cx),
            }
            cx.notify();
        });
        Self {
            gallery,
            trial: None,
            said,
            heard: vec![heard],
        }
    }

    fn tries(&mut self, bar: &Entity<Trial>, window: &mut Window, cx: &mut Context<Self>) {
        let heard = cx.subscribe_in(bar, window, |this, _, event: &TrialEvent, window, cx| {
            this.trial = None;
            match event {
                TrialEvent::Kept => this.said.borrow_mut().push("kept"),
                TrialEvent::Gallery(key) => {
                    let key = key.clone();
                    this.gallery
                        .update(cx, |gallery, cx| gallery.is_back(Some(key), window, cx));
                }
            }
            cx.notify();
        });
        self.heard.push(heard);
        self.trial = Some(bar.clone());
    }
}

/// The gallery in a window, and what it is over.
struct Shown {
    visual: VisualTestContext,
    window: Entity<Shows>,
    fake: Arc<Fake>,
    said: Rc<RefCell<Vec<&'static str>>>,
}

/// A theme for `mode` whose window is of `color`.
fn theme(name: &str, mode: Option<Theme>, color: [u8; 3]) -> ThemeFile {
    let palette = Palette {
        window: Some(Color(color).into()),
        ..Palette::default()
    };
    ThemeFile {
        name: name.to_owned(),
        author: "Mara".to_owned(),
        mode,
        style: Style {
            dark: palette,
            light: palette,
            ..Style::default()
        },
        ..ThemeFile::default()
    }
}

/// The file of the community's theme called `name`.
fn file_of(name: &str) -> String {
    format!("{}.json", name.to_lowercase().replace(' ', "-"))
}

/// The id of its poster.
fn poster_of(name: &str) -> String {
    format!("gallery-poster-{}", file_of(name))
}

fn listed(theme: ThemeFile, (downloads, week): (u64, u64), added: &str) -> Listed {
    Listed {
        file: file_of(&theme.name),
        theme,
        downloads,
        week,
        added: added.to_owned(),
        partial: false,
    }
}

/// So many themes for the dark, all of which are said to be warm.
fn many(themes: u8) -> Vec<Listed> {
    let one = |nth: u8| {
        let mut theme = theme(&format!("Theme {nth}"), Some(Theme::Dark), [90, nth, 30]);
        theme.tags = vec!["warm".to_owned()];
        listed(theme, (u64::from(u8::MAX - nth), 0), "2026-12-01")
    };
    (0..themes).map(one).collect()
}

/// Four themes of the community: a blue one for the dark, a green one for the light, a red one in which it snows, and
/// one for both.
fn community() -> Vec<Listed> {
    let mut ember = theme("Ember", Some(Theme::Dark), [120, 12, 12]);
    ember.style.sky.weather = Weather::Snow;
    ember.tags = vec!["warm".to_owned()];
    vec![
        listed(
            theme("Harbor", Some(Theme::Dark), [12, 24, 96]),
            (120, 10),
            "2026-12-01",
        ),
        listed(
            theme("Meadow", Some(Theme::Light), [196, 232, 196]),
            (20, 19),
            "2026-12-20",
        ),
        listed(ember, (60, 1), "2026-11-02"),
        listed(
            theme("Tide", Some(Theme::System), [16, 120, 128]),
            (90, 5),
            "2026-12-05",
        ),
    ]
}

/// Opens the gallery in a window, over a community that has `themes`.
fn open(cx: &mut TestAppContext, themes: Vec<Listed>) -> Shown {
    open_with(cx, themes, AppState::default())
}

/// [`open`], with that in the saved state.
fn open_with(cx: &mut TestAppContext, themes: Vec<Listed>, saved: AppState) -> Shown {
    let fake = Fake::new();
    *lock(&fake.community) = Some(themes);
    open_over(cx, fake, saved, |_| {})
}

/// [`open`] without a connection, with the themes that were `kept` the last time.
fn open_without(cx: &mut TestAppContext, kept: Vec<Listed>) -> Shown {
    let fake = Fake::new();
    *lock(&fake.kept_themes) = kept;
    open_over(cx, fake, AppState::default(), |_| {})
}

/// Opens the gallery over [`community`] for the theme in that `file`.
fn open_for(cx: &mut TestAppContext, file: &'static str) -> Shown {
    let fake = Fake::new();
    *lock(&fake.community) = Some(community());
    open_over(cx, fake, AppState::default(), |cx| {
        cx.default_global::<Begins>().0 = Some((Section::Community, file.into()));
    })
}

/// Opens the gallery over the backend `fake`, once `before` was done. It is always the same day.
fn open_over(cx: &mut TestAppContext, fake: Fake, saved: AppState, before: impl FnOnce(&mut App)) -> Shown {
    cx.update(|cx| {
        testing::init(cx);
        persistence::init_with(cx, saved);
        before(cx);
    });
    let fake = Arc::new(fake);
    let said = Rc::<RefCell<Vec<&'static str>>>::default();
    let (visual, window) = testing::open_window(cx, {
        let (backend, said): (Arc<dyn Backend>, _) = (fake.clone(), said.clone());
        move |window, cx| cx.new(|cx| Shows::new(backend, said, window, cx))
    });
    let mut shown = Shown {
        visual,
        window,
        fake,
        said,
    };
    shown.gallery(|gallery, _, _| (gallery.day, gallery.at) = (20_000, None));
    // Only a few posters are drawn for the first time in a frame.
    frames(&mut shown.visual);
    frames(&mut shown.visual);
    shown
}

impl Shown {
    fn gallery<T>(&mut self, does: impl FnOnce(&mut Gallery, &mut Window, &mut Context<Gallery>) -> T) -> T {
        let gallery = self.window.read_with(&self.visual, |shows, _| shows.gallery.clone());
        self.visual
            .update(|window, cx| gallery.update(cx, |gallery, cx| does(gallery, window, cx)))
    }

    /// The names of the themes on the wall, in the order they are read.
    fn hang(&mut self) -> Vec<String> {
        self.gallery(|gallery, _, cx| {
            let works = gallery.works(cx);
            works.iter().map(|work| work.theme().name.clone()).collect()
        })
    }

    /// [`Self::hang`], by name.
    fn hang_sorted(&mut self) -> Vec<String> {
        let mut names = self.hang();
        names.sort();
        names
    }

    /// The name of the theme whose room one is in.
    fn room(&mut self) -> Option<String> {
        self.gallery(|gallery, _, _| Some(gallery.room.as_ref()?.work()?.theme().name.clone()))
    }

    /// The name of the theme that the keyboard is on.
    fn at(&mut self) -> Option<String> {
        self.gallery(|gallery, _, _| {
            let (work, _) = gallery.wall.hung(gallery.at.as_ref()?)?;
            Some(work.theme().name.clone())
        })
    }

    /// What is typed in the box that finds a theme, as far as it was sought.
    fn sought(&mut self) -> String {
        self.gallery(|gallery, _, _| gallery.sought.typed.clone())
    }

    /// Shows the wall of that `section`.
    fn show(&mut self, section: Section) {
        self.gallery(|gallery, window, cx| gallery.show(section, window, cx));
        frames(&mut self.visual);
    }

    /// The middle of the element called `id`.
    fn middle(&mut self, id: &str) -> Point<Pixels> {
        let element = by_id(&mut self.visual, SharedString::from(id.to_owned()));
        element.bounds().center()
    }

    /// Presses the middle of the element called `id`, with frames between the two events of it.
    fn click(&mut self, id: &str) {
        let at = self.middle(id);
        testing::press_at(&mut self.visual, at, 1);
        frames(&mut self.visual);
    }

    /// Presses the place `at`, which is the second press of a double click where `clicks` is 2.
    fn press_place(&mut self, at: Point<Pixels>, clicks: usize) {
        testing::press_at(&mut self.visual, at, clicks);
        frames(&mut self.visual);
    }

    /// [`Self::press_place`] with the other button, which is held.
    fn press_other(&mut self, at: Point<Pixels>, clicks: usize) {
        self.visual.simulate_event(MouseDownEvent {
            position: at,
            button: MouseButton::Right,
            click_count: clicks,
            ..MouseDownEvent::default()
        });
        frames(&mut self.visual);
    }

    /// Whether a menu is there.
    fn has_menu(&mut self) -> bool {
        has_id(&mut self.visual, ("menu-row", 0_usize))
    }

    /// Presses `label` in the menu of the poster called `id`.
    fn menu(&mut self, id: &str, label: &str) {
        let at = self.middle(id);
        self.press_other(at, 1);
        self.choose(label);
    }

    /// The middle of the `nth` entry of the menu that is there.
    fn entry(&mut self, nth: usize) -> Point<Pixels> {
        by_id(&mut self.visual, ("menu-row", nth)).bounds().center()
    }

    /// Presses the entry called `label` of the menu that is there.
    fn choose(&mut self, label: &str) {
        let is_it = |shown: &mut Self, nth: usize| {
            let row = ("menu-row", nth);
            has_id(&mut shown.visual, row) && by_id(&mut shown.visual, row).label() == Some(label)
        };
        // What parts them has a number too.
        let nth = (0..12).find(|nth| is_it(self, *nth)).expect("it is in the menu");
        let at = self.entry(nth);
        self.press_place(at, 1);
    }

    fn press(&mut self, key: &str) {
        press(&mut self.visual, key);
        frames(&mut self.visual);
    }

    /// Types `text` wherever the keyboard is.
    fn types(&mut self, text: &str) {
        self.visual.simulate_input(text);
        frames(&mut self.visual);
    }

    /// Presses Tab until the button called `id` has the keyboard, and says whether it ever had.
    fn tabs_to(&mut self, id: &str) -> bool {
        (0..40).any(|_| {
            self.press("tab");
            let button = by_id(&mut self.visual, SharedString::from(id.to_owned()));
            button.focused() == Some(true)
        })
    }

    /// How far the wall is scrolled.
    fn scrolled(&mut self) -> Pixels {
        self.gallery(|gallery, _, _| -gallery.wall.scroll.offset().y)
    }

    /// Whether the wall was scrolled as far as to the poster of the theme called `name`, and all of that is in sight.
    fn went_to(&mut self, name: &str) -> bool {
        // Only a few posters are drawn for the first time in a frame.
        frames(&mut self.visual);
        let poster = by_id(&mut self.visual, SharedString::from(poster_of(name))).bounds();
        self.scrolled() > px(100.) && poster.top() >= px(0.) && poster.bottom() <= px(700.)
    }

    /// Lets so much time go by.
    fn waits(&mut self, time: Duration) {
        self.visual.executor().advance_clock(time);
        frames(&mut self.visual);
    }

    fn has(&mut self, label: &str) -> bool {
        has(&mut self.visual, label)
    }

    fn has_id(&mut self, id: &str) -> bool {
        has_id(&mut self.visual, SharedString::from(id.to_owned()))
    }

    fn settings(&mut self) -> Settings {
        self.visual.update(|_, cx| state::settings(cx).clone())
    }

    fn memory(&mut self) -> ThemeMemory {
        self.visual.update(|_, cx| persistence::theme_memory(cx))
    }

    /// How often the backend was asked for `what`.
    fn asked(&self, what: &str) -> usize {
        self.fake.calls().iter().filter(|call| *call == what).count()
    }

    /// Whether the backend was asked for one of the themes, to have it or to look at it.
    fn asked_for_one(&self) -> bool {
        let is_for_one = |call: &String| call.starts_with("community_theme ") || call.starts_with("whole_theme ");
        self.fake.calls().iter().any(is_for_one)
    }

    /// What the gallery and the bar told the window.
    fn said(&self) -> Vec<&'static str> {
        self.said.borrow().clone()
    }
}

/// `names`, with the one that is `first` before the others.
fn with_first<'a>(first: &'a str, names: &[&'a str]) -> Vec<&'a str> {
    let others = names.iter().copied().filter(|name| *name != first);
    std::iter::once(first).chain(others).collect()
}

/// Shows only the themes for the dark, with the keyboard on the first of them, and gives their names.
fn dark_ones(shown: &mut Shown) -> Vec<String> {
    shown.click("gallery-dark");
    shown.gallery(|gallery, _, _| gallery.at = None);
    frames(&mut shown.visual);
    shown.hang()
}

/// Two themes that are saved here.
fn with_two_saved() -> Settings {
    Settings {
        themes: vec![theme("Cabin", None, [90, 60, 30]), theme("Attic", None, [60, 60, 70])],
        ..Settings::default()
    }
}

#[gpui_kit::test]
fn the_themes_hang_round_the_one_of_the_day_in_the_order_that_is_chosen(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open(cx, community());
    let day = shown.hang().remove(0);
    assert!(shown.has_id("gallery-open"));
    let popular = ["Harbor", "Tide", "Ember", "Meadow"];
    assert_eq!(shown.hang(), with_first(&day, &popular), "the most downloaded first");
    for (order, names) in [
        ("Newest", ["Meadow", "Tide", "Harbor", "Ember"]),
        ("Name", ["Ember", "Harbor", "Meadow", "Tide"]),
    ] {
        shown.click("gallery-order");
        shown.choose(order);
        assert_eq!(shown.hang(), with_first(&day, &names), "{order}");
    }
    assert_eq!(shown.asked("community_themes"), 1);
    assert!(!shown.asked_for_one(), "looking at them asks for nothing else");
}

#[gpui_kit::test]
fn a_letter_typed_on_the_wall_begins_a_search_that_is_answered_at_once(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open(cx, community());
    shown.types("m");
    assert_eq!(shown.sought(), "m");
    let found = shown.hang();
    assert_eq!(
        found.first().map(String::as_str),
        Some("Meadow"),
        "before those by Mara"
    );
    shown.types("ea");
    assert_eq!(shown.hang(), ["Meadow"]);
    assert!(!shown.has_id("gallery-open"), "what is found hangs side by side");
    // Enter is one step on: to what was found, and into its room.
    shown.press("enter");
    assert_eq!((shown.at().as_deref(), shown.room()), (Some("Meadow"), None));
    shown.press("enter");
    assert_eq!(shown.room().as_deref(), Some("Meadow"));
    // A letter typed in a room goes on with the search, and what is found hangs on the wall.
    shown.types("d");
    assert_eq!((shown.sought().as_str(), shown.room()), ("mead", None));
    // A color finds the themes that are of it.
    shown.press("escape");
    assert_eq!(shown.sought(), "");
    shown.types("blue");
    assert_eq!(shown.hang().first().map(String::as_str), Some("Harbor"));
}

#[gpui_kit::test]
fn what_is_chosen_at_the_foot_leaves_only_the_themes_that_have_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open(cx, community());
    assert!(shown.has("Blue (1)") && shown.has("Dark (3)") && shown.has("Moving (1)"));
    shown.click("gallery-dark");
    assert_eq!(shown.hang_sorted(), ["Ember", "Harbor", "Tide"]);
    // The other one takes its place, and pressed again it lets go.
    shown.click("gallery-light");
    assert_eq!(shown.hang_sorted(), ["Meadow", "Tide"]);
    shown.click("gallery-light");
    assert_eq!(shown.hang().len(), 4);
    shown.click("gallery-moves");
    assert_eq!(shown.hang(), ["Ember"], "it snows in that one");
    // None of those left is blue, so there is nothing to choose there.
    shown.click("gallery-color-blue");
    assert_eq!(shown.hang(), ["Ember"]);
    shown.click("settings-button-gallery-clear");
    assert_eq!(shown.hang().len(), 4);
    shown.click("gallery-color-blue");
    assert_eq!(shown.hang(), ["Harbor"]);
    // Escape takes back what was chosen, and only then closes the gallery.
    shown.press("escape");
    assert_eq!((shown.hang().len(), shown.said()), (4, Vec::new()));
    shown.press("escape");
    assert_eq!(shown.said(), ["closed"]);
}

#[gpui_kit::test]
fn the_keyboard_goes_over_the_wall_into_a_room_and_back(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open(cx, community());
    let names = shown.hang();
    assert_eq!(shown.at().as_ref(), names.first());
    let names = dark_ones(&mut shown);
    shown.press("right");
    assert_eq!(shown.at().as_ref(), names.get(1));
    shown.press("left");
    assert_eq!(shown.at().as_ref(), names.first());
    shown.press("enter");
    assert_eq!(shown.room().as_ref(), names.first());
    // In a room the arrows go to the themes beside it, round and round.
    shown.press("right");
    assert_eq!(shown.room().as_ref(), names.get(1));
    shown.press("left");
    shown.press("left");
    assert_eq!(shown.room().as_ref(), names.last());
    // Back on the wall one is at the theme that was looked at last.
    shown.press("escape");
    assert_eq!((shown.room(), shown.at().as_ref()), (None, names.last()));
    shown.click("gallery-poster-harbor.json");
    shown.press("escape");
    assert_eq!(shown.at().as_deref(), Some("Harbor"));
    shown.press("enter");
    assert_eq!(shown.room().as_deref(), Some("Harbor"));
}

#[gpui_kit::test]
fn a_theme_is_liked_on_its_poster_and_hangs_with_the_persons_own(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open(cx, community());
    shown.click("gallery-dark");
    // What there is to do with a theme is on its poster while that is pointed at.
    let at = shown.middle("gallery-poster-harbor.json");
    shown.visual.simulate_mouse_move(at, None, Modifiers::default());
    frames(&mut shown.visual);
    shown.click("gallery-like");
    assert_eq!(shown.memory().favorites, ["harbor.json"]);
    assert_eq!(shown.room(), None, "that was no press of the poster");
    assert!(shown.has("Harbor by Mara, One of your favorites"));
    shown.show(Section::Yours);
    assert_eq!(shown.hang(), ["Glint", "Harbor"], "beside the look there is now");
    shown.gallery(|gallery, _, cx| {
        let harbor = gallery.works(cx).pop().expect("it hangs there");
        gallery.like(&harbor, cx);
    });
    assert_eq!(shown.memory().favorites, Vec::<String>::new());
    assert_eq!(shown.hang(), ["Glint"]);
}

#[gpui_kit::test]
fn ones_own_are_what_is_saved_the_favorites_and_what_was_worn_lately(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let worn = |name: &str, since: i64| Worn {
        name: name.to_owned(),
        since,
    };
    let saved = AppState {
        settings: with_two_saved(),
        theme_memory: ThemeMemory {
            favorites: vec!["tide.json".to_owned(), "gone.json".to_owned()],
            worn: vec![
                worn("Harbor", 20_000),
                worn("Cabin", 19_990),
                worn("Harbor", 19_985),
                worn("Gone", 19_980),
            ],
            ..ThemeMemory::default()
        },
        ..AppState::default()
    };
    let mut shown = open_with(cx, community(), saved);
    shown.show(Section::Yours);
    // Each hangs there once, and what is gone from the list doesn't.
    assert_eq!(shown.hang(), ["Glint", "Cabin", "Attic", "Tide", "Harbor"]);
    for (kind, names) in [
        (Kind::Saved, ["Cabin", "Attic"].as_slice()),
        (Kind::Favorites, &["Tide"]),
        (Kind::Worn, &["Harbor", "Cabin"]),
    ] {
        shown.gallery(|gallery, _, _| gallery.kind = kind);
        assert_eq!(shown.hang(), names, "{kind:?}");
    }
    let counted = shown.gallery(|gallery, _, cx| gallery.own(cx).worn.len());
    assert_eq!(counted, 2, "one that was worn twice counts once");
    shown.gallery(|gallery, _, _| gallery.kind = Kind::All);
    shown.types("att");
    assert_eq!(shown.hang(), ["Attic"], "the box finds them too");
}

#[gpui_kit::test]
fn tab_gets_to_what_narrows_the_wall_and_back_to_the_wall(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open(cx, community());
    let gallery = by_id(&mut shown.visual, "theme-gallery");
    assert_eq!((gallery.role(), gallery.label()), (Some(Role::Group), Some("Themes")));
    // Behind the other choices come the colors that there are.
    assert!(shown.tabs_to("gallery-moves"));
    shown.press("tab");
    shown.press("enter");
    let shade = shown.gallery(|gallery, _, _| gallery.sought.shade);
    assert_eq!((shade, shown.hang()), (Some(Shade::Red), vec!["Ember".to_owned()]));
    let wall = shown.gallery(|gallery, _, _| gallery.focus.clone());
    assert!(testing::tab_reaches(&mut shown.visual, &wall));
    shown.press("enter");
    assert_eq!(shown.room().as_deref(), Some("Ember"));
    shown.press("escape");
    shown.press("escape");
    assert_eq!(shown.hang().len(), 4);
    // The words are there while the box has the keyboard, and stay while one of them has it.
    shown.press("ctrl-f");
    shown.press("tab");
    shown.press("enter");
    assert_eq!(shown.hang(), ["Ember"]);
    shown.press("enter");
    assert_eq!(shown.hang().len(), 4, "and pressed again it lets go");
}

/// The wall was at its top, and the keyboard on a theme far below it that nobody saw.
#[gpui_kit::test]
fn whatever_is_asked_for_one_is_on_the_first_that_is_seen(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open(cx, many(60));
    let first = shown.at();
    assert_eq!(first, shown.hang().first().cloned());
    shown.types("theme 47");
    shown.press("enter");
    assert_eq!(shown.at().as_deref(), Some("Theme 47"));
    shown.press("escape");
    assert_eq!((shown.at(), shown.scrolled()), (first.clone(), px(0.)));
    shown.press("end");
    assert!(shown.at() != first && shown.scrolled() > px(0.));
    shown.click("gallery-dark");
    assert_eq!(shown.at(), shown.hang().first().cloned());
    assert_eq!(shown.scrolled(), px(0.));
    // On one's own as well.
    let mut saved = many(60);
    shown.visual.update(|_, cx| {
        state::update(cx, |s| s.themes = saved.drain(..).map(|listed| listed.theme).collect());
    });
    shown.show(Section::Yours);
    shown.press("end");
    assert!(shown.scrolled() > px(0.));
    shown.click("gallery-kind-1");
    assert_eq!((shown.at(), shown.scrolled()), (shown.hang().first().cloned(), px(0.)));
}

#[gpui_kit::test]
fn down_leads_from_the_box_to_what_was_found(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open(cx, many(60));
    shown.types("theme 5");
    assert!(shown.hang().len() > 2);
    let on_the_wall = |shown: &mut Shown| shown.gallery(|gallery, window, _| gallery.focus.is_focused(window));
    assert!(!on_the_wall(&mut shown));
    shown.press("down");
    assert!(on_the_wall(&mut shown));
    assert_eq!(shown.at(), shown.hang().first().cloned());
    // From there the arrows are the wall's.
    shown.press("right");
    assert_eq!(shown.at(), shown.hang().get(1).cloned());
    assert_eq!(shown.sought(), "theme 5");
}

#[gpui_kit::test]
fn a_search_that_finds_nothing_says_so_and_offers_ideas(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open(cx, community());
    shown.types("qx");
    assert_eq!(shown.hang(), Vec::<String>::new());
    let said = by_id(&mut shown.visual, "gallery-open-words");
    assert_eq!(said.label(), Some("No theme is like that"));
    assert_eq!((said.role(), said.live()), (Some(Role::Status), Some(Live::Polite)));
    shown.click("settings-button-gallery-ideas");
    assert_eq!(shown.hang().len(), 13, "Glint thinks of some that are like it");
    // Enter does the same.
    shown.show(Section::Community);
    shown.press("enter");
    assert_eq!(shown.gallery(|gallery, _, _| gallery.section), Section::Ideas);
}

#[gpui_kit::test]
fn what_is_chosen_for_the_communitys_counts_for_ideas_but_not_for_ones_own(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let saved = AppState {
        theme_memory: ThemeMemory {
            favorites: vec!["tide.json".to_owned()],
            ..ThemeMemory::default()
        },
        ..AppState::default()
    };
    let mut shown = open_with(cx, community(), saved);
    shown.press("ctrl-f");
    shown.click("gallery-word-warm");
    shown.click("gallery-dark");
    // The word is said over the ideas too, and can be let go of there.
    shown.show(Section::Ideas);
    assert_eq!(shown.hang().len(), 13);
    shown.click("gallery-word-warm");
    shown.waits(Duration::from_secs(1));
    assert_eq!((shown.hang().len(), shown.has_id("gallery-word-warm")), (13, false));
    // One's own are as they are: Tide goes on in the mode there is.
    shown.show(Section::Yours);
    shown.gallery(|gallery, window, cx| {
        let tide = gallery.works(cx).pop().expect("it hangs there");
        gallery.try_on(&tide, window, cx);
    });
    frames(&mut shown.visual);
    let s = shown.settings();
    assert_eq!((s.theme, s.style), (Theme::System, community().remove(3).theme.style));
    shown.press("escape");
    // Nothing is to be taken back there before the gallery closes, and nothing of it is lost.
    assert_eq!(shown.gallery(|gallery, _, _| gallery.sought.dark), Some(true));
    shown.press("escape");
    assert_eq!(shown.said(), ["closed"]);
}

#[gpui_kit::test]
fn a_choice_that_is_taken_back_at_once_leaves_the_ideas_that_hang(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open(cx, community());
    shown.show(Section::Ideas);
    let ideas = shown.hang();
    shown.click("gallery-dark");
    shown.click("gallery-dark");
    shown.waits(Duration::from_secs(1));
    assert_eq!(shown.hang(), ideas);
    let thinks = shown.gallery(|gallery, _, _| gallery.ideas.thinking.is_some());
    assert!(!thinks);
    // Nothing falls in a yellow theme by itself.
    shown.click("gallery-color-yellow");
    shown.click("gallery-moves");
    shown.waits(Duration::from_secs(1));
    let still = shown.gallery(|gallery, _, cx| {
        let works = gallery.works(cx);
        let stays = |sticker: &Sticker| sticker.moves == Moves::Still;
        let is_still = |style: &Style| style.sky.is_none() && style.stickers.iter().all(stays);
        works.iter().filter(|work| is_still(&work.theme().style)).count()
    });
    assert_eq!((shown.hang().len(), still), (13, 0));
}

#[gpui_kit::test]
fn a_theme_that_is_another_in_a_newer_list_is_drawn_anew(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open(cx, community());
    let color = |shown: &mut Shown| {
        shown.gallery(|gallery, _, cx| {
            let harbor = gallery.shelf.place("harbor.json").expect("it is listed");
            let harbor = Work::listed(gallery.shelf.themes(), harbor);
            let look = gallery.looks.of(&harbor, true, cx);
            look.outfit().wear(cx, |cx| theme::window_ground(cx))
        })
    };
    let before = color(&mut shown);
    let mut newer = community();
    newer[0].downloads += 1;
    *lock(&shown.fake.community) = Some(newer.clone());
    shown.press("f5");
    assert_eq!(color(&mut shown), before);
    newer[0].theme = theme("Harbor", Some(Theme::Dark), [90, 10, 60]);
    *lock(&shown.fake.community) = Some(newer);
    shown.press("f5");
    assert_ne!(color(&mut shown), before);
}

#[gpui_kit::test]
fn a_saved_theme_that_is_deleted_can_be_brought_back(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let saved = AppState {
        settings: with_two_saved(),
        ..AppState::default()
    };
    let mut shown = open_with(cx, community(), saved);
    shown.show(Section::Yours);
    shown.menu("gallery-poster-saved:Cabin", "Delete");
    let names = |shown: &mut Shown| {
        let themes = shown.settings().themes;
        themes.into_iter().map(|theme| theme.name).collect::<Vec<_>>()
    };
    assert_eq!(names(&mut shown), ["Attic"]);
    press_notice(&mut shown.visual, "theme-undelete");
    assert_eq!(names(&mut shown), ["Cabin", "Attic"], "at the place where it was");
}

#[gpui_kit::test]
fn a_saved_theme_is_written_to_a_file_and_shared(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let dir = Scratch::new("theme-files");
    let out = dir.join("cabin.json");
    let saved = AppState {
        settings: with_two_saved(),
        ..AppState::default()
    };
    let mut shown = open_with(cx, community(), saved);
    shown.show(Section::Yours);
    fake::answer_with(vec![Ok(vec![out.display().to_string()])]);
    shown.menu("gallery-poster-saved:Cabin", "Export");
    testing::settle(&mut shown.visual, "the file is written", |_| out.exists());
    let written = std::fs::read_to_string(&out).expect("a file");
    assert_eq!(ThemeFile::parse(&written), Ok(with_two_saved().themes.remove(0)));
    shown.menu("gallery-poster-saved:Cabin", "Share");
    assert_eq!(testing::clipboard_text(&mut shown.visual), Some(written));
    assert_eq!(
        shown.visual.opened_url().as_deref(),
        Some("https://github.com/shadijhade/glint-themes/new/master/themes?filename=cabin.json")
    );
}

#[gpui_kit::test]
fn with_the_studio_a_saved_theme_is_sent_from_here(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let saved = AppState {
        settings: with_two_saved(),
        ..AppState::default()
    };
    let mut shown = open_with(cx, community(), saved);
    let fake = shown.fake.clone();
    shown.visual.update(|_, cx| {
        stand_in(cx, &fake);
        has_studio_from_now_on(cx);
    });
    shown.show(Section::Yours);
    shown.menu("gallery-poster-saved:Cabin", "Submit to the gallery");
    assert!(shown.has_id("submit-theme"));
    assert_eq!(shown.visual.opened_url(), None, "nothing is left to do at GitHub");
    shown.press("escape");
    // The same from its room, where one stays also when it goes out under another name.
    shown.click("gallery-poster-saved:Cabin");
    shown.click("room-submit");
    click(&mut shown.visual, "submit-theme-theirs");
    shown.visual.update(|window, cx| {
        window.press("ctrl-a", cx);
        window.input("Cottage", cx);
        window.press("enter", cx);
    });
    frames(&mut shown.visual);
    assert_eq!(lock(&fake.offered).len(), 1);
    shown.press("enter");
    assert!(!shown.has_id("submit-theme"));
    assert_eq!(shown.room().as_deref(), Some("Cottage"));
}

#[gpui_kit::test]
fn without_the_communitys_list_one_can_ask_again_or_see_ideas(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open_without(cx, Vec::new());
    assert!(shown.has("The community's themes can't be reached"));
    assert_eq!(shown.hang(), Vec::<String>::new());
    shown.click("settings-button-gallery-again");
    assert_eq!(shown.asked("community_themes"), 2);
    shown.click("settings-button-gallery-ideas");
    assert_eq!(shown.hang().len(), 13, "Glint thinks of some by itself");
    shown.show(Section::Community);
    *lock(&shown.fake.community) = Some(community());
    shown.click("settings-button-gallery-again");
    assert_eq!(
        (shown.hang().len(), shown.has_id("settings-button-gallery-again")),
        (4, false)
    );
}

#[gpui_kit::test]
fn the_themes_from_the_last_time_hang_where_no_others_can_be_had(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open_without(cx, community());
    assert_eq!(shown.hang().len(), 4);
    assert!(shown.has_id("gallery-stale"), "the gallery says that they are");
    let mut more = community();
    more.push(listed(theme("Dune", None, [200, 170, 110]), (0, 0), "2026-12-22"));
    *lock(&shown.fake.community) = Some(more);
    shown.click("gallery-stale");
    assert_eq!((shown.hang().len(), shown.has_id("gallery-stale")), (5, false));
}

#[gpui_kit::test]
fn the_poster_that_is_nobodys_yet_leads_to_ideas(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open(cx, community());
    // What nobody has made yet has no menu.
    let at = shown.middle("gallery-poster-made:invite-");
    shown.press_other(at, 1);
    assert!(!shown.has_menu());
    shown.click("gallery-poster-made:invite-");
    assert_eq!(shown.gallery(|gallery, _, _| gallery.section), Section::Ideas);
    let ideas = shown.hang();
    assert_eq!(ideas.len(), 13);
    // Others take their place, and what is chosen is what they are like.
    shown.click("settings-button-gallery-others");
    let others = shown.hang();
    assert_eq!(others.len(), 13);
    assert_ne!(others, ideas);
    shown.click("gallery-light");
    shown.waits(Duration::from_millis(400));
    let for_the_dark = shown.gallery(|gallery, _, cx| {
        let works = gallery.works(cx);
        works.iter().filter(|work| work.modes() == works::Modes::Dark).count()
    });
    assert_eq!((shown.hang().len(), for_the_dark), (13, 0));
    // One of them has a room as any other theme.
    let first = shown.hang().remove(0);
    shown.press("enter");
    assert_eq!(shown.room(), Some(first));
}

#[gpui_kit::test]
fn what_came_since_the_last_time_is_said_to_be_new(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let saved = AppState {
        theme_memory: ThemeMemory {
            seen: "2026-12-10".to_owned(),
            ..ThemeMemory::default()
        },
        ..AppState::default()
    };
    let mut shown = open_with(cx, community(), saved);
    shown.click("gallery-light");
    assert!(shown.has("Meadow by Mara, Just added") && shown.has("Tide by Mara"));
    assert_eq!(shown.memory().seen, "2026-12-20", "the next time it isn't any more");
}

#[gpui_kit::test]
fn only_what_is_in_sight_of_thousands_of_themes_is_drawn(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let themes = (0..2000_u32).map(|nth| {
        let [_, red, green, blue] = nth.wrapping_mul(7_919).to_be_bytes();
        let theme = theme(&format!("Theme {nth}"), Some(Theme::Dark), [red, green, blue]);
        listed(theme, (0, 0), "2026-12-01")
    });
    let mut shown = open(cx, themes.collect());
    for _ in 0..3 {
        frames(&mut shown.visual);
    }
    assert_eq!(shown.hang().len(), 2000);
    let drawn = |shown: &mut Shown| shown.gallery(|gallery, _, _| gallery.wall.drawn());
    let first = drawn(&mut shown);
    assert!((8..80).contains(&first), "{first} of them are drawn");
    // The keyboard takes the wall along.
    for _ in 0..12 {
        shown.press("down");
    }
    let at = shown.at();
    let scrolled = shown.gallery(|gallery, _, _| gallery.wall.scroll.offset().y);
    assert!(scrolled < px(-400.), "{scrolled} {at:?}");
    for _ in 0..3 {
        frames(&mut shown.visual);
    }
    let last = drawn(&mut shown);
    assert!((8..80).contains(&last), "{last} of them are drawn");
    // A newer list leaves the wall where it is.
    let at = shown.scrolled();
    lock(&shown.fake.community).as_mut().expect("there is a list")[7].downloads = 1;
    shown.press("f5");
    assert_eq!((shown.asked("community_themes"), shown.scrolled()), (2, at));
    // As much of it as is seen at once, all the way down, and up again.
    shown.press("pagedown");
    let on = shown.scrolled() - at;
    assert!((px(250.)..px(700.)).contains(&on), "{on}");
    shown.press("end");
    assert_eq!(
        shown.at().as_deref(),
        Some("Make your own"),
        "the last place is anybody's"
    );
    let end = shown.scrolled();
    shown.press("pageup");
    assert!(shown.scrolled() < end);
    shown.press("home");
    assert_eq!(shown.scrolled(), px(0.));
}

#[gpui_kit::test]
fn the_wall_is_read_from_the_right_in_arabic(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open(cx, community());
    testing::set_rtl(true);
    let names = dark_ones(&mut shown);
    let mut at = |name: &str| shown.middle(&poster_of(name));
    let (first, second) = (at(&names[0]), at(&names[1]));
    assert!(first.x > second.x, "{names:?}: {first:?} {second:?}");
    // The arrow that points to what is read next goes on, in a room too.
    shown.press("left");
    assert_eq!(shown.at().as_ref(), names.get(1));
    shown.press("enter");
    let (panel, stage) = (shown.middle("room-part-colors"), shown.middle("room-beside"));
    assert!(panel.x < stage.x, "{panel:?} {stage:?}");
    shown.press("right");
    assert_eq!(shown.room().as_ref(), names.first());
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn the_smallest_window_has_room_for_all_of_the_gallerys_buttons(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open(cx, community());
    let all = size(px(520.), px(360.));
    shown.visual.simulate_resize(all);
    frames(&mut shown.visual);
    let within = |shown: &mut Shown, ids: &[&str]| {
        for id in ids {
            let bounds = by_id(&mut shown.visual, SharedString::from((*id).to_owned())).bounds();
            let is_within = bounds.left() >= px(0.) && bounds.right() <= all.width && bounds.bottom() <= all.height;
            assert!(is_within, "{id}: {bounds:?}");
        }
    };
    let foot = [
        "gallery-light",
        "gallery-dark",
        "gallery-moves",
        "gallery-order",
        "settings-button-gallery-make",
    ];
    within(&mut shown, &["gallery-back", "gallery-find"]);
    within(&mut shown, &foot);
    shown.show(Section::Yours);
    within(
        &mut shown,
        &["settings-button-gallery-import", "settings-button-gallery-make"],
    );
    shown.show(Section::Community);
    shown.press("enter");
    within(&mut shown, &["gallery-back"]);
    // What there is to do with a theme is under it, a short way down.
    for _ in 0..4 {
        shown.press("down");
    }
    within(&mut shown, &["settings-button-room-try"]);
}

#[gpui_kit::test]
fn the_gallery_begins_in_the_room_of_the_theme_that_was_asked_for(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open_for(cx, "ember.json");
    assert_eq!(shown.room().as_deref(), Some("Ember"));
    assert!(!shown.visual.update(|_, cx| is_asked_for(cx)), "that was once");
    shown.press("escape");
    assert_eq!(shown.at().as_deref(), Some("Ember"));
}

#[gpui_kit::test]
fn the_look_there_is_has_its_name_in_its_room_once_the_list_is_there(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let harbor = community().remove(0).theme;
    let saved = AppState {
        settings: Settings {
            theme: Theme::Dark,
            style: harbor.style.clone(),
            ..Settings::default()
        },
        ..AppState::default()
    };
    let fake = Fake::new();
    *lock(&fake.kept_themes) = community();
    let mut shown = open_over(cx, fake, saved, |cx| {
        cx.default_global::<Begins>().0 = Some((Section::Yours, works::WORN.into()));
    });
    assert_eq!(shown.room().as_deref(), Some("Harbor"));
}

#[gpui_kit::test]
fn a_theme_that_is_gone_from_the_list_leaves_one_at_the_wall(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut shown = open_for(cx, "gone.json");
    assert_eq!((shown.room(), shown.hang().len()), (None, 4));
    // It isn't waited for: the next list doesn't open a room under somebody's hands.
    let mut more = community();
    more.push(listed(theme("Gone", None, [200, 170, 110]), (0, 0), "2026-12-22"));
    *lock(&shown.fake.community) = Some(more);
    shown.press("f5");
    assert_eq!((shown.room(), shown.hang().len()), (None, 5));
}
