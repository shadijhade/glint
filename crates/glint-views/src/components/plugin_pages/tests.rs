//! Tests of the pages that plugins have for tabs, over plugins whose code is the test's own.

use super::*;
use crate::explorer::NavOptions;
use crate::explorer::fake::{FakeDisk, file, folder};
use crate::persistence;
use crate::plugins::fake::{Code, Fake, fake, lock};
use crate::plugins::making::fake::fake as maker;
use crate::plugins::reads_svgs;
use crate::plugins::settles::SETTLES;
use crate::testing::{self, click, has, has_id, press};
use glint_core::plugins::{Deed, Event, Reply, Step, Stopped, Wish};
use glint_model::i18n::{self as words, Language};
use glint_model::plugins::Agreed;
use glint_model::store::AppState;
use gpui_kit::{TestAppContext, VisualTestContext};
use std::collections::BTreeMap;
use std::path::PathBuf;

const PROGRAMS: &str = r#"{"name": "Package Tools", "description": "What is installed here", "main": "main.js",
    "places": [{"label": "Programs", "call": "programs", "icon": "package"}],
    "words": {"de": {"Programs": "Programme", "What is installed here": "Was hier installiert ist"}}}"#;
const PROJECTS: &str = r#"{"name": "Projects", "main": "main.js",
    "places": [{"label": "All", "call": "all"}, {"label": "New", "call": "fresh", "icon": "no such icon"}]}"#;

const AT_PROGRAMS: &str = "plugin:programs/Programs";

/// A page with a button whose function is "go".
const PAGE: &str = r#"["Forty programs", {"buttons": [{"label": "Update", "press": "go"}]}]"#;
const UPDATE: &str = "Update";

/// The window as far as these pages go: what is in its two panes.
struct Panes {
    pages: Entity<PluginPages>,
    _explorer: Subscription,
}

impl Render for Panes {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pages = self.pages.read(cx);
        let shown = [0, 1].map(|pane| div().flex_1().h_full().children(pages.in_pane(pane, cx).cloned()));
        row_start().size_full().children(shown)
    }
}

struct World {
    visual: VisualTestContext,
    explorer: Entity<Explorer>,
    pages: Entity<PluginPages>,
    plugins: Arc<Fake>,
}

/// A window whose one tab is in `C:\x`, of a person who agreed to all that is there if `is_agreed`.
fn world(cx: &mut TestAppContext, is_agreed: bool) -> World {
    let plugins = fake(&[("programs", PROGRAMS), ("projects", PROJECTS)]);
    cx.update(|cx| {
        testing::init(cx);
        let agreed = ["programs", "projects"].map(|id| (id.to_owned(), Agreed::default()));
        let app = AppState {
            allowed_plugins: BTreeMap::from_iter(agreed.into_iter().filter(|_| is_agreed)),
            ..AppState::default()
        };
        persistence::init_with(cx, app);
        reads_svgs(cx);
        plugins.install(cx);
        let disk = FakeDisk::new();
        disk.folder("C:\\", vec![folder("C:\\", "x")]);
        disk.folder("C:\\x", vec![file("C:\\x", "a.txt", 1, 1)]);
        crate::explorer::init_with(cx, disk.source());
    });
    let (mut visual, view) = testing::open_window(cx, |window, cx| {
        let pages = cx.new(|cx| PluginPages::new(window, cx));
        cx.new(|cx| Panes {
            pages,
            _explorer: cx.observe(&explorer(cx), |_, _, cx| cx.notify()),
        })
    });
    visual.update(|window, _| window.activate_window());
    let explorer = visual.update(|_, cx| explorer(cx));
    let pages = view.read_with(&visual, |view, _| view.pages.clone());
    let mut w = World {
        visual,
        explorer,
        pages,
        plugins,
    };
    w.goes("C:\\x");
    w
}

impl World {
    /// The tab with the keyboard goes to `place`.
    fn goes(&mut self, place: &str) {
        self.does(|explorer, cx| explorer.navigate(Location::parse(place), NavOptions::default(), cx));
        assert_eq!(self.path(), place);
    }

    fn does(&mut self, act: impl FnOnce(&mut Explorer, &mut Context<Explorer>)) {
        self.explorer.update(&mut self.visual, act);
        self.visual.run_until_parked();
        testing::frames(&mut self.visual);
    }

