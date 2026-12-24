//! Tests of the marketplace, over a glint-core that is played: what it lists and what is installed is what the test says,
//! and an install ends when the test has it end.

use super::*;
use crate::core_bridge::CallError;
use crate::explorer::{self, fake::FakeDisk};
use crate::persistence;
use crate::plugins::fake::Fake as Plugins;
use crate::plugins::look_again;
use crate::plugins::settles::SETTLES;
use crate::testing::{self, Host, by_id, click, frames, has_id, press};
use glint_core::plugins::NotRead;
use glint_model::i18n::{Language, speaking};
use glint_model::location::Location;
use glint_model::plugins::market::{Counts, Index, Origin};
use glint_model::plugins::{Plugin, Version};
use glint_model::store::AppState;
use gpui_kit::test::{ElementSnapshot, TestWindowExt};
use gpui_kit::{ElementId, TestAppContext, VisualTestContext};
use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, SystemTime};

mod making;

/// Three plugins for this Glint and one for a later one. `#1` and the like stand for the hash of a file.
const INDEX: &str = r##"{"format": 1, "plugins": [
    {"id": "data-peek", "by": "glint", "since": "2026-12-01T00:00:00Z",
        "source": "https://github.com/shadijhade/glint-plugins/tree/main/plugins/data-peek",
        "page": {"at": "pages/data-peek.md", "size": 1, "sha256": "#1"},
        "pictures": [{"at": "pictures/1.png", "size": 1, "sha256": "#2"}, {"at": "pictures/2.png", "size": 1, "sha256": "#3"}],
        "releases": [{
            "manifest": {"name": "Data Peek", "version": "1.2.0", "description": "Looks into large tables",
                "author": "Glint", "license": "MIT", "categories": ["documents"], "main": "main.js",
                "commands": [{"label": "Look into it", "call": "look", "types": ["csv", "json"]}],
                "thumbnails": [{"call": "table", "types": ["csv"]}],
                "may": [{"read": "chosen", "why": "To show what is in the tables"}],
                "words": {"ar": {"Look into it": "انظر فيه"}}},
            "date": "2026-12-20T10:00:00Z", "news": "Reads larger files",
            "file": {"at": "files/data-peek.zip", "size": 1000, "sha256": "#4"}}]},
    {"id": "tidy-text", "since": "2026-12-10T00:00:00Z",
        "releases": [{
            "manifest": {"name": "Tidy Text", "version": "0.3.0", "description": "Counts the words of what you paste",
                "author": "Ada", "categories": ["documents"], "main": "main.js",
                "commands": [{"label": "Count words", "call": "count"}]},
            "date": "2026-12-12T10:00:00Z", "file": {"at": "files/tidy-text.zip", "size": 1000, "sha256": "#5"}}]},
    {"id": "halves", "since": "2026-12-05T00:00:00Z",
        "releases": [{
            "manifest": {"name": "Halves", "version": "2.0.0", "description": "Makes pictures half as large",
                "author": "Ben", "categories": ["pictures"],
                "commands": [{"label": "Halve", "run": "halve.exe {paths}"}]},
            "date": "2026-12-06T10:00:00Z", "file": {"at": "files/halves.zip", "size": 1000, "sha256": "#6"}}]},
    {"id": "tomorrow", "since": "2026-12-05T00:00:00Z",
        "releases": [{
            "manifest": {"glint": "99.0.0", "name": "Tomorrow", "version": "1.0.0"},
            "date": "2026-12-06T10:00:00Z", "file": {"at": "files/tomorrow.zip", "size": 1000, "sha256": "#7"}}]}
]}"##;

/// A list without a line, and no installs.
const NO_LINES: [&str; 0] = [];
const NOTHING: [(String, Over); 0] = [];

/// A glint-core that is played.
#[derive(Default)]
struct Fake {
    kept: Mutex<Option<List>>,
    /// What the marketplace answers. Without it, there is no connection.
    online: Mutex<Option<List>>,
    fetches: AtomicUsize,
    /// The files that can be fetched, by where they are.
    files: Mutex<HashMap<String, Vec<u8>>>,
    /// The plugins on this PC.
    here: Mutex<Vec<Found>>,
    installs: Mutex<Vec<Install>>,
    /// What the person gave the plugins.
    given: Mutex<Given>,
    /// What was removed, switched on or off, and taken back.
    done: Mutex<Vec<String>>,
}

/// An install that is under way.
struct Install {
    release: Release,
    over: Over,
    stop: Arc<AtomicBool>,
    progress: Channel<u64>,
    ends: async_channel::Sender<Result<Agreed, Error>>,
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What is answered at once.
fn at_once<T: Send + 'static>(answer: T) -> Fut<T> {
    Box::pin(std::future::ready(answer))
}

impl Backend for Fake {
    fn kept(&self) -> Fut<Option<List>> {
        at_once(lock(&self.kept).clone())
    }

    fn fetch(&self) -> Fut<Result<List, Error>> {
        self.fetches.fetch_add(1, Ordering::Relaxed);
        at_once(lock(&self.online).clone().ok_or(Error::Later))
    }

    fn file(&self, hosted: Hosted) -> Fut<Result<Vec<u8>, Error>> {
        at_once(lock(&self.files).get(&hosted.at).cloned().ok_or(Error::NotAsListed))
    }

    fn install(
        &self,
        release: Release,
        over: Over,
        stop: Arc<AtomicBool>,
        progress: Channel<u64>,
    ) -> Fut<Result<Agreed, Error>> {
        let (ends, ended) = async_channel::bounded(1);
        lock(&self.installs).push(Install {
            release,
            over,
            stop,
            progress,
            ends,
        });
        Box::pin(async move { ended.recv().await.unwrap_or(Err(Error::Cancelled)) })
    }