    fn goes_back(&mut self) {
        self.does(|explorer, cx| explorer.go_back(cx).detach());
    }

    fn path(&self) -> String {
        let at = |explorer: &Explorer, _: &App| explorer.current_location().text().into_owned();
        self.explorer.read_with(&self.visual, at)
    }

    fn passes(&mut self, time: Duration) {
        self.visual.executor().advance_clock(time);
        self.visual.run_until_parked();
        testing::frames(&mut self.visual);
    }

    fn has(&mut self, id: &'static str) -> bool {
        has_id(&mut self.visual, id)
    }

    /// How many times code of a plugin has begun to run.
    fn runs(&self) -> usize {
        lock(&self.plugins.codes).len()
    }

    /// Goes to the page of the programs, whose code shows [`PAGE`] and has nothing more to do.
    fn at_programs(&mut self) -> Arc<Code> {
        self.goes(AT_PROGRAMS);
        let code = self.plugins.code();
        code.shows_first(PAGE, &mut self.visual);
        assert!(self.has("plugin-page"));
        code
    }

    /// Presses the page's button.
    fn updates(&mut self) {
        testing::click_label(&mut self.visual, UPDATE);
    }
}

#[gpui_kit::test]
fn the_page_of_a_tab_begins_once_the_tab_is_at_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx, true);
    assert_eq!(w.runs(), 0);
    w.goes(AT_PROGRAMS);
    assert_eq!(w.plugins.asked(), [("Programs".to_owned(), None)]);
    let code = w.plugins.code();
    assert!(code.targets.is_empty());
    let waits = testing::by_id(&mut w.visual, "plugin-tab-waiting");
    assert_eq!(waits.label(), Some("Loading Programs"));
    code.shows(PAGE, &mut w.visual);
    assert!(w.has("plugin-page") && !w.has("plugin-tab-waiting"));
    assert!(has(&mut w.visual, "Forty programs") && has(&mut w.visual, UPDATE));
    // Another page of the same tab is another call.
    w.goes("plugin:projects/New");
    assert_eq!(w.plugins.asked(), [("New".to_owned(), None)]);
    assert!(!w.has("plugin-page"));
}

/// Back returns to the page as the person left it, for as long as they may still think of it.
#[gpui_kit::test]
fn a_page_stays_for_a_while_once_its_tab_is_elsewhere(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx, true);
    let code = w.at_programs();
    w.goes("C:\\x");
    assert!(!w.has("plugin-page") && !code.is_over());
    w.passes(STAYS / 2);
    w.goes_back();
    assert!(w.has("plugin-page") && w.runs() == 1);
    // The time begins again each time that the tab leaves it.
    w.passes(STAYS * 2);
    w.goes("C:\\x");
    w.passes(STAYS / 2);
    assert!(!code.is_over());
    w.passes(STAYS);
    assert!(code.is_over());
    w.goes_back();
    assert_eq!(w.runs(), 2);
}

/// Whoever starts something that takes long and goes on with their folders finds it done.
#[gpui_kit::test]
fn what_was_begun_on_a_page_ends_before_the_page_goes(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx, true);
    let code = w.at_programs();
    w.updates();
    assert_eq!(code.pressed(), ["go"]);
    w.goes("C:\\x");
    w.passes(STAYS * 3);
    assert!(!code.is_over() && code.is_waited_for());
    code.ends(Ok(()), &mut w.visual);
    w.passes(STAYS);
    assert!(code.is_over());
}

#[gpui_kit::test]
fn a_page_goes_on_behind_other_tabs_and_ends_with_its_own(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx, true);
    let code = w.at_programs();
    let tab = w.explorer.read_with(&w.visual, |explorer, _| explorer.active_tab_id());
    w.does(|explorer, cx| explorer.new_tab(Some(Location::parse("C:\\x")), cx));
    assert!(!w.has("plugin-page"));
    w.passes(STAYS * 3);
    assert!(!code.is_over());
    w.does(|explorer, cx| explorer.activate_tab(tab, cx));
    assert!(w.has("plugin-page") && w.runs() == 1);
    w.does(|explorer, cx| explorer.close_tab(Some(tab), cx));
    assert!(code.is_over());
}