    fn remove(&self, id: String) -> Fut<Result<(), Error>> {
        lock(&self.here).retain(|found| found.id != id);
        lock(&self.done).push(format!("remove {id}"));
        at_once(Ok(()))
    }

    fn installed(&self) -> Fut<Result<Vec<Found>, plugins::Error>> {
        at_once(Ok(lock(&self.here).clone()))
    }

    fn switch(&self, id: String, on: bool) -> Fut<Result<(), plugins::Error>> {
        for found in lock(&self.here).iter_mut().filter(|found| found.id == id) {
            found.is_on = on;
        }
        lock(&self.done).push(format!("switch {id} {}", if on { "on" } else { "off" }));
        at_once(Ok(()))
    }

    fn given(&self, _: String) -> Fut<Result<Given, plugins::Error>> {
        at_once(Ok(lock(&self.given).clone()))
    }

    fn take_back(&self, id: String, kind: Kind, one: String) -> Fut<Result<(), plugins::Error>> {
        lock(&self.done).push(format!("take {kind:?} {one} from {id}"));
        if kind == Kind::Password {
            return at_once(Err(plugins::Error::Administrator));
        }
        let mut given = lock(&self.given);
        given.folders.retain(|other| *other != one);
        given.servers.retain(|other| *other != one);
        at_once(Ok(()))
    }

    fn page(&self, id: String) -> Fut<Option<String>> {
        let has_one = lock(&self.here).iter().any(|found| found.id == id);
        at_once(has_one.then(|| "# Its title\n\nWhat is in its folder".to_owned()))
    }

    fn folder(&self) -> Fut<Result<PathBuf, plugins::Error>> {
        at_once(Ok(r"C:\Data\plugins".into()))
    }

    /// The pictures of these tests have been fetched already.
    fn draw(&self, picture: Recipe, frame: Frame) -> Fut<Option<Drawn>> {
        CoreBackend.draw(picture, frame)
    }
}

impl Fake {
    /// What was asked to be installed, over what.
    fn installs(&self) -> Vec<(String, Over)> {
        let installs = lock(&self.installs);
        let asked = installs.iter().map(|one| (one.release.plugin.id.clone(), one.over));
        asked.collect()
    }

    /// The install of `id` ends.
    fn ends(&self, id: &str, cx: &mut VisualTestContext) {
        let install = self.take(id);
        let plugin = install.release.plugin;
        let agreed = Agreed::to(&plugin.may, plugin.starts_programs().then(|| "files".to_owned()));
        let mut here = lock(&self.here);
        here.retain(|found| found.id != id);
        here.push(Found {
            id: id.into(),
            origin: Origin::Market(install.release.version),
            plugin: Ok(plugin),
            taken_back: None,
            is_on: true,
        });
        drop(here);
        install.ends.try_send(Ok(agreed)).expect("it is waited for");
        cx.run_until_parked();
    }

    /// The install of `id` fails.
    fn fails(&self, id: &str, error: Error, cx: &mut VisualTestContext) {
        self.take(id).ends.try_send(Err(error)).expect("it is waited for");
        cx.run_until_parked();
    }

    fn take(&self, id: &str) -> Install {
        let mut installs = lock(&self.installs);
        let at = installs.iter().position(|one| one.release.plugin.id == id);
        installs.remove(at.expect("it is being installed"))
    }

    fn done(&self) -> Vec<String> {
        std::mem::take(&mut lock(&self.done))
    }
}

/// The list as [`INDEX`] has it, `at` this time.
fn list(at: SystemTime) -> List {
    let hashed = (1..=7).fold(INDEX.to_owned(), |text, n| {
        text.replace(&format!("#{n}\""), &format!("{}\"", n.to_string().repeat(64)))
    });
    List {
        index: Index::read(&hashed).expect("a list without a fault"),
        counts: Counts::read(r#"{"data-peek": 8755, "halves": 12}"#),
        at,
    }
}

/// The plugin `id` as the marketplace has it, which came from there in `version`.
fn from_there(id: &str, version: &str) -> Found {
    let list = list(SystemTime::now());
    let offer = list.index.offer(id).expect("it is listed");
    Found {
        id: id.into(),
        plugin: Ok(offer.release.plugin.clone()),
        origin: Origin::Market(Version::read(version).expect("a version")),
        taken_back: None,
        is_on: true,
    }
}

/// A plugin that somebody put in its folder.
fn own(id: &str, manifest: &str) -> Found {
    Found {
        id: id.into(),
        plugin: Plugin::read(id, manifest).map_err(NotRead::Fault),
        origin: Origin::Folder,
        taken_back: None,
        is_on: true,
    }
}

/// A window with a connection to the marketplace, and `here` on this PC.
fn window(cx: &mut TestAppContext, here: Vec<Found>) -> (VisualTestContext, Arc<Fake>) {
    window_over(cx, |fake| {
        *lock(&fake.online) = Some(list(SystemTime::now()));
        *lock(&fake.here) = here;
    })
}

fn window_over(cx: &mut TestAppContext, set_up: impl FnOnce(&Fake)) -> (VisualTestContext, Arc<Fake>) {
    let fake = Arc::new(Fake::default());
    set_up(&fake);
    let backend: Arc<dyn Backend> = fake.clone();
    // What came from the marketplace was agreed to when it was installed.
    let here = lock(&fake.here).clone();
    let agreed = here.iter().filter_map(|found| {
        let plugin = found.plugin.as_ref().ok()?;
        let files = plugin.starts_programs().then(|| "files".to_owned());
        Some((found.id.clone(), Agreed::to(&plugin.may, files)))
    });
    let allowed_plugins: BTreeMap<_, _> = agreed.collect();
    cx.update(|cx| {
        testing::init(cx);
        let app = AppState {
            allowed_plugins,
            ..AppState::default()
        };
        persistence::init_with(cx, app);
        init_with(cx, backend);
    });
    let mut visual = testing::open_window(cx, |_, cx| cx.new(|_| Host)).0;
    visual.update(|window, _| window.activate_window());
    visual.run_until_parked();
    (visual, fake)
}

fn opens(cx: &mut VisualTestContext, place: Place) {
    cx.update(|window, cx| open(place, window, cx));
    cx.run_until_parked();
    frames(cx);
}

fn found(cx: &mut VisualTestContext, id: impl Into<ElementId>) -> Option<ElementSnapshot> {
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.try_find(id)
    })
}