/// A page of the last session in a tab behind another isn't worth starting a program for.
#[gpui_kit::test]
fn a_page_that_nobody_has_seen_yet_doesnt_begin(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx, true);
    let place = Location::parse(AT_PROGRAMS);
    w.does(|explorer, cx| {
        let before = explorer.active_tab_id();
        explorer.new_tab(Some(place), cx);
        explorer.activate_tab(before, cx);
    });
    assert_eq!(w.runs(), 0);
    w.does(|explorer, cx| explorer.select_tab(9, cx));
    assert_eq!((w.path().as_str(), w.runs()), (AT_PROGRAMS, 1));
}

#[gpui_kit::test]
fn a_page_of_a_plugin_nobody_agreed_to_asks_with_a_card(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx, false);
    w.goes(AT_PROGRAMS);
    assert!(w.has("plugin-tab-asks") && w.runs() == 0 && !w.has("plugin-question"));
    assert!(has(&mut w.visual, "“Programs” opens here once you allow it."));
    click(&mut w.visual, "plugin-tab-allow");
    assert!(w.has("plugin-question"));
    w.passes(SETTLES);
    click(&mut w.visual, "plugin-allow");
    w.visual.run_until_parked();
    assert_eq!(w.runs(), 1);
    w.plugins.code().shows(PAGE, &mut w.visual);
    assert!(w.has("plugin-page"));
}

#[gpui_kit::test]
fn a_page_that_its_code_closes_is_left_for_where_the_tab_was(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx, true);
    let code = w.at_programs();
    code.says(Event::Over(Ok(())), &mut w.visual);
    assert_eq!(w.path(), "C:\\x");
    // One that it failed under stays, with the way to begin it again.
    let code = w.at_programs();
    code.says(Event::Over(Err(Stopped::Ended)), &mut w.visual);
    assert_eq!(w.path(), AT_PROGRAMS);
    assert!(w.has("plugin-page"));
    let before = w.runs();
    click(&mut w.visual, "plugin-again");
    w.visual.run_until_parked();
    assert_eq!(w.runs(), before + 1);
}

#[gpui_kit::test]
fn refresh_begins_a_page_anew_unless_something_was_begun_on_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx, true);
    let refresh = |explorer: &mut Explorer, cx: &mut Context<Explorer>| drop(explorer.refresh(cx));
    let code = w.at_programs();
    w.does(refresh);
    assert!(code.is_over() && w.runs() == 2);
    let code = w.plugins.code();
    code.shows_first(PAGE, &mut w.visual);
    w.updates();
    w.does(refresh);
    assert!(!code.is_over() && w.runs() == 2);
}

/// Whoever makes the plugin sees each change at once, but never at the cost of what they have begun on the page.
#[gpui_kit::test]
fn a_page_whose_plugin_is_changed_begins_anew(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx, true);
    let maker = w.visual.update(|_, cx| maker("programs", PROGRAMS, cx));
    let code = w.at_programs();
    maker.saves("programs", &mut w.visual);
    assert!(code.is_over() && w.runs() == 2 && w.has("plugin-page"));
    let code = w.plugins.code();
    code.shows_first(PAGE, &mut w.visual);
    w.updates();
    maker.saves("programs", &mut w.visual);
    assert!(!code.is_over() && w.runs() == 2 && w.has("plugin-note-old"));
    click(&mut w.visual, "plugin-again");
    w.visual.run_until_parked();
    assert!(code.is_over() && w.runs() == 3);
}

/// What a page opens is a step on from it, which Back returns from.
#[gpui_kit::test]
fn a_folder_that_a_page_opens_is_in_the_same_tab(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx, true);
    let code = w.at_programs();
    let (path, is_folder) = (PathBuf::from("C:\\x"), true);
    code.says(Event::Open { path, is_folder }, &mut w.visual);
    assert_eq!(w.path(), "C:\\x");
    w.goes_back();
    assert!(w.has("plugin-page") && w.runs() == 1);
    code.says(Event::Reveal(PathBuf::from("C:\\x\\a.txt")), &mut w.visual);
    assert_eq!(w.path(), "C:\\x");
    let tabs = w.explorer.read_with(&w.visual, |explorer, _| explorer.tabs().count());
    assert_eq!(tabs, 1);
}