/// The names of the plugins in the list.
fn lines(cx: &mut VisualTestContext) -> Vec<String> {
    let line = |ix: usize| {
        let line = found(cx, ("market-line", ix))?;
        line.label().map(str::to_owned)
    };
    (0..).map_while(line).collect()
}

/// What a screen reader is told of the line of the plugin at `ix`.
fn line_says(cx: &mut VisualTestContext, ix: usize) -> String {
    let line = by_id(cx, ("market-line", ix));
    line.description().unwrap_or_default().to_owned()
}

fn types(cx: &mut VisualTestContext, text: &str) {
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.input(text, cx);
    });
    cx.run_until_parked();
}

fn is_open(cx: &mut VisualTestContext) -> bool {
    has_id(cx, "market")
}

fn has_keyboard(cx: &mut VisualTestContext, id: &'static str) -> bool {
    by_id(cx, id).focused() == Some(true)
}

/// A window with a connection to the marketplace on a PC without what runs the code of plugins, of which `known` can be
/// used.
fn without_engine(cx: &mut TestAppContext, known: &[(&str, &str)]) -> (VisualTestContext, Arc<Fake>, Arc<Plugins>) {
    let (mut visual, fake) = window(cx, Vec::new());
    let there = crate::plugins::fake::fake(known);
    there.has_engine.store(false, Ordering::Relaxed);
    visual.update(|_, cx| there.install(cx));
    opens(&mut visual, Place::Browse);
    (visual, fake, there)
}

/// Whether the person has agreed to what the plugin `id` may do.
fn is_allowed(cx: &mut VisualTestContext, id: &str) -> bool {
    cx.update(|_, cx| persistence::app(cx).is_some_and(|app| app.allowed_plugins.contains_key(id)))
}

#[gpui_kit::test]
fn the_list_has_what_the_marketplace_offers_in_the_order_that_is_chosen(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _) = window(cx, Vec::new());
    opens(&mut visual, Place::Browse);
    assert_eq!(
        lines(&mut visual),
        ["Data Peek", "Halves", "Tidy Text"],
        "the most popular first"
    );
    assert_eq!(
        line_says(&mut visual, 0),
        "Looks into large tables\nGlint\n8,755 downloads"
    );
    assert_eq!(
        line_says(&mut visual, 2),
        "Counts the words of what you paste\nCommunity",
        "one nobody has installed says no number"
    );
    let header = by_id(&mut visual, "market-header");
    assert_eq!(
        (header.label(), header.description()),
        (Some("Browse"), Some("3 plugins"))
    );
    let later = by_id(&mut visual, "market-later");
    assert_eq!(later.label(), Some("1 more plugin needs a newer version of Glint."));

    click(&mut visual, "market-order-1");
    assert_eq!(
        lines(&mut visual),
        ["Tidy Text", "Halves", "Data Peek"],
        "the newest first"
    );
    click(&mut visual, "market-order-2");
    assert_eq!(lines(&mut visual), ["Data Peek", "Halves", "Tidy Text"], "by name");

    click(&mut visual, "market-place-pictures");
    assert_eq!(lines(&mut visual), ["Halves"]);
    click(&mut visual, "market-place-places");
    assert_eq!(lines(&mut visual), NO_LINES);
    let nothing = by_id(&mut visual, "market-nothing");
    assert_eq!(nothing.label(), Some("There is nothing here yet"));
}

#[gpui_kit::test]
fn what_is_typed_is_looked_for_and_the_keyboard_goes_through_what_is_found(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _) = window(cx, Vec::new());
    opens(&mut visual, Place::Browse);
    types(&mut visual, "words");
    assert_eq!(
        lines(&mut visual),
        ["Tidy Text"],
        "by what it is for and by its commands"
    );
    types(&mut visual, " nowhere");
    let nothing = by_id(&mut visual, "market-nothing");
    assert_eq!(nothing.label(), Some("No plugin matches “words nowhere”"));
    // Escape clears the box first, and the dialog stays.
    press(&mut visual, "escape");
    assert!(is_open(&mut visual));
    assert_eq!(lines(&mut visual).len(), 3);

    let current = |cx: &mut VisualTestContext| {
        let is_current = |ix: usize| found(cx, ("market-line", ix)).is_some_and(|line| line.selected() == Some(true));
        (0..3).position(is_current)
    };
    press(&mut visual, "down");
    assert!(has_keyboard(&mut visual, "market-list"));
    press(&mut visual, "end");
    assert_eq!(current(&mut visual), Some(2));
    press(&mut visual, "up");
    assert_eq!(current(&mut visual), Some(1));
    press(&mut visual, "enter");
    assert_eq!(by_id(&mut visual, "market-about").label(), Some("Halves"));
    press(&mut visual, "backspace");
    assert!(!has_id(&mut visual, "market-about"));
    assert_eq!(current(&mut visual), Some(1), "back where it was");
    press(&mut visual, "home");
    press(&mut visual, "up");
    assert!(!has_keyboard(&mut visual, "market-list"), "and out of the list again");
    press(&mut visual, "escape");
    testing::settle(&mut visual, "the dialog closes", |cx| !is_open(cx));
}

#[gpui_kit::test]
fn a_plugin_that_may_do_nothing_is_installed_at_once(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, fake) = window(cx, Vec::new());
    opens(&mut visual, Place::Browse);
    click(&mut visual, "market-get-tidy-text");
    assert_eq!(fake.installs(), [("tidy-text".to_owned(), Over::Nothing)]);
    assert!(!has_id(&mut visual, "market-question"));
    // The bar has as much of it as there is.
    let install = lock(&fake.installs)[0].progress.clone();
    install.send(250).expect("it is heard");
    visual.run_until_parked();
    let bar = by_id(&mut visual, "market-comes-tidy-text");
    assert_eq!(bar.label(), Some("Installing Tidy Text"));
    assert!(
        !has_id(&mut visual, "market-get-tidy-text"),
        "it can only be stopped now"
    );

    fake.ends("tidy-text", &mut visual);
    assert_eq!(testing::notices(&mut visual), 1);
    assert!(is_allowed(&mut visual, "tidy-text"));
    assert!(!has_id(&mut visual, "market-get-tidy-text"), "it is there");
    let place = by_id(&mut visual, "market-place-installed");
    assert_eq!(place.description(), Some("1"));
}

#[gpui_kit::test]
fn an_install_can_be_stopped(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, fake) = window(cx, Vec::new());
    opens(&mut visual, Place::Browse);
    click(&mut visual, "market-get-tidy-text");
    let stop = lock(&fake.installs)[0].stop.clone();
    click(&mut visual, "market-stop-tidy-text");
    assert!(stop.load(Ordering::Relaxed));
    assert!(!has_id(&mut visual, "market-about"), "the line isn't opened with it");
    fake.fails("tidy-text", Error::Cancelled, &mut visual);
    assert_eq!(testing::notices(&mut visual), 0, "the person knows it");
    assert!(has_id(&mut visual, "market-get-tidy-text"));
    assert!(!is_allowed(&mut visual, "tidy-text"));
}

#[gpui_kit::test]
fn an_install_goes_on_when_the_dialog_closes_and_says_how_it_went(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, fake) = window(cx, Vec::new());
    opens(&mut visual, Place::Browse);
    click(&mut visual, "market-get-tidy-text");
    press(&mut visual, "escape");
    testing::settle(&mut visual, "the dialog closes", |cx| !is_open(cx));
    assert!(!lock(&fake.installs)[0].stop.load(Ordering::Relaxed));
    fake.fails("tidy-text", Error::NotAsListed, &mut visual);
    assert_eq!(testing::notices(&mut visual), 1);
}

#[gpui_kit::test]
fn a_plugin_that_may_do_something_is_installed_once_the_person_agrees(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, fake) = window(cx, Vec::new());
    opens(&mut visual, Place::Browse);
    click(&mut visual, "market-get-data-peek");
    let question = by_id(&mut visual, "market-question");
    assert_eq!(question.label(), Some("Install Data Peek?"));
    let said = question.description().unwrap_or_default().to_owned();
    assert!(said.starts_with("By Glint · Version 1.2.0\nGlint\n"), "{said}");
    let may = by_id(&mut visual, ("plugin-may", 0_usize));
    assert_eq!(may.description(), Some("Its reason: To show what is in the tables"));
    // Neither Enter nor the second press of a double click agrees.
    press(&mut visual, "enter");
    click(&mut visual, "market-agree");
    assert_eq!(fake.installs(), NOTHING);
    visual.executor().advance_clock(SETTLES);
    click(&mut visual, "market-cancel");
    testing::settle(&mut visual, "the question closes", |cx| !has_id(cx, "market-question"));
    assert!(is_open(&mut visual), "the marketplace is still there");
    assert_eq!(fake.installs(), NOTHING);

    click(&mut visual, "market-get-data-peek");
    visual.executor().advance_clock(SETTLES);
    click(&mut visual, "market-agree");
    assert_eq!(fake.installs(), [("data-peek".to_owned(), Over::Nothing)]);
    fake.ends("data-peek", &mut visual);
    assert!(is_allowed(&mut visual, "data-peek"), "its first run asks nothing again");
}

#[gpui_kit::test]
fn updates_that_want_no_more_come_all_at_once(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let here = ["data-peek", "tidy-text", "halves"].map(|id| from_there(id, "0.1.0"));
    let (mut visual, fake) = window(cx, here.into());
    // An earlier version of it could read nothing.
    visual.update(|_, cx| {
        persistence::update_app(cx, |app| {
            app.allowed_plugins.insert("data-peek".into(), Agreed::default());
        });
    });
    opens(&mut visual, Place::Updates);
    let place = by_id(&mut visual, "market-place-updates");
    assert_eq!(place.description(), Some("3"));
    assert_eq!(lines(&mut visual), ["Data Peek", "Halves", "Tidy Text"]);
    assert_eq!(
        line_says(&mut visual, 0),
        "Version 1.2.0: Reads larger files\nGlint\nIt wants more than you allowed before.",
        "what is new, in place of what it is for"
    );
    assert_eq!(line_says(&mut visual, 1), "Version 2.0.0\nCommunity");
    let button = by_id(&mut visual, "market-update-all");
    assert_eq!(button.label(), Some("Update all (2)"));
    click(&mut visual, "market-update-all");
    let unchanged = |id: &str| (id.to_owned(), Over::Unchanged);
    assert_eq!(fake.installs(), [unchanged("tidy-text"), unchanged("halves")]);
    assert!(
        !has_id(&mut visual, "market-update-all"),
        "nothing is left that comes by itself"
    );
    fake.ends("halves", &mut visual);
    fake.ends("tidy-text", &mut visual);
    assert_eq!(lines(&mut visual), ["Data Peek"]);

    click(&mut visual, "market-get-data-peek");
    let question = by_id(&mut visual, "market-question");
    assert_eq!(question.label(), Some("Update Data Peek?"));
    assert!(has_id(&mut visual, "market-wants-more"));
    visual.executor().advance_clock(SETTLES);
    click(&mut visual, "market-agree");
    assert_eq!(fake.installs(), [unchanged("data-peek")]);
}