/// The person sees whose page asks before they are asked for something.
#[gpui_kit::test]
fn a_page_out_of_sight_asks_the_person_once_they_come_back(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx, true);
    let code = w.at_programs();
    w.updates();
    w.goes("C:\\x");
    let step = Step {
        path: PathBuf::from("C:\\x\\a.txt"),
        is_folder: false,
        what: Deed::Recycle,
    };
    let (answer, _heard) = Reply::new();
    lock(&code.wishes).push_back(Wish::Plan {
        title: "Tidy up".to_owned(),
        steps: vec![step],
        answer,
    });
    code.says(Event::Wish, &mut w.visual);
    assert!(!w.has("plugin-asks"));
    w.goes_back();
    assert!(w.has("plugin-asks"));
}

#[gpui_kit::test]
fn a_page_whose_plugin_is_gone_begins_once_that_is_back(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx, true);
    w.plugins.loses("programs");
    w.visual.update(|_, cx| plugins::look_again(cx));
    w.visual.run_until_parked();
    w.goes(AT_PROGRAMS);
    assert!(w.has("plugin-tab-failed") && w.has("plugin-tab-market"));
    let why = "Can't show this page · The plugin isn't here anymore.";
    assert!(has(&mut w.visual, why));
    w.plugins.has("programs", PROGRAMS);
    w.visual.update(|_, cx| plugins::look_again(cx));
    w.visual.run_until_parked();
    assert!(!w.has("plugin-tab-failed") && w.runs() == 1);
}

/// The keyboard waits for the page, and comes to what is there for it.
#[gpui_kit::test]
fn the_keyboard_comes_to_a_page_once_there_is_one(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx, true);
    w.goes(AT_PROGRAMS);
    let has_focus = |w: &mut World| {
        let pages = w.pages.clone();
        w.visual.update(|window, cx| pages.read(cx).has_focus(window, cx))
    };
    assert!(!has_focus(&mut w));
    w.visual.update(|window, cx| {
        let page = w.pages.read(cx).in_pane(0, cx).expect("the page").clone();
        page.update(cx, |page, cx| page.focus(window, cx));
    });
    assert!(has_focus(&mut w));
    let field = r#"[{"form": [{"kind": "text", "id": "name", "label": "Name"}]}]"#;
    w.plugins.code().shows(field, &mut w.visual);
    assert!(has_focus(&mut w));
    let focused = |w: &mut World| testing::element(&mut w.visual, "Name").and_then(|field| field.focused());
    assert_eq!(focused(&mut w), Some(true));
    // One Escape leaves the field, and the page has the keyboard still.
    press(&mut w.visual, "escape");
    assert!(focused(&mut w) == Some(false) && has_focus(&mut w));
}

#[gpui_kit::test]
fn each_pane_has_a_page_of_its_own(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx, true);
    w.at_programs();
    w.does(Explorer::toggle_dual);
    w.goes(AT_PROGRAMS);
    assert_eq!(w.runs(), 2);
    let active = |w: &World| w.explorer.read_with(&w.visual, |explorer, _| explorer.active_pane());
    assert_eq!(active(&w), 1);
    // A press on the page of the other pane makes that the one with the keyboard.
    w.updates();
    assert_eq!(active(&w), 0);
}

#[test]
fn the_ways_to_pages_say_what_their_plugins_do() {
    let _guard = testing::lock();
    let read = |id, manifest| Plugin::read(id, manifest).expect("a manifest without a fault");
    let plugins = [read("programs", PROGRAMS), read("projects", PROJECTS)];
    let described = |way: Way| format!("{} ({:?}): {}, {}", way.name, way.icon, way.about, way.to().text());
    let all: Vec<String> = ways(&plugins).into_iter().map(described).collect();
    assert_eq!(
        all,
        [
            "Programs (Package): What is installed here, plugin:programs/Programs",
            "All (Puzzle): Projects, plugin:projects/All",
            "New (Puzzle): Projects, plugin:projects/New",
        ]
    );
    let german = words::speaking(Language::De, || ways(&plugins)).remove(0);
    assert_eq!(
        (german.name.as_ref(), german.about.as_ref(), german.to().text().as_ref()),
        ("Programme", "Was hier installiert ist", AT_PROGRAMS)
    );
}