#[gpui_kit::test]
fn a_folder_somebody_changed_is_replaced_only_when_they_say_so(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, fake) = window(cx, vec![from_there("tidy-text", "0.1.0")]);
    opens(&mut visual, Place::Updates);
    click(&mut visual, "market-get-tidy-text");
    fake.fails("tidy-text", Error::Changed, &mut visual);
    frames(&mut visual);
    assert_eq!(testing::notices(&mut visual), 0, "it is asked about, and no failure");
    assert_eq!(fake.installs(), NOTHING);
    click(&mut visual, "confirm-ok");
    assert_eq!(fake.installs(), [("tidy-text".to_owned(), Over::Changed)]);
}

#[gpui_kit::test]
fn a_plugins_page_says_what_it_is_for_adds_and_may_do(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, fake) = window_over(cx, |fake| {
        *lock(&fake.online) = Some(list(SystemTime::now()));
        let page = "# Data Peek\n\nTables of any size".as_bytes().to_vec();
        *lock(&fake.files) = HashMap::from([("pages/data-peek.md".to_owned(), page)]);
    });
    opens(&mut visual, Place::Browse);
    click(&mut visual, ("market-line", 0_usize));
    frames(&mut visual);
    let head = by_id(&mut visual, "market-about-head");
    assert_eq!(head.label(), Some("Data Peek"));
    let facts = head.description().unwrap_or_default().to_owned();
    assert!(facts.starts_with("Glint\nBy Glint · Version 1.2.0 · "), "{facts}");
    assert!(facts.ends_with("8,755 downloads · MIT"), "{facts}");
    let news = by_id(&mut visual, "market-news");
    assert_eq!(
        (news.label(), news.description()),
        (Some("What's new in 1.2.0"), Some("Reads larger files"))
    );
    for (n, name, of) in [(0_usize, "Look into it", "For CSV, JSON"), (1, "Thumbnails", "For CSV")] {
        let adds = by_id(&mut visual, ("market-adds", n));
        assert_eq!((adds.label(), adds.description()), (Some(name), Some(of)));
    }
    let may = by_id(&mut visual, ("plugin-may", 0_usize));
    assert_eq!(may.description(), Some("Its reason: To show what is in the tables"));
    assert!(!has_id(&mut visual, "market-here"), "it isn't on this PC");
    // It can be installed from here too, and then the page has it.
    click(&mut visual, "market-about-get");
    visual.executor().advance_clock(SETTLES);
    click(&mut visual, "market-agree");
    fake.ends("data-peek", &mut visual);
    frames(&mut visual);
    assert!(!has_id(&mut visual, "market-about-get"));
    assert!(has_id(&mut visual, "market-here"));
    click(&mut visual, "market-back");
    assert!(!has_id(&mut visual, "market-about"));
    // A link asks first, as it leaves Glint. The keyboard goes down to it: it has the page as soon as that opens.
    click(&mut visual, ("market-line", 0_usize));
    press(&mut visual, "end");
    click(&mut visual, "market-report");
    let asked = by_id(&mut visual, "confirm").label().map(str::to_owned);
    assert_eq!(asked.as_deref(), Some("Open this link?"));
}

#[gpui_kit::test]
fn a_plugin_that_doesnt_speak_glints_language_says_that_it_is_in_english(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _) = window(cx, Vec::new());
    let mut facts_of = |id: &str| {
        visual.update(|window, cx| show(id, window, cx));
        visual.run_until_parked();
        frames(&mut visual);
        let head = by_id(&mut visual, "market-about-head");
        let facts = head.description().unwrap_or_default().to_owned();
        press(&mut visual, "escape");
        testing::settle(&mut visual, "the dialog closes", |cx| !is_open(cx));
        facts
    };
    let facts = facts_of("tidy-text");
    assert!(!facts.contains("In English"), "that goes without saying: {facts}");
    let [tidy, data] = speaking(Language::Ar, || ["tidy-text", "data-peek"].map(&mut facts_of));
    assert!(tidy.ends_with(" · بالإنجليزية"), "{tidy}");
    assert!(data.ends_with(" · MIT"), "it has words in Arabic: {data}");
}

#[gpui_kit::test]
fn the_marketplace_opens_at_a_plugin_and_from_there_the_page_that_it_adds(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let adds = r#"{"name": "Halves", "main": "main.js", "places": [{"label": "Bench", "call": "bench"}]}"#;
    let here = Found {
        origin: from_there("halves", "2.0.0").origin,
        ..own("halves", adds)
    };
    let plugin = here.plugin.as_ref().expect("it is one").clone();
    let (mut visual, _) = window(cx, vec![here]);
    let explorer = visual.update(|_, cx| {
        explorer::init_with(cx, FakeDisk::new().source());
        let explorer = explorer::explorer(cx);
        explorer.update(cx, |explorer, cx| explorer.set_plugins(&[plugin].into(), cx));
        explorer
    });
    let mut opens_at = |id: &str| {
        visual.update(|window, cx| show(id, window, cx));
        visual.run_until_parked();
        frames(&mut visual);
        by_id(&mut visual, "market-about-head").label().map(str::to_owned)
    };
    assert_eq!(
        opens_at("tidy-text").as_deref(),
        Some("Tidy Text"),
        "once the list has come"
    );
    assert_eq!(opens_at("halves").as_deref(), Some("Halves"), "and at once");
    click(&mut visual, "market-about-open");
    testing::settle(&mut visual, "the dialog closes", |cx| !is_open(cx));
    let place = explorer.read_with(&visual, |explorer, _| explorer.current_location().text().into_owned());
    assert_eq!(place, "plugin:halves/Bench");
}

#[gpui_kit::test]
fn a_picture_of_a_plugin_opens_larger_over_its_page(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let picture = |wide| testing::pictures::png(wide, 20, |_, _| [200, 30, 30, 255]);
    let (mut visual, _) = window_over(cx, |fake| {
        *lock(&fake.online) = Some(list(SystemTime::now()));
        let pictures = [("pictures/1.png", picture(40)), ("pictures/2.png", picture(60))];
        *lock(&fake.files) = pictures.map(|(at, bytes)| (at.to_owned(), bytes)).into();
    });
    opens(&mut visual, Place::Browse);
    click(&mut visual, ("market-line", 0_usize));
    testing::settle(&mut visual, "its pictures are drawn", |cx| {
        has_id(cx, "market-picture-next") && has_id(cx, "plugin-picture-drawn")
    });
    assert!(!has_id(&mut visual, "market-large"));
    click(&mut visual, "market-picture");
    frames(&mut visual);
    let large = by_id(&mut visual, "market-large");
    assert_eq!(
        (large.label(), large.focused()),
        (Some("Data Peek, picture 1 of 2"), Some(true))
    );
    // The arrows go through them, and end where the pictures do.
    for (key, label) in [
        ("right", "2 of 2"),
        ("right", "2 of 2"),
        ("left", "1 of 2"),
        ("left", "1 of 2"),
    ] {
        press(&mut visual, key);
        let large = by_id(&mut visual, "market-large");
        assert_eq!(
            large.label(),
            Some(format!("Data Peek, picture {label}").as_str()),
            "{key}"
        );
    }
    // Escape leaves the page as it was.
    press(&mut visual, "escape");
    testing::settle(&mut visual, "the picture is closed", |cx| !has_id(cx, "market-large"));
    assert!(has_id(&mut visual, "market-about"));
}

#[gpui_kit::test]
fn what_is_on_this_pc_can_be_switched_off_and_removed(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mine = own(
        "mine",
        r#"{"name": "Mine", "commands": [{"label": "Sort", "run": "sort.exe {paths}"}]}"#,
    );
    let broken = own("broken", "{");
    let mut taken_back = from_there("halves", "2.0.0");
    taken_back.taken_back = Some("It sent names elsewhere.".into());
    let here = vec![broken, taken_back, mine, from_there("tidy-text", "0.3.0")];
    let (mut visual, fake) = window(cx, here);
    opens(&mut visual, Place::Installed);
    assert_eq!(lines(&mut visual), ["broken", "Halves", "Mine", "Tidy Text"]);
    let says = line_says(&mut visual, 0);
    assert!(says.starts_with("Its plugin.json is wrong: "), "{says}");
    assert!(
        !has_id(&mut visual, "market-switch-broken"),
        "there is nothing to switch"
    );
    assert_eq!(
        line_says(&mut visual, 1),
        "Taken out of the marketplace: It sent names elsewhere.\nCommunity"
    );
    assert_eq!(
        line_says(&mut visual, 2),
        "Sort\nYour own",
        "without a description, its commands"
    );

    click(&mut visual, "market-switch-mine");
    assert_eq!(fake.done(), ["switch mine off"]);
    assert!(!has_id(&mut visual, "market-about"), "the line isn't opened with it");

    click(&mut visual, ("market-line", 2_usize));
    frames(&mut visual);
    click(&mut visual, "settings-button-market-remove");
    assert!(fake.done().is_empty(), "it is asked first");
    click(&mut visual, "confirm-ok");
    assert_eq!(fake.done(), ["remove mine"]);
    testing::settle(&mut visual, "the question closes", |cx| !has_id(cx, "confirm"));
    assert!(!has_id(&mut visual, "market-about"), "its page goes with it");
    assert_eq!(lines(&mut visual), ["broken", "Halves", "Tidy Text"]);
    assert!(!is_allowed(&mut visual, "mine"));
}

#[gpui_kit::test]
fn what_was_given_to_a_plugin_can_be_taken_back(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, fake) = window(cx, vec![from_there("tidy-text", "0.3.0")]);
    // Nothing was given to one that isn't here, nor yet to this one.
    opens(&mut visual, Place::Browse);
    click(&mut visual, ("market-line", 0_usize));
    assert!(!has_id(&mut visual, "market-given"));
    press(&mut visual, "backspace");
    click(&mut visual, "market-place-installed");
    click(&mut visual, ("market-line", 0_usize));
    assert!(!has_id(&mut visual, "market-given"));
    press(&mut visual, "backspace");
    *lock(&fake.given) = Given {
        folders: vec![r"D:\Work\Texts".into(), r"E:\".into()],
        files: vec![r"D:\Work\words.txt".into()],
        servers: vec!["https://nas:8080".into()],
        passwords: vec!["nas".into()],
    };
    click(&mut visual, ("market-line", 0_usize));
    let rows = |cx: &mut VisualTestContext| -> Vec<String> {
        let row = |number: usize| {
            let row = found(cx, ("market-given", number))?;
            Some(format!("{}: {}", row.label()?, row.description()?))
        };
        (0..).map_while(row).collect()
    };
    assert_eq!(
        rows(&mut visual),
        [
            r"Texts: D:\Work\Texts",
            r"E:: E:\",
            r"words.txt: D:\Work\words.txt",
            "https://nas:8080: A server that it may reach",
            "nas: A password that it keeps",
        ]
    );
    let take = by_id(&mut visual, "settings-button-market-take-1");
    assert_eq!(take.label(), Some("Take back “E:”"));
    click(&mut visual, "settings-button-market-take-1");
    click(&mut visual, "settings-button-market-take-2");
    let taken = [
        r"take Folder E:\ from tidy-text",
        "take Server https://nas:8080 from tidy-text",
    ];
    assert_eq!(fake.done(), taken);
    assert_eq!((rows(&mut visual).len(), testing::notices(&mut visual)), (3, 0));
    // What can't be taken stays in the list, and why is said.
    click(&mut visual, "settings-button-market-take-2");
    assert_eq!((rows(&mut visual).len(), testing::notices(&mut visual)), (3, 1));
}

#[gpui_kit::test]
fn a_folder_of_ones_own_is_in_the_way_of_a_plugin_with_its_name(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mine = own("tidy-text", r#"{"name": "My words", "commands": []}"#);
    let (mut visual, _) = window(cx, vec![mine]);
    opens(&mut visual, Place::Browse);
    assert_eq!(
        lines(&mut visual)[2],
        "Tidy Text",
        "it is still what the marketplace has"
    );
    assert!(!has_id(&mut visual, "market-get-tidy-text"));
    click(&mut visual, ("market-line", 2_usize));
    assert!(has_id(&mut visual, "market-in-the-way"));
    click(&mut visual, "market-place-installed");
    assert_eq!(lines(&mut visual), ["My words"]);
}

#[gpui_kit::test]
fn a_list_from_before_is_there_at_once_and_without_a_connection(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, fake) = window_over(cx, |fake| {
        *lock(&fake.kept) = Some(list(SystemTime::UNIX_EPOCH));
    });
    opens(&mut visual, Place::Browse);
    assert_eq!(fake.fetches.load(Ordering::Relaxed), 1, "it is an old one");
    assert_eq!(lines(&mut visual).len(), 3);
    let trouble = by_id(&mut visual, "market-trouble").label().map(str::to_owned);
    let trouble = trouble.unwrap_or_default();
    assert!(trouble.starts_with("Date of this list: "), "{trouble}");
    // Once there is a connection, what is wrong goes with what is old.
    *lock(&fake.online) = Some(list(SystemTime::now()));
    press(&mut visual, "f5");
    assert!(!has_id(&mut visual, "market-trouble"));
    press(&mut visual, "escape");
    testing::settle(&mut visual, "the dialog closes", |cx| !is_open(cx));
    opens(&mut visual, Place::Browse);
    assert_eq!(
        fake.fetches.load(Ordering::Relaxed),
        2,
        "a list this new isn't asked for again"
    );
}

#[gpui_kit::test]
fn a_marketplace_that_was_never_reached_says_so(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, fake) = window_over(cx, |_| {});
    opens(&mut visual, Place::Browse);
    let nothing = by_id(&mut visual, "market-nothing");
    assert_eq!(
        (nothing.label(), nothing.description()),
        (
            Some("The marketplace can't be reached"),
            Some("The plugin marketplace needs a newer version of Glint.")
        )
    );
    // What is installed is there all the same.
    click(&mut visual, "market-place-installed");
    assert_eq!(by_id(&mut visual, "market-nothing").label(), Some("No plugins yet"));
    click(&mut visual, "market-place-browse");
    *lock(&fake.online) = Some(list(SystemTime::now()));
    click(&mut visual, "market-again");
    assert_eq!(lines(&mut visual).len(), 3);
}

#[gpui_kit::test]
fn the_plugins_folder_opens_in_a_tab(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _) = window(cx, Vec::new());
    let explorer = visual.update(|_, cx| {
        let disk = FakeDisk::new();
        disk.folder(r"C:\Data\plugins", Vec::new());
        explorer::init_with(cx, disk.source());
        explorer::explorer(cx)
    });
    opens(&mut visual, Place::Browse);
    click(&mut visual, "market-folder");
    testing::settle(&mut visual, "the dialog closes", |cx| !is_open(cx));
    let shown = explorer.read_with(&visual, |explorer, _| explorer.current_location().clone());
    assert_eq!(shown, Location::from_path(r"C:\Data\plugins"));
}

#[gpui_kit::test]
fn its_parts_are_at_the_side_that_reading_begins_at(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _) = window(cx, Vec::new());
    for is_rtl in [false, true] {
        testing::set_rtl(is_rtl);
        opens(&mut visual, Place::Browse);
        let places = by_id(&mut visual, "market-places").bounds();
        let list = by_id(&mut visual, "market-list").bounds();
        assert_eq!(places.left() > list.right() - px(1.), is_rtl);
        let line = by_id(&mut visual, ("market-line", 0_usize)).bounds();
        let button = by_id(&mut visual, "market-get-data-peek").bounds();
        let is_at_the_right = button.center().x > line.center().x;
        assert_eq!(is_at_the_right, !is_rtl, "what can be done stands at a line's end");
        press(&mut visual, "escape");
        testing::settle(&mut visual, "the dialog closes", |cx| !is_open(cx));
    }
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn in_a_narrow_window_the_parts_are_signs_and_the_search_box_is_over_the_list(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _) = window(cx, Vec::new());
    visual.simulate_resize(size(px(640.), px(560.)));
    opens(&mut visual, Place::Browse);
    assert!(by_id(&mut visual, "market-places").bounds().size.width < px(60.));
    types(&mut visual, "tables");
    assert_eq!(lines(&mut visual), ["Data Peek"]);
    click(&mut visual, ("market-line", 0_usize));
    let (page, adds) = (
        by_id(&mut visual, "market-about").bounds(),
        by_id(&mut visual, "market-adds").bounds(),
    );
    assert!(adds.size.width > page.size.width * 0.8, "one under the other");
}

#[gpui_kit::test]
fn whoever_comes_back_from_an_editor_sees_what_is_there_now(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, fake) = window(cx, Vec::new());
    opens(&mut visual, Place::Installed);
    assert_eq!(lines(&mut visual), NO_LINES);
    *lock(&fake.here) = vec![own("mine", r#"{"name": "Mine", "commands": []}"#)];
    visual.deactivate_window();
    visual.update(|window, _| window.activate_window());
    visual.run_until_parked();
    assert_eq!(lines(&mut visual), ["Mine"]);
    // One that knows how long an install takes doesn't look for it in between.
    visual.executor().advance_clock(Duration::from_mins(1));
    assert_eq!(fake.fetches.load(Ordering::Relaxed), 1);
}

/// How often something was said in the main window.
#[derive(Default)]
struct Said(usize);

impl Global for Said {}

fn say(cx: &mut App, _: Notification) {
    cx.default_global::<Said>().0 += 1;
}

#[gpui_kit::test]
fn a_plugin_from_there_has_the_marketplace_looked_at_once_a_day(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mine = own("mine", r#"{"name": "Mine", "commands": []}"#);
    let (mut visual, fake) = window(cx, vec![mine]);
    let hour = |cx: &mut VisualTestContext| {
        cx.executor().advance_clock(Duration::from_hours(1));
        cx.run_until_parked();
    };
    let fetches = |fake: &Fake| fake.fetches.load(Ordering::Relaxed);
    let said = |cx: &mut VisualTestContext| cx.update(|_, cx| cx.default_global::<Said>().0);
    visual.update(|_, cx| watch(say, cx));
    hour(&mut visual);
    assert_eq!(fetches(&fake), 0, "nothing is from there");

    lock(&fake.here).push(from_there("halves", "1.0.0"));
    // The list of yesterday is not asked for again before it is a day old.
    let almost = SystemTime::now() - Duration::from_hours(23);
    *lock(&fake.kept) = Some(list(almost));
    hour(&mut visual);
    assert_eq!(fetches(&fake), 0);
    assert_eq!(visual.update(|_, cx| updates(cx)), 1, "but there is an update in it");
    shared_list_is_old(&mut visual);
    // Which is when it says that this one was taken back.
    lock(&fake.here)[1].taken_back = Some("It sent names elsewhere.".into());
    hour(&mut visual);
    assert_eq!(fetches(&fake), 1);
    assert_eq!(said(&mut visual), 1);
    hour(&mut visual);
    assert_eq!((fetches(&fake), said(&mut visual)), (1, 1), "and says it once");
}

/// A day goes by for the list that is known.
fn shared_list_is_old(cx: &mut VisualTestContext) {
    cx.update(|_, cx| {
        let market = shared(cx);
        market.update(cx, |market, _| market.gets_old());
    });
}

/// Even one that asks for nothing is a question then: Glint downloads a program for it.
#[gpui_kit::test]
fn what_runs_plugins_comes_with_the_first_that_has_code(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, fake, there) = without_engine(cx, &[]);
    assert!(!has_id(&mut visual, "plugin-engine"), "nothing here needs it");
    click(&mut visual, "market-get-tidy-text");
    assert!(has_id(&mut visual, "market-question") && has_id(&mut visual, "plugin-engine"));
    visual.executor().advance_clock(SETTLES);
    click(&mut visual, "market-agree");
    frames(&mut visual);
    assert_eq!(fake.installs(), [("tidy-text".to_owned(), Over::Nothing)]);
    there.engine_comes(22 << 20);
    visual.run_until_parked();
    let engine = by_id(&mut visual, "plugin-engine");
    assert_eq!(engine.description(), Some("Downloading · 22 MB of 42 MB"));
    // It is on its way, so the next has nothing to ask for.
    click(&mut visual, "market-get-data-peek");
    assert!(has_id(&mut visual, "market-question"), "it wants to read files");
    let questions = visual.update(|window, cx| {
        window.render_frame(cx);
        window.find_all("plugin-engine").len()
    });
    assert_eq!(questions, 1, "the marketplace has it, and the question doesn't");
    visual.executor().advance_clock(SETTLES);
    click(&mut visual, "market-cancel");

    fake.ends("tidy-text", &mut visual);
    assert!(there.engine_ends(Ok(())));
    visual.run_until_parked();
    assert!(!has_id(&mut visual, "plugin-engine"));
}

#[gpui_kit::test]
fn plugins_that_nothing_runs_offer_the_download_in_the_marketplace(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let runs = r#"{"commands": [{"label": "Halve", "run": "halve.exe {paths}"}]}"#;
    let has_code = r#"{"main": "main.js", "commands": [{"label": "Count", "call": "count"}]}"#;
    let (mut visual, _, there) = without_engine(cx, &[("halves", runs)]);
    assert!(!has_id(&mut visual, "plugin-engine"));
    there.has("tidy-text", has_code);
    visual.update(|_, cx| look_again(cx));
    visual.run_until_parked();
    let get = by_id(&mut visual, "market-engine-get");
    assert_eq!(get.label(), Some("Download"));
    click(&mut visual, "market-engine-get");
    click(&mut visual, "market-engine-stop");
    assert!(!there.engine_ends(Ok(())), "it was stopped");
    visual.run_until_parked();
    there.has_engine.store(false, Ordering::Relaxed);

    click(&mut visual, "market-engine-get");
    assert!(there.engine_ends(Err(CallError::Failed("There is no connection.".into()))));
    visual.run_until_parked();
    let engine = by_id(&mut visual, "plugin-engine");
    assert_eq!(engine.description(), Some("There is no connection."));
    let again = by_id(&mut visual, "market-engine-get");
    assert_eq!(again.label(), Some("Try again"));
}
